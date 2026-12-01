//! Framing only: payload fields and type identifiers are deliberately opaque.
use crate::{Error, Result, slice};
include!(concat!(env!("OUT_DIR"), "/framing_fields.rs"));
pub const MAX_CHUNK: usize = 65536;
const MAX_STREAM: usize = 16 * 1024 * 1024;
pub fn decode_chunks(mut data: &[u8]) -> Result<Vec<u8>> {
    let mut output = Vec::new();
    let mut decoder = snap::raw::Decoder::new();
    while !data.is_empty() {
        let h = slice(data, 0, 4)?;
        if h[0] != 0 {
            return Err(Error::Corrupt("IWA 조각 종류"));
        }
        let len = h[1] as usize | ((h[2] as usize) << 8) | ((h[3] as usize) << 16);
        let compressed = slice(data, 4, len)?;
        let size =
            snap::raw::decompress_len(compressed).map_err(|_| Error::Corrupt("Snappy 길이"))?;
        let start = output.len();
        let end = start.checked_add(size).ok_or(Error::Limit)?;
        if size > MAX_CHUNK || end > MAX_STREAM {
            return Err(Error::Limit);
        }
        output.resize(end, 0);
        let actual = decoder
            .decompress(compressed, &mut output[start..])
            .map_err(|_| Error::Corrupt("Snappy 데이터"))?;
        output.truncate(start + actual);
        data = &data[4 + len..];
    }
    Ok(output)
}
pub fn encode_chunks(data: &[u8]) -> Result<Vec<u8>> {
    if data.len() > MAX_STREAM {
        return Err(Error::Limit);
    }
    let mut output = Vec::new();
    for chunk in data.chunks(MAX_CHUNK) {
        let compressed = snap::raw::Encoder::new()
            .compress_vec(chunk)
            .map_err(|_| Error::Corrupt("Snappy 압축 오류"))?;
        let n = compressed.len();
        output.extend_from_slice(&[0, n as u8, (n >> 8) as u8, (n >> 16) as u8]);
        output.extend_from_slice(&compressed);
    }
    Ok(output)
}
pub fn varint(data: &[u8], cursor: &mut usize) -> Result<u64> {
    let mut value = 0u64;
    for i in 0..10 {
        let b = *data.get(*cursor).ok_or(Error::Corrupt("잘린 varint"))?;
        *cursor += 1;
        if i == 9 && b > 1 {
            return Err(Error::Corrupt("varint 범위 초과"));
        }
        value |= ((b & 127) as u64) << (7 * i);
        if b & 128 == 0 {
            return Ok(value);
        }
    }
    Err(Error::Corrupt("varint 길이 초과"))
}
pub fn put_varint(mut n: u64, out: &mut Vec<u8>) {
    while n >= 128 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}
enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Opaque,
}
fn skip_group(data: &[u8], p: &mut usize, number: u64) -> Result<()> {
    let mut stack = vec![number];
    while !stack.is_empty() {
        let key = varint(data, p)?;
        let field = key >> 3;
        if field == 0 || field > 0x1fff_ffff {
            return Err(Error::Corrupt("와이어 필드 번호"));
        }
        match key & 7 {
            0 => {
                varint(data, p)?;
            }
            1 => {
                slice(data, *p, 8)?;
                *p += 8;
            }
            2 => {
                let n = usize::try_from(varint(data, p)?).map_err(|_| Error::Limit)?;
                slice(data, *p, n)?;
                *p += n;
            }
            3 => {
                if stack.len() >= 64 {
                    return Err(Error::Limit);
                }
                stack.push(field);
            }
            4 => {
                if stack.pop() != Some(field) {
                    return Err(Error::Corrupt("와이어 그룹 경계"));
                }
            }
            5 => {
                slice(data, *p, 4)?;
                *p += 4;
            }
            _ => return Err(Error::Corrupt("와이어 종류")),
        }
    }
    Ok(())
}
fn fields(mut data: &[u8], mut visit: impl FnMut(u64, Value<'_>) -> Result<()>) -> Result<()> {
    while !data.is_empty() {
        let mut p = 0;
        let key = varint(data, &mut p)?;
        let number = key >> 3;
        if number == 0 || number > 0x1fff_ffff {
            return Err(Error::Corrupt("와이어 필드 번호"));
        }
        let value = match key & 7 {
            0 => Value::Number(varint(data, &mut p)?),
            1 => {
                slice(data, p, 8)?;
                p += 8;
                Value::Opaque
            }
            2 => {
                let n = usize::try_from(varint(data, &mut p)?).map_err(|_| Error::Limit)?;
                let bytes = slice(data, p, n)?;
                p += n;
                Value::Bytes(bytes)
            }
            3 => {
                skip_group(data, &mut p, number)?;
                Value::Opaque
            }
            5 => {
                slice(data, p, 4)?;
                p += 4;
                Value::Opaque
            }
            _ => return Err(Error::Corrupt("지원하지 않는 프레이밍 와이어 종류")),
        };
        visit(number, value)?;
        data = &data[p..];
    }
    Ok(())
}
#[derive(Debug)]
pub struct MessageInfo {
    pub type_id: u64,
    pub length: usize,
    pub base_message_index: Option<usize>,
}
#[derive(Debug)]
pub struct Archive<'a> {
    pub identifier: Option<u64>,
    pub should_merge: bool,
    pub messages: Vec<MessageInfo>,
    pub raw_header: &'a [u8],
    pub payloads: Vec<&'a [u8]>,
    raw: &'a [u8],
}
impl Archive<'_> {
    pub fn encode(&self) -> Vec<u8> {
        self.raw.to_vec()
    }
}
pub fn decode_archives(data: &[u8]) -> Result<Vec<Archive<'_>>> {
    if data.len() > MAX_STREAM {
        return Err(Error::Limit);
    }
    let mut p = 0;
    let mut archives = Vec::new();
    let mut total_messages = 0usize;
    while p < data.len() {
        if archives.len() >= 65536 {
            return Err(Error::Limit);
        }
        let start = p;
        let header_len = usize::try_from(varint(data, &mut p)?).map_err(|_| Error::Limit)?;
        let header = slice(data, p, header_len)?;
        p += header_len;
        let mut identifier = None;
        let mut should_merge = false;
        let mut messages = Vec::new();
        fields(header, |n, value| {
            match (n, value) {
                (ARCHIVE_IDENTIFIER, Value::Number(id)) => identifier = Some(id),
                (ARCHIVE_MERGE, Value::Number(v)) => should_merge = v != 0,
                (ARCHIVE_MESSAGE, Value::Bytes(bytes)) => {
                    total_messages += 1;
                    if total_messages > 131072 {
                        return Err(Error::Limit);
                    }
                    let mut type_id = None;
                    let mut length = None;
                    let mut base_message_index = None;
                    fields(bytes, |f, v| {
                        match (f, v) {
                            (MESSAGE_KIND, Value::Number(v)) => type_id = Some(v),
                            (MESSAGE_BASE, Value::Number(v)) => {
                                base_message_index =
                                    Some(usize::try_from(v).map_err(|_| Error::Limit)?)
                            }
                            (MESSAGE_LENGTH, Value::Number(v)) => {
                                length = Some(usize::try_from(v).map_err(|_| Error::Limit)?)
                            }
                            _ => (),
                        }
                        Ok(())
                    })?;
                    messages.push(MessageInfo {
                        base_message_index,
                        type_id: type_id.ok_or(Error::Corrupt("메시지 종류 누락"))?,
                        length: length.ok_or(Error::Corrupt("메시지 길이 누락"))?,
                    });
                }
                _ => (),
            }
            Ok(())
        })?;
        let mut payloads = Vec::new();
        for message in &messages {
            payloads.push(slice(data, p, message.length)?);
            p += message.length;
        }
        archives.push(Archive {
            identifier,
            should_merge,
            messages,
            raw_header: header,
            payloads,
            raw: &data[start..p],
        });
    }
    Ok(archives)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    #[test]
    fn chunk_boundaries() {
        for n in [0, 1, 65535, 65536, 65537, 131072] {
            let data: Vec<u8> = (0..n).map(|i| (i * 31) as u8).collect();
            assert_eq!(decode_chunks(&encode_chunks(&data).unwrap()).unwrap(), data);
        }
        assert!(decode_chunks(&[0, 255, 255, 255]).is_err());
        assert!(decode_chunks(&[1, 0, 0, 0]).is_err());
        let compressed = snap::raw::Encoder::new()
            .compress_vec(&vec![0; 65537])
            .unwrap();
        let n = compressed.len();
        let mut data = vec![0, n as u8, (n >> 8) as u8, (n >> 16) as u8];
        data.extend(compressed);
        assert!(decode_chunks(&data).is_err());
        let mut truncated = encode_chunks(b"first chunk").unwrap();
        truncated.extend_from_slice(&[0, 1, 0, 0, 1]);
        assert!(matches!(
            decode_chunks(&truncated),
            Err(Error::Corrupt("Snappy 데이터"))
        ));
    }
    #[test]
    fn noncanonical_header_and_unknown_fields_preserved() {
        // Deliberately overlong header length, unknown fixed fields and two messages.
        let h = [
            8, 7, 0x48, 0x81, 0, 18, 4, 8, 99, 24, 2, 18, 4, 8, 98, 24, 0,
        ];
        let mut b = vec![0x80 | h.len() as u8, 0];
        b.extend(h);
        b.extend([11, 22]);
        let a = decode_archives(&b).unwrap();
        assert_eq!(a[0].identifier, Some(7));
        assert_eq!(a[0].messages.len(), 2);
        assert_eq!(a[0].payloads[0], &[11, 22]);
        assert_eq!(a[0].encode(), b);
    }
    #[test]
    fn arbitrary_bytes_never_panic() {
        let mut state = 19u64;
        for n in 0..4096 {
            let data: Vec<u8> = (0..n % 512)
                .map(|_| {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    state as u8
                })
                .collect();
            let _ = decode_chunks(&data);
            if let Ok(archives) = decode_archives(&data) {
                assert_eq!(
                    archives
                        .iter()
                        .flat_map(Archive::encode)
                        .collect::<Vec<_>>(),
                    data
                );
            }
        }
    }
}
use std::collections::BTreeMap;

