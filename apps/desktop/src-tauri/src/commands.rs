use crate::output::OutputVersion;
use crate::startup::Startup;
use lc_wasm::native::{NativeService, SaveMode};
use serde_json::{Value, json};
use std::{
    io::Read,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
use tauri::{PhysicalPosition, State};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

pub struct Desktop {
    pub service: NativeService,
    pub(crate) pending: Mutex<Option<Result<PendingFile, String>>>,
    pub(crate) picking: Arc<AtomicBool>,
    pending_image: Mutex<Option<(u64, PathBuf)>>,
    next_image: AtomicU64,
    startup: Startup,
}
pub(crate) struct PendingFile {
    pub(crate) path: PathBuf,
    pub(crate) position: Option<PhysicalPosition<f64>>,
}
impl Desktop {
    pub(crate) fn new(service: NativeService, path: Option<PathBuf>, startup: Startup) -> Self {
        Self {
            service,
            pending: Mutex::new(path.map(|path| {
                Ok(PendingFile {
                    path,
                    position: None,
                })
            })),
            picking: Arc::new(AtomicBool::new(false)),
            pending_image: Mutex::new(None),
            next_image: AtomicU64::new(1),
            startup,
        }
    }

    pub(crate) fn mark_ready(&self) -> Result<(), String> {
        if self.startup.ready() {
            Ok(())
        } else {
            Err("앱을 종료하고 있습니다.".into())
        }
    }

    fn take_image_path(&self, ticket: u64) -> Result<PathBuf, String> {
        let mut pending = self
            .pending_image
            .lock()
            .map_err(|_| "그림 경로를 확인하지 못했습니다.")?;
        if pending
            .as_ref()
            .is_none_or(|(current, _)| *current != ticket)
        {
            return Err("이 그림 요청은 만료되었습니다. 다시 놓아 주세요.".into());
        }
        Ok(pending.take().ok_or("그림 요청을 찾지 못했습니다.")?.1)
    }
}
struct PickerReservation(Arc<AtomicBool>);

impl Drop for PickerReservation {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn error(e: lc_container::Error) -> String {
    match e {
        lc_container::Error::Io(_) => "파일을 읽거나 저장하지 못했습니다.".into(),
        _ => e.to_string(),
    }
}
async fn work<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(job)
        .await
        .map_err(|_| "문서 작업이 종료되었습니다.".to_string())?
}
#[tauri::command]
pub async fn desktop_pick_file(
    app: tauri::AppHandle,
    state: State<'_, Desktop>,
) -> Result<Option<String>, String> {
    state.mark_ready()?;
    if state.picking.swap(true, Ordering::AcqRel) {
        return Err("파일 선택 창이 열려 있습니다. 문서를 선택하거나 창을 닫아 주세요.".into());
    }
    let reservation = PickerReservation(state.picking.clone());
    work(move || {
        let _reservation = reservation;
        app.dialog()
            .file()
            .set_title("학습지 열기")
            .add_filter("호환 문서", &["numbers", "pages", "key", "zip"])
            .blocking_pick_file()
            .map(|p| {
                p.into_path()
                    .map(|p| p.to_string_lossy().into_owned())
                    .map_err(|_| "이 파일 경로는 지원하지 않습니다.".into())
            })
            .transpose()
    })
    .await
}
#[tauri::command]
pub fn desktop_take_path(
    _view: tauri::Webview,
    state: State<'_, Desktop>,
) -> Result<Option<Value>, String> {
    state.mark_ready()?;
    #[cfg(windows)]
    if _view.label() == "main" {
        // The UI calls this after mounting and subscribing to native open events.
        let view = _view.clone();
        let _ = _view.run_on_main_thread(move || crate::handoff_early_window(view));
    }
    state.take_pending_file()
}

impl Desktop {
    fn take_pending_file(&self) -> Result<Option<Value>, String> {
        let Some(pending) = self
            .pending
            .lock()
            .map_err(|_| "파일 경로를 확인하지 못했습니다.".to_string())?
            .take()
        else {
            return Ok(None);
        };
        let PendingFile { path, position } = pending?;
        let extension = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(extension.as_str(), "numbers" | "pages" | "key" | "zip") {
            return Ok(Some(json!(path.to_string_lossy())));
        }
        let mime = match extension.as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            _ => return Err("학습지 파일이나 PNG·JPEG 그림을 놓아 주세요.".into()),
        };
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("그림 이름을 확인하지 못했습니다.")?
            .to_string();
        let ticket = self
            .next_image
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| "그림 요청을 더 처리할 수 없습니다.")?;
        *self
            .pending_image
            .lock()
            .map_err(|_| "그림 경로를 확인하지 못했습니다.")? = Some((ticket, path));
        let position = position.map(|point| [point.x, point.y]);
        Ok(Some(
            json!({"name":name,"mime":mime,"ticket":ticket.to_string(),"position":position}),
        ))
    }
}
const IMAGE_MAX: u64 = 16 * 1024 * 1024;

