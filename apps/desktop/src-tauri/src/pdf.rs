//! Browser-engine printing. No PDF layout or document bytes cross IPC.
use crate::output::OutputVersion;
use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicI32, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

const PRINT_TIMEOUT: &str = "PDF 인쇄 시간이 초과되었습니다.";

/// Set only when automatic export saved the PDF. `main` derives the process
/// exit code from it, because a window-close exit can otherwise report 0.
pub static AUTO_SUCCESS: AtomicBool = AtomicBool::new(false);

// Enabled only for the host harness's automatic export. Emit fixed labels and
// elapsed times without inspecting or logging the document or output path.
static TIMING_START: OnceLock<Instant> = OnceLock::new();

pub fn start_timing() {
    if std::env::var_os("LC_PDF_TIMING").as_deref() == Some(std::ffi::OsStr::new("1")) {
        TIMING_START.get_or_init(Instant::now);
    }
}

pub fn mark_timing(stage: &str) {
    if let Some(start) = TIMING_START.get() {
        use std::io::Write;
        let _ = writeln!(
            std::io::stderr().lock(),
            "LC_PDF_TIME {stage} {}",
            start.elapsed().as_micros()
        );
    }
}

// Harness-only failure categories. The first observed failure owns the diagnosis.
static FAILURE: AtomicI32 = AtomicI32::new(1);

pub fn record_failure(code: i32) {
    let _ = FAILURE.compare_exchange(1, code, Ordering::AcqRel, Ordering::Acquire);
}

pub fn failure_exit() -> i32 {
    if std::env::var_os("LC_PDF_DIAGNOSTICS").as_deref() == Some(std::ffi::OsStr::new("1")) {
        FAILURE.load(Ordering::Acquire)
    } else {
        1
    }
}

#[derive(Clone, Copy)]
#[repr(i32)]
enum PdfFileFailure {
    Create = 50,
    Write = 51,
    Sync = 52,
    Publish = 53,
}

impl PdfFileFailure {
    fn error(self, automatic: bool) -> String {
        if automatic {
            record_failure(self as i32);
        }
        match self {
            Self::Create => "PDF 임시 파일 생성 실패",
            Self::Write | Self::Sync => "PDF 파일 쓰기 실패",
            Self::Publish => "PDF를 저장하지 못했습니다.",
        }
        .into()
    }
}

#[derive(Default)]
pub struct PdfState {
    output: Option<PdfDestination>,
    pub original: bool,
    busy: AtomicBool,
    completed: AtomicBool,
    temporary: Mutex<Option<PathBuf>>,
    selection: Mutex<PdfSelection>,
}
#[derive(Default)]
struct PdfSelection {
    ticket: u64,
    request: Option<PdfRequest>,
}
enum PdfRequest {
    Selected(PdfDestination),
    Printing,
    Cancelled,
}
impl PdfSelection {
    fn cancel(&mut self, ticket: &str) -> bool {
        if ticket.parse::<u64>() != Ok(self.ticket) || self.request.is_none() {
            return false;
        }
        self.request = Some(PdfRequest::Cancelled);
        true
    }

    fn start(&mut self, ticket: &str) -> Result<Option<PdfDestination>, String> {
        let expired = "PDF 저장 요청이 만료됐습니다.";
        if ticket.parse::<u64>() != Ok(self.ticket) {
            return Err(expired.into());
        }
        match self.request.take() {
            Some(PdfRequest::Selected(destination)) => {
                self.request = Some(PdfRequest::Printing);
                Ok(Some(destination))
            }
            Some(PdfRequest::Cancelled) => Ok(None),
            other => {
                self.request = other;
                Err(expired.into())
            }
        }
    }

    fn claim_publication(&mut self) -> bool {
        matches!(self.request.take(), Some(PdfRequest::Printing))
    }