/// Replace physical archive/message payloads without changing other wire fields.
/// Keys are zero-based `(archive_index, message_index)` pairs.
pub fn replace_payloads(
    data: &[u8],
    replacements: &BTreeMap<(usize, usize), Vec<u8>>,
) -> Result<Vec<u8>> {
    if replacements.values().any(|bytes| bytes.len() > MAX_STREAM) {
        return Err(Error::Limit);
    }
    let archives = decode_archives(data)?;
    for &(a, m) in replacements.keys() {
        if archives.get(a).and_then(|a| a.payloads.get(m)).is_none() {
            return Err(Error::Corrupt("IWA 교체 대상 범위"));
        }
    }
    let mut output = Vec::new();
    for (index, archive) in archives.iter().enumerate() {
        let dirty = replacements
            .range((index, 0)..=(index, usize::MAX))
            .any(|(&(a, m), bytes)| archive.payloads[m] != bytes && a == index);
        if !dirty {
            output.extend_from_slice(archive.raw);
            continue;
        }
        let mut header = Vec::new();
        let mut message_index = 0;
        for field in field_ranges(archive.raw_header)? {
            let raw = &archive.raw_header[field.start..field.end];
            if field.number == ARCHIVE_MESSAGE && field.kind == 2 {
                let mut message = Vec::new();
                let bytes = &archive.raw_header[field.value..field.end];
                if let Some(replacement) = replacements.get(&(index, message_index)) {
                    let lengths: Vec<_> = field_ranges(bytes)?
                        .into_iter()
                        .filter(|f| f.number == MESSAGE_LENGTH && f.kind == 0)
                        .collect();
                    if lengths.len() != 1 {
                        return Err(Error::Unsupported("모호한 IWA 메시지 길이"));
                    }
                    let length = &lengths[0];
                    message.extend_from_slice(&bytes[..length.value]);
                    if replacement.len() == archive.messages[message_index].length {
                        message.extend_from_slice(&bytes[length.value..length.end]);
                    } else {
                        put_varint(replacement.len() as u64, &mut message);
                    }
                    message.extend_from_slice(&bytes[length.end..]);
                } else {
                    message.extend_from_slice(bytes);
                }
                header.extend_from_slice(&archive.raw_header[field.start..field.length]);
                if message.len() == bytes.len() {
                    header.extend_from_slice(&archive.raw_header[field.length..field.value]);
                } else {
                    put_varint(message.len() as u64, &mut header);
                }
                header.extend_from_slice(&message);
                message_index += 1;
            } else {
                header.extend_from_slice(raw);
            }
        }
        if header.len() == archive.raw_header.len() {
            let prefix_len = archive.raw.len()
                - archive.raw_header.len()
                - archive.payloads.iter().map(|p| p.len()).sum::<usize>();
            output.extend_from_slice(&archive.raw[..prefix_len]);
        } else {
            put_varint(header.len() as u64, &mut output);
        }
        if output.len().checked_add(header.len()).ok_or(Error::Limit)? > MAX_STREAM {
            return Err(Error::Limit);
        }
        output.extend_from_slice(&header);
        for (m, payload) in archive.payloads.iter().enumerate() {
            let bytes = replacements
                .get(&(index, m))
                .map_or(*payload, Vec::as_slice);
            if output.len().checked_add(bytes.len()).ok_or(Error::Limit)? > MAX_STREAM {
                return Err(Error::Limit);
            }
            output.extend_from_slice(bytes);
        }
        if output.len() > MAX_STREAM {
            return Err(Error::Limit);
        }
    }
    if output.len() > MAX_STREAM {
        return Err(Error::Limit);
    }
    Ok(output)
}

