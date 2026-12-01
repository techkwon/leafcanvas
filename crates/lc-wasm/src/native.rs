//! Native actor: the range-backed editor stays on one thread, never in IPC state.
use crate::Editor;
pub use crate::editing::SaveMode;
use lc_container::{Error, FileSource, Result};
use lc_model::media::{MediaKind, transport_type};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

type Job = Box<dyn FnOnce(&mut Option<Document>, &mut u64) + Send>;
struct Document {
    token: String,
    revision: u64,
    editor: Editor,
    cache: lc_codecs::Cache,
}
#[derive(Clone)]
pub struct NativeService(mpsc::Sender<Job>);
pub struct MediaResponse {
    pub status: u16,
    pub mime: &'static str,
    pub length: u64,
    pub content_range: Option<String>,
    pub body: Vec<u8>,
}
impl NativeService {
    pub fn start() -> Result<Self> {
        let (send, receive) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("lc-document".into())
            .spawn(move || {
                let mut document = None;
                let mut next = 0;
                for job in receive {
                    job(&mut document, &mut next);
                }
            })?;
        Ok(Self(send))
    }
    fn request<T: Send + 'static>(
        &self,
        action: impl FnOnce(&mut Option<Document>, &mut u64) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (send, receive) = mpsc::sync_channel(1);
        self.0
            .send(Box::new(move |document, next| {
                let _ = send.send(action(document, next));
            }))
            .map_err(|_| Error::Corrupt("문서 작업이 종료되었습니다"))?;
        receive
            .recv()
            .map_err(|_| Error::Corrupt("문서 응답이 종료되었습니다"))?
    }
    pub fn open(&self, path: PathBuf) -> Result<Value> {
        self.request(move |slot, next| {
            let source = FileSource::open(&path)?;
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or(Error::Corrupt("파일 이름"))?;
            let editor = Editor::open(Box::new(source), name)?;
            // A wrapped document reports its rebuilt name and length.
            let name = editor.filename();
            let size = editor.source_len()?;
            *next = next.checked_add(1).ok_or(Error::Limit)?;
            let token = next.to_string();
            let result =
                json!({"token":token,"revision":0,"name":name,"size":size,"info":editor.info()});
            *slot = Some(Document {
                token,
                revision: 0,
                editor,
                cache: Default::default(),
            });
            Ok(result)
        })
    }
    pub fn query(&self, token: String, method: String, n: usize) -> Result<Value> {
        self.request(move |slot, _| {
            let d = document(slot, &token)?;
            match method.as_str() {
                "info" => Ok(d.editor.info()),
                "sheet_svg" => d.editor.sheet_svg(n),
                "print_page" => d.editor.print_page(n),
                "objects" => d.editor.objects(n),
                "unsupported" => Ok(d.editor.unsupported()),
                _ => Err(Error::Corrupt("문서 명령")),
            }
        })
    }
    pub fn enable_keynote_move(&self, token: String) -> Result<Value> {
        self.request(move |slot, _| document(slot, &token)?.editor.enable_keynote_move())
    }
    pub fn enable_keynote_resize(&self, token: String, id: String) -> Result<Value> {
        self.request(move |slot, _| document(slot, &token)?.editor.enable_keynote_resize(&id))
    }
    pub fn enable_keynote_placement(&self, token: String, id: String) -> Result<Value> {
        self.request(move |slot, _| document(slot, &token)?.editor.enable_keynote_placement(&id))
    }
    pub fn enable_layout_text(&self, token: String) -> Result<Value> {
        self.request(move |slot, _| document(slot, &token)?.editor.enable_layout_text())
    }
    pub fn layout_text(&self, token: String, id: String) -> Result<String> {
        self.request(move |slot, _| {
            document(slot, &token)?
                .editor
                .layout_text(&id)
                .map(str::to_owned)
        })
    }
    pub fn replay(&self, token: String, ops: String) -> Result<Value> {
        self.request(move |slot, _| {
            let d = document(slot, &token)?;
            let next = d.revision.checked_add(1).ok_or(Error::Limit)?;
            let mut result = d.editor.replay(&ops).map_err(|e| match e {
                lc_edit::Error::Refused { code } => Error::Unsupported(code),
                lc_edit::Error::Container(e) => e,
            })?;
            d.revision = next;
            d.cache = Default::default();
            result["revision"] = json!(next);
            Ok(result)
        })
    }
    pub fn save(&self, token: String, path: PathBuf) -> Result<()> {
        self.request(move |slot, _| document(slot, &token)?.editor.save_atomic(&path))
    }
    /// Publish a complete staged file. For `NewCopy`, the callback must fail if
    /// the destination already exists, including when it appears during saving.
    pub fn save_with(
        &self,
        token: String,
        path: PathBuf,
        publish: impl FnOnce(&Path, &Path, SaveMode) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        self.request(move |slot, _| {
            document(slot, &token)?
                .editor
                .save_atomic_with(&path, publish)
        })
    }
    pub fn close(&self, token: String) -> Result<()> {
        self.request(move |slot, _| {
            if slot.as_ref().is_some_and(|d| d.token == token) {
                *slot = None;
            }
            Ok(())
        })
    }
    pub fn media(
        &self,
        token: String,
        revision: u64,
        entry: usize,
        range: Option<String>,
        head: bool,
    ) -> Result<MediaResponse> {
        self.request(move |slot, _| {
            let d = document(slot, &token)?;
            if revision != d.revision {
                return Err(Error::Corrupt("이전 문서 미디어 요청"));
            }
            media(&d.editor, &mut d.cache, entry, range.as_deref(), head)
        })
    }
}
fn document<'a>(slot: &'a mut Option<Document>, token: &str) -> Result<&'a mut Document> {
    slot.as_mut()
        .filter(|d| d.token == token)
        .ok_or(Error::Corrupt("닫힌 문서 요청"))
}
fn media(
    editor: &Editor,
    cache: &mut lc_codecs::Cache,
    index: usize,
    range: Option<&str>,
    head: bool,
) -> Result<MediaResponse> {
    let viewer = &editor.viewer;
    if !viewer.media_entries.contains(&index) {
        return Err(Error::Corrupt("미디어 참조 없음"));
    }
    let entry = viewer
        .package
        .entries
        .get(index)
        .ok_or(Error::Corrupt("미디어 항목 범위"))?;
    let mut prefix = vec![0; entry.uncompressed_size.min(64) as usize];
    let inflated = if entry.method == 0 {
        viewer.source.read_at(entry.data_offset, &mut prefix)?;
        None
    } else {
        let bytes = viewer.media(index)?;
        let length = prefix.len();
        prefix.copy_from_slice(bytes.get(..length).ok_or(Error::Corrupt("미디어 길이"))?);
        Some(bytes)
    };
    let kind = MediaKind::sniff(&prefix);
    if matches!(
        kind,
        MediaKind::Heif | MediaKind::Jp2 | MediaKind::Unknown | MediaKind::Opaque
    ) {
        return Err(Error::Unsupported("이 미디어 형식은 자리 표시로 보입니다"));
    }
    let converted = if kind == MediaKind::Tiff {
        let bytes = match &inflated {
            Some(b) => b.clone(),
            None => viewer.media(index)?,
        };
        Some(
            cache
                .convert(&bytes)
                .map_err(|_| Error::Corrupt("TIFF 변환 실패"))?,
        )
    } else {
        None
    };
    let memory = converted
        .as_ref()
        .map(|c| c.png.as_slice())
        .or(inflated.as_deref());
    let size = memory.map_or(entry.uncompressed_size, |b| b.len() as u64);
    let mime = if converted.is_some() {
        "image/png"
    } else {
        transport_type(&prefix).0
    };
    // HEAD describes the entire representation and ignores Range. Large media
    // GETs require a range instead of returning a truncated 200 response.
    if head {
        return Ok(MediaResponse {
            status: 200,
            mime,
            length: size,
            content_range: None,
            body: Vec::new(),
        });
    }
    let streaming = matches!(kind, MediaKind::Movie | MediaKind::Audio);
    if range.is_none() && streaming && size > 8 * 1024 * 1024 {
        return Ok(MediaResponse {
            status: 413,
            mime,
            length: 0,
            content_range: None,
            body: Vec::new(),
        });
    }
    let Some((start, end)) = byte_range(range, size) else {
        return Ok(MediaResponse {
            status: 416,
            mime,
            length: 0,
            content_range: Some(format!("bytes */{size}")),
            body: Vec::new(),
        });
    };
    // Tauri's responder owns a byte buffer. Limit each range response; a large
    // movie never becomes a whole-file allocation. Players request more ranges.
    let end = if streaming {
        end.min(start.saturating_add(8 * 1024 * 1024))
    } else {
        end
    };
    if end - start > lc_codecs::MAX_BUFFER_BYTES as u64 {
        return Err(Error::Limit);
    }
    let partial = range.is_some() || start != 0 || end != size;
    let mut body = if head {
        Vec::new()
    } else {
        vec![0; (end - start) as usize]
    };
    if !head {
        if let Some(bytes) = memory {
            body.copy_from_slice(&bytes[start as usize..end as usize]);
        } else {
            viewer.source.read_at(
                entry.data_offset.checked_add(start).ok_or(Error::Limit)?,
                &mut body,
            )?;
        }
    }
    Ok(MediaResponse {
        status: if partial { 206 } else { 200 },
        mime,
        length: end - start,
        content_range: partial.then(|| format!("bytes {start}-{}/{size}", end.saturating_sub(1))),
        body,
    })
}
/// A single HTTP byte range, returned as an exclusive end. Reject multipart,
/// overflows and unsatisfiable suffixes instead of guessing at malformed input.
pub fn byte_range(header: Option<&str>, size: u64) -> Option<(u64, u64)> {
    let Some(header) = header else {
        return Some((0, size));
    };
    let value = header.strip_prefix("bytes=")?;
    let (a, b) = value.split_once('-')?;
    let number = |s: &str| -> Option<u64> {
        if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        s.parse().ok()
    };
    if a.is_empty() {
        let suffix = number(b)?;
        return (suffix > 0 && size > 0).then(|| (size.saturating_sub(suffix), size));
    }
    let start = number(a)?;
    let end = if b.is_empty() {
        size
    } else {
        number(b)?.saturating_add(1).min(size)
    };
    (start < size && start < end).then_some((start, end))
}
