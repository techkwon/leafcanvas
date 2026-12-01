//! Deterministic data authored here, never derived from local samples.
pub mod geometry;
pub mod legacy;
pub mod media;
pub mod model;
pub mod other_kinds;
pub mod table;
pub mod text;
pub mod wrapped;
use lc_container::{Error, Result, iwa};
#[cfg(test)]
mod wrapped_tests;
#[cfg(test)]
mod zip64_tests;
pub struct Fixture {
    pub name: &'static str,
    pub bytes: Vec<u8>,
    pub valid: bool,
}
pub struct Item<'a> {
    pub name: &'a str,
    pub bytes: &'a [u8],
    pub method: u16,
    pub size: u32,
    pub crc: u32,
}
impl<'a> Item<'a> {
    pub fn stored(name: &'a str, bytes: &'a [u8]) -> Self {
        Self {
            name,
            bytes,
            method: 0,
            size: bytes.len() as u32,
            crc: crc32fast::hash(bytes),
        }
    }
}
fn u16le(n: u16, out: &mut Vec<u8>) {
    out.extend(n.to_le_bytes());
}
fn u32le(n: u32, out: &mut Vec<u8>) {
    out.extend(n.to_le_bytes());
}
pub fn package(items: &[Item<'_>]) -> Result<Vec<u8>> {
    package_zip64(items, 0, false)
}
// Bits select sentinel fields: original size, compressed size, offset, disk.
fn package_zip64(items: &[Item<'_>], fields: u8, zip64_end: bool) -> Result<Vec<u8>> {
    if items.len() >= u16::MAX as usize {
        return Err(Error::Limit);
    }
    let mut out = Vec::new();
    let mut central = Vec::new();
    let version = if fields != 0 || zip64_end { 45 } else { 20 };
    for item in items {
        let name = item.name.as_bytes();
        let name_len = u16::try_from(name.len()).map_err(|_| Error::Limit)?;
        let offset = u32::try_from(out.len()).map_err(|_| Error::Limit)?;
        let size = u32::try_from(item.bytes.len()).map_err(|_| Error::Limit)?;
        let mut local_extra = Vec::new();
        let mut central_extra = Vec::new();
        if fields & 1 != 0 {
            local_extra.extend((item.size as u64).to_le_bytes());
            central_extra.extend((item.size as u64).to_le_bytes());
        }
        if fields & 2 != 0 {
            local_extra.extend((size as u64).to_le_bytes());
            central_extra.extend((size as u64).to_le_bytes());
        }
        if fields & 4 != 0 {
            central_extra.extend((offset as u64).to_le_bytes());
        }
        if fields & 8 != 0 {
            central_extra.extend(0u32.to_le_bytes());
        }
        for extra in [&mut local_extra, &mut central_extra] {
            if !extra.is_empty() {
                let mut framed = Vec::new();
                u16le(1, &mut framed);
                u16le(extra.len() as u16, &mut framed);
                framed.append(extra);
                *extra = framed;
            }
        }
        out.extend(b"PK\x03\x04");
        u16le(version, &mut out);
        u16le(0, &mut out);
        u16le(item.method, &mut out);
        u32le(0, &mut out);
        u32le(item.crc, &mut out);
        u32le(if fields & 2 != 0 { u32::MAX } else { size }, &mut out);
        u32le(if fields & 1 != 0 { u32::MAX } else { item.size }, &mut out);
        u16le(name_len, &mut out);
        u16le(local_extra.len() as u16, &mut out);
        out.extend(name);
        out.extend(local_extra);
        out.extend(item.bytes);
        central.extend(b"PK\x01\x02");
        u16le(version, &mut central);
        u16le(version, &mut central);
        u16le(0, &mut central);
        u16le(item.method, &mut central);
        u32le(0, &mut central);
        u32le(item.crc, &mut central);
        u32le(if fields & 2 != 0 { u32::MAX } else { size }, &mut central);
        u32le(
            if fields & 1 != 0 { u32::MAX } else { item.size },
            &mut central,
        );
        u16le(name_len, &mut central);
        u16le(central_extra.len() as u16, &mut central);
        u16le(0, &mut central);
        u16le(if fields & 8 != 0 { u16::MAX } else { 0 }, &mut central);
        u16le(0, &mut central);
        u32le(0, &mut central);
        u32le(
            if fields & 4 != 0 { u32::MAX } else { offset },
            &mut central,
        );
        central.extend(name);
        central.extend(central_extra);
    }
    let offset = u32::try_from(out.len()).map_err(|_| Error::Limit)?;
    let size = u32::try_from(central.len()).map_err(|_| Error::Limit)?;
    out.extend(central);
    if zip64_end {
        let record_offset = out.len() as u64;
        out.extend(b"PK\x06\x06");
        out.extend(44u64.to_le_bytes());
        u16le(45, &mut out);
        u16le(45, &mut out);
        u32le(0, &mut out);
        u32le(0, &mut out);
        out.extend((items.len() as u64).to_le_bytes());
        out.extend((items.len() as u64).to_le_bytes());
        out.extend((size as u64).to_le_bytes());
        out.extend((offset as u64).to_le_bytes());
        out.extend(b"PK\x06\x07");
        u32le(0, &mut out);
        out.extend(record_offset.to_le_bytes());
        u32le(1, &mut out);
    }
    out.extend(b"PK\x05\x06");
    u32le(0, &mut out);
    u16le(
        if zip64_end {
            u16::MAX
        } else {
            items.len() as u16
        },
        &mut out,
    );
    u16le(
        if zip64_end {
            u16::MAX
        } else {
            items.len() as u16
        },
        &mut out,
    );
    u32le(if zip64_end { u32::MAX } else { size }, &mut out);
    u32le(if zip64_end { u32::MAX } else { offset }, &mut out);
    u16le(0, &mut out);
    Ok(out)
}
/// Field numbers come exclusively from the same framing table as the reader.
pub fn archive(id: u64, kind: u64, payload: &[u8]) -> Result<Vec<u8>> {
    let table = include_str!("../../../spec/fields/container.toml");
    let number = |name: &str| -> Result<u64> {
        for field in table.split("[[field]]").skip(1) {
            if field
                .lines()
                .any(|line| line.trim() == format!("name = \"{name}\""))
            {
                return field
                    .lines()
                    .find_map(|line| line.trim().strip_prefix("number = "))
                    .ok_or(Error::Corrupt("필드 표"))?
                    .parse()
                    .map_err(|_| Error::Corrupt("필드 번호"));
            }
        }
        Err(Error::Corrupt("필드 표 누락"))
    };
    let mut message = Vec::new();
    iwa::put_varint(number("MESSAGE_KIND")? << 3, &mut message);
    iwa::put_varint(kind, &mut message);
    iwa::put_varint(number("MESSAGE_LENGTH")? << 3, &mut message);
    iwa::put_varint(payload.len() as u64, &mut message);
    let mut header = Vec::new();
    iwa::put_varint(number("ARCHIVE_IDENTIFIER")? << 3, &mut header);
    iwa::put_varint(id, &mut header);
    iwa::put_varint((number("ARCHIVE_MESSAGE")? << 3) | 2, &mut header);
    iwa::put_varint(message.len() as u64, &mut header);
    header.extend(message);
    // Arbitrary unknown field with an intentionally overlong value varint.
    iwa::put_varint(123 << 3, &mut header);
    header.extend([0x81, 0]);
    let mut output = Vec::new();
    iwa::put_varint(header.len() as u64, &mut output);
    output.extend(header);
    output.extend(payload);
    Ok(output)
}
/// Authored framing and wire payloads for Phase 2, never sample-derived.
pub fn wire_archive(merge: bool, base: Option<usize>) -> Result<Vec<u8>> {
    let table = include_str!("../../../spec/fields/container.toml");
    let field = |name: &str| -> Result<u64> {
        for row in table.split("[[field]]").skip(1) {
            if row
                .lines()
                .any(|l| l.trim() == format!("name = \"{name}\""))
            {
                return row
                    .lines()
                    .find_map(|l| l.trim().strip_prefix("number = "))
                    .ok_or(Error::Corrupt("필드 표"))?
                    .parse()
                    .map_err(|_| Error::Corrupt("필드 표"));
            }
        }
        Err(Error::Corrupt("필드 표"))
    };
    let mut h = Vec::new();
    iwa::put_varint(field("ARCHIVE_IDENTIFIER")? << 3, &mut h);
    iwa::put_varint(42, &mut h);
    iwa::put_varint(field("ARCHIVE_MERGE")? << 3, &mut h);
    iwa::put_varint(u64::from(merge), &mut h);
    let marker = b"LC-WIRE-PRIVATE-MARKER";
    let mut payload = vec![0x88, 0, 0x81, 0, 18, marker.len() as u8];
    payload.extend(marker);
    let patch = [8, 2];
    for (index, body) in [payload.as_slice(), patch.as_slice()].iter().enumerate() {
        let mut m = Vec::new();
        iwa::put_varint(field("MESSAGE_KIND")? << 3, &mut m);
        iwa::put_varint(if index == 0 { 777 } else { 0 }, &mut m);
        iwa::put_varint(field("MESSAGE_LENGTH")? << 3, &mut m);
        iwa::put_varint(body.len() as u64, &mut m);
        if index == 1
            && let Some(base) = base
        {
            iwa::put_varint(field("MESSAGE_BASE")? << 3, &mut m);
            iwa::put_varint(base as u64, &mut m);
        }
        iwa::put_varint((field("ARCHIVE_MESSAGE")? << 3) | 2, &mut h);
        iwa::put_varint(m.len() as u64, &mut h);
        h.extend(m);
    }
    let mut out = Vec::new();
    iwa::put_varint(h.len() as u64, &mut out);
    out.extend(h);
    out.extend(payload);
    out.extend(patch);
    Ok(out)
}
pub fn generate() -> Result<Vec<Fixture>> {
    let mut all = Vec::new();
    let mut state = 1234567u64;
    for (name, len) in [
        ("basic.numbers", 123),
        ("boundary-65535.numbers", 65535),
        ("boundary-65536.numbers", 65536),
        ("boundary-65537.numbers", 65537),
    ] {
        let payload: Vec<u8> = (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state as u8
            })
            .collect();
        let raw = archive(42, 987654, &payload)?;
        let compressed = iwa::encode_chunks(&raw)?;
        let bytes = package(&[
            Item::stored("Index/Document.iwa", &compressed),
            Item::stored("Data/한글.bin", b"\x89PNG\r\n\x1a\n"),
            Item::stored("Data/한글.bin", b"%PDF-1.0"),
        ])?;
        all.push(Fixture {
            name,
            bytes,
            valid: true,
        });
    }
    all.push(Fixture {
        name: "empty-iwa.numbers",
        bytes: package(&[Item::stored("Index/Document.iwa", &[])])?,
        valid: true,
    });
    // Raw deflate for 'x': retained as opaque bytes, never decoded by our reader.
    all.push(Fixture {
        name: "legacy-xml.numbers",
        bytes: package(&[Item {
            name: "index.xml",
            bytes: &[0xab, 0, 0],
            method: 8,
            size: 1,
            crc: crc32fast::hash(b"x"),
        }])?,
        valid: true,
    });
    all.push(Fixture {
        name: "legacy-bundle.numbers",
        bytes: package(&[Item::stored("Index.zip", &[])])?,
        valid: true,
    });
    all.push(Fixture {
        name: "unknown.numbers",
        bytes: package(&[])?,
        valid: true,
    });
    let basic = all[0].bytes.clone();
    all.push(Fixture {
        name: "truncated.numbers",
        bytes: basic[..basic.len() - 7].to_vec(),
        valid: false,
    });
    let mut corrupt = basic;
    corrupt[0] = 0;
    all.push(Fixture {
        name: "corrupt-header.numbers",
        bytes: corrupt,
        valid: false,
    });
    all.push(Fixture {
        name: "corrupt-chunk.numbers",
        bytes: package(&[Item::stored("Index/Document.iwa", &[0, 255, 255, 255])])?,
        valid: false,
    });
    let truncated = iwa::encode_chunks(&[255])?;
    all.push(Fixture {
        name: "corrupt-archive.numbers",
        bytes: package(&[Item::stored("Index/Document.iwa", &truncated)])?,
        valid: false,
    });
    let zip64 = package_zip64(&[Item::stored("Index/Document.iwa", &[])], 15, true)?;
    all.push(Fixture {
        name: "zip64.numbers",
        bytes: zip64.clone(),
        valid: true,
    });
    all.push(Fixture {
        name: "zip64-offset.numbers",
        bytes: package_zip64(&[Item::stored("Index/Document.iwa", &[])], 4, false)?,
        valid: true,
    });
    let mut corrupt = zip64.clone();
    let locator = corrupt.len() - 42;
    corrupt[locator + 8..locator + 16].copy_from_slice(&u64::MAX.to_le_bytes());
    all.push(Fixture {
        name: "zip64-corrupt-locator.numbers",
        bytes: corrupt,
        valid: false,
    });
    let mut corrupt = zip64.clone();
    let extra = 30 + "Index/Document.iwa".len();
    corrupt[extra + 2..extra + 4].copy_from_slice(&8u16.to_le_bytes());
    all.push(Fixture {
        name: "zip64-corrupt-extra.numbers",
        bytes: corrupt,
        valid: false,
    });
    let mut corrupt = zip64;
    let record = corrupt.len() - 98;
    corrupt[record + 4..record + 12].copy_from_slice(&43u64.to_le_bytes());
    all.push(Fixture {
        name: "zip64-corrupt-record.numbers",
        bytes: corrupt,
        valid: false,
    });
    let wire = iwa::encode_chunks(&wire_archive(true, Some(0))?)?;
    all.push(Fixture {
        name: "wire-merge.numbers",
        bytes: package(&[Item::stored("Index/Document.iwa", &wire)])?,
        valid: true,
    });
    all.push(Fixture {
        name: "model-skeleton.numbers",
        bytes: model::build()?,
        valid: true,
    });
    all.push(Fixture {
        name: "geometry.numbers",
        bytes: geometry::build()?,
        valid: true,
    });
    all.push(Fixture {
        name: "media.numbers",
        bytes: media::build()?,
        valid: true,
    });
    all.push(Fixture {
        name: "text.numbers",
        bytes: text::build()?,
        valid: true,
    });
    all.push(Fixture {
        name: "tables.numbers",
        bytes: table::build()?,
        valid: true,
    });
    all.push(Fixture {
        name: "legacy-model.numbers",
        bytes: legacy::build()?,
        valid: true,
    });
    for name in ["estimated.pages", "estimated.key"] {
        all.push(Fixture {
            name,
            bytes: other_kinds::build()?,
            valid: true,
        });
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use lc_container::{ByteSource, Format, Package, SavePlan, Segment};
    #[test]
    fn fixtures_and_l0() {
        for f in generate().unwrap() {
            let parsed = Package::open(&f.bytes);
            if !f.valid {
                if let Ok(p) = parsed {
                    let e = p.find("Index/Document.iwa").unwrap();
                    let b = e.read(&f.bytes).unwrap();
                    assert!(
                        iwa::decode_chunks(&b)
                            .and_then(|raw| iwa::decode_archives(&raw).map(|_| ()))
                            .is_err()
                    );
                }
                continue;
            }
            let p = parsed.unwrap();
            let plan = SavePlan::unchanged(f.bytes.len() as u64);
            assert_eq!(
                plan.segments,
                vec![Segment::CopyRange {
                    offset: 0,
                    len: f.bytes.len() as u64
                }]
            );
            let mut saved = Vec::new();
            plan.write(&f.bytes, &mut saved).unwrap();
            assert_eq!(saved, f.bytes);
            if p.format() == Format::Iwa {
                let b = p
                    .find("Index/Document.iwa")
                    .unwrap()
                    .read(&f.bytes)
                    .unwrap();
                let raw = iwa::decode_chunks(&b).unwrap();
                let archives = iwa::decode_archives(&raw).unwrap();
                assert_eq!(
                    archives
                        .iter()
                        .flat_map(iwa::Archive::encode)
                        .collect::<Vec<_>>(),
                    raw
                );
            }
        }
    }
    #[test]
    fn normalization_and_opaque_deflate() {
        let fixtures = generate().unwrap();
        let f = &fixtures[0];
        let p = Package::open(&f.bytes).unwrap();
        assert_eq!(p.find_all("Data/한글.bin").len(), 2);
        assert_eq!(
            p.find_indexed("Data/한글.bin")
                .map(|(index, _)| index)
                .collect::<Vec<_>>(),
            [1, 2]
        );
        assert!(std::ptr::eq(
            p.find("Data/한글.bin").unwrap(),
            &p.entries[1]
        ));
        assert_eq!(p.entries[1].flags, 0);
        assert_ne!(p.entries[1].raw_name, p.entries[2].raw_name);
        assert_eq!(p.media_counts(&f.bytes).unwrap().get("PNG"), Some(&1));
        let legacy = fixtures
            .iter()
            .find(|f| f.name == "legacy-xml.numbers")
            .unwrap();
        let p = Package::open(&legacy.bytes).unwrap();
        assert_eq!(p.format(), Format::LegacyXml);
        assert_eq!(p.format().exit_code(), 3);
        assert_eq!(p.entries[0].stored_range(), None);
        assert_eq!(p.entries[0].read(&legacy.bytes).unwrap(), [0xab, 0, 0]);
    }
    #[test]
    fn generated_archive_roundtrip_property() {
        for n in 0..1024 {
            let payload: Vec<u8> = (0..n % 127).map(|i| (i * n) as u8).collect();
            let raw = archive(n, u64::MAX - n, &payload).unwrap();
            let a = iwa::decode_archives(&raw).unwrap();
            assert_eq!(a[0].identifier, Some(n));
            assert_eq!(a[0].payloads[0], payload);
            assert_eq!(a[0].encode(), raw);
        }
    }
    #[test]
    fn encrypted_missing_zip64_and_crc_errors() {
        let original = package(&[
            Item::stored("Index/Document.iwa", &[]),
            Item::stored("Data/test", b"abc"),
        ])
        .unwrap();
        let central = original
            .windows(4)
            .position(|b| b == b"PK\x01\x02")
            .unwrap();
        let mut encrypted = original.clone();
        encrypted[central + 8] |= 1;
        assert!(matches!(
            Package::open(&encrypted),
            Err(Error::Unsupported("암호화 ZIP"))
        ));
        let mut zip64 = original.clone();
        let end = zip64.len() - 22;
        zip64[end + 10..end + 12].copy_from_slice(&u16::MAX.to_le_bytes());
        assert!(matches!(
            Package::open(&zip64),
            Err(Error::Corrupt("ZIP64 끝 레코드 없음"))
        ));
        let parsed = Package::open(&original).unwrap();
        let at = parsed.entries[1].data_offset as usize;
        let mut corrupt = original.clone();
        corrupt[at] ^= 255;
        let parsed = Package::open(&corrupt).unwrap();
        assert!(parsed.entries[1].read(&corrupt).is_err());
    }
    #[test]
    fn save_segments_and_range_validation() {
        let source = vec![1, 2, 3];
        let plan = SavePlan {
            segments: vec![
                Segment::CopyRange { offset: 2, len: 1 },
                Segment::Bytes(vec![9]),
                Segment::CopyRange { offset: 0, len: 2 },
            ],
        };
        let mut output = Vec::new();
        plan.write(&source, &mut output).unwrap();
        assert_eq!(output, [3, 9, 1, 2]);
        let bad = SavePlan {
            segments: vec![Segment::CopyRange {
                offset: u64::MAX,
                len: 2,
            }],
        };
        assert!(bad.write(&source, &mut Vec::new()).is_err());
    }
    #[test]
    fn directory_and_magic_reads_are_bounded() {
        struct Counting {
            data: Vec<u8>,
            read: std::cell::Cell<usize>,
        }
        impl ByteSource for Counting {
            fn len(&self) -> Result<u64> {
                Ok(self.data.len() as u64)
            }
            fn read_at(&self, offset: u64, out: &mut [u8]) -> Result<()> {
                self.read.set(self.read.get() + out.len());
                self.data.read_at(offset, out)
            }
        }
        let media = vec![0; 2 * 1024 * 1024];
        let source = Counting {
            data: package(&[
                Item::stored("Index/Document.iwa", &[]),
                Item::stored("Data/large", &media),
            ])
            .unwrap(),
            read: std::cell::Cell::new(0),
        };
        let p = Package::open(&source).unwrap();
        p.media_counts(&source).unwrap();
        assert!(source.read.get() < 100000);
    }
    #[test]
    fn arbitrary_and_mutated_packages_never_panic() {
        let fixtures = generate().unwrap();
        let original = &fixtures[0].bytes;
        for p in 0..original.len() {
            let mut mutated = original.clone();
            mutated[p] ^= 255;
            let _ = Package::open(&mutated);
        }
        for n in 0..2048 {
            let b: Vec<u8> = (0..n % 256).map(|i| (i * 73 + n) as u8).collect();
            let _ = Package::open(&b);
        }
        let source = vec![1, 2, 3];
        assert!(source.read_at(u64::MAX, &mut [0]).is_err());
    }
}

#[cfg(test)]
mod write_tests;