fn read_dropped_image(path: PathBuf) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|_| "그림 파일을 읽지 못했습니다.")?;
    let size = file
        .metadata()
        .map_err(|_| "그림 크기를 확인하지 못했습니다.")?
        .len();
    if size > IMAGE_MAX {
        return Err("그림은 16MB 이하만 추가할 수 있습니다.".into());
    }
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(IMAGE_MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "그림 파일을 읽지 못했습니다.")?;
    if bytes.len() as u64 > IMAGE_MAX {
        return Err("그림은 16MB 이하만 추가할 수 있습니다.".into());
    }
    if !((bytes.len() >= 24 && bytes.starts_with(b"\x89PNG\r\n\x1a\n"))
        || bytes.starts_with(b"\xff\xd8"))
    {
        return Err("PNG·JPEG 그림만 추가할 수 있습니다.".into());
    }
    Ok(bytes)
}

#[tauri::command]
pub async fn desktop_take_image(
    state: State<'_, Desktop>,
    ticket: String,
) -> Result<tauri::ipc::Response, String> {
    let ticket = ticket
        .parse::<u64>()
        .map_err(|_| "그림 요청이 올바르지 않습니다.")?;
    let path = state.take_image_path(ticket)?;
    work(move || read_dropped_image(path).map(tauri::ipc::Response::new)).await
}

