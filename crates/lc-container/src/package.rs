use crate::{ByteSource, Error, Result, slice, u16_at, u32_at, u64_at};
use std::collections::BTreeMap;
use unicode_normalization::UnicodeNormalization;
const LIMIT: u64 = 16 * 1024 * 1024;
const MEDIA_SIGNATURE_LEN: usize = 12;
const HEADER_PREFETCH_BATCH: u64 = 64;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Iwa,
    LegacyXml,
    LegacyBundle,
    Unknown,
}
impl Format {
    pub fn label(self) -> &'static str {
        match self {
            Self::Iwa => "IWA",
            Self::LegacyXml => "구형 XML",
            Self::LegacyBundle => "구형 묶음",
            Self::Unknown => "알 수 없음",
        }
    }
    pub fn exit_code(self) -> u8 {
        if self == Self::Iwa { 0 } else { 3 }
    }
}
#[derive(Debug)]
pub struct Entry {
    pub raw_name: Vec<u8>,
    pub name: String,
    pub flags: u16,
    pub method: u16,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub crc32: u32,
    pub local_header_offset: u64,
    pub data_offset: u64,
    pub raw_central_header: Vec<u8>,
    pub raw_local_header: Vec<u8>,
}
impl Entry {
    pub fn stored_range(&self) -> Option<std::ops::Range<u64>> {
        if self.method != 0 {
            return None;
        }
        Some(self.data_offset..self.data_offset.checked_add(self.compressed_size)?)
    }
    /// Deflate remains opaque: return compressed bytes, never inflate it.
    pub fn read(&self, source: &dyn ByteSource) -> Result<Vec<u8>> {
        if self.compressed_size > LIMIT {
            return Err(Error::Limit);
        }
        let mut bytes = vec![0; self.compressed_size as usize];
        source.read_at(self.data_offset, &mut bytes)?;
        if self.method == 0 && crc32fast::hash(&bytes) != self.crc32 {
            return Err(Error::Corrupt("항목 CRC 불일치"));
        }
        Ok(bytes)
    }
}
pub struct Package {
    pub entries: Vec<Entry>,
    lookup: BTreeMap<String, Vec<usize>>,
    media_labels: Vec<(usize, &'static str)>,
    pub(crate) directory_offset: u64,
    pub(crate) source_len: u64,
    format: Format,
    pub raw_eocd: Vec<u8>,
    pub raw_zip64_eocd: Vec<u8>,
    pub raw_zip64_locator: Vec<u8>,
}
// ZIP64 values appear only for sentinel fields, in their specified order.
fn zip64_extra(mut extra: &[u8], sizes: &mut [u64], disk: &mut u32) -> Result<()> {
    let mut found = false;
    while !extra.is_empty() {
        let id = u16_at(extra, 0)?;
        let len = u16_at(extra, 2)? as usize;
        let data = slice(extra, 4, len)?;
        if id == 1 {
            if found {
                return Err(Error::Corrupt("중복 ZIP64 확장 필드"));
            }
            found = true;
            let mut cursor = 0;
            for value in sizes.iter_mut() {
                if *value == u32::MAX as u64 {
                    *value = u64_at(data, cursor)?;
                    cursor += 8;
                }
            }
            if *disk == u16::MAX as u32 {
                *disk = u32_at(data, cursor)?;
            }
        }
        extra = extra
            .get(4 + len..)
            .ok_or(Error::Corrupt("확장 헤더 길이"))?;
    }
    if !found && (sizes.contains(&(u32::MAX as u64)) || *disk == u16::MAX as u32) {
        return Err(Error::Corrupt("ZIP64 확장 필드 없음"));
    }
    Ok(())
}

// Central headers only suggest where to warm a cache. Do not accept an entry
// based on this scan or resolve ZIP64 sentinels here.
fn local_header_hints(
    directory: &[u8],
    mut cursor: usize,
    directory_offset: u64,
) -> impl Iterator<Item = (u64, usize)> + '_ {
    std::iter::from_fn(move || {
        let fixed = slice(directory, cursor, 46).ok()?;
        if &fixed[..4] != b"PK\x01\x02" {
            return None;
        }
        let name = u16_at(fixed, 28).ok()? as usize;
        let extra = u16_at(fixed, 30).ok()? as usize;
        let comment = u16_at(fixed, 32).ok()? as usize;
        let total = 46 + name + extra + comment;
        slice(directory, cursor, total).ok()?;
        cursor += total;
        Some((
            u32_at(fixed, 42).ok()? as u64,
            30 + name + extra + MEDIA_SIGNATURE_LEN,
        ))
    })
    .take(HEADER_PREFETCH_BATCH as usize)
    .filter_map(move |(start, len)| {
        let available = directory_offset.checked_sub(start)?;
        (start != u32::MAX as u64 && available >= 30)
            .then_some((start, (len as u64).min(available) as usize))
    })
}
impl Package {
    pub fn open(source: &dyn ByteSource) -> Result<Self> {
        Self::open_impl(source, false)
    }

