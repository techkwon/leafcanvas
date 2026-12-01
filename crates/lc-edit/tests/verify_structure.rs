#![allow(clippy::unwrap_used, clippy::panic)]
use lc_container::{Package, StoredEntry, iwa};
use lc_edit::{
    EditOp, ImageSource,
    verify::{VerificationReport, verify},
};
use std::collections::BTreeMap;

fn text() -> EditOp {
    EditOp::AddTextBox {
        sheet: 20,
        x: -12000.,
        y: 15000.,
        w: 160.,
        h: 70.,
        text: "한글 😀\n둘째".into(),
    }
}
fn save(original: &Vec<u8>, ops: &[EditOp]) -> (Vec<u8>, Vec<lc_edit::CreationPath>) {
    let plan = lc_edit::plan(original, &Package::open(original).unwrap(), ops).unwrap();
    let mut output = Vec::new();
    plan.save.write(original, &mut output).unwrap();
    (output, plan.creation_paths)
}
fn check(original: &Vec<u8>, saved: &Vec<u8>, ops: &[EditOp]) -> VerificationReport {
    verify(
        original,
        &Package::open(original).unwrap(),
        saved,
        &Package::open(saved).unwrap(),
        Some(ops),
    )
    .unwrap()
}
fn replace(saved: &Vec<u8>, index: usize, bytes: Vec<u8>) -> Vec<u8> {
    let plan = Package::open(saved)
        .unwrap()
        .replacement_plan(saved, &BTreeMap::from([(index, bytes)]))
        .unwrap();
    let mut output = Vec::new();
    plan.write(saved, &mut output).unwrap();
    output
}
fn unknown_field(saved: &Vec<u8>, id: u64) -> Vec<u8> {
    let package = Package::open(saved).unwrap();
    let entries = lc_edit::read_entries(&package, saved).unwrap();
    for (&entry, raw) in &entries {
        let archives = iwa::decode_archives(raw).unwrap();
        if let Some(index) = archives.iter().position(|a| a.identifier == Some(id)) {
            let mut payload = archives[index].payloads[0].to_vec();
            iwa::put_varint(12345 << 3, &mut payload);
            iwa::put_varint(42, &mut payload);
            let raw = iwa::replace_payloads(raw, &BTreeMap::from([((index, 0), payload)])).unwrap();
            return replace(saved, entry, iwa::encode_chunks(&raw).unwrap());
        }
    }
    panic!("authored target missing");
}

#[test]
fn structural_logs_reject_unknown_mutations_and_wrong_intent() {
    let original = lc_fixtures::text::build().unwrap();
    let ops = [text()];
    let (saved, paths) = save(&original, &ops);
    assert!(check(&original, &saved, &ops).passed());
    for id in [101, 20, paths[0].id] {
        let report = check(&original, &unknown_field(&saved, id), &ops);
        assert!(report.l1);
        assert_eq!(report.l2, Some(false));
        assert!(!report.passed());
    }
    let mut wrong = text();
    if let EditOp::AddTextBox { text, .. } = &mut wrong {
        text.push('!');
    }
    let report = check(&original, &saved, &[wrong]);
    assert_eq!(report.l2, Some(false));
    assert_eq!(report.l3, Some(false));
    assert!(!check(&original, &saved, &[EditOp::Delete { id: 101 }]).passed());
}

#[test]
fn structural_verification_requires_exact_appended_entries_and_zip_metadata() {
    let original = lc_fixtures::media::build().unwrap();
    let ops = [EditOp::AddImage {
        sheet: 10,
        x: 1.,
        y: 2.,
        w: 3.,
        h: 4.,
        source: ImageSource::Bytes(lc_fixtures::media::png()),
    }];
    let (saved, _) = save(&original, &ops);
    let package = Package::open(&saved).unwrap();
    assert!(check(&original, &saved, &ops).passed());
    let appended = package.entries.len() - 1;
    let report = check(
        &original,
        &replace(&saved, appended, b"unexpected media".to_vec()),
        &ops,
    );
    assert!(!report.l1);
    assert_eq!(report.l3, Some(false));
    let plan = package
        .replacement_append_plan(
            &saved,
            &BTreeMap::new(),
            &[StoredEntry {
                name: "Data/extra.png".into(),
                bytes: lc_fixtures::media::png(),
            }],
        )
        .unwrap();
    let mut extra = Vec::new();
    plan.write(&saved, &mut extra).unwrap();
    assert!(!check(&original, &extra, &ops).l1);
    let mut timestamps = saved.clone();
    timestamps[package.entries[appended].local_header_offset as usize + 10] ^= 1;
    let central = saved
        .windows(4)
        .enumerate()
        .filter(|(_, b)| *b == b"PK\x01\x02")
        .map(|(i, _)| i)
        .next_back()
        .unwrap();
    timestamps[central + 12] ^= 1;
    assert!(!check(&original, &timestamps, &ops).l1);
}

