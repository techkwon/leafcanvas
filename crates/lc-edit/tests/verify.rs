#![allow(clippy::unwrap_used)]
use lc_container::{Package, iwa};
use lc_edit::{
    EditOp,
    verify::{VerificationReport, verify},
};
use lc_fixtures::{Item, package};
use std::collections::BTreeMap;

fn fixture() -> Vec<u8> {
    let iwa = iwa::encode_chunks(&lc_fixtures::text::streams().unwrap()).unwrap();
    package(&[
        Item::stored("Index/Document.iwa", &iwa),
        Item::stored("opaque.bin", b"untouched opaque data"),
    ])
    .unwrap()
}
fn movement() -> Vec<EditOp> {
    vec![EditOp::Move {
        id: 101,
        dx: -12000.,
        dy: 15000.,
    }]
}
fn saved(original: &Vec<u8>, ops: &[EditOp]) -> Vec<u8> {
    let package = Package::open(original).unwrap();
    let plan = lc_edit::plan(original, &package, ops).unwrap();
    let mut out = Vec::new();
    plan.save.write(original, &mut out).unwrap();
    out
}
fn check(original: &Vec<u8>, saved: &Vec<u8>, ops: Option<&[EditOp]>) -> VerificationReport {
    verify(
        original,
        &Package::open(original).unwrap(),
        saved,
        &Package::open(saved).unwrap(),
        ops,
    )
    .unwrap()
}
fn replace_entry(saved: &Vec<u8>, index: usize, bytes: Vec<u8>) -> Vec<u8> {
    let package = Package::open(saved).unwrap();
    let plan = package
        .replacement_plan(saved, &BTreeMap::from([(index, bytes)]))
        .unwrap();
    let mut out = Vec::new();
    plan.write(saved, &mut out).unwrap();
    out
}
fn change_archive(saved: &Vec<u8>, id: u64, target: bool) -> Vec<u8> {
    let package = Package::open(saved).unwrap();
    let raw = iwa::decode_chunks(&package.entries[0].read(saved).unwrap()).unwrap();
    let archives = iwa::decode_archives(&raw).unwrap();
    let index = archives
        .iter()
        .position(|a| a.identifier == Some(id))
        .unwrap();
    let mut payload = archives[index].payloads[0].to_vec();
    // Unknown field must remain byte-identical even in the edited object.
    iwa::put_varint(12345 << 3, &mut payload);
    iwa::put_varint(if target { 42 } else { 99 }, &mut payload);
    let raw = iwa::replace_payloads(&raw, &BTreeMap::from([((index, 0), payload)])).unwrap();
    replace_entry(saved, 0, iwa::encode_chunks(&raw).unwrap())
}

#[test]
fn unchanged_is_l0_and_expected_empty_log_proves_all_levels() {
    let original = fixture();
    let report = check(&original, &original, Some(&[]));
    assert!(report.l0 && report.l1);
    assert_eq!(report.l2, Some(true));
    assert_eq!(report.l3, Some(true));
    assert_eq!(report.changed_entries, 0);
    assert!(report.passed());
}
#[test]
fn no_expect_log_does_not_claim_object_or_semantic_verification() {
    let original = fixture();
    let output = saved(&original, &movement());
    let report = check(&original, &output, None);
    assert!(!report.l0);
    assert!(report.l1);
    assert_eq!(report.l2, None);
    assert_eq!(report.l3, None);
}
#[test]
fn move_roundtrip_proves_every_level_and_checks_requested_delta() {
    let original = fixture();
    let ops = movement();
    let report = check(&original, &saved(&original, &ops), Some(&ops));
    assert!(!report.l0);
    assert!(report.l1);
    assert_eq!(report.l2, Some(true));
    assert_eq!(report.l3, Some(true));
    assert_eq!(report.changed_entries, 1);
    assert!(report.passed());
}
#[test]
fn wrong_log_and_missing_edit_are_detected() {
    let original = fixture();
    let output = saved(&original, &movement());
    let wrong = [EditOp::Move {
        id: 101,
        dx: 1.,
        dy: 2.,
    }];
    let report = check(&original, &output, Some(&wrong));
    assert_eq!(report.l2, Some(false));
    assert_eq!(report.l3, Some(false));
    assert!(!report.passed());
    let report = check(&original, &original, Some(&movement()));
    assert!(report.l0 && report.l1);
    assert_eq!(report.l2, Some(false));
    assert_eq!(report.l3, Some(false));
}
#[test]
fn edited_and_untouched_objects_both_preserve_unknown_fields() {
    let original = fixture();
    let ops = movement();
    let output = saved(&original, &ops);
    for id in [101, 700] {
        let tampered = change_archive(&output, id, id == 101);
        let report = check(&original, &tampered, Some(&ops));
        assert!(report.l1);
        assert_eq!(report.l2, Some(false));
        assert!(!report.passed());
    }
}
#[test]
fn unrelated_entry_data_and_zip_metadata_are_detected() {
    let original = fixture();
    let ops = movement();
    let output = saved(&original, &ops);
    let changed = replace_entry(&output, 1, b"tampered opaque data".to_vec());
    assert!(!check(&original, &changed, Some(&ops)).l1);
    let parsed = Package::open(&output).unwrap();
    let mut changed = output.clone();
    // Both timestamps agree with each other, but changing them is unauthorized.
    changed[parsed.entries[0].local_header_offset as usize + 10] ^= 1;
    let central = output.windows(4).position(|b| b == b"PK\x01\x02").unwrap();
    changed[central + 12] ^= 1;
    assert!(!check(&original, &changed, Some(&ops)).l1);
    let mut changed = output.clone();
    let end = changed.len();
    changed[end - 2..].copy_from_slice(&7u16.to_le_bytes());
    changed.extend(b"comment");
    assert!(!check(&original, &changed, Some(&ops)).l1);
}
#[test]
fn entry_name_bytes_order_and_archive_unknown_headers_are_checked() {
    let original = fixture();
    let ops = movement();
    let output = saved(&original, &ops);
    let parsed = Package::open(&output).unwrap();
    let mut renamed = output.clone();
    let entry = &parsed.entries[1];
    renamed[entry.local_header_offset as usize + 30] = b'O';
    let directory = output
        .windows(4)
        .enumerate()
        .filter(|(_, b)| *b == b"PK\x01\x02")
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    renamed[directory[1] + 46] = b'O';
    assert!(!check(&original, &renamed, Some(&ops)).l1);
    let raw = iwa::decode_chunks(&parsed.entries[0].read(&output).unwrap()).unwrap();
    let mut rebuilt = Vec::new();
    for archive in iwa::decode_archives(&raw).unwrap() {
        if archive.identifier == Some(101) {
            let mut header = archive.raw_header.to_vec();
            iwa::put_varint(99 << 3, &mut header);
            iwa::put_varint(1, &mut header);
            iwa::put_varint(header.len() as u64, &mut rebuilt);
            rebuilt.extend(header);
            for payload in archive.payloads {
                rebuilt.extend(payload);
            }
        } else {
            rebuilt.extend(archive.encode());
        }
    }
    let changed = replace_entry(&output, 0, iwa::encode_chunks(&rebuilt).unwrap());
    let report = check(&original, &changed, Some(&ops));
    assert!(report.l1);
    assert_eq!(report.l2, Some(false));
}
#[test]
fn different_snappy_chunk_boundaries_still_pass_object_verification() {
    let original = fixture();
    let ops = movement();
    let output = saved(&original, &ops);
    let p = Package::open(&output).unwrap();
    let raw = iwa::decode_chunks(&p.entries[0].read(&output).unwrap()).unwrap();
    let midpoint = raw.len() / 2;
    let mut compressed = iwa::encode_chunks(&raw[..midpoint]).unwrap();
    compressed.extend(iwa::encode_chunks(&raw[midpoint..]).unwrap());
    let changed = replace_entry(&output, 0, compressed);
    assert_ne!(output, changed);
    let report = check(&original, &changed, Some(&ops));
    assert!(report.l1);
    assert_eq!(report.l2, Some(true));
    assert_eq!(report.l3, Some(true));
}