    /// Reuse stored media signatures read alongside ZIP headers. Later media
    /// queries must use the same source snapshot.
    pub fn open_with_media_probe(source: &dyn ByteSource) -> Result<Self> {
        Self::open_impl(source, true)
    }

    fn open_impl(source: &dyn ByteSource, media_probe: bool) -> Result<Self> {
        let file_len = source.len()?;
        if file_len >= 3 {
            let mut magic = [0; 3];
            source.read_at(0, &mut magic)?;
            if magic == [0x1f, 0x8b, 8] {
                return Err(Error::Unsupported("독립 gzip XML 변형"));
            }
        }
        let tail_len = file_len.min(65557) as usize;
        let mut tail = vec![0; tail_len];
        source.read_at(file_len - tail_len as u64, &mut tail)?;
        let end = (0..tail_len.saturating_sub(21))
            .rev()
            .find(|&p| {
                tail.get(p..p + 4) == Some(b"PK\x05\x06")
                    && u16_at(&tail, p + 20).is_ok_and(|n| p + 22 + n as usize == tail_len)
            })
            .ok_or(Error::Corrupt("ZIP 끝 레코드 없음"))?;
        let end_offset = file_len - tail_len as u64 + end as u64;
        let eocd = &tail[end..];
        let mut count = u16_at(eocd, 10)? as u64;
        let mut size = u32_at(eocd, 12)? as u64;
        let mut offset = u32_at(eocd, 16)? as u64;
        if u16_at(eocd, 4)? != 0 || u16_at(eocd, 6)? != 0 {
            return Err(Error::Unsupported("분할 ZIP"));
        }
        let mut raw_zip64_locator = Vec::new();
        let mut raw_zip64_eocd = Vec::new();
        let mut directory_end = end_offset;
        if end_offset >= 20 {
            let mut locator = vec![0; 20];
            source.read_at(end_offset - 20, &mut locator)?;
            if &locator[..4] == b"PK\x06\x07" {
                if u32_at(&locator, 4)? != 0 || u32_at(&locator, 16)? != 1 {
                    return Err(Error::Unsupported("분할 ZIP"));
                }
                let record_offset = u64_at(&locator, 8)?;
                if record_offset.checked_add(56).ok_or(Error::Limit)? > end_offset - 20 {
                    return Err(Error::Corrupt("ZIP64 끝 레코드 범위"));
                }
                let mut record = vec![0; 56];
                source.read_at(record_offset, &mut record)?;
                if &record[..4] != b"PK\x06\x06" {
                    return Err(Error::Corrupt("ZIP64 끝 레코드 서명"));
                }
                let record_len = u64_at(&record, 4)?.checked_add(12).ok_or(Error::Limit)?;
                if !(56..=LIMIT).contains(&record_len) {
                    return Err(Error::Limit);
                }
                if record_offset.checked_add(record_len).ok_or(Error::Limit)? != end_offset - 20 {
                    return Err(Error::Corrupt("ZIP64 끝 레코드 길이"));
                }
                if u32_at(&record, 16)? != 0
                    || u32_at(&record, 20)? != 0
                    || u64_at(&record, 24)? != u64_at(&record, 32)?
                {
                    return Err(Error::Unsupported("분할 ZIP"));
                }
                let zip_count = u64_at(&record, 32)?;
                let zip_size = u64_at(&record, 40)?;
                let zip_offset = u64_at(&record, 48)?;
                if (count != u16::MAX as u64 && count != zip_count)
                    || (u16_at(eocd, 8)? != u16::MAX && u16_at(eocd, 8)? as u64 != zip_count)
                    || (size != u32::MAX as u64 && size != zip_size)
                    || (offset != u32::MAX as u64 && offset != zip_offset)
                {
                    return Err(Error::Corrupt("ZIP64 끝 레코드 불일치"));
                }
                count = zip_count;
                size = zip_size;
                offset = zip_offset;
                directory_end = record_offset;
                record.resize(record_len as usize, 0);
                source.read_at(record_offset, &mut record)?;
                raw_zip64_eocd = record;
                raw_zip64_locator = locator;
            }
        }
        if raw_zip64_locator.is_empty() {
            if count == u16::MAX as u64
                || u16_at(eocd, 8)? == u16::MAX
                || size == u32::MAX as u64
                || offset == u32::MAX as u64
            {
                return Err(Error::Corrupt("ZIP64 끝 레코드 없음"));
            }
            if u16_at(eocd, 8)? as u64 != count {
                return Err(Error::Unsupported("분할 ZIP"));
            }
        }
        if size > LIMIT {
            return Err(Error::Limit);
        }
        if offset.checked_add(size).ok_or(Error::Limit)? != directory_end {
            return Err(Error::Corrupt("중앙 디렉터리 범위"));
        }
        let mut directory = vec![0; size as usize];
        source.read_at(offset, &mut directory)?;
        let mut entries = Vec::new();
        let mut lookup: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut media_labels = Vec::new();
        let mut cursor = 0;
        let mut ranges = Vec::new();
        let mut local_header_bytes = 0u64;
        for ordinal in 0..count {
            if ordinal % HEADER_PREFETCH_BATCH == 0 {
                source.prefetch(&mut local_header_hints(&directory, cursor, offset));
            }
            let fixed = slice(&directory, cursor, 46)?;
            if &fixed[..4] != b"PK\x01\x02" {
                return Err(Error::Corrupt("중앙 헤더 서명"));
            }
            let flags = u16_at(fixed, 8)?;
            if flags & (1 | 64 | 8192) != 0 {
                return Err(Error::Unsupported("암호화 ZIP"));
            }
            let method = u16_at(fixed, 10)?;
            if method != 0 && method != 8 {
                return Err(Error::Unsupported("ZIP 압축 방식"));
            }
            let mut sizes = [
                u32_at(fixed, 24)? as u64,
                u32_at(fixed, 20)? as u64,
                u32_at(fixed, 42)? as u64,
            ];
            let mut disk = u16_at(fixed, 34)? as u32;
            let name_len = u16_at(fixed, 28)? as usize;
            let extra_len = u16_at(fixed, 30)? as usize;
            let total = 46 + name_len + extra_len + u16_at(fixed, 32)? as usize;
            let raw = slice(&directory, cursor, total)?;
            let raw_name = slice(raw, 46, name_len)?.to_vec();
            let name = std::str::from_utf8(&raw_name)
                .map_err(|_| Error::Corrupt("UTF-8 이름 오류"))?
                .to_owned();
            zip64_extra(slice(raw, 46 + name_len, extra_len)?, &mut sizes, &mut disk)?;
            let [uncompressed_size, compressed_size, local_header_offset] = sizes;
            if disk != 0 {
                return Err(Error::Unsupported("분할 ZIP"));
            }
            if method == 0 && compressed_size != uncompressed_size {
                return Err(Error::Corrupt("저장 항목 크기"));
            }
            let available = offset
                .checked_sub(local_header_offset)
                .ok_or(Error::Corrupt("지역 헤더 범위"))?;
            let predicted = (30 + name_len + extra_len) as u64;
            let initial_len = predicted.min(available) as usize;
            if initial_len < 30 {
                return Err(Error::Corrupt("지역 헤더 범위"));
            }
            // Usually both headers have the same name/extra lengths. Read once
            // in that case, then extend only when the local extra is longer.
            let signature_len = if media_probe
                && method == 0
                && name.starts_with("Data/")
                && !name.ends_with('/')
            {
                compressed_size.min(MEDIA_SIGNATURE_LEN as u64) as usize
            } else {
                0
            };
            let read_len = (predicted + signature_len as u64).min(available) as usize;
            let mut local = vec![0; read_len];
            match source.read_at(local_header_offset, &mut local) {
                Err(_) if read_len > initial_len => {
                    local.truncate(initial_len);
                    source.read_at(local_header_offset, &mut local)?;
                }
                result => result?,
            }
            if &local[..4] != b"PK\x03\x04"
                || u16_at(&local, 6)? != flags
                || u16_at(&local, 8)? != method
            {
                return Err(Error::Corrupt("지역 헤더 불일치"));
            }
            let local_name_len = u16_at(&local, 26)? as usize;
            let local_extra_len = u16_at(&local, 28)? as usize;
            let local_len = 30 + local_name_len + local_extra_len;
            local_header_bytes = local_header_bytes
                .checked_add(local_len as u64)
                .ok_or(Error::Limit)?;
            if local_header_bytes > LIMIT {
                return Err(Error::Limit);
            }
            let data_offset = local_header_offset
                .checked_add(local_len as u64)
                .ok_or(Error::Limit)?;
            let data_end = data_offset
                .checked_add(compressed_size)
                .ok_or(Error::Limit)?;
            if data_end > offset {
                return Err(Error::Corrupt("항목 데이터 범위"));
            }
            if local_len > local.len() {
                let previous = local.len();
                local.resize(local_len, 0);
                source.read_at(
                    local_header_offset + previous as u64,
                    &mut local[previous..],
                )?;
            }
            if slice(&local, 30, local_name_len)? != raw_name {
                return Err(Error::Corrupt("항목 이름 불일치"));
            }
            let mut local_sizes = [u32_at(&local, 22)? as u64, u32_at(&local, 18)? as u64];
            zip64_extra(
                slice(&local, 30 + local_name_len, local_extra_len)?,
                &mut local_sizes,
                &mut 0,
            )?;
            let crc32 = u32_at(fixed, 16)?;
            if flags & 8 == 0
                && (u32_at(&local, 14)? != crc32
                    || local_sizes[1] != compressed_size
                    || local_sizes[0] != uncompressed_size)
            {
                return Err(Error::Corrupt("지역 크기 또는 CRC 불일치"));
            }
            if signature_len != 0
                && local_extra_len == extra_len
                && let Some(signature) = local.get(local_len..local_len + signature_len)
            {
                media_labels.push((entries.len(), sniff(signature)));
            }
            local.truncate(local_len);
            lookup
                .entry(name.nfc().collect())
                .or_default()
                .push(entries.len());
            ranges.push(local_header_offset..data_end);
            entries.push(Entry {
                raw_name,
                name,
                flags,
                method,
                compressed_size,
                uncompressed_size,
                crc32,
                local_header_offset,
                data_offset,
                raw_central_header: raw.to_vec(),
                raw_local_header: local,
            });
            cursor += total;
        }
        if cursor != directory.len() {
            return Err(Error::Corrupt("중앙 디렉터리 항목 수"));
        }
        ranges.sort_by_key(|r| r.start);
        if ranges.windows(2).any(|w| w[0].end > w[1].start) {
            return Err(Error::Corrupt("겹친 항목 범위"));
        }
        let format = if lookup.contains_key("Index/Document.iwa") {
            Format::Iwa
        } else if lookup.contains_key("index.xml") {
            Format::LegacyXml
        } else if lookup.contains_key("Index.zip") {
            Format::LegacyBundle
        } else {
            Format::Unknown
        };
        Ok(Self {
            entries,
            lookup,
            media_labels,
            directory_offset: offset,
            source_len: file_len,
            format,
            raw_eocd: eocd.to_vec(),
            raw_zip64_eocd,
            raw_zip64_locator,
        })
    }
    pub fn format(&self) -> Format {
        self.format
    }
    pub fn find(&self, name: &str) -> Option<&Entry> {
        self.find_indexed(name).next().map(|(_, entry)| entry)
    }
    /// Normalization collisions remain in their original order.
    pub fn find_all(&self, name: &str) -> Vec<&Entry> {
        self.find_indexed(name).map(|(_, entry)| entry).collect()
    }
    /// Physical indices alongside normalized name matches, in archive order.
    pub fn find_indexed<'a>(
        &'a self,
        name: &str,
    ) -> impl Iterator<Item = (usize, &'a Entry)> + use<'a> {
        let indices = if name.is_ascii() {
            self.lookup.get(name)
        } else {
            self.lookup.get(&name.nfc().collect::<String>())
        };
        indices
            .into_iter()
            .flatten()
            .filter_map(|&index| self.entries.get(index).map(|entry| (index, entry)))
    }
    pub fn iwa_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.name.starts_with("Index/") && e.name.ends_with(".iwa"))
            .count()
    }
    /// Classify a physical entry by content, or report opaque compression.
    pub fn media_label(&self, source: &dyn ByteSource, index: usize) -> Result<&'static str> {
        self.media_label_with_limit(source, index, 64)
    }

    fn media_label_with_limit(
        &self,
        source: &dyn ByteSource,
        index: usize,
        fallback_len: u64,
    ) -> Result<&'static str> {
        let entry = self
            .entries
            .get(index)
            .ok_or(Error::Corrupt("미디어 항목 없음"))?;
        if entry.method != 0 {
            return Ok("불투명 압축");
        }
        if let Ok(slot) = self.media_labels.binary_search_by_key(&index, |&(i, _)| i) {
            return Ok(self.media_labels[slot].1);
        }
        let mut bytes = [0; 64];
        let n = entry.compressed_size.min(fallback_len) as usize;
        source.read_at(entry.data_offset, &mut bytes[..n])?;
        Ok(sniff(&bytes[..n]))
    }

    pub fn media_counts(&self, source: &dyn ByteSource) -> Result<BTreeMap<&'static str, usize>> {
        let mut counts = BTreeMap::new();
        for (index, _) in self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.name.starts_with("Data/") && !e.name.ends_with('/'))
        {
            let kind = self.media_label_with_limit(source, index, 32)?;
            *counts.entry(kind).or_insert(0) += 1;
        }
        Ok(counts)
    }
}
pub fn sniff(b: &[u8]) -> &'static str {
    let b = &b[..b.len().min(MEDIA_SIGNATURE_LEN)];
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        "PNG"
    } else if b.starts_with(b"\xff\xd8\xff") {
        "JPEG"
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        "GIF"
    } else if b.starts_with(b"%PDF-") {
        "PDF"
    } else if b.starts_with(b"\x00\x00\x00\x0cjP  \r\n\x87\n") || b.starts_with(b"\xff\x4f\xff\x51")
    {
        "JP2"
    } else if b.starts_with(b"II\x2a\0")
        || b.starts_with(b"MM\0\x2a")
        || b.starts_with(b"II\x2b\0")
        || b.starts_with(b"MM\0\x2b")
    {
        "TIFF"
    } else if b.starts_with(b"ID3")
        || b.starts_with(b"fLaC")
        || b.starts_with(b"OggS")
        || (b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WAVE"))
    {
        "오디오"
    } else if b.get(4..8) == Some(b"ftyp") {
        if b.get(8..12).is_some_and(|s| {
            [b"heic", b"heix", b"hevc", b"hevx", b"mif1", b"msf1"]
                .iter()
                .any(|v| s == *v)
        }) {
            "HEIF"
        } else if b.get(8..12) == Some(b"M4A ") {
            "오디오"
        } else {
            "동영상"
        }
    } else {
        "알 수 없음"
    }
}

