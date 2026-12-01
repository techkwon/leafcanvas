//! Bounded, in-memory conversion of browser-incompatible images.
//!
//! HEIF and JPEG 2000 deliberately remain placeholders on every platform.
//! No filesystem, operating-system decoder, or network access is used.

use sha2::{Digest, Sha256};
use std::{collections::VecDeque, sync::Arc};

#[cfg(feature = "tiff")]
mod tiff;

/// Maximum bytes retained by the cache (external `Arc` owners are independent).
pub const CACHE_CAPACITY: usize = 64 * 1024 * 1024;
/// Maximum encoded input/output size and decoded sample-buffer size.
pub const MAX_BUFFER_BYTES: usize = 64 * 1024 * 1024;
/// Maximum first-image pixel count, before allocating decoded samples.
pub const MAX_PIXELS: u64 = 16 * 1024 * 1024;
/// Reject extreme aspect ratios as well as excessive total pixels.
pub const MAX_DIMENSION: u32 = 16_384;
const MAX_CACHE_ENTRIES: usize = 256;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn tiff_png(bytes: &[u8]) -> Result<Vec<u8>, wasm_bindgen::JsValue> {
    convert(bytes)
        .map(|image| image.png)
        .map_err(|error| wasm_bindgen::JsValue::from_str(&error.to_string()))
}

#[derive(Debug)]
pub struct Converted {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodecError {
    DecoderMissing,
    InvalidData,
    LimitExceeded,
}

impl CodecError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::DecoderMissing => "decoder-missing",
            Self::InvalidData => "invalid-data",
            Self::LimitExceeded => "limit-exceeded",
        }
    }
}

impl std::fmt::Display for CodecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::DecoderMissing => "이 이미지 형식의 디코더를 제공하지 않아 자리 표시로 보입니다",
            Self::InvalidData => "이미지 데이터가 손상되었거나 올바르지 않습니다",
            Self::LimitExceeded => "이미지의 안전한 처리 크기 제한을 초과했습니다",
        })
    }
}

impl std::error::Error for CodecError {}

/// Convert a TIFF's first image to PNG. Classification uses bytes, never names.
/// Other formats, including directly displayable ones, require no converter here.
pub fn convert(bytes: &[u8]) -> Result<Converted, CodecError> {
    if bytes.len() > MAX_BUFFER_BYTES {
        return Err(CodecError::LimitExceeded);
    }
    if !matches!(
        bytes.get(..4),
        Some(b"II\x2a\0" | b"MM\0\x2a" | b"II\x2b\0" | b"MM\0\x2b")
    ) {
        return Err(CodecError::DecoderMissing);
    }
    #[cfg(feature = "tiff")]
    {
        tiff::convert(bytes)
    }
    #[cfg(not(feature = "tiff"))]
    {
        Err(CodecError::DecoderMissing)
    }
}

/// An LRU cache keyed by the input's SHA-256; input data is never retained.
/// The cap measures actual PNG vector capacities, plus a fixed entry-count cap.
/// Cloned results held by callers may outlive eviction and are outside this cap.
pub struct Cache {
    entries: VecDeque<([u8; 32], Arc<Converted>)>,
    retained_bytes: usize,
    capacity: usize,
}

impl Default for Cache {
    fn default() -> Self {
        Self {
            entries: VecDeque::new(),
            retained_bytes: 0,
            capacity: CACHE_CAPACITY,
        }
    }
}

impl Cache {
    pub fn convert(&mut self, bytes: &[u8]) -> Result<Arc<Converted>, CodecError> {
        if bytes.len() > MAX_BUFFER_BYTES {
            return Err(CodecError::LimitExceeded);
        }
        let key = Sha256::digest(bytes).into();
        if let Some(position) = self.entries.iter().position(|(hash, _)| hash == &key)
            && let Some(entry) = self.entries.remove(position)
        {
            let converted = Arc::clone(&entry.1);
            self.entries.push_back(entry);
            return Ok(converted);
        }
        let result = Arc::new(convert(bytes)?);
        self.insert(key, Arc::clone(&result));
        Ok(result)
    }

