#![allow(clippy::unwrap_used)]
use lc_container::Package;
use lc_edit::{EditOp, ImageSource};
use lc_fixtures::legacy::{Encoding, package_xml_entries};
use lc_legacy::read::Legacy;

const TEXT: &str = "& < > \" ' 한글😀\r\n두 번째\t줄";
fn source() -> Vec<u8> {
    lc_fixtures::legacy::build().unwrap()
}
fn open(bytes: &[u8]) -> Legacy {
    let bytes = bytes.to_vec();
    let p = Package::open(&bytes).unwrap();
    lc_legacy::read::open(&bytes, &p).unwrap()
}
fn roundtrip(bytes: &[u8], ops: &[EditOp]) -> Vec<u8> {
    let bytes = bytes.to_vec();
    let p = Package::open(&bytes).unwrap();
    let plan = lc_edit::plan(&bytes, &p, ops).unwrap();
    let mut saved = vec![];
    plan.save.write(&bytes, &mut saved).unwrap();
    let q = Package::open(&saved).unwrap();
    let report = lc_edit::verify::verify(&bytes, &p, &saved, &q, Some(ops)).unwrap();
    assert!(report.l1, "L1 {report:?}");
    assert_eq!(report.l2, Some(true), "{report:?}");
    assert_eq!(report.l3, Some(true), "{report:?}");
    saved
}
fn operations(l: &Legacy) -> Vec<EditOp> {
    let d = &l.document;
    let id = *d.sheets[0]
        .drawables
        .iter()
        .find(|id| d.text_owners.contains_key(id))
        .unwrap();
    let table = *d.tables.keys().next().unwrap();
    let sheet = d.sheets[0].id;
    vec![
        EditOp::Move {
            id,
            dx: -20000.,
            dy: 15000.,
        },
        EditOp::Resize {
            id,
            w: 210.,
            h: 95.,
        },
        EditOp::SetText {
            id,
            text: TEXT.into(),
            collapse_runs: true,
        },
        EditOp::SetCell {
            table,
            row: 0,
            col: 0,
            value: serde_json::json!(TEXT),
        },
        EditOp::Delete { id },
        EditOp::AddTextBox {
            sheet,
            x: -20.,
            y: 15000.,
            w: 160.,
            h: 80.,
            text: TEXT.into(),
        },
        EditOp::AddImage {
            sheet,
            x: -30.,
            y: 10000.,
            w: 32.,
            h: 24.,
            source: ImageSource::Bytes(lc_fixtures::media::png()),
        },
    ]
}
#[test]
fn every_legacy_operation_preserves_l1_l2_and_semantic_intent() {
    let bytes = source();
    let l = open(&bytes);
    for op in operations(&l) {
        roundtrip(&bytes, &[op]);
    }
}
#[test]
fn sequential_ids_survive_token_insertions_and_deletions() {
    let bytes = source();
    let l = open(&bytes);
    let mut ops = operations(&l);
    let delete = ops.remove(4);
    ops.push(delete);
    // The table and second sheet IDs must still refer to the original tokens.
    let table = *l.document.tables.keys().next().unwrap();
    ops.push(EditOp::SetCell {
        table,
        row: 1,
        col: 1,
        value: serde_json::json!("마지막 &😀"),
    });
    let saved = roundtrip(&bytes, &ops);
    let out = open(&saved);
    assert_eq!(out.document.drawables.len(), l.document.drawables.len() + 1);
    assert!(
        out.document.tables.values().any(
            |t| t.cells[&(1, 1)].value == lc_model::table::CellValue::Text("마지막 &😀".into())
        )
    );
}
#[test]
fn zero_operations_are_byte_identical_for_all_encodings_and_preserve_preview() {
    let base = source();
    let xml = open(&base).index.bytes;
    for encoding in [Encoding::Stored, Encoding::Deflate, Encoding::Gzip] {
        let bytes = package_xml_entries(
            &xml,
            encoding,
            &[
                ("QuickLook/preview.png", b"opaque preview"),
                ("opaque", b"opaque unknown"),
            ],
        )
        .unwrap();
        assert_eq!(roundtrip(&bytes, &[]), bytes);
        let l = open(&bytes);
        let op = operations(&l).remove(2);
        let saved = roundtrip(&bytes, &[op]);
        let p = Package::open(&saved).unwrap();
        assert_eq!(
            p.find("QuickLook/preview.png")
                .unwrap()
                .read(&saved)
                .unwrap(),
            b"opaque preview"
        );
        assert_eq!(
            p.find("opaque").unwrap().read(&saved).unwrap(),
            b"opaque unknown"
        );
    }
}

