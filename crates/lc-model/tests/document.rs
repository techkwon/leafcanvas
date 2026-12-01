#![allow(clippy::unwrap_used)]
use lc_container::iwa;
use lc_model::{Document, DrawableKind as K, graph::Graph};
#[test]
fn document_skeleton_and_order() {
    let raw = lc_fixtures::model::streams().unwrap();
    let mut graph = Graph::default();
    graph.insert_entry(7, &raw).unwrap();
    let d = Document::from_graph(&graph).unwrap();
    assert_eq!(d.sheets.iter().map(|s| s.id).collect::<Vec<_>>(), [20, 10]);
    assert_eq!(d.sheets[0].drawables, [101, 102, 103, 104, 105, 106, 107]);
    assert_eq!(d.drawables[&104].children, [101]);
    for k in [
        K::Shape,
        K::Image,
        K::Media,
        K::Group,
        K::Table,
        K::Chart,
        K::Unknown,
    ] {
        assert_eq!(d.count(k), 1);
    }
    assert_eq!(d.unknown_type_ids.get(&987654), Some(&1));
    assert_eq!(d.unsupported.len(), 4);
    assert!(
        d.unsupported
            .iter()
            .any(|u| u.object_id == 105 && u.reason == "unsupported-table")
    );
    assert!(
        d.unsupported
            .iter()
            .all(|u| u.sheet == Some(20) && u.bbox.is_none())
    );
    graph.verify_payload_roundtrips().unwrap();
    let original = iwa::decode_archives(&raw)
        .unwrap()
        .iter()
        .flat_map(|a| a.encode())
        .collect::<Vec<_>>();
    assert_eq!(original, raw);
}
#[test]
fn bad_sheet_and_group_are_local_errors_and_missing_target_is_listed() {
    let mut raw = lc_fixtures::model::streams().unwrap();
    // Replace the first sheet with a valid wire message containing a malformed reference.
    let archives = iwa::decode_archives(&raw).unwrap();
    let mut changed = Vec::new();
    for a in archives {
        if a.identifier == Some(20) {
            changed.extend(
                lc_fixtures::archive(20, lc_schema::sheet_root::TYPE_ID, &[18, 1, 255]).unwrap(),
            );
        } else {
            changed.extend(a.encode());
        }
    }
    raw = changed;
    let mut g = Graph::default();
    g.insert_entry(1, &raw).unwrap();
    let d = Document::from_graph(&g).unwrap();
    assert_eq!(d.sheets.len(), 1);
    assert!(
        d.unsupported
            .iter()
            .any(|u| u.object_id == 20 && u.reason == "parse-error")
    );
    g.verify_payload_roundtrips().unwrap();
}
#[test]
fn cyclic_groups_and_dangling_children_do_not_loop_or_discard_bytes() {
    let raw = lc_fixtures::model::streams().unwrap();
    let mut bytes = Vec::new();
    for a in iwa::decode_archives(&raw).unwrap() {
        if a.identifier == Some(104) {
            // Self reference and a missing child; both remain in original order.
            bytes.extend(
                lc_fixtures::archive(
                    104,
                    lc_schema::group_item::TYPE_ID,
                    &[18, 2, 8, 104, 18, 2, 8, 120],
                )
                .unwrap(),
            );
        } else {
            bytes.extend(a.encode());
        }
    }
    let mut g = Graph::default();
    g.insert_entry(1, &bytes).unwrap();
    let d = Document::from_graph(&g).unwrap();
    assert_eq!(d.drawables[&104].children, [104, 120]);
    assert!(
        d.unsupported
            .iter()
            .any(|u| u.object_id == 120 && u.reason == "parse-error")
    );
    assert!(!d.drawables[&120].editable);
    g.verify_payload_roundtrips().unwrap();
}
#[test]
fn ambiguous_root_is_rejected() {
    let mut bytes = lc_fixtures::model::streams().unwrap();
    bytes.extend(lc_fixtures::archive(9, lc_schema::document_root::TYPE_ID, &[]).unwrap());
    let mut g = Graph::default();
    g.insert_entry(1, &bytes).unwrap();
    assert!(Document::from_graph(&g).is_err());
}

#[test]
fn repeated_sheet_expansion_is_bounded() {
    let mut root = Vec::new();
    for _ in 0..129 {
        root.extend([10, 2, 8, 20]);
    }
    let mut sheet = Vec::new();
    for _ in 0..1024 {
        sheet.extend([18, 2, 8, 101]);
    }
    let mut raw = lc_fixtures::archive(1, lc_schema::document_root::TYPE_ID, &root).unwrap();
    raw.extend(lc_fixtures::archive(20, lc_schema::sheet_root::TYPE_ID, &sheet).unwrap());
    let mut g = Graph::default();
    g.insert_entry(1, &raw).unwrap();
    assert!(matches!(
        Document::from_graph(&g),
        Err(lc_container::Error::Limit)
    ));
}
#[test]
fn bad_group_is_noneditable_and_other_objects_survive() {
    let raw = lc_fixtures::model::streams().unwrap();
    let mut bytes = Vec::new();
    for a in iwa::decode_archives(&raw).unwrap() {
        if a.identifier == Some(104) {
            bytes.extend(
                lc_fixtures::archive(104, lc_schema::group_item::TYPE_ID, &[18, 1, 255]).unwrap(),
            );
        } else {
            bytes.extend(a.encode());
        }
    }
    let mut g = Graph::default();
    g.insert_entry(1, &bytes).unwrap();
    let d = Document::from_graph(&g).unwrap();
    assert!(!d.drawables[&104].editable);
    assert_eq!(d.count(K::Image), 1);
    assert!(
        d.unsupported
            .iter()
            .any(|u| u.object_id == 104 && u.reason == "parse-error")
    );
    g.verify_payload_roundtrips().unwrap();
}