#[cfg(test)]
mod variant_tests {
    use super::*;

    #[test]
    fn bare_gzip_is_unsupported_without_inflating_or_panicking() {
        let bytes = vec![0x1f, 0x8b, 8, 0, 0, 0];
        assert!(matches!(
            Package::open(&bytes),
            Err(Error::Unsupported("독립 gzip XML 변형"))
        ));
        assert!(matches!(
            Package::open(&vec![0x1f, 0x8b]),
            Err(Error::Corrupt(_))
        ));
    }
}

#[cfg(test)]
mod media_probe_tests {
    use super::*;
    use crate::StoredEntry;
    use std::cell::RefCell;

    struct TracedSource {
        bytes: Vec<u8>,
        reads: RefCell<Vec<(u64, usize)>>,
        rejected: Option<(u64, usize)>,
    }

    impl ByteSource for TracedSource {
        fn len(&self) -> Result<u64> {
            ByteSource::len(&self.bytes)
        }

        fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<()> {
            let request = (offset, buffer.len());
            self.reads.borrow_mut().push(request);
            if self.rejected == Some(request) {
                return Err(Error::Corrupt("테스트 읽기 거부"));
            }
            self.bytes.read_at(offset, buffer)
        }
    }

    fn stored_zip(entries: &[(&str, &[u8])]) -> Result<Vec<u8>> {
        let mut empty = b"PK\x05\x06".to_vec();
        empty.resize(22, 0);
        let appended: Vec<_> = entries
            .iter()
            .map(|(name, payload)| StoredEntry {
                name: (*name).to_owned(),
                bytes: payload.to_vec(),
            })
            .collect();
        let mut bytes = Vec::new();
        Package::open(&empty)?
            .replacement_append_plan(&empty, &BTreeMap::new(), &appended)?
            .write(&empty, &mut bytes)?;
        Ok(bytes)
    }