    fn can_submit(&self, ticket: &str) -> bool {
        ticket.parse::<u64>() == Ok(self.ticket)
            && matches!(self.request, Some(PdfRequest::Printing))
    }
}
struct PdfDestination {
    path: PathBuf,
    version: OutputVersion,
}
impl PdfDestination {
    fn capture(path: PathBuf) -> std::io::Result<Self> {
        let version = OutputVersion::read(&path)?;
        Ok(Self { path, version })
    }
}
impl Drop for PdfState {
    fn drop(&mut self) {
        if let Ok(path) = self.temporary.get_mut()
            && let Some(path) = path.take()
        {
            let _ = std::fs::remove_file(path);
        }
    }
}
impl PdfState {
    pub(crate) fn is_automatic(&self) -> bool {
        self.output.is_some()
    }

    pub fn new(output: Option<PathBuf>, original: bool) -> Result<Self, String> {
        let output = output
            .map(PdfDestination::capture)
            .transpose()
            .map_err(|_| PdfFileFailure::Publish.error(true))?;
        Ok(Self {
            output,
            original,
            busy: AtomicBool::new(false),
            completed: AtomicBool::new(false),
            temporary: Mutex::new(None),
            selection: Mutex::new(PdfSelection::default()),
        })
    }
}
#[derive(Debug, PartialEq)]
pub struct Launch {
    pub input: Option<PathBuf>,
    pub output: Option<PathBuf>,
    pub original: bool,
}
pub fn arguments(args: Vec<std::ffi::OsString>) -> Result<Launch, String> {
    if args.len() == 4 && args[0] == "--export-pdf" && args[3] == "--original-size" {
        let mut launch = arguments(args[..3].to_vec())?;
        launch.original = true;
        return Ok(launch);
    }
    match args.as_slice() {
        [] => Ok(Launch {
            input: None,
            output: None,
            original: false,
        }),
        [flag, input, output] if flag == "--export-pdf" => {
            let input = std::fs::canonicalize(input).map_err(|_| "입력 파일을 열지 못했습니다.")?;
            let output = PathBuf::from(output);
            if !input.is_file()
                || output.file_name().is_none()
                || std::fs::canonicalize(&output).is_ok_and(|p| p == input)
            {
                return Err("PDF 출력 경로는 입력 파일과 달라야 합니다.".into());
            }
            Ok(Launch {
                input: Some(input),
                output: Some(output),
                original: false,
            })
        }
        [input] if !input.to_string_lossy().starts_with('-') => Ok(Launch {
            input: Some(input.into()),
            output: None,
            original: false,
        }),
        _ => Err("사용법: leafcanvas [파일] | --export-pdf <입력> <출력>".into()),
    }
}
#[tauri::command]
pub fn desktop_auto_pdf(
    state: State<'_, PdfState>,
    desktop: State<'_, crate::commands::Desktop>,
) -> Result<Option<&'static str>, String> {
    if state.output.is_none() {
        // The interactive UI asks while setting up window-close handling.
        desktop.mark_ready()?;
    }
    Ok(state
        .output
        .as_ref()
        .map(|_| if state.original { "original" } else { "a4" }))
}
#[tauri::command]
pub fn desktop_finish_pdf(
    app: tauri::AppHandle,
    state: State<'_, PdfState>,
    success: bool,
    open_failed: Option<bool>,
) {
    if state.output.is_some() {
        let saved = success && state.completed.load(Ordering::Acquire);
        if saved {
            AUTO_SUCCESS.store(true, Ordering::Release);
            mark_timing("finish");
        } else {
            record_failure(if open_failed == Some(true) { 41 } else { 42 });
        }
        app.exit(if saved { 0 } else { 1 });
    }
}
struct Busy<'a>(&'a AtomicBool);
impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[tauri::command]
pub async fn desktop_pick_pdf(
    window: WebviewWindow,
    state: State<'_, PdfState>,
) -> Result<Option<String>, String> {
    if state.output.is_some() {
        return Ok(Some("0".into()));
    }
    if state.busy.swap(true, Ordering::AcqRel) {
        return Err("인쇄 작업이 진행 중입니다.".into());
    }
    let _busy = Busy(&state.busy);
    state
        .selection
        .lock()
        .map_err(|_| "PDF 저장 위치를 확인하지 못했습니다.")?
        .request = None;
    let app = window.app_handle().clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("PDF로 저장")
            .add_filter("PDF 문서", &["pdf"])
            .set_file_name("학습지.pdf")
            .blocking_save_file()
    })
    .await
    .map_err(|_| "저장 창을 열지 못했습니다.")?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|_| "이 저장 경로는 지원하지 않습니다.")?;
    check_extension(&path)?;
    let destination =
        PdfDestination::capture(path).map_err(|_| "PDF 저장 위치를 확인하지 못했습니다.")?;
    let mut pending = state
        .selection
        .lock()
        .map_err(|_| "PDF 저장 위치를 확인하지 못했습니다.")?;
    pending.ticket = pending
        .ticket
        .checked_add(1)
        .ok_or("PDF 저장 요청을 만들지 못했습니다.")?;
    pending.request = Some(PdfRequest::Selected(destination));
    Ok(Some(pending.ticket.to_string()))
}

