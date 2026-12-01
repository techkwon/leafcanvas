#![allow(clippy::unwrap_used)]
use super::*;
use lc_container::{ByteSource, Package, SavePlan};

fn read64(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}
fn write64(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
}
fn fixture(fields: u8, end: bool) -> Vec<u8> {
    package_zip64(
        &[
            Item::stored("Index/Document.iwa", &[]),
            Item::stored("Data/한글.bin", b"abc"),
        ],
        fields,
        end,
    )
    .unwrap()
}

#[test]
fn local_extra_longer_than_central_is_read_and_preserved() {
    let mut bytes = package(&[Item::stored("Index/Document.iwa", &[])]).unwrap();
    let at = 30 + "Index/Document.iwa".len();
    let extra = [0x34, 0x12, 3, 0, 9, 8, 7];
    bytes.splice(at..at, extra);
    bytes[28..30].copy_from_slice(&(extra.len() as u16).to_le_bytes());
    let end = bytes.len() - 22;
    bytes[end + 16..end + 20].copy_from_slice(&((at + extra.len()) as u32).to_le_bytes());
    let p = Package::open(&bytes).unwrap();
    assert_eq!(&p.entries[0].raw_local_header[at..], &extra);
    assert_eq!(p.entries[0].data_offset, (at + extra.len()) as u64);
    assert_eq!(p.entries[0].read(&bytes).unwrap(), b"");
}

#[test]
fn zip64_sentinel_combinations_preserve_raw_headers_and_l0() {
    for fields in 0..16 {
        for end in [false, true] {
            let bytes = fixture(fields, end);
            let p = Package::open(&bytes).unwrap();
            assert_eq!(p.iwa_count(), 1);
            assert_eq!(p.entries[1].read(&bytes).unwrap(), b"abc");
            let mut central = if end {
                read64(&bytes, bytes.len() - 98 + 48) as usize
            } else {
                u32::from_le_bytes(bytes[bytes.len() - 6..bytes.len() - 2].try_into().unwrap())
                    as usize
            };
            for entry in &p.entries {
                let local = entry.local_header_offset as usize;
                assert_eq!(
                    entry.raw_local_header,
                    bytes[local..entry.data_offset as usize]
                );
                let len = entry.raw_central_header.len();
                assert_eq!(entry.raw_central_header, bytes[central..central + len]);
                central += len;
            }
            assert_eq!(p.raw_eocd, bytes[bytes.len() - 22..]);
            if end {
                assert_eq!(p.raw_zip64_eocd, bytes[bytes.len() - 98..bytes.len() - 42]);
                assert_eq!(
                    p.raw_zip64_locator,
                    bytes[bytes.len() - 42..bytes.len() - 22]
                );
            } else {
                assert!(p.raw_zip64_eocd.is_empty());
                assert!(p.raw_zip64_locator.is_empty());
            }
            let mut saved = Vec::new();
            SavePlan::unchanged(bytes.len() as u64)
                .write(&bytes, &mut saved)
                .unwrap();
            assert_eq!(saved, bytes);
        }
    }
}

#[test]
fn zip64_optional_locator_and_extensible_record() {
    let mut bytes = fixture(0, true);
    let record = bytes.len() - 98;
    let end = bytes.len() - 22;
    let count = read64(&bytes, record + 32) as u16;
    let size = read64(&bytes, record + 40) as u32;
    let offset = read64(&bytes, record + 48) as u32;
    bytes[end + 8..end + 10].copy_from_slice(&count.to_le_bytes());
    bytes[end + 10..end + 12].copy_from_slice(&count.to_le_bytes());
    bytes[end + 12..end + 16].copy_from_slice(&size.to_le_bytes());
    bytes[end + 16..end + 20].copy_from_slice(&offset.to_le_bytes());
    assert!(Package::open(&bytes).is_ok());
    bytes.splice(record + 56..record + 56, [9, 8, 7, 6]);
    write64(&mut bytes, record + 4, 48);
    let p = Package::open(&bytes).unwrap();
    assert_eq!(p.raw_zip64_eocd.len(), 60);
    assert_eq!(&p.raw_zip64_eocd[56..], &[9, 8, 7, 6]);
    // Conflicting classic metadata must not silently override ZIP64.
    let end = bytes.len() - 22;
    bytes[end + 10] = 3;
    assert!(Package::open(&bytes).is_err());
}