#[tauri::command]
pub fn desktop_close_window(
    window: tauri::WebviewWindow,
    state: State<'_, crate::pdf::PdfState>,
) -> Result<(), String> {
    if window.label() != "main" || state.is_automatic() {
        return Err("이 창은 닫을 수 없습니다.".into());
    }
    window.destroy().map_err(|_| "창을 닫지 못했습니다.".into())
}
#[tauri::command]
pub async fn desktop_open(state: State<'_, Desktop>, path: String) -> Result<Value, String> {
    state.mark_ready()?;
    crate::pdf::mark_timing("open_start");
    let service = state.service.clone();
    let result = work(move || service.open(PathBuf::from(path)).map_err(error)).await;
    crate::pdf::mark_timing("open_end");
    result
}
#[tauri::command]
pub async fn desktop_query(
    state: State<'_, Desktop>,
    token: String,
    method: String,
    n: usize,
) -> Result<Value, String> {
    let service = state.service.clone();
    work(move || service.query(token, method, n).map_err(error)).await
}
/// Largest byte range one `desktop_media_range` call returns.
pub const MEDIA_CHUNK: u64 = 1024 * 1024;
/// Reads `[start, end)` of a referenced media entry for local image decoding.
/// Large media then never sits in this process as one whole-file buffer.
#[tauri::command]
pub async fn desktop_media_range(
    state: State<'_, Desktop>,
    token: String,
    revision: u64,
    entry: usize,
    start: u64,
    end: u64,
) -> Result<tauri::ipc::Response, String> {
    if end <= start || end - start > MEDIA_CHUNK {
        return Err("미디어 범위가 올바르지 않습니다.".into());
    }
    let service = state.service.clone();
    let range = format!("bytes={start}-{}", end - 1);
    let media = work(move || {
        service
            .media(token, revision, entry, Some(range), false)
            .map_err(error)
    })
    .await?;
    if media.status != 206 || media.body.len() as u64 != end - start {
        return Err("미디어 범위를 읽지 못했습니다.".into());
    }
    Ok(tauri::ipc::Response::new(media.body))
}
#[tauri::command]
pub async fn desktop_enable_keynote_move(
    state: State<'_, Desktop>,
    token: String,
) -> Result<Value, String> {
    let service = state.service.clone();
    work(move || service.enable_keynote_move(token).map_err(error)).await
}
#[tauri::command]
pub async fn desktop_enable_keynote_resize(
    state: State<'_, Desktop>,
    token: String,
    id: String,
) -> Result<Value, String> {
    let service = state.service.clone();
    work(move || service.enable_keynote_resize(token, id).map_err(error)).await
}
#[tauri::command]
pub async fn desktop_enable_keynote_placement(
    state: State<'_, Desktop>,
    token: String,
    id: String,
) -> Result<Value, String> {
    let service = state.service.clone();
    work(move || service.enable_keynote_placement(token, id).map_err(error)).await
}
#[tauri::command]
pub async fn desktop_enable_layout_text(
    state: State<'_, Desktop>,
    token: String,
) -> Result<Value, String> {
    let service = state.service.clone();
    work(move || service.enable_layout_text(token).map_err(error)).await
}
#[tauri::command]
pub async fn desktop_layout_text(
    state: State<'_, Desktop>,
    token: String,
    id: String,
) -> Result<String, String> {
    let service = state.service.clone();
    work(move || service.layout_text(token, id).map_err(error)).await
}
#[tauri::command]
pub async fn desktop_replay(
    state: State<'_, Desktop>,
    token: String,
    ops: String,
) -> Result<Value, String> {
    let service = state.service.clone();
    work(move || {
        service.replay(token, ops).map_err(|e| match e {
            lc_container::Error::Unsupported(code) => format!("편집 거부: {code}"),
            e => error(e),
        })
    })
    .await
}
#[tauri::command]
pub async fn desktop_save(
    app: tauri::AppHandle,
    state: State<'_, Desktop>,
    token: String,
    name: String,
) -> Result<bool, String> {
    let service = state.service.clone();
    work(move || {
        // Only this dialog supplies the write path. No filesystem plugin or
        // arbitrary output path is exposed to the webview.
        let Some(path) = app
            .dialog()
            .file()
            .set_title("편집본 저장")
            .set_file_name(name)
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = path
            .into_path()
            .map_err(|_| "이 저장 경로는 지원하지 않습니다.".to_string())?;
        let selected =
            OutputVersion::read(&path).map_err(|_| "편집본 저장 위치를 확인하지 못했습니다.")?;
        service
            .save_with(
                token,
                path,
                move |temporary, destination, mode| match mode {
                    SaveMode::NewCopy => selected.publish_copy(temporary, destination),
                    SaveMode::ReplaceAllowed => selected.publish(temporary, destination),
                },
            )
            .map_err(|failure| match failure {
                lc_container::Error::Io(ref cause)
                    if cause.kind() == std::io::ErrorKind::AlreadyExists =>
                {
                    "새 사본의 파일 이름을 골라 주세요.".into()
                }
                failure => error(failure),
            })?;
        Ok(true)
    })
    .await
}
#[tauri::command]
pub async fn desktop_close(state: State<'_, Desktop>, token: String) -> Result<(), String> {
    let service = state.service.clone();
    work(move || service.close(token).map_err(error)).await
}
fn open_link_after_consent(
    url: &str,
    confirm: impl FnOnce() -> bool,
    open: impl FnOnce(&tauri::Url) -> Result<(), String>,
) -> Result<(), String> {
    let url = tauri::Url::parse(url).map_err(|_| "올바른 웹 주소가 아닙니다.".to_string())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("이 주소는 열 수 없습니다.".into());
    }
    if confirm() { open(&url) } else { Ok(()) }
}

