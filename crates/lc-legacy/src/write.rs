//! Recompress only the XML payload; retain ZIP names, extras and opaque entries.
use crate::{Error, Result, TokenIndex};
use lc_container::{ByteSource, EncodedEntry, Package, SavePlan, StoredEntry};
use std::{borrow::Cow, collections::BTreeMap};

pub fn save(
    source: &dyn ByteSource,
    package: &Package,
    xml: &[u8],
    appended: &[StoredEntry],
) -> Result<SavePlan> {
    TokenIndex::parse(xml.to_vec())?;
    save_validated(source, package, Cow::Borrowed(xml), appended)
}

/// Validate owned XML, let the caller use its index, then encode the same bytes.
pub fn save_owned_with_index<T>(
    source: &dyn ByteSource,
    package: &Package,
    xml: Vec<u8>,
    appended: &[StoredEntry],
    map: impl FnOnce(&TokenIndex) -> T,
) -> Result<(SavePlan, T)> {
    let (xml, mapped) = {
        let index = TokenIndex::parse(xml)?;
        let mapped = map(&index);
        (index.bytes, mapped)
    };
    let plan = save_validated(source, package, Cow::Owned(xml), appended)?;
    Ok((plan, mapped))
}

fn save_validated(
    source: &dyn ByteSource,
    package: &Package,
    xml: Cow<'_, [u8]>,
    appended: &[StoredEntry],
) -> Result<SavePlan> {
    let entries: Vec<_> = package
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.name == "index.xml")
        .collect();
    let [(i, entry)] = entries.as_slice() else {
        return Err(Error::Corrupt("XML 항목 없음 또는 중복"));
    };
    let original = crate::inflate::entry(source, entry)?;
    let gzip = original.starts_with(&[0x1f, 0x8b]);
    let unchanged = if gzip {
        crate::inflate::gzip(&original)? == xml.as_ref()
    } else {
        original == xml.as_ref()
    };
    if unchanged && appended.is_empty() {
        return Ok(SavePlan::unchanged(source.len()?));
    }
    let payload = if gzip {
        let header_end = crate::inflate::gzip_header_end(&original)?;
        let mut bytes = original[..header_end].to_vec();
        bytes.extend(miniz_oxide::deflate::compress_to_vec(&xml, 1));
        bytes.extend(crc32fast::hash(&xml).to_le_bytes());
        bytes.extend((xml.len() as u32).to_le_bytes());
        Cow::Owned(bytes)
    } else {
        xml
    };
    drop(original);
    let encoded = EncodedEntry {
        uncompressed_size: payload.len() as u64,
        crc32: crc32fast::hash(&payload),
        bytes: match entry.method {
            0 => payload.into_owned(),
            8 => miniz_oxide::deflate::compress_to_vec(&payload, 1),
            _ => return Err(Error::Unsupported("XML 압축 방식")),
        },
    };
    package.encoded_append_plan(source, &BTreeMap::from([(*i, encoded)]), appended)
}