#[test]
fn zip64_rejects_bad_metadata_and_encryption() {
    let original = fixture(15, true);
    let p = Package::open(&original).unwrap();
    let record = original.len() - 98;
    let locator = original.len() - 42;
    let central = read64(&original, record + 48) as usize;
    let extra = 30 + p.entries[0].raw_name.len();
    for (at, replacement) in [
        (locator + 8, u64::MAX),
        (record + 4, u64::MAX),
        (record + 4, 43),
        (record + 40, u64::MAX),
        (record + 48, u64::MAX),
        (record + 24, 3),
        (record + 32, 3),
        (extra + 4, 1),
        (central + 46 + p.entries[0].raw_name.len() + 4, 1),
    ] {
        let mut bytes = original.clone();
        write64(&mut bytes, at, replacement);
        assert!(Package::open(&bytes).is_err(), "offset {at}");
    }
    for at in [extra, central + 46 + p.entries[0].raw_name.len()] {
        let mut bytes = original.clone();
        bytes[at] = 2; // Required ZIP64 extra is missing.
        assert!(Package::open(&bytes).is_err());
        let mut bytes = original.clone();
        bytes[at + 2..at + 4].copy_from_slice(&7u16.to_le_bytes());
        assert!(Package::open(&bytes).is_err());
    }
    for flag in [1u16, 64, 8192] {
        let mut bytes = original.clone();
        bytes[central + 8..central + 10].copy_from_slice(&flag.to_le_bytes());
        assert!(matches!(
            Package::open(&bytes),
            Err(Error::Unsupported("암호화 ZIP"))
        ));
    }
    for at in [locator + 4, locator + 16, record + 16, record + 20] {
        let mut bytes = original.clone();
        bytes[at] = 2;
        assert!(matches!(
            Package::open(&bytes),
            Err(Error::Unsupported("분할 ZIP"))
        ));
    }
    for at in 0..original.len() {
        let mut bytes = original.clone();
        bytes[at] ^= 255;
        let _ = Package::open(&bytes);
        let _ = Package::open(&original[..at].to_vec());
    }
}

#[test]
fn zip64_reads_offsets_and_sizes_above_four_gib_without_allocating_payload() {
    // Sparse virtual source: no large allocation or disk fixture is needed.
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
    let original = package_zip64(&[Item::stored("Data/large", &[])], 15, true).unwrap();
    let p = Package::open(&original).unwrap();
    let entry = &p.entries[0];
    let base = u32::MAX as u64 + 19;
    let size = u32::MAX as u64 + 7;
    let directory = base + entry.data_offset + size;
    let mut local = entry.raw_local_header.clone();
    let extra = 30 + entry.raw_name.len() + 4;
    write64(&mut local, extra, size);
    write64(&mut local, extra + 8, size);
    let mut tail = entry.raw_central_header.clone();
    let extra = 46 + entry.raw_name.len() + 4;
    write64(&mut tail, extra, size);
    write64(&mut tail, extra + 8, size);
    write64(&mut tail, extra + 16, base);
    let record = tail.len();
    tail.extend(&p.raw_zip64_eocd);
    write64(&mut tail, record + 48, directory);
    let locator = tail.len();
    tail.extend(&p.raw_zip64_locator);
    write64(&mut tail, locator + 8, directory + record as u64);
    tail.extend(&p.raw_eocd);
    let source = Sparse {
        len: directory + tail.len() as u64,
        sections: vec![(base, local), (directory, tail)],
    };
    let p = Package::open(&source).unwrap();
    let entry = &p.entries[0];
    assert_eq!(entry.compressed_size, size);
    assert_eq!(entry.uncompressed_size, size);
    assert_eq!(entry.local_header_offset, base);
    assert_eq!(entry.stored_range().unwrap().end, directory);
    assert!(matches!(entry.read(&source), Err(Error::Limit)));
    assert_eq!(p.media_counts(&source).unwrap().get("알 수 없음"), Some(&1));
}
