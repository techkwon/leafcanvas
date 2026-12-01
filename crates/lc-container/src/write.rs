//! Lossless ZIP write-back: copy untouched ranges and patch only ZIP metadata.
use crate::{ByteSource, Error, Package, Result, SavePlan, Segment, slice, u16_at, u32_at};
use std::collections::{BTreeMap, BTreeSet};
const LIMIT: usize = 16 * 1024 * 1024;
const APPENDED_LIMIT: usize = 64 * 1024 * 1024;
// Every central-directory entry requires at least 46 bytes within LIMIT.
const ENTRY_LIMIT: usize = LIMIT / 46;

/// A new uncompressed media entry, appended after the original local data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredEntry {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// Already encoded contents; compression method is retained from the original entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedEntry {
    pub bytes: Vec<u8>,
    pub uncompressed_size: u64,
    pub crc32: u32,
}

impl Package {
    /// Entry indices refer to the original central-directory order. Replacement
    /// bytes are the complete contents of a stored entry, after IWA compression.
    pub fn replacement_plan(
        &self,
        source: &dyn ByteSource,
        replacements: &BTreeMap<usize, Vec<u8>>,
    ) -> Result<SavePlan> {
        self.replacement_append_plan(source, replacements, &[])
    }

    /// Preserve original entry order and append stored ASCII `Data/` entries.
    /// New payloads are limited to 16 MiB each and 64 MiB in total; directory
    /// and local-header totals retain the reader's 16 MiB limits.
    pub fn replacement_append_plan(
        &self,
        source: &dyn ByteSource,
        replacements: &BTreeMap<usize, Vec<u8>>,
        appended: &[StoredEntry],
    ) -> Result<SavePlan> {
        let encoded = replacements
            .iter()
            .map(|(&i, b)| {
                (
                    i,
                    EncodedEntry {
                        bytes: b.clone(),
                        uncompressed_size: b.len() as u64,
                        crc32: crc32fast::hash(b),
                    },
                )
            })
            .collect();
        for &i in replacements.keys() {
            if self.entries.get(i).is_none_or(|e| e.method != 0) {
                return Err(Error::Unsupported("압축 항목은 부호화 저장 계획 필요"));
            }
        }
        self.encoded_append_plan(source, &encoded, appended)
    }

