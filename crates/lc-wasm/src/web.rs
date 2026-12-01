use super::Editor;
use lc_container::{ByteSource, Error, Result};
use wasm_bindgen::prelude::*;

struct BlobSource {
    file: web_sys::File,
    reader: web_sys::FileReaderSync,
}
impl BlobSource {
    fn copy_blob(&self, blob: &web_sys::Blob, buffer: &mut [u8]) -> Result<()> {
        let bytes = self
            .reader
            .read_as_array_buffer(blob)
            .map_err(|_| Error::Corrupt("파일 읽기 실패"))?;
        let array = js_sys::Uint8Array::new(&bytes);
        if array.length() as usize != buffer.len() {
            return Err(Error::Corrupt("파일 읽기 길이"));
        }
        array.copy_to(buffer);
        Ok(())
    }

    fn slice(&self, offset: u64, end: u64) -> Result<web_sys::Blob> {
        self.file
            .slice_with_f64_and_f64(offset as f64, end as f64)
            .map_err(|_| Error::Corrupt("파일 범위 읽기 실패"))
    }
}
impl ByteSource for BlobSource {
    fn len(&self) -> Result<u64> {
        let size = self.file.size();
        if !size.is_finite() || !(0. ..=9_007_199_254_740_991.).contains(&size) {
            return Err(Error::Limit);
        }
        Ok(size as u64)
    }
    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<()> {
        let end = offset
            .checked_add(buffer.len() as u64)
            .ok_or(Error::Limit)?;
        if end > self.len()? {
            return Err(Error::Corrupt("파일 범위 초과"));
        }
        self.copy_blob(&self.slice(offset, end)?, buffer)
    }