#[tauri::command]
pub fn desktop_cancel_pdf(state: State<'_, PdfState>, ticket: String) -> Result<bool, String> {
    Ok(state
        .selection
        .lock()
        .map_err(|_| "PDF 저장 위치를 확인하지 못했습니다.")?
        .cancel(&ticket))
}

#[tauri::command]
pub async fn desktop_print_pdf(
    window: WebviewWindow,
    state: State<'_, PdfState>,
    ticket: String,
) -> Result<bool, String> {
    mark_timing("print_start");
    let result = print_pdf(&window, &state, &ticket).await;
    if state.output.is_some()
        && let Err(message) = &result
    {
        record_failure(match message.as_str() {
            "인쇄 화면에 연결하지 못했습니다." | "브라우저 PDF 인쇄를 시작하지 못했습니다." => {
                44
            }
            "브라우저 PDF 인쇄 실패" | PRINT_TIMEOUT => 45,
            "PDF 크기 제한을 초과했습니다."
            | "PDF 결과 해석 실패"
            | "PDF 데이터 누락"
            | "PDF 데이터 해석 실패"
            | "PDF 형식 오류" => 46,
            "PDF 임시 파일 생성 실패" | "PDF 파일 쓰기 실패" | "PDF를 저장하지 못했습니다." => {
                47
            }
            _ => 43,
        });
    }
    result
}

fn check_extension(path: &Path) -> Result<(), String> {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
    {
        return Err("PDF 파일 확장자로 저장해 주세요.".into());
    }
    Ok(())
}

async fn print_pdf(window: &WebviewWindow, state: &PdfState, ticket: &str) -> Result<bool, String> {
    if state.busy.swap(true, Ordering::AcqRel) {
        return Err("인쇄 작업이 진행 중입니다.".into());
    }
    let _busy = Busy(&state.busy);
    let manual_destination;
    let destination = if let Some(destination) = &state.output {
        if ticket != "0" {
            return Err("PDF 저장 요청이 만료됐습니다.".into());
        }
        destination
    } else {
        let selected = state
            .selection
            .lock()
            .map_err(|_| "PDF 저장 위치를 확인하지 못했습니다.")?
            .start(ticket)?;
        let Some(selected) = selected else {
            return Ok(false);
        };
        manual_destination = selected;
        &manual_destination
    };
    let result = print_to_destination(window, state, destination, ticket).await;
    if !state.is_automatic()
        && let Ok(mut pending) = state.selection.lock()
    {
        pending.request = None;
    }
    result
}

async fn print_to_destination(
    window: &WebviewWindow,
    state: &PdfState,
    destination: &PdfDestination,
    ticket: &str,
) -> Result<bool, String> {
    let path = &destination.path;
    check_extension(path)?;
    // Use a sibling temporary file; failures never truncate an existing PDF.
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let temporary = parent.join(format!(
        ".lc-pdf-{}-{}.tmp",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "시계 오류")?
            .as_nanos()
    ));
    *state
        .temporary
        .lock()
        .map_err(|_| "PDF 작업을 준비하지 못했습니다.")? = Some(temporary.clone());
    let automatic = state.is_automatic();
    let exported = export(window, temporary.clone(), automatic, ticket).await;
    // Claim the final write under the same lock as cancellation. The disk
    // operation itself does not hold the lock or block the cancel command.
    let publish = if automatic {
        Ok(true)
    } else {
        state
            .selection
            .lock()
            .map(|mut pending| pending.claim_publication())
            .map_err(|_| "PDF 저장 위치를 확인하지 못했습니다.".to_string())
    };
    let result = publish.and_then(|publish| match (publish, exported) {
        (true, result) => result.and_then(|()| {
            publish_pdf(&temporary, destination, automatic)?;
            Ok(true)
        }),
        (false, Err(error)) if error == PRINT_TIMEOUT => Err(error),
        (false, _) => Ok(false),
    });
    if matches!(result, Ok(true)) {
        state.completed.store(true, Ordering::Release);
        mark_timing("published");
    } else {
        let _ = std::fs::remove_file(&temporary);
    }
    *state
        .temporary
        .lock()
        .map_err(|_| "PDF 작업을 정리하지 못했습니다.")? = None;
    result
}