    /// Write bounded stored/deflated replacements without interpreting the codec.
    /// The caller must validate the decoded bytes, length and CRC before use.
    pub fn encoded_append_plan(
        &self,
        source: &dyn ByteSource,
        replacements: &BTreeMap<usize, EncodedEntry>,
        appended: &[StoredEntry],
    ) -> Result<SavePlan> {
        if source.len()? != self.source_len {
            return Err(Error::Corrupt("저장 원본 길이 변경"));
        }
        let entry_count = self
            .entries
            .len()
            .checked_add(appended.len())
            .ok_or(Error::Limit)?;
        if entry_count > ENTRY_LIMIT {
            return Err(Error::Limit);
        }
        let mut names: BTreeSet<_> = self
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        let mut appended_size = 0usize;
        let mut local_size = self.entries.iter().try_fold(0usize, |total, entry| {
            total
                .checked_add(entry.raw_local_header.len())
                .ok_or(Error::Limit)
        })?;
        for entry in appended {
            validate_name(&entry.name)?;
            if !names.insert(&entry.name) {
                return Err(Error::Corrupt("ZIP 추가 항목 이름 중복"));
            }
            appended_size = appended_size
                .checked_add(entry.bytes.len())
                .ok_or(Error::Limit)?;
            local_size = local_size
                .checked_add(30 + entry.name.len())
                .ok_or(Error::Limit)?;
            if entry.bytes.len() > LIMIT || appended_size > APPENDED_LIMIT || local_size > LIMIT {
                return Err(Error::Limit);
            }
        }
        let mut dirty = BTreeMap::new();
        for (&index, bytes) in replacements {
            let entry = self
                .entries
                .get(index)
                .ok_or(Error::Corrupt("ZIP 교체 대상 범위"))?;
            if bytes.bytes.len() > LIMIT || bytes.uncompressed_size > 32 * 1024 * 1024 {
                return Err(Error::Limit);
            }
            if !matches!(entry.method, 0 | 8) || entry.flags & 8 != 0 {
                return Err(Error::Unsupported("압축 또는 데이터 설명자 항목 편집"));
            }
            if entry.method == 0
                && (bytes.uncompressed_size != bytes.bytes.len() as u64
                    || bytes.crc32 != crc32fast::hash(&bytes.bytes))
            {
                return Err(Error::Corrupt("저장 항목 크기 또는 CRC 오류"));
            }
            if entry.read(source)? != bytes.bytes
                || entry.uncompressed_size != bytes.uncompressed_size
                || entry.crc32 != bytes.crc32
            {
                dirty.insert(index, bytes);
            }
        }
        if dirty.is_empty() && appended.is_empty() {
            return Ok(SavePlan::unchanged(self.source_len));
        }
        let mut physical: Vec<_> = self.entries.iter().enumerate().collect();
        physical.sort_by_key(|(_, entry)| entry.local_header_offset);
        let mut segments = Vec::new();
        let mut offsets = vec![0; self.entries.len()];
        let mut cursor = 0u64;
        let mut position = 0u64;
        for (index, entry) in physical {
            let gap = entry
                .local_header_offset
                .checked_sub(cursor)
                .ok_or(Error::Corrupt("저장 항목 겹침"))?;
            copy(&mut segments, cursor, gap);
            position = position.checked_add(gap).ok_or(Error::Limit)?;
            offsets[index] = position;
            let end = entry
                .data_offset
                .checked_add(entry.compressed_size)
                .ok_or(Error::Limit)?;
            if let Some(bytes) = dirty.get(&index) {
                let mut header = patch_header(
                    &entry.raw_local_header,
                    false,
                    Some((bytes.uncompressed_size, bytes.bytes.len() as u64)),
                    None,
                )?;
                set32(&mut header, 14, bytes.crc32)?;
                position = position
                    .checked_add(header.len() as u64)
                    .and_then(|n| n.checked_add(bytes.bytes.len() as u64))
                    .ok_or(Error::Limit)?;
                segments.push(Segment::Bytes(header));
                segments.push(Segment::Bytes(bytes.bytes.clone()));
            } else {
                let len = end
                    .checked_sub(entry.local_header_offset)
                    .ok_or(Error::Limit)?;
                copy(&mut segments, entry.local_header_offset, len);
                position = position.checked_add(len).ok_or(Error::Limit)?;
            }
            cursor = end;
        }
        let gap = self
            .directory_offset
            .checked_sub(cursor)
            .ok_or(Error::Corrupt("저장 중앙 디렉터리 범위"))?;
        copy(&mut segments, cursor, gap);
        position = position.checked_add(gap).ok_or(Error::Limit)?;
        let mut appended_headers = Vec::new();
        for entry in appended {
            let (local, central) = stored_headers(entry, position)?;
            position = position
                .checked_add(local.len() as u64)
                .and_then(|n| n.checked_add(entry.bytes.len() as u64))
                .ok_or(Error::Limit)?;
            segments.push(Segment::Bytes(local));
            segments.push(Segment::Bytes(entry.bytes.clone()));
            appended_headers.push(central);
        }
        let directory_offset = position;
        let mut directory = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            let size = dirty
                .get(&index)
                .map(|b| (b.uncompressed_size, b.bytes.len() as u64));
            let mut header =
                patch_header(&entry.raw_central_header, true, size, Some(offsets[index]))?;
            if let Some(bytes) = dirty.get(&index) {
                set32(&mut header, 16, bytes.crc32)?;
            }
            directory.extend_from_slice(&header);
            if directory.len() > LIMIT {
                return Err(Error::Limit);
            }
        }
        for header in appended_headers {
            if directory
                .len()
                .checked_add(header.len())
                .ok_or(Error::Limit)?
                > LIMIT
            {
                return Err(Error::Limit);
            }
            directory.extend_from_slice(&header);
        }
        let directory_size = directory.len() as u64;
        let mut eocd = self.raw_eocd.clone();
        let zip64 = !self.raw_zip64_eocd.is_empty()
            || entry_count >= u16::MAX as usize
            || directory_offset >= u32::MAX as u64
            || directory_size >= u32::MAX as u64;
        patch_classic(&mut eocd, 12, directory_size)?;
        patch_classic(&mut eocd, 16, directory_offset)?;
        for at in [8, 10] {
            let count = if u16_at(&eocd, at)? == u16::MAX || entry_count >= u16::MAX as usize {
                u16::MAX
            } else {
                entry_count as u16
            };
            set16(&mut eocd, at, count)?;
        }
        segments.push(Segment::Bytes(directory));
        if zip64 {
            let mut record = if self.raw_zip64_eocd.is_empty() {
                let mut bytes = vec![0; 56];
                bytes[..4].copy_from_slice(b"PK\x06\x06");
                set64(&mut bytes, 4, 44)?;
                set16(&mut bytes, 12, 45)?;
                set16(&mut bytes, 14, 45)?;
                bytes
            } else {
                self.raw_zip64_eocd.clone()
            };
            set64(&mut record, 24, entry_count as u64)?;
            set64(&mut record, 32, entry_count as u64)?;
            set64(&mut record, 40, directory_size)?;
            set64(&mut record, 48, directory_offset)?;
            let mut locator = if self.raw_zip64_locator.is_empty() {
                let mut bytes = vec![0; 20];
                bytes[..4].copy_from_slice(b"PK\x06\x07");
                set32(&mut bytes, 16, 1)?;
                bytes
            } else {
                self.raw_zip64_locator.clone()
            };
            set64(
                &mut locator,
                8,
                directory_offset
                    .checked_add(directory_size)
                    .ok_or(Error::Limit)?,
            )?;
            segments.push(Segment::Bytes(record));
            segments.push(Segment::Bytes(locator));
        }
        segments.push(Segment::Bytes(eocd));
        Ok(SavePlan { segments })
    }
}

