//! Range-based lossless package access. Errors never contain document content.
pub mod iwa;
mod package;
mod source;
mod unwrap;
pub use package::{Entry, Format, Package, sniff};
pub use source::{ByteSource, FileSource, SavePlan, Segment};
pub use unwrap::{MAX_UNWRAPPED, Opened, Unwrapped, document_path, unwrap};
pub use write::{EncodedEntry, StoredEntry};
pub type Result<T> = std::result::Result<T, Error>;
#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Corrupt(&'static str),
    Unsupported(&'static str),
    Limit,
    #[cfg(not(target_arch = "wasm32"))]
    OutputChanged,
}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(_) => f.write_str("파일 입출력 오류"),
            Self::Corrupt(s) => write!(f, "손상된 파일: {s}"),
            Self::Unsupported(s) => write!(f, "지원하지 않는 형식: {s}"),
            Self::Limit => f.write_str("안전한 처리 크기 제한 초과"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::OutputChanged => {
                f.write_str("저장할 파일이 변경됐습니다. 저장 위치를 다시 골라 주세요.")
            }
        }
    }
}
impl std::error::Error for Error {}
pub(crate) fn slice(data: &[u8], start: usize, len: usize) -> Result<&[u8]> {
    data.get(start..start.checked_add(len).ok_or(Error::Limit)?)
        .ok_or(Error::Corrupt("잘린 바이트 범위"))
}
pub(crate) fn u16_at(d: &[u8], p: usize) -> Result<u16> {
    let b = slice(d, p, 2)?;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}
pub(crate) fn u32_at(d: &[u8], p: usize) -> Result<u32> {
    let b = slice(d, p, 4)?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}
pub(crate) fn u64_at(d: &[u8], p: usize) -> Result<u64> {
    let b = slice(d, p, 8)?;
    Ok(u64::from_le_bytes([
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
    ]))
}
mod write;