#[test]
fn text_resize_and_sequential_edits_match_semantic_intent() {
    let original = fixture();
    for text in ["", "한글 😀", "첫째 줄\n둘째 줄\n"] {
        let ops = [
            EditOp::Move {
                id: 101,
                dx: 0.1,
                dy: -0.2,
            },
            EditOp::Resize {
                id: 101,
                w: 440.125,
                h: 150.5,
            },
            EditOp::Move {
                id: 101,
                dx: 0.2,
                dy: 0.3,
            },
            EditOp::SetText {
                id: 101,
                text: text.into(),
                collapse_runs: false,
            },
            EditOp::SetText {
                id: 102,
                text: text.into(),
                collapse_runs: true,
            },
        ];
        let output = saved(&original, &ops);
        let report = check(&original, &output, Some(&ops));
        assert!(report.passed(), "{report:?}");
        assert_eq!(report.l2, Some(true));
        assert_eq!(report.l3, Some(true));
    }
}

#[test]
fn text_cell_and_every_control_match_semantic_intent() {
    let original = lc_fixtures::table::build().unwrap();
    let ops = [
        EditOp::SetCell {
            table: 101,
            row: 0,
            col: 0,
            value: serde_json::json!("검증 😀\n둘째 줄"),
        },
        EditOp::SetCellControl {
            table: 101,
            row: 2,
            col: 0,
            value: serde_json::json!(false),
        },
        EditOp::SetCellControl {
            table: 101,
            row: 2,
            col: 1,
            value: serde_json::json!(5),
        },
        EditOp::SetCellControl {
            table: 101,
            row: 2,
            col: 2,
            value: serde_json::json!(0),
        },
    ];
    let output = saved(&original, &ops);
    let report = check(&original, &output, Some(&ops));
    assert!(report.passed(), "{report:?}");
    assert_eq!(report.l2, Some(true));
    assert_eq!(report.l3, Some(true));
}

#[test]
fn reordered_and_appended_entries_fail_preservation() {
    let original = fixture();
    let ops = movement();
    let output = saved(&original, &ops);
    let parsed = Package::open(&output).unwrap();
    let iwa = parsed.entries[0].read(&output).unwrap();
    let opaque = parsed.entries[1].read(&output).unwrap();
    let reordered = package(&[
        Item::stored("opaque.bin", &opaque),
        Item::stored("Index/Document.iwa", &iwa),
    ])
    .unwrap();
    assert!(!check(&original, &reordered, Some(&ops)).l1);
    let appended = package(&[
        Item::stored("Index/Document.iwa", &iwa),
        Item::stored("opaque.bin", &opaque),
        Item::stored("extra.bin", b"extra"),
    ])
    .unwrap();
    let report = check(&original, &appended, Some(&ops));
    assert!(!report.l1 && !report.passed());
    assert_eq!(report.l2, Some(false));
    assert_eq!(report.l3, Some(false));
}