fn validate_name(name: &str) -> Result<()> {
    if name.len() > u16::MAX as usize {
        return Err(Error::Limit);
    }
    if !name.starts_with("Data/")
        || !name
            .bytes()
            .all(|b| (b' '..=b'~').contains(&b) && b != b'\\' && b != b':')
        || name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(Error::Corrupt("ZIP 추가 항목 경로"));
    }
    Ok(())
}

fn stored_headers(entry: &StoredEntry, offset: u64) -> Result<(Vec<u8>, Vec<u8>)> {
    let name = entry.name.as_bytes();
    let size = u32::try_from(entry.bytes.len()).map_err(|_| Error::Limit)?;
    let crc = crc32fast::hash(&entry.bytes);
    let mut local = vec![0; 30];
    local[..4].copy_from_slice(b"PK\x03\x04");
    set16(&mut local, 4, 20)?;
    set32(&mut local, 14, crc)?;
    set32(&mut local, 18, size)?;
    set32(&mut local, 22, size)?;
    set16(&mut local, 26, name.len() as u16)?;
    local.extend_from_slice(name);
    let mut central = vec![0; 46];
    central[..4].copy_from_slice(b"PK\x01\x02");
    set16(&mut central, 4, 20)?;
    set16(&mut central, 6, 20)?;
    set32(&mut central, 16, crc)?;
    set32(&mut central, 20, size)?;
    set32(&mut central, 24, size)?;
    set16(&mut central, 28, name.len() as u16)?;
    central.extend_from_slice(name);
    let central = patch_header(&central, true, None, Some(offset))?;
    Ok((local, central))
}

fn copy(segments: &mut Vec<Segment>, offset: u64, len: u64) {
    if len == 0 {
        return;
    }
    if let Some(Segment::CopyRange {
        offset: previous,
        len: n,
    }) = segments.last_mut()
        && previous.checked_add(*n) == Some(offset)
    {
        *n += len;
        return;
    }
    segments.push(Segment::CopyRange { offset, len });
}
fn set16(bytes: &mut [u8], at: usize, value: u16) -> Result<()> {
    set(bytes, at, &value.to_le_bytes())
}
fn set32(bytes: &mut [u8], at: usize, value: u32) -> Result<()> {
    set(bytes, at, &value.to_le_bytes())
}
fn set64(bytes: &mut [u8], at: usize, value: u64) -> Result<()> {
    set(bytes, at, &value.to_le_bytes())
}
fn set(bytes: &mut [u8], at: usize, value: &[u8]) -> Result<()> {
    let end = at.checked_add(value.len()).ok_or(Error::Limit)?;
    bytes
        .get_mut(at..end)
        .ok_or(Error::Corrupt("저장 헤더 범위"))?
        .copy_from_slice(value);
    Ok(())
}
fn patch_classic(bytes: &mut [u8], at: usize, value: u64) -> Result<()> {
    if u32_at(bytes, at)? == u32::MAX || value >= u32::MAX as u64 {
        set32(bytes, at, u32::MAX)
    } else {
        set32(bytes, at, value as u32)
    }
}