    fn read_ranges(&self, ranges: &[(u64, usize)], buffer: &mut [u8]) -> Result<()> {
        if let [(offset, len)] = ranges {
            if *len != buffer.len() {
                return Err(Error::Corrupt("파일 읽기 길이"));
            }
            return self.read_at(*offset, buffer);
        }
        let file_len = self.len()?;
        let mut remaining = buffer.len();
        let parts = js_sys::Array::new();
        for &(offset, len) in ranges {
            let end = offset.checked_add(len as u64).ok_or(Error::Limit)?;
            if end > file_len {
                return Err(Error::Corrupt("파일 범위 초과"));
            }
            remaining = remaining
                .checked_sub(len)
                .ok_or(Error::Corrupt("파일 읽기 길이"))?;
            if len != 0 {
                parts.push(self.slice(offset, end)?.as_ref());
            }
        }
        if remaining != 0 {
            return Err(Error::Corrupt("파일 읽기 길이"));
        }
        if buffer.is_empty() {
            return Ok(());
        }
        // The composite Blob holds slices in output order for a single synchronous read.
        let blob = web_sys::Blob::new_with_blob_sequence(parts.as_ref())
            .map_err(|_| Error::Corrupt("파일 범위 읽기 실패"))?;
        self.copy_blob(&blob, buffer)
    }
}
fn error(e: Error) -> JsValue {
    JsValue::from_str(&e.to_string())
}
#[wasm_bindgen]
pub struct WasmViewer {
    inner: Editor,
    unwrapped: Option<web_sys::File>,
}
fn blob_source(file: web_sys::File) -> std::result::Result<Box<dyn ByteSource>, JsValue> {
    let source = BlobSource {
        file,
        reader: web_sys::FileReaderSync::new()
            .map_err(|_| JsValue::from_str("워커 파일 읽기를 사용할 수 없습니다"))?,
    };
    // Each FileReaderSync call has a large fixed cost; read cached blocks.
    Ok(Box::new(
        super::cache::BlockCache::new(source).map_err(error)?,
    ))
}
#[wasm_bindgen]
pub fn open(file: web_sys::File) -> std::result::Result<WasmViewer, JsValue> {
    let filename = file.name();
    let source = blob_source(file)?;
    let package = lc_container::Package::open_with_media_probe(source.as_ref()).map_err(error)?;
    let Some(rebuilt) = lc_container::unwrap(source.as_ref(), &package).map_err(error)? else {
        return Ok(WasmViewer {
            inner: Editor::open_parsed(source, package, &filename).map_err(error)?,
            unwrapped: None,
        });
    };
    // Page code slices media and unchanged save ranges from a File. Hand the
    // rebuilt document over as one, then release the copy in WASM memory.
    let name = lc_container::document_path(std::path::Path::new(&filename), rebuilt.extension)
        .to_string_lossy()
        .into_owned();
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(rebuilt.bytes.as_slice()));
    drop(rebuilt);
    let file = web_sys::File::new_with_u8_array_sequence(parts.as_ref(), &name)
        .map_err(|_| error(Error::Limit))?;
    Ok(WasmViewer {
        inner: Editor::open(blob_source(file.clone())?, &name).map_err(error)?,
        unwrapped: Some(file),
    })
}
#[wasm_bindgen]
impl WasmViewer {
    /// The rebuilt single-file document when the picked file was a wrapper.
    /// Save and media ranges refer to this file, not to the picked one.
    #[wasm_bindgen(js_name=unwrappedFile)]
    pub fn unwrapped_file(&self) -> Option<web_sys::File> {
        self.unwrapped.clone()
    }
    pub fn enable_keynote_move(&mut self) -> std::result::Result<String, JsValue> {
        self.inner
            .enable_keynote_move()
            .map(|value| value.to_string())
            .map_err(error)
    }
    #[wasm_bindgen(js_name=enableKeynoteResize)]
    pub fn enable_keynote_resize(&mut self, id: &str) -> std::result::Result<String, JsValue> {
        self.inner
            .enable_keynote_resize(id)
            .map(|v| v.to_string())
            .map_err(error)
    }
    #[wasm_bindgen(js_name=enableKeynotePlacement)]
    pub fn enable_keynote_placement(&mut self, id: &str) -> std::result::Result<String, JsValue> {
        self.inner
            .enable_keynote_placement(id)
            .map(|v| v.to_string())
            .map_err(error)
    }
    #[wasm_bindgen(js_name=enableLayoutText)]
    pub fn enable_layout_text(&mut self) -> std::result::Result<String, JsValue> {
        self.inner
            .enable_layout_text()
            .map(|info| info.to_string())
            .map_err(error)
    }
    #[wasm_bindgen(js_name=layoutText)]
    pub fn layout_text(&self, id: &str) -> std::result::Result<String, JsValue> {
        self.inner.layout_text(id).map(str::to_owned).map_err(error)
    }
    pub fn replay(&mut self, ops: &str) -> std::result::Result<String, JsValue> {
        self.inner
            .replay(ops)
            .map(|v| v.to_string())
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }
    #[wasm_bindgen(js_name=savePlan)]
    pub fn save_plan(&self) -> std::result::Result<JsValue, JsValue> {
        let parts = js_sys::Array::new();
        self.inner
            .allow_save()
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        for part in &self.inner.save_plan().segments {
            let object = js_sys::Object::new();
            match part {
                lc_container::Segment::CopyRange { offset, len } => {
                    let _ = js_sys::Reflect::set(
                        &object,
                        &"offset".into(),
                        &JsValue::from_f64(*offset as f64),
                    );
                    let _ = js_sys::Reflect::set(
                        &object,
                        &"len".into(),
                        &JsValue::from_f64(*len as f64),
                    );
                }
                lc_container::Segment::Bytes(bytes) => {
                    let _ = js_sys::Reflect::set(
                        &object,
                        &"bytes".into(),
                        &js_sys::Uint8Array::from(bytes.as_slice()),
                    );
                }
            }
            parts.push(&object);
        }
        Ok(parts.into())
    }
    pub fn info(&self) -> String {
        self.inner.info().to_string()
    }
    #[wasm_bindgen(js_name=sheetSvg)]
    pub fn sheet_svg(&self, n: usize) -> std::result::Result<String, JsValue> {
        self.inner
            .sheet_svg(n)
            .map(|v| v.to_string())
            .map_err(error)
    }
    pub fn objects(&self, n: usize) -> std::result::Result<String, JsValue> {
        self.inner.objects(n).map(|v| v.to_string()).map_err(error)
    }
    #[wasm_bindgen(js_name=printPage)]
    pub fn print_page(&self, n: usize) -> std::result::Result<String, JsValue> {
        self.inner
            .print_page(n)
            .map(|v| v.to_string())
            .map_err(error)
    }
    pub fn unsupported(&self) -> String {
        self.inner.unsupported().to_string()
    }
    pub fn media(&self, index: usize) -> std::result::Result<Vec<u8>, JsValue> {
        self.inner.viewer.media(index).map_err(error)
    }
}