fn publish_pdf(
    temporary: &Path,
    destination: &PdfDestination,
    automatic: bool,
) -> Result<(), String> {
    let result = destination.version.publish(temporary, &destination.path);
    result.map_err(|error| match error {
        lc_container::Error::OutputChanged => {
            if automatic {
                record_failure(PdfFileFailure::Publish as i32);
            }
            "저장할 PDF가 변경됐습니다. 저장 위치를 다시 골라 주세요.".into()
        }
        _ => PdfFileFailure::Publish.error(automatic),
    })
}

// The only unsafe code is the documented Windows COM boundary, confined to the
// WebView2 UI thread. Owned COM handles and callback keep their arguments alive.
#[cfg(windows)]
#[allow(unsafe_code)]
async fn export(
    window: &WebviewWindow,
    path: PathBuf,
    automatic: bool,
    ticket: &str,
) -> Result<(), String> {
    use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
    use windows::core::HSTRING;
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let app = window.app_handle().clone();
    let ticket = ticket.to_owned();
    window.with_webview(move|webview| {
        if !automatic {
            let state=app.state::<PdfState>();
            let may_submit=state.selection.lock().is_ok_and(|pending|pending.can_submit(&ticket));
            if !may_submit {
                let _=sender.try_send(Err("PDF 저장 요청이 종료됐습니다.".into()));
                return;
            }
        }
        let callback_sender=sender.clone();
        let callback=CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move|status,result| {
            let value=status.map(|()|result).map_err(|_|"브라우저 PDF 인쇄 실패".to_string());
            let _=callback_sender.try_send(value);Ok(())
        }));
        // WebView2's internal protocol print path supports CSS named-page sizes;
        // no remote-debugging port, subprocess or network connection is used.
        let result=unsafe {
            webview.controller().CoreWebView2().and_then(|core|core.CallDevToolsProtocolMethod(
                &HSTRING::from("Page.printToPDF"),
                &HSTRING::from(r#"{"printBackground":true,"displayHeaderFooter":false,"preferCSSPageSize":true,"marginTop":0,"marginBottom":0,"marginLeft":0,"marginRight":0,"transferMode":"ReturnAsBase64"}"#),
                &callback))
        };
        if result.is_err() {let _=sender.try_send(Err("브라우저 PDF 인쇄를 시작하지 못했습니다.".into()));}
    }).map_err(|_|"인쇄 화면에 연결하지 못했습니다.")?;
    tauri::async_runtime::spawn_blocking(move || {
        let result =
            receiver
                .recv_timeout(Duration::from_secs(90))
                .map_err(|error| match error {
                    std::sync::mpsc::RecvTimeoutError::Timeout => PRINT_TIMEOUT.to_string(),
                    std::sync::mpsc::RecvTimeoutError::Disconnected => {
                        "브라우저 PDF 인쇄 실패".into()
                    }
                })??;
        mark_timing("print_result");
        stage_pdf_response(&result, &path, automatic)
    })
    .await
    .map_err(|_| "PDF 인쇄 작업 종료".to_string())?
}