#[test]
fn text_edit_matches_validated_raw_save_in_every_encoding() {
    let xml = String::from_utf8(open(&source()).index.bytes).unwrap();
    let edited_xml = xml.replacen(
        "<sf:p>한글 &amp; English 😀</sf:p>",
        &format!("<sf:p>{}</sf:p>", lc_legacy::splice::escape(TEXT).unwrap()),
        1,
    );
    for encoding in [Encoding::Stored, Encoding::Deflate, Encoding::Gzip] {
        let bytes = package_xml_entries(xml.as_bytes(), encoding, &[]).unwrap();
        let package = Package::open(&bytes).unwrap();
        let op = operations(&open(&bytes)).remove(2);
        let plan = lc_edit::plan(&bytes, &package, &[op]).unwrap();
        let raw = lc_legacy::write::save(&bytes, &package, edited_xml.as_bytes(), &[]).unwrap();
        assert_eq!(plan.save, raw);
    }
}

#[test]
fn saving_validates_edited_xml_and_original_gzip_with_appended_entries() {
    let xml = b"<document/>";
    let bytes = package_xml_entries(xml, Encoding::Gzip, &[]).unwrap();
    let package = Package::open(&bytes).unwrap();
    let appended = [lc_container::StoredEntry {
        name: "Data/appended.png".into(),
        bytes: lc_fixtures::media::png(),
    }];

    assert!(matches!(
        lc_legacy::write::save(&bytes, &package, b"<unclosed>", &appended),
        Err(lc_container::Error::Corrupt("XML 문법 오류"))
    ));

    let mut gzip = package.find("index.xml").unwrap().read(&bytes).unwrap();
    let crc_offset = gzip.len() - 8;
    gzip[crc_offset] ^= 1;
    let damaged = lc_fixtures::package(&[lc_fixtures::Item::stored("index.xml", &gzip)]).unwrap();
    let package = Package::open(&damaged).unwrap();
    assert!(matches!(
        lc_legacy::write::save(&damaged, &package, xml, &appended),
        Err(lc_container::Error::Corrupt("XML 압축 데이터 오류"))
    ));
}
#[test]
fn verifier_rejects_unrelated_xml_preview_metadata_and_resource_changes() {
    let base = source();
    let xml = open(&base).index.bytes;
    let bytes = package_xml_entries(
        &xml,
        Encoding::Deflate,
        &[("QuickLook/preview.png", b"original")],
    )
    .unwrap();
    let p = Package::open(&bytes).unwrap();
    let ops = vec![operations(&open(&bytes)).remove(2)];
    let saved = roundtrip(&bytes, &ops);
    let q = Package::open(&saved).unwrap();
    // An opaque attribute changed in addition to the authorized text operation.
    let changed = String::from_utf8(open(&saved).index.bytes)
        .unwrap()
        .replace("preserve &amp; do not interpret", "changed");
    let plan = lc_legacy::write::save(&saved, &q, changed.as_bytes(), &[]).unwrap();
    let mut bad = vec![];
    plan.write(&saved, &mut bad).unwrap();
    let b = Package::open(&bad).unwrap();
    let report = lc_edit::verify::verify(&bytes, &p, &bad, &b, Some(&ops)).unwrap();
    assert_eq!(report.l2, Some(false));
    assert!(!report.passed());
    let preview = q
        .entries
        .iter()
        .position(|e| e.name == "QuickLook/preview.png")
        .unwrap();
    let plan = q
        .replacement_plan(
            &saved,
            &std::collections::BTreeMap::from([(preview, b"changed".to_vec())]),
        )
        .unwrap();
    let mut bad = vec![];
    plan.write(&saved, &mut bad).unwrap();
    let b = Package::open(&bad).unwrap();
    assert!(
        !lc_edit::verify::verify(&bytes, &p, &bad, &b, Some(&ops))
            .unwrap()
            .l1
    );
    let mut bad = saved.clone();
    bad[q.entries[0].local_header_offset as usize + 10] ^= 1;
    let b = Package::open(&bad).unwrap();
    assert!(
        !lc_edit::verify::verify(&bytes, &p, &bad, &b, Some(&ops))
            .unwrap()
            .l1
    );
}
#[test]
fn rejects_group_children_locked_fields_invalid_values_and_unknown_ids() {
    let bytes = source();
    let l = open(&bytes);
    let p = Package::open(&bytes).unwrap();
    let child = l
        .document
        .drawables
        .values()
        .find(|d| d.observation.parent.is_some())
        .unwrap()
        .id;
    let id = l.document.sheets[0].drawables[0];
    for (op, code) in [
        (
            EditOp::Move {
                id: child,
                dx: 1.,
                dy: 1.,
            },
            "group-child",
        ),
        (
            EditOp::Move {
                id: u64::MAX,
                dx: 1.,
                dy: 1.,
            },
            "no-evidence",
        ),
        (EditOp::Resize { id, w: -1., h: 10. }, "out-of-domain"),
        (
            EditOp::SetText {
                id,
                text: "\0".into(),
                collapse_runs: true,
            },
            "corrupt",
        ),
    ] {
        assert_eq!(lc_edit::plan(&bytes, &p, &[op]).unwrap_err().code(), code);
    }
    let xml = String::from_utf8(l.index.bytes)
        .unwrap()
        .replace("한글 &amp; English 😀", "<future>field</future>");
    let bytes = package_xml_entries(xml.as_bytes(), Encoding::Deflate, &[]).unwrap();
    let l = open(&bytes);
    let p = Package::open(&bytes).unwrap();
    let id = l.document.sheets[0].drawables[0];
    assert_eq!(
        lc_edit::plan(
            &bytes,
            &p,
            &[EditOp::SetText {
                id,
                text: "new".into(),
                collapse_runs: true
            }]
        )
        .unwrap_err()
        .code(),
        "locked-content"
    );
}