#[test]
fn unsupported_cells_are_visible_and_make_table_noneditable() {
    use lc_fixtures::table;
    let raw = table::streams().unwrap();
    let mut tile = Vec::new();
    let row = table::row(0, &[table::cell(255, None, &[])]);
    table::b(lc_schema::table_tile::ROWS.number, &row, &mut tile);
    let mut changed = Vec::new();
    for archive in iwa::decode_archives(&raw).unwrap() {
        if archive.identifier == Some(603) {
            changed
                .extend(lc_fixtures::archive(603, lc_schema::table_tile::TYPE_ID, &tile).unwrap());
        } else {
            changed.extend(archive.encode());
        }
    }
    let mut graph = Graph::default();
    graph.insert_entry(0, &changed).unwrap();
    let document = Document::from_graph(&graph).unwrap();
    assert!(document.tables.contains_key(&101));
    assert!(!document.drawables[&101].editable);
    assert!(
        document
            .unsupported
            .iter()
            .any(|u| u.object_id == 101 && u.sheet == Some(20) && u.reason == "unsupported-cell")
    );
    graph.verify_payload_roundtrips().unwrap();
}

#[test]
fn arbitrary_cell_bytes_never_panic_or_change_graph_payloads() {
    use lc_fixtures::table;
    let raw = table::streams().unwrap();
    let archives = iwa::decode_archives(&raw).unwrap();
    let mut seed = 0x5eed_u64;
    for case in 0..512 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let mut bytes = vec![0; (seed as usize) % 192];
        for byte in &mut bytes {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            *byte = (seed >> 32) as u8;
        }
        if case % 2 == 0 && !bytes.is_empty() {
            bytes[0] = lc_schema::table_constants::CELL_VERSION as u8;
        }
        let mut tile = Vec::new();
        table::b(
            lc_schema::table_tile::ROWS.number,
            &table::row(1, &[bytes]),
            &mut tile,
        );
        let mut changed = Vec::new();
        for archive in &archives {
            if archive.identifier == Some(603) {
                changed.extend(
                    lc_fixtures::archive(603, lc_schema::table_tile::TYPE_ID, &tile).unwrap(),
                );
            } else {
                changed.extend(archive.encode());
            }
        }
        let mut graph = Graph::default();
        graph.insert_entry(0, &changed).unwrap();
        let _ = lc_model::table::read(&graph, 101);
        graph.verify_payload_roundtrips().unwrap();
    }
}

#[test]
fn aliased_empty_tables_share_a_bounded_document_materialization_budget() {
    use lc_fixtures::table;
    let mut root = Vec::new();
    table::reference(lc_schema::document_root::SHEETS.number, 20, &mut root);
    let mut raw = lc_fixtures::archive(1, lc_schema::document_root::TYPE_ID, &root).unwrap();
    let mut sheet = Vec::new();
    for id in 101..=112 {
        table::reference(lc_schema::sheet_root::DRAWABLES.number, id, &mut sheet);
        let mut item = Vec::new();
        table::reference(lc_schema::table_outer::MODEL.number, 501, &mut item);
        raw.extend(lc_fixtures::archive(id, lc_schema::table_item::TYPE_ID, &item).unwrap());
    }
    raw.extend(lc_fixtures::archive(20, lc_schema::sheet_root::TYPE_ID, &sheet).unwrap());
    let mut model = Vec::new();
    table::n(lc_schema::table_model::ROWS.number, 0, &mut model);
    table::n(lc_schema::table_model::COLUMNS.number, 100_000, &mut model);
    table::b(lc_schema::table_model::STORE.number, &[], &mut model);
    raw.extend(lc_fixtures::archive(501, lc_schema::table_model::TYPE_ID, &model).unwrap());
    let mut graph = Graph::default();
    graph.insert_entry(0, &raw).unwrap();
    let doc = Document::from_graph(&graph).unwrap();
    assert_eq!(doc.tables.len(), 9);
    assert_eq!(doc.count(K::Table), 12);
    for id in 110..=112 {
        assert!(!doc.drawables[&id].editable);
        assert!(
            doc.unsupported
                .iter()
                .any(|u| u.object_id == id && u.reason == "unsupported-table")
        );
    }
    graph.verify_payload_roundtrips().unwrap();
}