#[cfg(windows)]
fn pdf_data(response: &str) -> Result<std::borrow::Cow<'_, str>, String> {
    use serde_json::value::RawValue;
    use std::{borrow::Cow, collections::BTreeMap};

    if response.len() > 384 * 1024 * 1024 {
        return Err("PDF 크기 제한을 초과했습니다.".into());
    }
    let fields: BTreeMap<String, &RawValue> =
        serde_json::from_str(response).map_err(|_| "PDF 결과 해석 실패")?;
    let data = fields.get("data").ok_or("PDF 데이터 누락")?.get();
    // CDP normally returns unescaped base64. Accept escaped JSON strings too.
    match serde_json::from_str::<&str>(data) {
        Ok(text) => Ok(Cow::Borrowed(text)),
        Err(_) => serde_json::from_str(data)
            .map(Cow::Owned)
            .map_err(|_| "PDF 데이터 누락".into()),
    }
}

#[cfg(windows)]
fn stage_pdf_response(response: &str, path: &Path, automatic: bool) -> Result<(), String> {
    use base64::{engine::general_purpose::STANDARD, read::DecoderReader};
    use std::io::{BufWriter, ErrorKind, Read, Write};

    let data = pdf_data(response)?;
    let mut decoder = DecoderReader::new(data.as_bytes(), &STANDARD);
    let mut header = [0; 5];
    decoder.read_exact(&mut header).map_err(|error| {
        if error.kind() == ErrorKind::UnexpectedEof {
            "PDF 형식 오류"
        } else {
            "PDF 데이터 해석 실패"
        }
    })?;
    if &header != b"%PDF-" {
        return Err("PDF 형식 오류".into());
    }

    let output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| PdfFileFailure::Create.error(automatic))?;
    let mut output = BufWriter::with_capacity(64 * 1024, output);
    output
        .write_all(&header)
        .map_err(|_| PdfFileFailure::Write.error(automatic))?;
    let mut buffer = [0; 8192];
    loop {
        let read = decoder
            .read(&mut buffer)
            .map_err(|_| "PDF 데이터 해석 실패")?;
        if read == 0 {
            break;
        }
        output
            .write_all(&buffer[..read])
            .map_err(|_| PdfFileFailure::Write.error(automatic))?;
    }
    output
        .flush()
        .map_err(|_| PdfFileFailure::Write.error(automatic))?;
    output
        .get_ref()
        .sync_all()
        .map_err(|_| PdfFileFailure::Sync.error(automatic))
}