/// Rewrite one dirty IWA entry. An empty or ineffective edit preserves its
/// original compressed chunks, including their original boundaries.
pub fn replace_entry_payloads(
    compressed: &[u8],
    replacements: &BTreeMap<(usize, usize), Vec<u8>>,
) -> Result<Vec<u8>> {
    if replacements.is_empty() {
        return Ok(compressed.to_vec());
    }
    let original = decode_chunks(compressed)?;
    let edited = replace_payloads(&original, replacements)?;
    if edited == original {
        Ok(compressed.to_vec())
    } else {
        encode_chunks(&edited)
    }
}

struct FieldRange {
    number: u64,
    kind: u64,
    start: usize,
    length: usize,
    value: usize,
    end: usize,
}
fn field_ranges(data: &[u8]) -> Result<Vec<FieldRange>> {
    let mut cursor = 0;
    let mut output = Vec::new();
    while cursor < data.len() {
        let start = cursor;
        let key = varint(data, &mut cursor)?;
        let number = key >> 3;
        let kind = key & 7;
        if number == 0 || number > 0x1fff_ffff {
            return Err(Error::Corrupt("와이어 필드 번호"));
        }
        let length = cursor;
        let mut value = cursor;
        match kind {
            0 => {
                varint(data, &mut cursor)?;
            }
            1 => {
                slice(data, cursor, 8)?;
                cursor += 8;
            }
            2 => {
                let n = usize::try_from(varint(data, &mut cursor)?).map_err(|_| Error::Limit)?;
                value = cursor;
                slice(data, cursor, n)?;
                cursor += n;
            }
            3 => skip_group(data, &mut cursor, number)?,
            5 => {
                slice(data, cursor, 4)?;
                cursor += 4;
            }
            _ => return Err(Error::Corrupt("와이어 종류")),
        }
        output.push(FieldRange {
            number,
            kind,
            start,
            length,
            value,
            end: cursor,
        });
        if output.len() > 131072 {
            return Err(Error::Limit);
        }
    }
    Ok(output)
}