#[test]
fn clone_ids_z_order_and_external_references_are_preserved_safely() {
    let xml = String::from_utf8(open(&source()).index.bytes)
        .unwrap()
        .replacen("<sf:shape>", "<sf:shape sfa:ID=\"object-1\">", 1)
        .replacen(
            "<sf:text-storage>",
            "<sf:text-storage sfa:ID=\"storage-1\">",
            1,
        )
        .replacen(
            "<ls:workspace>",
            "<ls:workspace><ls:z-order><sf:shape-ref sfa:IDREF=\"object-1\"/></ls:z-order>",
            1,
        );
    let bytes = package_xml_entries(xml.as_bytes(), Encoding::Deflate, &[]).unwrap();
    let l = open(&bytes);
    let sheet = l.document.sheets[0].id;
    let saved = roundtrip(
        &bytes,
        &[EditOp::AddTextBox {
            sheet,
            x: 1.,
            y: 2.,
            w: 30.,
            h: 40.,
            text: TEXT.into(),
        }],
    );
    let out = open(&saved);
    let mut ids = std::collections::BTreeSet::new();
    for n in 0..out.index.elements.len() {
        if let Some(id) = out.index.attr(n, lc_legacy::tags::ATTR_ID).unwrap() {
            assert!(ids.insert(id));
        }
    }
    let refs: Vec<_> = (0..out.index.elements.len())
        .filter(|n| out.index.elements[*n].name == "sf:shape-ref")
        .map(|n| {
            out.index
                .attr(n, lc_legacy::tags::ATTR_IDREF)
                .unwrap()
                .unwrap()
        })
        .collect();
    assert_eq!(refs.len(), 2);
    assert!(refs.iter().all(|id| ids.contains(id)));
    assert_ne!(refs[0], refs[1]);
    let id = l.document.sheets[0].drawables[0];
    let saved = roundtrip(&bytes, &[EditOp::Delete { id }]);
    assert!(
        !String::from_utf8(open(&saved).index.bytes)
            .unwrap()
            .contains("object-1")
    );
    let xml = xml.replace(
        "</ls:document>",
        "<lc:future sfa:IDREF=\"storage-1\"/></ls:document>",
    );
    let bytes = package_xml_entries(xml.as_bytes(), Encoding::Deflate, &[]).unwrap();
    let p = Package::open(&bytes).unwrap();
    assert_eq!(
        lc_edit::plan(&bytes, &p, &[EditOp::Delete { id }])
            .unwrap_err()
            .code(),
        "no-evidence"
    );
}