use tauri::Manager;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn cancels_a_selected_destination_before_the_export_starts() {
        let mut selection = PdfSelection {
            ticket: 12,
            request: Some(PdfRequest::Selected(PdfDestination {
                path: PathBuf::from("unused.pdf"),
                version: OutputVersion::Missing,
            })),
        };
        assert!(!selection.cancel("11"));
        assert!(selection.start("11").is_err());
        assert!(selection.cancel("12"));
        assert!(selection.start("12").unwrap().is_none());
        assert!(!selection.can_submit("12"));
        assert!(!selection.claim_publication());
    }

    #[test]
    fn only_cancellation_before_publication_prevents_the_final_write() {
        for (ticket, cancel_before_claim) in [("13", true), ("14", false)] {
            let mut selection = PdfSelection {
                ticket: ticket.parse().unwrap(),
                request: Some(PdfRequest::Selected(PdfDestination {
                    path: PathBuf::from("unused.pdf"),
                    version: OutputVersion::Missing,
                })),
            };
            assert!(selection.start(ticket).unwrap().is_some());
            assert!(selection.can_submit(ticket));
            assert!(!selection.can_submit("12"));
            assert!(!selection.cancel("12"));
            if cancel_before_claim {
                assert!(selection.cancel(ticket));
                assert!(!selection.can_submit(ticket));
            }
            assert_eq!(selection.claim_publication(), !cancel_before_claim);
            assert!(!selection.cancel(ticket));
            assert!(!selection.can_submit(ticket));
        }
    }

    #[cfg(windows)]
    #[test]
    fn pdf_response_borrows_plain_data_and_accepts_json_escapes() {
        use std::borrow::Cow;

        assert!(matches!(
            pdf_data(r#"{"data":"//8=","stream":null}"#).unwrap(),
            Cow::Borrowed("//8=")
        ));
        assert!(
            matches!(pdf_data(r#"{"data":"\/\/8="}"#).unwrap(), Cow::Owned(data) if data == "//8=")
        );
        assert_eq!(pdf_data(r#"{"data":null}"#).unwrap_err(), "PDF 데이터 누락");
        assert_eq!(
            pdf_data(r#"{"data":"//8="}x"#).unwrap_err(),
            "PDF 결과 해석 실패"
        );
    }

    #[cfg(windows)]
    #[test]
    fn stages_pdf_across_chunks_and_rejects_trailing_bad_base64() {
        use base64::{Engine, engine::general_purpose::STANDARD};

        let root = std::env::temp_dir().join(format!(
            "lc-pdf-response-{}-{}",
            std::process::id(),
            std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("staged.tmp");
        let mut data = b"%PDF-".to_vec();
        data.extend((0..196_608).map(|n| (n % 251) as u8));
        let mut encoded = STANDARD.encode(&data);
        let response = serde_json::json!({ "data": encoded }).to_string();
        stage_pdf_response(&response, &path, false).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), data);
        assert_eq!(
            stage_pdf_response(&response, &path, false).unwrap_err(),
            "PDF 임시 파일 생성 실패"
        );
        assert_eq!(std::fs::read(&path).unwrap(), data);
        std::fs::remove_file(&path).unwrap();

        assert_eq!(
            stage_pdf_response(r#"{"data":"YQ=="}"#, &path, false).unwrap_err(),
            "PDF 형식 오류"
        );
        assert!(!path.exists());
        encoded.pop();
        encoded.push('!');
        let malformed = serde_json::json!({ "data": encoded }).to_string();
        assert_eq!(
            stage_pdf_response(&malformed, &path, false).unwrap_err(),
            "PDF 데이터 해석 실패"
        );
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&root).unwrap();
    }

    #[test]
    fn publishing_preserves_an_output_changed_after_starting_automatic_export() {
        let root = std::env::temp_dir().join(format!(
            "lc-pdf-publish-{}-{}",
            std::process::id(),
            std::time::SystemTime::UNIX_EPOCH
                .elapsed()
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("output.pdf");
        let staged = root.join("staged.tmp");
        std::fs::write(&staged, b"candidate").unwrap();

        let missing = PdfState::new(Some(path.clone()), false).unwrap();
        std::fs::write(&path, b"created while preparing").unwrap();
        assert!(publish_pdf(&staged, missing.output.as_ref().unwrap(), false).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"created while preparing");
        assert!(crate::output::move_new(&staged, &path).is_err());

        let existing = PdfState::new(Some(path.clone()), true).unwrap();
        std::fs::write(&path, b"modified").unwrap();
        assert!(publish_pdf(&staged, existing.output.as_ref().unwrap(), false).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"modified");

        let confirmed = PdfDestination::capture(path.clone()).unwrap();
        publish_pdf(&staged, &confirmed, false).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"candidate");
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&root).unwrap();
    }
    #[test]
    fn distinguishes_pdf_file_failure_codes_without_changing_interactive_errors() {
        for (failure, code, user_message) in [
            (PdfFileFailure::Create, 50, "PDF 임시 파일 생성 실패"),
            (PdfFileFailure::Write, 51, "PDF 파일 쓰기 실패"),
            (PdfFileFailure::Sync, 52, "PDF 파일 쓰기 실패"),
            (PdfFileFailure::Publish, 53, "PDF를 저장하지 못했습니다."),
        ] {
            assert_eq!(failure as i32, code);
            assert_eq!(failure.error(false), user_message);
        }
    }
    #[test]
    fn rejects_invalid_export_arguments() {
        for args in [
            vec!["--export-pdf"],
            vec!["--export-pdf", "a"],
            vec!["--unknown"],
        ] {
            assert!(arguments(args.into_iter().map(Into::into).collect()).is_err());
        }
        assert_eq!(
            arguments(vec![]).unwrap(),
            Launch {
                input: None,
                output: None,
                original: false,
            }
        );
    }
    #[test]
    fn export_never_targets_input() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(
            arguments(vec![
                "--export-pdf".into(),
                path.clone().into(),
                path.into()
            ])
            .is_err()
        );
    }
}
