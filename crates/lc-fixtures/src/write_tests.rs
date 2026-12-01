#![allow(clippy::unwrap_used)]
use super::*;
use lc_container::{ByteSource, FileSource, Package, SavePlan, Segment, StoredEntry};
use std::collections::BTreeMap;

fn save(bytes: &Vec<u8>, replacements: BTreeMap<usize, Vec<u8>>) -> Vec<u8> {
    let p = Package::open(bytes).unwrap();
    let plan = p.replacement_plan(bytes, &replacements).unwrap();
    let mut saved = Vec::new();
    plan.write(bytes, &mut saved).unwrap();
    saved
}

fn append(name: &str, bytes: &[u8]) -> StoredEntry {
    StoredEntry {
        name: name.to_owned(),
        bytes: bytes.to_vec(),
    }
}

#[test]
fn appended_stored_entries_roundtrip_with_every_zip64_sentinel_combination() {
    for fields in 0..16 {
        for end in [false, true] {
            let bytes = package_zip64(
                &[
                    Item::stored("Index/Document.iwa", b"original"),
                    Item::stored("Data/keep", b"keep"),
                ],
                fields,
                end,
            )
            .unwrap();
            let before = Package::open(&bytes).unwrap();
            let plan = before
                .replacement_append_plan(
                    &bytes,
                    &BTreeMap::from([(0, b"edited".to_vec())]),
                    &[
                        append("Data/new.png", b"new image"),
                        append("Data/empty", b""),
                    ],
                )
                .unwrap();
            let mut saved = Vec::new();
            plan.write(&bytes, &mut saved).unwrap();
            let after = Package::open(&saved).unwrap();
            assert_eq!(after.entries.len(), 4);
            assert_eq!(after.entries[0].read(&saved).unwrap(), b"edited");
            assert_eq!(
                after.entries[1].raw_local_header,
                before.entries[1].raw_local_header
            );
            assert_eq!(after.entries[2].name, "Data/new.png");
            assert_eq!(after.entries[2].read(&saved).unwrap(), b"new image");
            assert_eq!(after.entries[3].read(&saved).unwrap(), b"");
            for entry in &after.entries[2..] {
                assert_eq!(entry.flags, 0);
                assert_eq!(entry.method, 0);
                assert_eq!(entry.compressed_size, entry.uncompressed_size);
            }
            assert_eq!(
                after.entries[2].local_header_offset,
                after.entries[1].data_offset + after.entries[1].compressed_size
            );
            if end {
                assert_eq!(
                    &after.raw_zip64_eocd[24..40],
                    &[4u64.to_le_bytes(), 4u64.to_le_bytes()].concat()
                );
            }
        }
    }
}

#[test]
fn append_only_preserves_original_local_ranges_and_rejects_unsafe_requests() {
    let bytes = package(&[Item::stored("Data/existing", b"same")]).unwrap();
    let before = Package::open(&bytes).unwrap();
    let plan = before
        .replacement_append_plan(&bytes, &BTreeMap::new(), &[append("Data/new", b"new")])
        .unwrap();
    let mut saved = Vec::new();
    plan.write(&bytes, &mut saved).unwrap();
    let after = Package::open(&saved).unwrap();
    assert_eq!(
        &saved[..after.entries[1].local_header_offset as usize],
        &bytes[..before.entries[0].data_offset as usize + 4]
    );
    assert_eq!(
        after.entries[0].raw_central_header,
        before.entries[0].raw_central_header
    );
    for name in [
        "Data/existing",
        "Data/../bad",
        "Data/./bad",
        "Data//bad",
        "Data/",
        "Data/a/",
        "Data/한글",
        "Data/a\\b",
        "Data/a:b",
        "Data/a\0b",
        "Other/image",
        "/Data/image",
    ] {
        assert!(
            before
                .replacement_append_plan(&bytes, &BTreeMap::new(), &[append(name, b"")])
                .is_err(),
            "{name:?}"
        );
    }
    assert!(
        before
            .replacement_append_plan(
                &bytes,
                &BTreeMap::new(),
                &[append("Data/new", b""), append("Data/new", b"")]
            )
            .is_err()
    );
    assert!(
        before
            .replacement_append_plan(&vec![0], &BTreeMap::new(), &[append("Data/new", b"")])
            .is_err()
    );
    assert!(
        before
            .replacement_append_plan(
                &bytes,
                &BTreeMap::new(),
                &[append(
                    &format!("Data/{}", "a".repeat(u16::MAX as usize)),
                    b""
                )]
            )
            .is_err()
    );
    let oversized = StoredEntry {
        name: "Data/large".to_owned(),
        bytes: vec![0; 16 * 1024 * 1024 + 1],
    };
    assert!(matches!(
        before.replacement_append_plan(&bytes, &BTreeMap::new(), &[oversized]),
        Err(Error::Limit)
    ));
    let mut entries: Vec<_> = (0..4)
        .map(|n| StoredEntry {
            name: format!("Data/{n}"),
            bytes: vec![0; 16 * 1024 * 1024],
        })
        .collect();
    entries.push(append("Data/overflow", b"x"));
    assert!(matches!(
        before.replacement_append_plan(&bytes, &BTreeMap::new(), &entries),
        Err(Error::Limit)
    ));
    drop(entries);
    let too_many = vec![append("Data/repeated", b""); 16 * 1024 * 1024 / 46 + 1];
    assert!(matches!(
        before.replacement_append_plan(&bytes, &BTreeMap::new(), &too_many),
        Err(Error::Limit)
    ));
}