// Reuse every existing sentinel and preserve unknown extra fields byte-for-byte.
// When an offset crosses 4 GiB, insert its ZIP64 value in the specified order.
fn patch_header(
    raw: &[u8],
    central: bool,
    size: Option<(u64, u64)>,
    offset: Option<u64>,
) -> Result<Vec<u8>> {
    let (fixed, name_at, extra_at, positions): (usize, usize, usize, &[usize]) = if central {
        (46, 28, 30, &[24, 20, 42])
    } else {
        (30, 26, 28, &[22, 18])
    };
    let name_len = u16_at(raw, name_at)? as usize;
    let extra_len = u16_at(raw, extra_at)? as usize;
    let extra_start = fixed + name_len;
    let extra_end = extra_start + extra_len;
    let extra = slice(raw, extra_start, extra_len)?;
    let mut original = Vec::new();
    let mut target = Vec::new();
    for (index, &at) in positions.iter().enumerate() {
        let old = u32_at(raw, at)?;
        let value = if index == 0 {
            size.map(|s| s.0)
        } else if index == 1 {
            size.map(|s| s.1)
        } else {
            offset
        };
        original.push(old == u32::MAX);
        target.push(old == u32::MAX || value.is_some_and(|n| n >= u32::MAX as u64));
    }
    let mut updated_extra = Vec::new();
    let mut cursor = 0;
    let mut found = false;
    while cursor < extra.len() {
        let id = u16_at(extra, cursor)?;
        let len = u16_at(extra, cursor + 2)? as usize;
        let data = slice(extra, cursor + 4, len)?;
        if id != 1 {
            updated_extra.extend_from_slice(slice(extra, cursor, len + 4)?);
        } else {
            if found {
                return Err(Error::Corrupt("중복 ZIP64 확장 필드"));
            }
            found = true;
            let mut payload = Vec::new();
            let mut at = 0;
            for index in 0..positions.len() {
                let old_bytes = if original[index] {
                    let b = slice(data, at, 8)?;
                    at += 8;
                    Some(b)
                } else {
                    None
                };
                if target[index] {
                    let value = if index == 0 {
                        size.map(|s| s.0)
                    } else if index == 1 {
                        size.map(|s| s.1)
                    } else {
                        offset
                    };
                    if let Some(value) = value {
                        payload.extend_from_slice(&value.to_le_bytes());
                    } else if let Some(bytes) = old_bytes {
                        payload.extend_from_slice(bytes);
                    } else {
                        return Err(Error::Corrupt("ZIP64 저장 값 누락"));
                    }
                }
            }
            payload.extend_from_slice(&data[at..]);
            updated_extra.extend_from_slice(&1u16.to_le_bytes());
            updated_extra.extend_from_slice(
                &u16::try_from(payload.len())
                    .map_err(|_| Error::Limit)?
                    .to_le_bytes(),
            );
            updated_extra.extend_from_slice(&payload);
        }
        cursor += 4 + len;
    }
    if !found && target.iter().any(|&b| b) {
        let mut payload = Vec::new();
        for (index, &use64) in target.iter().enumerate() {
            if use64 {
                let value = if index == 0 {
                    size.map(|s| s.0)
                } else if index == 1 {
                    size.map(|s| s.1)
                } else {
                    offset
                };
                payload.extend_from_slice(
                    &value
                        .ok_or(Error::Corrupt("ZIP64 저장 값 누락"))?
                        .to_le_bytes(),
                );
            }
        }
        updated_extra.extend_from_slice(&1u16.to_le_bytes());
        updated_extra.extend_from_slice(&(payload.len() as u16).to_le_bytes());
        updated_extra.extend_from_slice(&payload);
    }
    let mut header = raw[..extra_start].to_vec();
    header.extend_from_slice(&updated_extra);
    header.extend_from_slice(&raw[extra_end..]);
    set16(
        &mut header,
        extra_at,
        u16::try_from(updated_extra.len()).map_err(|_| Error::Limit)?,
    )?;
    for (index, &at) in positions.iter().enumerate() {
        let value = if index == 0 {
            size.map(|s| s.0)
        } else if index == 1 {
            size.map(|s| s.1)
        } else {
            offset
        };
        if let Some(value) = value {
            set32(
                &mut header,
                at,
                if target[index] {
                    u32::MAX
                } else {
                    value as u32
                },
            )?;
        }
    }
    if target.iter().zip(&original).any(|(&new, &old)| new && !old) {
        let version_at = if central { 6 } else { 4 };
        let version = u16_at(&header, version_at)?.max(45);
        set16(&mut header, version_at, version)?;
    }
    Ok(header)
}