#[test]
fn mixed_created_object_changes_and_deletion_keep_independent_intent() {
    let original = lc_fixtures::text::build().unwrap();
    let (_, paths) = save(&original, &[text()]);
    let id = paths[0].id;
    let ops = [
        text(),
        EditOp::Move {
            id,
            dx: 0.1,
            dy: -0.2,
        },
        EditOp::Resize {
            id,
            w: 210.,
            h: 140.,
        },
        EditOp::SetText {
            id,
            text: "바뀐 글 😀\n".into(),
            collapse_runs: true,
        },
        EditOp::SetLocked { id, locked: true },
    ];
    let (saved, _) = save(&original, &ops);
    assert!(check(&original, &saved, &ops).passed());
    let ops = [
        text(),
        EditOp::Move {
            id,
            dx: 0.1,
            dy: -0.2,
        },
        EditOp::SetText {
            id,
            text: "남는 저장소".into(),
            collapse_runs: true,
        },
        EditOp::Delete { id },
    ];
    let (saved, _) = save(&original, &ops);
    assert!(check(&original, &saved, &ops).passed());
    let ops = [
        EditOp::SetText {
            id: 101,
            text: "삭제 뒤에도 저장소 보존".into(),
            collapse_runs: true,
        },
        EditOp::Delete { id: 101 },
    ];
    let (saved, _) = save(&original, &ops);
    assert!(check(&original, &saved, &ops).passed());
}

#[test]
fn structural_batches_allow_storage_target_and_table_edits_before_deletion() {
    let original = lc_fixtures::text::build().unwrap();
    let (added, paths) = save(&original, &[text()]);
    let entries = lc_edit::read_entries(&Package::open(&added).unwrap(), &added).unwrap();
    let model = lc_model::Document::from_graph(&lc_edit::graph(&entries).unwrap()).unwrap();
    let id = paths[0].id;
    let storage = model.text_owners[&id];
    for deleted in [false, true] {
        let mut ops = vec![
            text(),
            EditOp::SetText {
                id: storage,
                text: "저장소를 직접 고침 😀".into(),
                collapse_runs: true,
            },
        ];
        if deleted {
            ops.push(EditOp::Delete { id });
        }
        let (saved, _) = save(&original, &ops);
        assert!(check(&original, &saved, &ops).passed());
    }
    let original = lc_fixtures::table::build().unwrap();
    for edit in [
        EditOp::SetCell {
            table: 101,
            row: 1,
            col: 0,
            value: serde_json::json!("바뀐 셀"),
        },
        EditOp::SetCellControl {
            table: 101,
            row: 2,
            col: 1,
            value: serde_json::json!(4),
        },
    ] {
        let ops = [edit, EditOp::Delete { id: 101 }];
        let (saved, _) = save(&original, &ops);
        assert!(check(&original, &saved, &ops).passed());
    }
}

#[test]
fn structural_list_writes_preserve_noncanonical_wrappers_and_interleaved_unknowns() {
    let original = lc_fixtures::text::build().unwrap();
    let package = Package::open(&original).unwrap();
    let raw = iwa::decode_chunks(&package.entries[0].read(&original).unwrap()).unwrap();
    let archives = iwa::decode_archives(&raw).unwrap();
    let index = archives
        .iter()
        .position(|archive| archive.identifier == Some(20))
        .unwrap();
    let message = lc_wire::decode(archives[index].payloads[0]).unwrap();
    let mut payload = Vec::new();
    for field in message.fields() {
        let bytes = field.original_bytes();
        if field.number() == lc_schema::sheet_root::DRAWABLES.number {
            assert!(bytes[0] < 128);
            payload.extend([bytes[0] | 0x80, 0]);
            payload.extend_from_slice(&bytes[1..]);
            iwa::put_varint(12345 << 3, &mut payload);
            iwa::put_varint(42, &mut payload);
        } else {
            payload.extend_from_slice(bytes);
        }
    }
    let raw = iwa::replace_payloads(&raw, &BTreeMap::from([((index, 0), payload)])).unwrap();
    let original = replace(&original, 0, iwa::encode_chunks(&raw).unwrap());
    for ops in [vec![text()], vec![EditOp::Delete { id: 101 }]] {
        let (saved, _) = save(&original, &ops);
        let report = check(&original, &saved, &ops);
        assert!(report.passed(), "{report:?}");
    }
}