#[test]
fn append_promotes_classic_entry_counts_to_zip64() {
    let bytes = package(&[]).unwrap();
    let before = Package::open(&bytes).unwrap();
    let entries: Vec<_> = (0..u16::MAX)
        .map(|n| append(&format!("Data/{n}"), b""))
        .collect();
    let plan = before
        .replacement_append_plan(&bytes, &BTreeMap::new(), &entries)
        .unwrap();
    let mut saved = Vec::new();
    plan.write(&bytes, &mut saved).unwrap();
    let after = Package::open(&saved).unwrap();
    assert_eq!(after.entries.len(), u16::MAX as usize);
    assert_eq!(&after.raw_eocd[8..12], &[255; 4]);
    assert_eq!(
        &after.raw_zip64_eocd[24..32],
        &(u16::MAX as u64).to_le_bytes()
    );
    assert_eq!(after.entries.last().unwrap().name, "Data/65534");
}
#[test]
fn replacements_preserve_all_zip64_sentinel_combinations() {
    for fields in 0..16 {
        for end in [false, true] {
            for replacement in [vec![], vec![42], vec![12; 200]] {
                let bytes = package_zip64(
                    &[
                        Item::stored("Index/Document.iwa", b"before"),
                        Item::stored("Data/한글.bin", b"preserve me"),
                    ],
                    fields,
                    end,
                )
                .unwrap();
                let before = Package::open(&bytes).unwrap();
                let saved = save(&bytes, BTreeMap::from([(0, replacement.clone())]));
                let after = Package::open(&saved).unwrap();
                assert_eq!(after.entries[0].read(&saved).unwrap(), replacement);
                assert_eq!(after.entries[1].read(&saved).unwrap(), b"preserve me");
                assert_eq!(
                    after.entries[1].raw_local_header,
                    before.entries[1].raw_local_header
                );
                for (old, new) in before.entries.iter().zip(&after.entries) {
                    assert_eq!(old.raw_name, new.raw_name);
                    assert_eq!(old.flags, new.flags);
                    assert_eq!(old.raw_central_header.len(), new.raw_central_header.len());
                    assert_eq!(old.raw_local_header.len(), new.raw_local_header.len());
                }
                assert_eq!(after.raw_zip64_eocd.len(), before.raw_zip64_eocd.len());
            }
        }
    }
}
#[test]
fn replacement_preserves_unknown_headers_comments_and_opaque_deflate() {
    let bytes = package(&[
        Item::stored("Index/Document.iwa", b"old"),
        Item {
            name: "Data/opaque",
            bytes: b"compressed opaque bytes",
            method: 8,
            size: 999,
            crc: 123,
        },
    ])
    .unwrap();
    let p = Package::open(&bytes).unwrap();
    let mut decorated = vec![17, 18, 19]; // Preserve self-extracting prefix and gaps.
    let mut headers = Vec::new();
    for entry in &p.entries {
        let offset = decorated.len() as u32;
        let mut local = entry.raw_local_header.clone();
        local[28..30].copy_from_slice(&7u16.to_le_bytes());
        local.extend([0x34, 0x12, 3, 0, 9, 8, 7]);
        decorated.extend(&local);
        decorated.extend(entry.read(&bytes).unwrap());
        decorated.extend([5, 4, 3, 2]);
        let mut central = entry.raw_central_header.clone();
        central[12..16].copy_from_slice(&[1, 2, 3, 4]);
        central[30..32].copy_from_slice(&7u16.to_le_bytes());
        central[32..34].copy_from_slice(&3u16.to_le_bytes());
        central[36..42].copy_from_slice(&[2, 3, 4, 5, 6, 7]);
        central[42..46].copy_from_slice(&offset.to_le_bytes());
        central.extend([0x35, 0x12, 3, 0, 6, 5, 4]);
        central.extend([0xe1, 0xe2, 0xe3]);
        headers.push(central);
    }
    let directory = decorated.len();
    // Central order deliberately differs from physical local order.
    decorated.extend(&headers[1]);
    decorated.extend(&headers[0]);
    let mut end = p.raw_eocd.clone();
    end[12..16].copy_from_slice(&((headers[0].len() + headers[1].len()) as u32).to_le_bytes());
    end[16..20].copy_from_slice(&(directory as u32).to_le_bytes());
    end[20..22].copy_from_slice(&3u16.to_le_bytes());
    end.extend([0xf1, 0xf2, 0xf3]);
    decorated.extend(end);
    let before = Package::open(&decorated).unwrap();
    let plan = before
        .replacement_append_plan(
            &decorated,
            &BTreeMap::from([(1, b"changed and longer".to_vec())]),
            &[append("Data/new.png", b"image")],
        )
        .unwrap();
    let mut saved = Vec::new();
    plan.write(&decorated, &mut saved).unwrap();
    let after = Package::open(&saved).unwrap();
    assert_eq!(
        after.entries[0].read(&saved).unwrap(),
        before.entries[0].read(&decorated).unwrap()
    );
    assert_eq!(
        after.entries[0].raw_local_header,
        before.entries[0].raw_local_header
    );
    let mut expected_central = before.entries[0].raw_central_header.clone();
    expected_central[42..46]
        .copy_from_slice(&(after.entries[0].local_header_offset as u32).to_le_bytes());
    assert_eq!(after.entries[0].raw_central_header, expected_central);
    assert_eq!(&saved[..3], &[17, 18, 19]);
    assert_eq!(&saved[saved.len() - 3..], &[0xf1, 0xf2, 0xf3]);
    let appended_at = after.entries[2].local_header_offset as usize;
    assert_eq!(&saved[appended_at - 4..appended_at], &[5, 4, 3, 2]);
    assert_eq!(after.entries[2].read(&saved).unwrap(), b"image");
    assert_eq!(
        &after.entries[1].raw_local_header[30 + "Index/Document.iwa".len()..],
        &[0x34, 0x12, 3, 0, 9, 8, 7]
    );
    assert!(
        before
            .replacement_plan(&decorated, &BTreeMap::from([(0, vec![1])]))
            .is_err()
    );
}
#[test]
fn ineffective_replacement_is_one_original_copy_range() {
    let bytes = package(&[Item::stored("Index/Document.iwa", b"same")]).unwrap();
    let p = Package::open(&bytes).unwrap();
    let plan = p
        .replacement_plan(&bytes, &BTreeMap::from([(0, b"same".to_vec())]))
        .unwrap();
    assert_eq!(plan, SavePlan::unchanged(bytes.len() as u64));
    assert!(
        p.replacement_plan(&bytes, &BTreeMap::from([(1, vec![])]))
            .is_err()
    );
}
#[test]
fn atomic_save_replaces_open_source_and_cleans_up_on_copy_failure() {
    let root = std::env::temp_dir().join(format!(
        "lc-atomic-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let path = root.join("input.bin");
    std::fs::write(&path, b"original").unwrap();
    let source = FileSource::open(&path).unwrap();
    let plan = SavePlan {
        segments: vec![
            Segment::Bytes(b"changed".to_vec()),
            Segment::CopyRange { offset: 0, len: 8 },
        ],
    };
    plan.write_atomic(&source, &path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"changedoriginal");
    let bad = SavePlan {
        segments: vec![
            Segment::Bytes(vec![1]),
            Segment::CopyRange {
                offset: 1,
                len: source.len().unwrap(),
            },
        ],
    };
    assert!(bad.write_atomic(&source, &path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"changedoriginal");
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    drop(source);
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&root).unwrap();
}

struct Sparse {
    sections: Vec<(u64, Vec<u8>)>,
    len: u64,
}
impl ByteSource for Sparse {
    fn len(&self) -> Result<u64> {
        Ok(self.len)
    }
    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<()> {
        let end = offset
            .checked_add(buffer.len() as u64)
            .ok_or(Error::Limit)?;
        if end > self.len {
            return Err(Error::Corrupt("범위 초과"));
        }
        buffer.fill(0);
        for (start, bytes) in &self.sections {
            let left = offset.max(*start);
            let right = end.min(start + bytes.len() as u64);
            if left < right {
                buffer[(left - offset) as usize..(right - offset) as usize]
                    .copy_from_slice(&bytes[(left - start) as usize..(right - start) as usize]);
            }
        }
        Ok(())
    }
}
struct Planned<'a> {
    plan: &'a SavePlan,
    source: &'a dyn ByteSource,
}
impl ByteSource for Planned<'_> {
    fn len(&self) -> Result<u64> {
        Ok(self
            .plan
            .segments
            .iter()
            .map(|s| match s {
                Segment::CopyRange { len, .. } => *len,
                Segment::Bytes(b) => b.len() as u64,
            })
            .sum())
    }
    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<()> {
        let mut start = 0;
        let end = offset + buffer.len() as u64;
        if end > self.len()? {
            return Err(Error::Corrupt("범위 초과"));
        }
        for segment in &self.plan.segments {
            let len = match segment {
                Segment::CopyRange { len, .. } => *len,
                Segment::Bytes(b) => b.len() as u64,
            };
            let left = start.max(offset);
            let right = (start + len).min(end);
            if left < right {
                let dest = &mut buffer[(left - offset) as usize..(right - offset) as usize];
                match segment {
                    Segment::CopyRange {
                        offset: original, ..
                    } => self.source.read_at(original + left - start, dest)?,
                    Segment::Bytes(b) => {
                        dest.copy_from_slice(&b[(left - start) as usize..(right - start) as usize])
                    }
                }
            }
            start += len;
        }
        Ok(())
    }
}
#[test]
fn growing_edit_promotes_classic_offsets_and_footer_above_four_gib() {
    let bytes = package(&[
        Item::stored("Index/Document.iwa", b"a"),
        Item::stored("Data/b", b"b"),
    ])
    .unwrap();
    let p = Package::open(&bytes).unwrap();
    let base = u32::MAX as u64 - 300;
    let mut last = p.entries[1].raw_local_header.clone();
    last.extend(b"b");
    let directory = base + last.len() as u64;
    let mut tail = p.entries[0].raw_central_header.clone();
    let mut central_last = p.entries[1].raw_central_header.clone();
    central_last[42..46].copy_from_slice(&(base as u32).to_le_bytes());
    tail.extend(central_last);
    let mut eocd = p.raw_eocd.clone();
    eocd[16..20].copy_from_slice(&(directory as u32).to_le_bytes());
    tail.extend(eocd);
    let mut first = p.entries[0].raw_local_header.clone();
    first.extend(b"a");
    let source = Sparse {
        len: directory + tail.len() as u64,
        sections: vec![(0, first), (base, last), (directory, tail)],
    };
    let before = Package::open(&source).unwrap();
    let plan = before
        .replacement_append_plan(
            &source,
            &BTreeMap::from([(0, vec![42; 1024])]),
            &[append("Data/appended", b"new")],
        )
        .unwrap();
    let saved = Planned {
        plan: &plan,
        source: &source,
    };
    let after = Package::open(&saved).unwrap();
    assert_eq!(after.entries[0].read(&saved).unwrap(), vec![42; 1024]);
    assert_eq!(after.entries[1].read(&saved).unwrap(), b"b");
    assert_eq!(
        after.entries[1].raw_local_header,
        before.entries[1].raw_local_header
    );
    assert!(after.entries[1].local_header_offset > u32::MAX as u64);
    assert_eq!(
        &after.entries[1].raw_central_header[42..46],
        &u32::MAX.to_le_bytes()
    );
    assert_eq!(after.raw_zip64_eocd.len(), 56);
    assert_eq!(after.raw_zip64_locator.len(), 20);
    assert!(after.entries[2].local_header_offset > u32::MAX as u64);
    assert_eq!(after.entries[2].read(&saved).unwrap(), b"new");
}

