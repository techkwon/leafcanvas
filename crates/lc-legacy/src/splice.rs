//! Bounded byte splices; no serialization of untouched XML.
use crate::{Error, Result, tokens::MAX_XML_BYTES};
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    pub range: Range<usize>,
    pub bytes: Vec<u8>,
}

pub fn apply(original: &[u8], replacements: &[Replacement]) -> Result<Vec<u8>> {
    if original.len() > MAX_XML_BYTES || replacements.len() > 1_000_000 {
        return Err(Error::Limit);
    }
    let mut size = original.len();
    let mut end = 0;
    for r in replacements {
        if r.range.start < end || r.range.end < r.range.start || r.range.end > original.len() {
            return Err(Error::Corrupt("XML 교체 범위 겹침 또는 범위 오류"));
        }
        size = size
            .checked_sub(r.range.len())
            .and_then(|n| n.checked_add(r.bytes.len()))
            .ok_or(Error::Limit)?;
        if size > MAX_XML_BYTES {
            return Err(Error::Limit);
        }
        end = r.range.end;
    }
    let mut out = Vec::with_capacity(size);
    end = 0;
    for r in replacements {
        out.extend_from_slice(&original[end..r.range.start]);
        out.extend_from_slice(&r.bytes);
        end = r.range.end;
    }
    out.extend_from_slice(&original[end..]);
    Ok(out)
}

pub fn escape(text: &str) -> Result<String> {
    if text.len() > 1024 * 1024 {
        return Err(Error::Limit);
    }
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\r' => out.push_str("&#13;"),
            '\n' => out.push_str("&#10;"),
            '\t' => out.push_str("&#9;"),
            c if matches!(c, '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}') => {
                out.push(c)
            }
            _ => return Err(Error::Corrupt("XML에 쓸 수 없는 문자")),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    #[test]
    fn bounded_ranges_and_literal_roundtrip() {
        use super::*;
        assert!(
            apply(
                b"abc",
                &[Replacement {
                    range: std::ops::Range { start: 2, end: 1 },
                    bytes: vec![]
                }]
            )
            .is_err()
        );
        assert!(
            apply(
                b"abc",
                &[
                    Replacement {
                        range: 0..2,
                        bytes: vec![]
                    },
                    Replacement {
                        range: 1..3,
                        bytes: vec![]
                    }
                ]
            )
            .is_err()
        );
        assert!(escape("\0").is_err());
        let text = "& < > \" ' 한글😀\r\n\t";
        let escaped = escape(text).unwrap();
        assert_eq!(
            crate::tokens::decode_attribute(escaped.as_bytes()).unwrap(),
            text
        );
        let r = Replacement {
            range: 2..3,
            bytes: b"long".to_vec(),
        };
        assert_eq!(
            apply(b"  x unknown='1' ", &[r]).unwrap(),
            b"  long unknown='1' "
        );
    }
}
