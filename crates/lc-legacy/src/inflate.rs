//! Bounded ZIP deflate and gzip decoding. Only the XML entry is interpreted.
use crate::{Error, Result, TokenIndex, tokens::MAX_XML_BYTES};
use lc_container::{ByteSource, Entry, Package};
use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::{DecompressorOxide, decompress, inflate_flags};

fn corrupt() -> Error {
    Error::Corrupt("XML 압축 데이터 오류")
}

/// Inflate a complete raw deflate stream, rejecting truncated and trailing data.
fn raw(input: &[u8], limit: usize) -> Result<Vec<u8>> {
    let capacity = limit.checked_add(1).ok_or(Error::Limit)?;
    let mut output = vec![0; capacity.min(65_536)];
    let mut decoder = DecompressorOxide::new();
    let mut consumed = 0;
    let mut written = 0;
    loop {
        let (status, used, produced) = decompress(
            &mut decoder,
            &input[consumed..],
            &mut output,
            written,
            inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
        );
        consumed += used;
        written += produced;
        if written > limit {
            return Err(Error::Limit);
        }
        match status {
            TINFLStatus::Done => {
                if consumed != input.len() {
                    return Err(corrupt());
                }
                output.truncate(written);
                return Ok(output);
            }
            TINFLStatus::HasMoreOutput if output.len() < capacity => {
                output.resize(output.len().saturating_mul(2).min(capacity), 0);
            }
            _ => return Err(corrupt()),
        }
    }
}

/// Read stored/deflated bytes with ZIP size and CRC validation.
pub fn entry(source: &dyn ByteSource, entry: &Entry) -> Result<Vec<u8>> {
    if entry.compressed_size > MAX_XML_BYTES as u64
        || entry.uncompressed_size > MAX_XML_BYTES as u64
    {
        return Err(Error::Limit);
    }
    if entry.flags & 1 != 0 {
        return Err(Error::Unsupported("암호화된 ZIP"));
    }
    if entry
        .data_offset
        .checked_add(entry.compressed_size)
        .ok_or(Error::Limit)?
        > source.len()?
    {
        return Err(corrupt());
    }
    let mut bytes = vec![0; entry.compressed_size as usize];
    source.read_at(entry.data_offset, &mut bytes)?;
    let bytes = match entry.method {
        0 => bytes,
        8 => raw(&bytes, entry.uncompressed_size as usize)?,
        _ => return Err(Error::Unsupported("XML 항목 압축 방식")),
    };
    if bytes.len() as u64 != entry.uncompressed_size || crc32fast::hash(&bytes) != entry.crc32 {
        return Err(Error::Corrupt("XML 항목 크기 또는 CRC 불일치"));
    }
    Ok(bytes)
}

pub(crate) fn gzip_header_end(bytes: &[u8]) -> Result<usize> {
    if bytes.len() < 18 || bytes[..3] != [0x1f, 0x8b, 8] || bytes[3] & 0xe0 != 0 {
        return Err(corrupt());
    }
    let flags = bytes[3];
    let trailer = bytes.len() - 8;
    let mut cursor = 10usize;
    if flags & 4 != 0 {
        let len = bytes.get(cursor..cursor + 2).ok_or_else(corrupt)?;
        let len = u16::from_le_bytes([len[0], len[1]]) as usize;
        cursor = cursor.checked_add(2 + len).ok_or(Error::Limit)?;
        if cursor > trailer {
            return Err(corrupt());
        }
    }
    for flag in [8, 16] {
        if flags & flag != 0 {
            let end = bytes
                .get(cursor..trailer)
                .ok_or_else(corrupt)?
                .iter()
                .position(|&b| b == 0)
                .ok_or_else(corrupt)?;
            cursor += end + 1;
        }
    }
    if flags & 2 != 0 {
        let header_crc = bytes.get(cursor..cursor + 2).ok_or_else(corrupt)?;
        if crc32fast::hash(&bytes[..cursor]) as u16
            != u16::from_le_bytes([header_crc[0], header_crc[1]])
        {
            return Err(corrupt());
        }
        cursor += 2;
    }
    Ok(cursor)
}

pub(crate) fn gzip(bytes: &[u8]) -> Result<Vec<u8>> {
    let cursor = gzip_header_end(bytes)?;
    let trailer = bytes.len() - 8;
    let payload = bytes.get(cursor..trailer).ok_or_else(corrupt)?;
    let crc = u32::from_le_bytes([
        bytes[trailer],
        bytes[trailer + 1],
        bytes[trailer + 2],
        bytes[trailer + 3],
    ]);
    let size = u32::from_le_bytes([
        bytes[trailer + 4],
        bytes[trailer + 5],
        bytes[trailer + 6],
        bytes[trailer + 7],
    ]) as usize;
    if size > MAX_XML_BYTES {
        return Err(Error::Limit);
    }
    let output = raw(payload, size)?;
    if output.len() != size || crc32fast::hash(&output) != crc {
        return Err(corrupt());
    }
    Ok(output)
}