    #[test]
    fn combines_stored_media_probes_with_local_headers() -> Result<()> {
        let mut png = [0; 72];
        png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        let source = TracedSource {
            bytes: stored_zip(&[
                ("Data/first.bin", &png),
                ("Data/short.bin", b"\xff\xd8\xff"),
            ])?,
            reads: RefCell::default(),
            rejected: None,
        };
        let ordinary = Package::open(&source)?;
        let opening_reads = source.reads.borrow().len();
        let first = &ordinary.entries[0];
        let short = &ordinary.entries[1];
        assert_eq!(ordinary.media_label(&source, 0)?, "PNG");
        assert_eq!(ordinary.media_label(&source, 1)?, "JPEG");
        let counts = ordinary.media_counts(&source)?;
        assert_eq!(
            source.reads.borrow()[opening_reads..],
            [
                (first.data_offset, 64),
                (short.data_offset, 3),
                (first.data_offset, 32),
                (short.data_offset, 3)
            ]
        );

        source.reads.borrow_mut().clear();
        let probed = Package::open_with_media_probe(&source)?;
        assert_eq!(source.reads.borrow().len(), opening_reads);
        for (ordinary, probed) in ordinary.entries.iter().zip(&probed.entries) {
            assert_eq!(ordinary.raw_local_header, probed.raw_local_header);
            assert_eq!(ordinary.raw_central_header, probed.raw_central_header);
            assert_eq!(ordinary.data_offset, probed.data_offset);
            let combined = ordinary.raw_local_header.len()
                + ordinary.compressed_size.min(MEDIA_SIGNATURE_LEN as u64) as usize;
            assert!(
                source
                    .reads
                    .borrow()
                    .contains(&(ordinary.local_header_offset, combined))
            );
        }
        assert_eq!(probed.media_label(&source, 0)?, "PNG");
        assert_eq!(probed.media_label(&source, 1)?, "JPEG");
        assert_eq!(probed.media_counts(&source)?, counts);
        assert_eq!(source.reads.borrow().len(), opening_reads);
        Ok(())
    }