#[cfg(test)]
mod write_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    #[test]
    fn targeted_payload_preserves_unknown_fields_noncanonical_lengths_and_records() {
        let header = [
            8, 7, 0x48, 0x81, 0, 18, 10, 0x28, 0x81, 0, 8, 99, 24, 0x82, 0, 0x30, 1, 18, 4, 8, 98,
            24, 0,
        ];
        let mut original = vec![header.len() as u8 | 128, 0];
        original.extend(header);
        original.extend([11, 22]);
        // Distinct second archive remains completely byte-identical.
        let second = vec![8, 8, 9, 18, 4, 8, 77, 24, 1, 99];
        original.extend(&second);
        let before = decode_archives(&original).unwrap();
        assert_eq!(before.len(), 2);
        let same = BTreeMap::from([((0, 0), vec![11, 22])]);
        assert_eq!(replace_payloads(&original, &same).unwrap(), original);
        for replacement in [vec![], vec![3, 4], vec![42; 16384]] {
            let changed =
                replace_payloads(&original, &BTreeMap::from([((0, 0), replacement.clone())]))
                    .unwrap();
            let after = decode_archives(&changed).unwrap();
            assert_eq!(after[0].payloads[0], replacement);
            assert_eq!(after[0].payloads[1], b"");
            assert_eq!(after[1].encode(), second);
            assert_eq!(&after[0].raw_header[..5], &header[..5]);
            assert_eq!(&after[0].raw_header[7..12], &[0x28, 0x81, 0, 8, 99]);
            assert!(after[0].raw_header.windows(2).any(|w| w == [0x30, 1]));
            if replacement.len() == 2 {
                assert_eq!(after[0].raw_header, before[0].raw_header);
                assert_eq!(&changed[..2], &original[..2]);
            }
        }
        assert!(replace_payloads(&original, &BTreeMap::from([((9, 0), vec![])])).is_err());
    }
    #[test]
    fn ineffective_edits_preserve_original_snappy_chunk_boundaries() {
        let data = [8, 8, 7, 18, 4, 8, 99, 24, 2, 11, 22];
        let mut split = encode_chunks(&data[..4]).unwrap();
        split.extend(encode_chunks(&data[4..]).unwrap());
        assert_eq!(
            replace_entry_payloads(&split, &BTreeMap::new()).unwrap(),
            split
        );
        assert_eq!(
            replace_entry_payloads(&split, &BTreeMap::from([((0, 0), vec![11, 22])])).unwrap(),
            split
        );
        let changed =
            replace_entry_payloads(&split, &BTreeMap::from([((0, 0), vec![12; 65537])])).unwrap();
        let inflated = decode_chunks(&changed).unwrap();
        assert_eq!(
            decode_archives(&inflated).unwrap()[0].payloads[0],
            vec![12; 65537]
        );
    }
}

/// Construct an authored simple archive using the evidenced framing fields.
pub fn new_archive(identifier: u64, type_id: u64, payload: &[u8]) -> Result<Vec<u8>> {
    if payload.len() > MAX_STREAM {
        return Err(Error::Limit);
    }
    let mut message = Vec::new();
    put_varint(MESSAGE_KIND << 3, &mut message);
    put_varint(type_id, &mut message);
    put_varint(MESSAGE_LENGTH << 3, &mut message);
    put_varint(payload.len() as u64, &mut message);
    let mut header = Vec::new();
    put_varint(ARCHIVE_IDENTIFIER << 3, &mut header);
    put_varint(identifier, &mut header);
    put_varint((ARCHIVE_MESSAGE << 3) | 2, &mut header);
    put_varint(message.len() as u64, &mut header);
    header.extend(message);
    let mut out = Vec::new();
    put_varint(header.len() as u64, &mut out);
    out.extend(header);
    out.extend(payload);
    if out.len() > MAX_STREAM {
        return Err(Error::Limit);
    }
    Ok(out)
}