pub fn xml_bytes(source: &dyn ByteSource, package: &Package) -> Result<Vec<u8>> {
    let entries = package.find_all("index.xml");
    if entries.len() != 1 {
        return Err(Error::Corrupt("XML 항목 없음 또는 중복"));
    }
    let mut bytes = entry(source, entries[0])?;
    if bytes.starts_with(&[0x1f, 0x8b]) {
        bytes = gzip(&bytes)?;
    }
    Ok(bytes)
}

pub fn open(source: &dyn ByteSource, package: &Package) -> Result<TokenIndex> {
    TokenIndex::parse(xml_bytes(source, package)?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn wrapped(xml: &[u8], flags: u8) -> Vec<u8> {
        let mut bytes = vec![0x1f, 0x8b, 8, flags, 0, 0, 0, 0, 0, 255];
        if flags & 4 != 0 {
            bytes.extend_from_slice(&[2, 0, 7, 8]);
        }
        if flags & 8 != 0 {
            bytes.extend_from_slice(b"hidden-name\0");
        }
        if flags & 16 != 0 {
            bytes.extend_from_slice(b"hidden-comment\0");
        }
        if flags & 2 != 0 {
            bytes.extend_from_slice(&(crc32fast::hash(&bytes) as u16).to_le_bytes());
        }
        bytes.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(xml, 6));
        bytes.extend_from_slice(&crc32fast::hash(xml).to_le_bytes());
        bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
        bytes
    }

    #[test]
    fn bounded_deflate_rejects_truncation_trailing_and_bombs() {
        let data = vec![b'x'; 200_000];
        let compressed = miniz_oxide::deflate::compress_to_vec(&data, 6);
        assert_eq!(raw(&compressed, data.len()).unwrap(), data);
        assert!(matches!(raw(&compressed, 100), Err(Error::Limit)));
        for n in 0..compressed.len() {
            assert!(raw(&compressed[..n], data.len()).is_err());
        }
        let mut trailing = compressed;
        trailing.push(0);
        assert!(raw(&trailing, data.len()).is_err());
    }

    #[test]
    fn gzip_optional_headers_crc_size_and_truncation() {
        let xml = "<문서>한글 &amp; 😀</문서>".as_bytes();
        for flags in [0, 1, 2, 4, 8, 16, 31] {
            let bytes = wrapped(xml, flags);
            assert_eq!(gzip(&bytes).unwrap(), xml);
            for n in 0..bytes.len() {
                assert!(gzip(&bytes[..n]).is_err());
            }
            let mut corrupt_crc = bytes.clone();
            let position = corrupt_crc.len() - 8;
            corrupt_crc[position] ^= 1;
            assert!(gzip(&corrupt_crc).is_err());
            let mut corrupt_size = bytes;
            let position = corrupt_size.len() - 4;
            corrupt_size[position] ^= 1;
            assert!(gzip(&corrupt_size).is_err());
        }
        let mut reserved = wrapped(xml, 0);
        reserved[3] = 32;
        assert!(gzip(&reserved).is_err());
        let mut header_crc = wrapped(xml, 2);
        header_crc[10] ^= 1;
        assert!(gzip(&header_crc).is_err());
        let mut oversized = wrapped(xml, 0);
        let trailer_size = oversized.len() - 4;
        oversized[trailer_size..].copy_from_slice(&((MAX_XML_BYTES + 1) as u32).to_le_bytes());
        assert!(matches!(gzip(&oversized), Err(Error::Limit)));
    }

    #[test]
    fn zip_crc_sizes_methods_and_limits_are_checked_before_use() {
        let data = b"<r/>".to_vec();
        let mut metadata = Entry {
            raw_name: b"index.xml".to_vec(),
            name: "index.xml".into(),
            flags: 0,
            method: 0,
            compressed_size: data.len() as u64,
            uncompressed_size: data.len() as u64,
            crc32: crc32fast::hash(&data),
            local_header_offset: 0,
            data_offset: 0,
            raw_central_header: Vec::new(),
            raw_local_header: Vec::new(),
        };
        assert_eq!(entry(&data, &metadata).unwrap(), data);
        let deflated = miniz_oxide::deflate::compress_to_vec(&data, 6);
        metadata.method = 8;
        metadata.compressed_size = deflated.len() as u64;
        assert_eq!(entry(&deflated, &metadata).unwrap(), data);
        metadata.crc32 ^= 1;
        assert!(entry(&deflated, &metadata).is_err());
        metadata.crc32 ^= 1;
        metadata.uncompressed_size += 1;
        assert!(entry(&deflated, &metadata).is_err());
        metadata.uncompressed_size -= 1;
        metadata.method = 99;
        assert!(matches!(
            entry(&deflated, &metadata),
            Err(Error::Unsupported(_))
        ));
        metadata.uncompressed_size = MAX_XML_BYTES as u64 + 1;
        assert!(matches!(entry(&data, &metadata), Err(Error::Limit)));
    }
}