    fn insert(&mut self, key: [u8; 32], result: Arc<Converted>) {
        let size = result.png.capacity();
        if size > self.capacity {
            return;
        }
        while self.retained_bytes > self.capacity - size || self.entries.len() >= MAX_CACHE_ENTRIES
        {
            let Some((_, old)) = self.entries.pop_front() else {
                break;
            };
            self.retained_bytes -= old.png.capacity();
        }
        self.retained_bytes += size;
        self.entries.push_back((key, result));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn absent_decoders_are_platform_independent_and_redacted() {
        for input in [
            b"\0\0\0\x18ftypheic".as_slice(),
            b"\0\0\0\x0cjP  \r\n\x87\n",
            b"\xffO\xffQ",
            b"\xff\xd8\xff",
            b"\x89PNG\r\n\x1a\n",
            b"",
        ] {
            assert_eq!(convert(input).unwrap_err(), CodecError::DecoderMissing);
        }
        assert_eq!(CodecError::DecoderMissing.code(), "decoder-missing");
        assert_eq!(CodecError::InvalidData.code(), "invalid-data");
        assert_eq!(CodecError::LimitExceeded.code(), "limit-exceeded");
        assert!(CodecError::DecoderMissing.to_string().contains("자리 표시"));
    }

    #[test]
    fn arbitrary_and_tiff_prefixed_bytes_never_panic() {
        let mut state = 0x8b5a_1987_u32;
        for length in 0..512 {
            let mut bytes: Vec<_> = (0..length)
                .map(|_| {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                    state as u8
                })
                .collect();
            let _ = convert(&bytes);
            for header in [b"II\x2a\0", b"MM\0\x2a", b"II\x2b\0", b"MM\0\x2b"] {
                if let Some(prefix) = bytes.get_mut(..4) {
                    prefix.copy_from_slice(header);
                    let _ = convert(&bytes);
                }
            }
        }
    }

    #[test]
    fn cache_accounts_for_capacity_and_evicts_oldest_retained_result() {
        let mut cache = Cache {
            capacity: 32,
            ..Cache::default()
        };
        let make = || {
            Arc::new(Converted {
                png: Vec::with_capacity(20),
                width: 1,
                height: 1,
            })
        };
        let first = make();
        cache.insert([1; 32], Arc::clone(&first));
        assert_eq!(cache.retained_bytes, 20);
        cache.insert([2; 32], make());
        assert_eq!(cache.retained_bytes, 20);
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(cache.entries[0].0, [2; 32]);
        assert_eq!(Arc::strong_count(&first), 1);
        cache.insert(
            [3; 32],
            Arc::new(Converted {
                png: Vec::with_capacity(40),
                width: 1,
                height: 1,
            }),
        );
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(Cache::default().capacity, 64 * 1024 * 1024);
    }

    #[test]
    fn zero_size_cache_entries_are_also_bounded() {
        let mut cache = Cache::default();
        for index in 0..MAX_CACHE_ENTRIES + 100 {
            let mut key = [0; 32];
            key[..8].copy_from_slice(&(index as u64).to_le_bytes());
            cache.insert(
                key,
                Arc::new(Converted {
                    png: Vec::new(),
                    width: 1,
                    height: 1,
                }),
            );
        }
        assert_eq!(cache.entries.len(), MAX_CACHE_ENTRIES);
        assert_eq!(cache.retained_bytes, 0);
    }

    #[cfg(not(feature = "tiff"))]
    #[test]
    fn disabled_tiff_feature_is_explicitly_missing() {
        assert_eq!(
            convert(b"II\x2a\0\x08\0\0\0").unwrap_err(),
            CodecError::DecoderMissing
        );
    }
}