#[test]
fn empty_paragraph_and_mixed_styles_do_not_lose_unknown_inline_bytes() {
    let xml = String::from_utf8(open(&source()).index.bytes)
        .unwrap()
        .replace("<sf:p>한글 &amp; English 😀</sf:p>", "<sf:p/>");
    let bytes = package_xml_entries(xml.as_bytes(), Encoding::Stored, &[]).unwrap();
    let l = open(&bytes);
    roundtrip(
        &bytes,
        &[EditOp::SetText {
            id: l.document.sheets[0].drawables[0],
            text: TEXT.into(),
            collapse_runs: true,
        }],
    );
    let xml = xml.replace(
        "<sf:p/>",
        "<sf:p sf:style=\"a\">one</sf:p><sf:p sf:style=\"b\">two</sf:p>",
    );
    let bytes = package_xml_entries(xml.as_bytes(), Encoding::Deflate, &[]).unwrap();
    let l = open(&bytes);
    let p = Package::open(&bytes).unwrap();
    let id = l.document.sheets[0].drawables[0];
    assert_eq!(
        lc_edit::plan(
            &bytes,
            &p,
            &[EditOp::SetText {
                id,
                text: TEXT.into(),
                collapse_runs: false
            }]
        )
        .unwrap_err()
        .code(),
        "mixed-run"
    );
    roundtrip(
        &bytes,
        &[EditOp::SetText {
            id,
            text: TEXT.into(),
            collapse_runs: true,
        }],
    );
    let xml = xml.replace("one", "one<!-- opaque -->");
    let bytes = package_xml_entries(xml.as_bytes(), Encoding::Deflate, &[]).unwrap();
    let p = Package::open(&bytes).unwrap();
    assert_eq!(
        lc_edit::plan(
            &bytes,
            &p,
            &[EditOp::SetText {
                id,
                text: TEXT.into(),
                collapse_runs: true
            }]
        )
        .unwrap_err()
        .code(),
        "locked-content"
    );
}

