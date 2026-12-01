//! Schema-free lossless wire messages. Errors never contain source data.
mod decode;
mod encode;
pub mod path;
mod tree;
pub use decode::{decode, decode_single, validate};
pub use tree::{Field, Message, Value};
pub type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Truncated,
    Invalid,
    Limit,
    Missing,
    Ambiguous,
    TypeMismatch,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Truncated => "잘린 와이어 데이터",
            Self::Invalid => "잘못된 와이어 데이터",
            Self::Limit => "와이어 처리 제한 초과",
            Self::Missing => "필드 경로 없음",
            Self::Ambiguous => "중복 필드 경로",
            Self::TypeMismatch => "필드 종류 불일치",
        })
    }
}
impl std::error::Error for Error {}
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_FIELDS: usize = 131072;
pub const MAX_DEPTH: usize = 64;