#[tauri::command]
pub async fn desktop_open_link(app: tauri::AppHandle, url: String) -> Result<(), String> {
    work(move || {
        open_link_after_consent(
            &url,
            || {
                app.dialog()
                    .message("외부 브라우저에서 이 주소를 열까요?")
                    .title("외부 링크 열기")
                    .buttons(MessageDialogButtons::OkCancel)
                    .blocking_show()
            },
            |url| {
                // Explorer hands the approved URL to the default browser.
                std::process::Command::new("explorer.exe")
                    .arg(url.as_str())
                    .spawn()
                    .map_err(|_| "기본 브라우저를 열지 못했습니다.".to_string())?;
                Ok(())
            },
        )
    })
    .await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::{Desktop, IMAGE_MAX, open_link_after_consent, read_dropped_image};
    use std::cell::RefCell;

    #[test]
    fn external_link_dispatch_requires_affirmative_consent() {
        let url = "https://example.invalid/worksheet";
        for (approved, expected) in [(false, &["confirm"][..]), (true, &["confirm", "open"][..])] {
            let calls = RefCell::new(Vec::new());
            assert_eq!(
                open_link_after_consent(
                    url,
                    || {
                        calls.borrow_mut().push("confirm");
                        approved
                    },
                    |confirmed_url| {
                        calls.borrow_mut().push("open");
                        assert_eq!(confirmed_url.as_str(), url);
                        Ok(())
                    },
                ),
                Ok(())
            );
            assert_eq!(calls.borrow().as_slice(), expected);
        }
    }

    #[test]
    fn external_link_invalid_url_is_rejected_before_consent() {
        for url in [
            "not a URL",
            "ftp://example.invalid/",
            "https://user:pass@example.invalid/",
        ] {
            let calls = RefCell::new(Vec::new());
            assert!(
                open_link_after_consent(
                    url,
                    || {
                        calls.borrow_mut().push("confirm");
                        true
                    },
                    |_| {
                        calls.borrow_mut().push("open");
                        Ok(())
                    },
                )
                .is_err()
            );
            assert!(calls.borrow().is_empty());
        }
    }

    #[test]
    fn dropped_image_keeps_the_position_and_authorizes_its_path_once() {
        let state = Desktop::new(
            lc_wasm::native::NativeService::start().unwrap(),
            None,
            crate::startup::Startup::watch(false),
        );
        let path = std::path::PathBuf::from("owned-drop.png");
        *state.pending.lock().unwrap() = Some(Ok(super::PendingFile {
            path: path.clone(),
            position: Some(tauri::PhysicalPosition::new(320.0, 185.0)),
        }));
        let pending = state.take_pending_file().unwrap().unwrap();
        assert_eq!(pending["position"], serde_json::json!([320.0, 185.0]));
        assert_eq!(pending["mime"], "image/png");
        let ticket: u64 = pending["ticket"].as_str().unwrap().parse().unwrap();
        assert!(state.take_pending_file().unwrap().is_none());
        assert!(state.take_image_path(ticket + 1).is_err());
        assert_eq!(state.take_image_path(ticket).unwrap(), path);
        assert!(state.take_image_path(ticket).is_err());
    }

    #[test]
    fn dropped_image_read_rejects_oversize_and_non_image_bytes() {
        let path = std::env::temp_dir().join(format!("lc-drop-image-{}.png", std::process::id()));
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(IMAGE_MAX + 1).unwrap();
        drop(file);
        assert!(
            read_dropped_image(path.clone())
                .unwrap_err()
                .contains("16MB")
        );
        std::fs::write(&path, b"not a picture").unwrap();
        assert!(
            read_dropped_image(path.clone())
                .unwrap_err()
                .contains("PNG")
        );
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.resize(24, 0);
        std::fs::write(&path, &png).unwrap();
        assert_eq!(read_dropped_image(path.clone()).unwrap(), png);
        std::fs::write(&path, [255, 216, 255, 217]).unwrap();
        assert_eq!(
            read_dropped_image(path.clone()).unwrap(),
            [255, 216, 255, 217]
        );
        std::fs::remove_file(path).unwrap();
    }
}