#[test]
fn edited_zip64_preserves_extensible_end_record_and_classic_optional_values() {
    let mut bytes = package_zip64(&[Item::stored("Index/Document.iwa", b"a")], 15, true).unwrap();
    let record = bytes.len() - 98;
    let end = bytes.len() - 22;
    let p = Package::open(&bytes).unwrap();
    let directory_size = p.entries[0].raw_central_header.len() as u32;
    let directory_offset = p.entries[0].data_offset as u32 + 1;
    bytes[end + 8..end + 10].copy_from_slice(&1u16.to_le_bytes());
    bytes[end + 10..end + 12].copy_from_slice(&1u16.to_le_bytes());
    bytes[end + 12..end + 16].copy_from_slice(&directory_size.to_le_bytes());
    bytes[end + 16..end + 20].copy_from_slice(&directory_offset.to_le_bytes());
    bytes.splice(record + 56..record + 56, [81, 82, 83]);
    bytes[record + 4..record + 12].copy_from_slice(&47u64.to_le_bytes());
    let plan = Package::open(&bytes)
        .unwrap()
        .replacement_append_plan(
            &bytes,
            &BTreeMap::from([(0, vec![42; 500])]),
            &[append("Data/new", b"new")],
        )
        .unwrap();
    let mut saved = Vec::new();
    plan.write(&bytes, &mut saved).unwrap();
    let after = Package::open(&saved).unwrap();
    assert_eq!(&after.raw_zip64_eocd[56..], &[81, 82, 83]);
    assert_eq!(&after.raw_eocd[8..12], &[2, 0, 2, 0]);
    assert_eq!(after.entries[0].read(&saved).unwrap(), vec![42; 500]);
}