    #[test]
    fn failed_lookahead_and_unequal_extras_use_original_media_reads() -> Result<()> {
        let mut jpeg = [0; 72];
        jpeg[..3].copy_from_slice(b"\xff\xd8\xff");
        let bytes = stored_zip(&[("Data/asset.bin", &jpeg)])?;
        let plain = Package::open(&bytes)?;
        let entry = &plain.entries[0];
        let combined = (
            entry.local_header_offset,
            entry.raw_local_header.len() + MEDIA_SIGNATURE_LEN,
        );
        let mut different_extras = bytes.clone();
        let extra = [0x34, 0x12, 0, 0];
        let extra_position = entry.data_offset as usize;
        different_extras.splice(extra_position..extra_position, extra);
        different_extras[28..30].copy_from_slice(&(extra.len() as u16).to_le_bytes());
        let end = different_extras.len() - 22;
        let directory = (plain.directory_offset + extra.len() as u64) as u32;
        different_extras[end + 16..end + 20].copy_from_slice(&directory.to_le_bytes());

        for (bytes, rejected) in [(bytes, Some(combined)), (different_extras, None)] {
            let source = TracedSource {
                bytes,
                reads: RefCell::default(),
                rejected,
            };
            let ordinary = Package::open(&source)?;
            let probed = Package::open_with_media_probe(&source)?;
            assert!(source.reads.borrow().contains(&combined));
            assert_eq!(
                ordinary.entries[0].raw_local_header,
                probed.entries[0].raw_local_header
            );
            assert_eq!(
                ordinary.entries[0].data_offset,
                probed.entries[0].data_offset
            );
            source.reads.borrow_mut().clear();
            assert_eq!(
                probed.media_label(&source, 0)?,
                ordinary.media_label(&source, 0)?
            );
            assert_eq!(
                probed.media_counts(&source)?,
                ordinary.media_counts(&source)?
            );
            let data = probed.entries[0].data_offset;
            assert_eq!(
                source.reads.borrow().as_slice(),
                &[(data, 64), (data, 64), (data, 32), (data, 32)]
            );
        }
        Ok(())
    }
}