#[test]
fn text_edit_keeps_external_references_and_refuses_to_remove_their_targets() {
    let original = String::from_utf8(open(&source()).index.bytes).unwrap();
    for (paragraphs, removes_target) in [
        (r#"<sf:p sfa:ID="ref-target">one</sf:p>"#, false),
        (
            r#"<sf:p>one</sf:p><sf:p sfa:ID="ref-target">two</sf:p>"#,
            true,
        ),
        (r#"<sf:p>one<sf:br sfa:ID="ref-target"/></sf:p>"#, true),
    ] {
        let xml = original
            .replace("<sf:p>한글 &amp; English 😀</sf:p>", paragraphs)
            .replace(
                "</ls:document>",
                r#"<lc:future sfa:IDREF="ref-target"/></ls:document>"#,
            );
        let bytes = package_xml_entries(xml.as_bytes(), Encoding::Stored, &[]).unwrap();
        let id = open(&bytes).document.sheets[0].drawables[0];
        let ops = [EditOp::SetText {
            id,
            text: TEXT.into(),
            collapse_runs: true,
        }];
        if removes_target {
            let package = Package::open(&bytes).unwrap();
            assert_eq!(
                lc_edit::plan(&bytes, &package, &ops).unwrap_err().code(),
                "no-evidence"
            );
        } else {
            let saved = roundtrip(&bytes, &ops);
            let xml = String::from_utf8(open(&saved).index.bytes).unwrap();
            assert!(xml.contains(r#"sfa:ID="ref-target""#));
            assert!(xml.contains(r#"sfa:IDREF="ref-target""#));
        }
    }
}

#[test]
fn added_objects_can_be_edited_and_deleted_in_the_same_transaction() {
    let bytes = source();
    let l = open(&bytes);
    let sheet = l.document.sheets[0].id;
    let created = l.index.elements.len() as u64 + 1;
    let add = EditOp::AddTextBox {
        sheet,
        x: 1.,
        y: 2.,
        w: 30.,
        h: 40.,
        text: "initial".into(),
    };
    roundtrip(
        &bytes,
        &[
            add.clone(),
            EditOp::Move {
                id: created,
                dx: 5.,
                dy: -5.,
            },
            EditOp::SetText {
                id: created,
                text: TEXT.into(),
                collapse_runs: true,
            },
        ],
    );
    let saved = roundtrip(&bytes, &[add, EditOp::Delete { id: created }]);
    assert_eq!(
        open(&saved).document.drawables.len(),
        l.document.drawables.len()
    );
}

#[test]
fn blank_cell_preserves_opaque_attributes_and_creation_uses_another_sheet_exemplar() {
    let xml = String::from_utf8(open(&source()).index.bytes)
        .unwrap()
        .replace(
            "<sf:t sf:ct=\"257\">",
            "<sf:g sf:ct=\"1\" lc:future=\"opaque\"/><sf:t sf:ct=\"256\">",
        );
    let bytes = package_xml_entries(xml.as_bytes(), Encoding::Deflate, &[]).unwrap();
    let l = open(&bytes);
    let table = *l.document.tables.keys().next().unwrap();
    let saved = roundtrip(
        &bytes,
        &[EditOp::SetCell {
            table,
            row: 0,
            col: 1,
            value: serde_json::json!(TEXT),
        }],
    );
    assert!(
        String::from_utf8(open(&saved).index.bytes)
            .unwrap()
            .contains("lc:future=\"opaque\"")
    );
    let sheet = l.document.sheets[1].id;
    roundtrip(
        &bytes,
        &[
            EditOp::AddTextBox {
                sheet,
                x: 5.,
                y: 6.,
                w: 70.,
                h: 80.,
                text: TEXT.into(),
            },
            EditOp::AddImage {
                sheet,
                x: 1.,
                y: 2.,
                w: 30.,
                h: 40.,
                source: ImageSource::Bytes(lc_fixtures::media::png()),
            },
        ],
    );
}

#[test]
fn preloaded_plan_matches_the_normal_path_and_rejects_a_stale_snapshot() {
    let bytes = source();
    let p = Package::open(&bytes).unwrap();
    let l = open(&bytes);
    let op = operations(&l).remove(2);
    let direct = lc_edit::plan(&bytes, &p, std::slice::from_ref(&op)).unwrap();
    let cached = lc_edit::legacy::plan_opened(&bytes, &p, l, std::slice::from_ref(&op)).unwrap();
    assert_eq!(direct.save, cached.save);
    let edited = roundtrip(&bytes, &[op]);
    let q = Package::open(&edited).unwrap();
    assert_eq!(
        lc_edit::legacy::plan_opened(&edited, &q, open(&bytes), &[])
            .unwrap_err()
            .code(),
        "corrupt"
    );
}
