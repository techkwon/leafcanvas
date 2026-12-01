//! Authored hostile inputs only. Run in an externally bounded test process.
#![allow(clippy::unwrap_used)]
use lc_container::{Package, iwa};
use lc_schema as s;

#[test]
fn hardening_truncated_zip_and_wrong_lengths() {
    let bytes = lc_fixtures::model::build().unwrap();
    for cut in 0..bytes.len() {
        assert!(Package::open(&bytes[..cut].to_vec()).is_err());
    }
    let mut wrong = bytes.clone();
    let end = wrong.len() - 22;
    wrong[end + 12..end + 16].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Package::open(&wrong).is_err());
    for bytes in [vec![0, 255, 255, 255], vec![0, 4, 0, 0, 255, 255, 255, 255]] {
        assert!(iwa::decode_chunks(&bytes).is_err());
    }
}

#[test]
fn hardening_huge_wire_length() {
    let mut bytes = vec![10];
    iwa::put_varint(u64::MAX, &mut bytes);
    assert!(lc_wire::decode(&bytes).is_err());
    let mut framing = Vec::new();
    iwa::put_varint(u64::MAX, &mut framing);
    assert!(iwa::decode_archives(&framing).is_err());
}

#[test]
fn hardening_deep_wire_groups() {
    let mut bytes = vec![11; lc_wire::MAX_DEPTH + 2];
    bytes.extend(vec![12; lc_wire::MAX_DEPTH + 2]);
    assert!(lc_wire::decode(&bytes).is_err());
}

fn reference(number: u32, id: u64, out: &mut Vec<u8>) {
    let mut body = Vec::new();
    iwa::put_varint(u64::from(s::reference::ID.number) << 3, &mut body);
    iwa::put_varint(id, &mut body);
    iwa::put_varint((u64::from(number) << 3) | 2, out);
    iwa::put_varint(body.len() as u64, out);
    out.extend(body);
}
fn group_stream(count: u64, cycle: bool) -> Vec<u8> {
    let mut root = Vec::new();
    reference(s::document_root::SHEETS.number, 10, &mut root);
    let mut sheet = Vec::new();
    reference(s::sheet_root::DRAWABLES.number, 100, &mut sheet);
    let mut raw = lc_fixtures::archive(1, s::document_root::TYPE_ID, &root).unwrap();
    raw.extend(lc_fixtures::archive(10, s::sheet_root::TYPE_ID, &sheet).unwrap());
    for id in 100..100 + count {
        let mut body = Vec::new();
        if id + 1 < 100 + count || cycle {
            reference(
                s::group_item::CHILDREN.number,
                if id + 1 == 100 + count { 100 } else { id + 1 },
                &mut body,
            );
        }
        raw.extend(lc_fixtures::archive(id, s::group_item::TYPE_ID, &body).unwrap());
    }
    raw
}

#[test]
fn hardening_reference_cycle_and_deep_scene() {
    for raw in [group_stream(2, true), group_stream(200, false)] {
        let mut graph = lc_model::graph::Graph::default();
        graph.insert_entry(0, &raw).unwrap();
        let document = lc_model::Document::from_graph(&graph).unwrap();
        assert!(lc_render::render(&document, &document.sheets[0]).is_err());
        graph.verify_payload_roundtrips().unwrap();
    }
}

#[test]
fn hardening_malformed_xml() {
    for xml in [
        b"<a><b></a>".as_slice(),
        b"<!DOCTYPE a [<!ENTITY x SYSTEM 'file:///x'>]><a>&x;</a>",
        b"<a x='1' x='2'/>",
        b"<a>&unknown;</a>",
        b"<a>\0</a>",
    ] {
        let bytes =
            lc_fixtures::legacy::package_xml(xml, lc_fixtures::legacy::Encoding::Deflate).unwrap();
        let package = Package::open(&bytes).unwrap();
        assert!(lc_legacy::read::open(&bytes, &package).is_err());
    }
}

#[test]
fn hardening_deep_xml() {
    let count = lc_legacy::tokens::MAX_DEPTH + 2;
    let xml = format!("{}{}", "<a>".repeat(count), "</a>".repeat(count));
    assert!(lc_legacy::TokenIndex::parse(xml.into_bytes()).is_err());
}

#[test]
fn hardening_absurd_image_dimensions() {
    // A complete uncompressed 2x2 grayscale TIFF. Prove the baseline decodes,
    // then mutate only dimensions so unrelated malformed tags cannot mask a bug.
    let mut bytes = b"II\x2a\0\x08\0\0\0".to_vec();
    bytes.extend(10_u16.to_le_bytes());
    for (tag, kind, value) in [
        (256_u16, 4_u16, 2_u32),
        (257, 4, 2),
        (258, 3, 8),
        (259, 3, 1),
        (262, 3, 1),
        (273, 4, 134),
        (277, 3, 1),
        (278, 4, 2),
        (279, 4, 4),
        (284, 3, 1),
    ] {
        bytes.extend(tag.to_le_bytes());
        bytes.extend(kind.to_le_bytes());
        bytes.extend(1_u32.to_le_bytes());
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend(0_u32.to_le_bytes());
    bytes.extend([0, 64, 128, 255]);
    let decoded = lc_codecs::convert(&bytes).unwrap();
    assert_eq!((decoded.width, decoded.height), (2, 2));
    bytes[18..22].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(
        lc_codecs::convert(&bytes).unwrap_err(),
        lc_codecs::CodecError::LimitExceeded
    );
    // Allocation-size attack in the directory count, independent of dimensions.
    bytes[14..18].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(lc_codecs::convert(&bytes).is_err());
}
