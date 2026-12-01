#![allow(clippy::unwrap_used)]
use lc_container::{ByteSource, Error, Package, Result, iwa};
use lc_fixtures::{Item, archive, package};
use lc_model::{DocumentKind, document, graph::Graph};
use std::path::Path;

#[test]
fn container_only_framed_input_does_not_require_valid_object_wire() {
    let raw = archive(1, 910_001, &[0x80]).unwrap();
    let stream = iwa::encode_chunks(&raw).unwrap();
    let bytes = package(&[Item::stored("Index/Only.iwa", &stream)]).unwrap();
    let package = Package::open(&bytes).unwrap();

    assert!(matches!(
        Graph::default().insert_entry(0, &raw),
        Err(Error::Corrupt("객체 와이어"))
    ));
    assert!(document::load(&bytes, &package).unwrap().is_none());
    assert!(
        document::load_with_entry_snapshot(&bytes, &package, Path::new(""))
            .unwrap()
            .is_none()
    );
}

#[test]
fn later_framing_or_read_error_precedes_earlier_invalid_object_wire() {
    let raw = archive(1, lc_schema::shape_item::TYPE_ID, &[0x80]).unwrap();
    let first = iwa::encode_chunks(&raw).unwrap();
    let corrupt_frame = [0x80];
    let later = iwa::encode_chunks(&corrupt_frame).unwrap();
    let bytes = package(&[
        Item::stored("Index/First.iwa", &first),
        Item::stored("Index/Later.iwa", &later),
    ])
    .unwrap();
    let package = Package::open(&bytes).unwrap();

    assert!(matches!(
        Graph::default().insert_entry(0, &raw),
        Err(Error::Corrupt("객체 와이어"))
    ));
    assert_eq!(
        document::load(&bytes, &package).unwrap_err().to_string(),
        iwa::decode_archives(&corrupt_frame)
            .unwrap_err()
            .to_string()
    );
    assert_eq!(
        document::load_with_entry_snapshot(&bytes, &package, Path::new(""))
            .unwrap_err()
            .to_string(),
        iwa::decode_archives(&corrupt_frame)
            .unwrap_err()
            .to_string()
    );

    struct FailingRead<'a> {
        source: &'a dyn ByteSource,
        later_offset: u64,
    }
    impl ByteSource for FailingRead<'_> {
        fn len(&self) -> Result<u64> {
            self.source.len()
        }

        fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<()> {
            if offset == self.later_offset {
                return Err(std::io::Error::other("synthetic read failure").into());
            }
            self.source.read_at(offset, buffer)
        }
    }
    let source = FailingRead {
        source: &bytes,
        later_offset: package.entries[1].data_offset,
    };
    assert!(matches!(
        document::load(&source, &package),
        Err(Error::Io(_))
    ));
    assert!(matches!(
        document::load_with_entry_snapshot(&source, &package, Path::new("")),
        Err(Error::Io(_))
    ));
}

#[test]
fn multi_entry_load_keeps_physical_order_and_media_indices() {
    let raw = lc_fixtures::other_kinds::streams().unwrap();
    let archives = iwa::decode_archives(&raw).unwrap();
    let first_raw: Vec<_> = archives[..2].iter().flat_map(|a| a.encode()).collect();
    let first = iwa::encode_chunks(&first_raw).unwrap();
    let second: Vec<_> = archives[2..].iter().flat_map(|a| a.encode()).collect();
    let padding = archive(920_000, 920_001, &[]).unwrap();
    let png = lc_fixtures::media::png();

    // Exercise an ordinary document and an unusually archive-dense one.
    for repeated in [0, 17_000] {
        let mut raw = second.clone();
        raw.extend(padding.repeat(repeated));
        let later = iwa::encode_chunks(&raw).unwrap();
        let bytes = package(&[
            Item::stored("Index/Z-first.iwa", &first),
            Item::stored("Data/authored.png", &png),
            Item::stored("Index/A-later.iwa", &later),
        ])
        .unwrap();
        let package = Package::open(&bytes).unwrap();
        let loaded = document::load_with_entry_snapshot(&bytes, &package, Path::new(""))
            .unwrap()
            .unwrap();
        let doc = loaded.document;
        let entries = loaded.entries.unwrap();
        assert_eq!(entries.keys().copied().collect::<Vec<_>>(), [0, 2]);
        assert_eq!(entries[&0], first_raw);
        assert_eq!(entries[&2], raw);

        assert_eq!(doc.kind, DocumentKind::Unknown);
        assert!(doc.estimated_view);
        assert_eq!(
            doc.sheets.iter().map(|s| s.id).collect::<Vec<_>>(),
            [20, 10]
        );
        assert_eq!(doc.sheets[0].drawables, [200, 102]);
        assert_eq!(doc.sheets[1].drawables, [103, 104]);
        assert_eq!(doc.drawables[&200].children, [101]);
        assert_eq!(doc.images[&103].source.as_ref().unwrap().entry, 1);
    }
}

#[test]
fn snapshot_limits_do_not_reject_valid_documents() {
    let first = iwa::encode_chunks(&lc_fixtures::text::streams().unwrap()).unwrap();
    let primary = || Item::stored("Index/Document.iwa", &first);
    let field_size = 4 * 1024 * 1024;
    let mut payload = vec![10];
    iwa::put_varint(field_size as u64, &mut payload);
    payload.resize(payload.len() + field_size, 0);
    let large = archive(920_000, 920_001, &payload).unwrap();
    let large = iwa::encode_chunks(&large).unwrap();
    let large = package(&[primary(), Item::stored("Index/Large.iwa", &large)]).unwrap();

    let names: Vec<_> = (0..2_048).map(|i| format!("Index/Empty-{i}.iwa")).collect();
    let mut items = vec![primary()];
    items.extend(names.iter().map(|name| Item::stored(name, &[])));
    let many = package(&items).unwrap();

    for bytes in [large, many] {
        let package = Package::open(&bytes).unwrap();
        let loaded = document::load_with_entry_snapshot(&bytes, &package, Path::new(""))
            .unwrap()
            .unwrap();
        assert!(loaded.entries.is_none());
        assert_eq!(loaded.document.kind, DocumentKind::Spreadsheet);
        assert_eq!(loaded.document.sheets.len(), 2);
    }
}
