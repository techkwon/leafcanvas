#![allow(clippy::unwrap_used)]
use lc_container::{Package, iwa};
use lc_edit::{EditOp, graph, plan, read_entries, verify::verify};
use lc_model::{
    Document,
    table::{CellControl, CellValue},
};
use lc_schema as s;
use serde_json::json;
fn check(input: Vec<u8>, ops: &[EditOp]) -> (Document, Vec<u8>) {
    let p = Package::open(&input).unwrap();
    let edit = plan(&input, &p, ops).unwrap();
    let mut saved = Vec::new();
    edit.save.write(&input, &mut saved).unwrap();
    let out = Package::open(&saved).unwrap();
    let result = verify(&input, &p, &saved, &out, Some(ops)).unwrap();
    assert!(result.l1, "L1: {result:?}");
    assert_eq!(result.l2, Some(true), "{result:?}");
    assert_eq!(result.l3, Some(true), "{result:?}");
    let d = lc_model::document::load(&saved, &out).unwrap().unwrap();
    (d, saved)
}
#[test]
fn negative_and_large_coordinates_sequential_noop_and_unlock() {
    let input = lc_fixtures::geometry::build().unwrap();
    let ops = [
        EditOp::SetLocked {
            id: 100,
            locked: false,
        },
        EditOp::Move {
            id: 100,
            dx: -20_000.,
            dy: 50_000.,
        },
        EditOp::Move {
            id: 100,
            dx: 12.,
            dy: -12.,
        },
    ];
    let (d, _) = check(input, &ops);
    let g = d.drawables[&100].observation.geometry.unwrap();
    assert!(g.position[0] < -10_000.);
    assert!(g.position[1] > 10_000.);
    let input = lc_fixtures::text::build().unwrap();
    let p = Package::open(&input).unwrap();
    let edit = plan(
        &input,
        &p,
        &[EditOp::Move {
            id: 101,
            dx: 0.,
            dy: 0.,
        }],
    )
    .unwrap();
    assert!(edit.dirty_entries.is_empty());
    let mut saved = Vec::new();
    edit.save.write(&input, &mut saved).unwrap();
    assert_eq!(input, saved);
}
#[test]
fn resizing_scales_natural_geometry_and_every_curve_point() {
    let input = lc_fixtures::geometry::build().unwrap();
    let (d, _) = check(
        input,
        &[
            EditOp::SetLocked {
                id: 100,
                locked: false,
            },
            EditOp::Resize {
                id: 100,
                w: 240.,
                h: 240.,
            },
        ],
    );
    let shape = d.drawables[&100].shape.as_ref().unwrap();
    assert_eq!(shape.natural_size, [200., 180.]);
    assert!(
        matches!(&shape.path,lc_model::shape::Path::Bezier(commands) if matches!(commands[1],lc_model::shape::PathCommand::Line([200.,0.])))
    );
}
#[test]
fn image_resize_scales_mask_placement_path_and_preserves_media() {
    let input = lc_fixtures::media::build().unwrap();
    let original = Package::open(&input).unwrap();
    let entries = read_entries(&original, &input).unwrap();
    let g = graph(&entries).unwrap();
    let d = Document::from_graph(&g).unwrap();
    let old = d.drawables[&100].observation.geometry.unwrap();
    let (d, output) = check(
        input.clone(),
        &[EditOp::Resize {
            id: 100,
            w: old.size[0] * 2.,
            h: old.size[1] * 3.,
        }],
    );
    let mask = d.images[&100].mask.as_ref().unwrap();
    let geom = mask.geometry.unwrap();
    assert_eq!(geom.position, [10., 12.]);
    assert_eq!(geom.size, [140., 150.]);
    assert_eq!(mask.shape.natural_size, [140., 150.]);
    let out = Package::open(&output).unwrap();
    for (a, b) in original
        .entries
        .iter()
        .zip(&out.entries)
        .filter(|(a, _)| !a.name.ends_with(".iwa"))
    {
        assert_eq!(a.read(&input).unwrap(), b.read(&output).unwrap());
    }
}
#[test]
fn text_handles_korean_emoji_empty_multiline_and_collapse_first_style() {
    for text in ["한글 😀\n둘째\n", "", "😀😀", "< & > \""] {
        let input = lc_fixtures::text::build().unwrap();
        let (d, _) = check(
            input,
            &[EditOp::SetText {
                id: 101,
                text: text.into(),
                collapse_runs: false,
            }],
        );
        assert_eq!(d.texts[&501].text, text);
    }
    let input = lc_fixtures::text::build().unwrap();
    let p = Package::open(&input).unwrap();
    let old = lc_model::document::load(&input, &p).unwrap().unwrap();
    let first = old.texts[&502].paragraphs[0].runs[0].style.clone();
    let (d, _) = check(
        input,
        &[EditOp::SetText {
            id: 102,
            text: "합침 😀\n둘째".into(),
            collapse_runs: true,
        }],
    );
    assert_eq!(d.texts[&502].paragraphs[0].runs[0].style, first);
    assert_eq!(
        d.texts[&502].editability,
        lc_model::text::Editability::SingleRun
    );
}
#[test]
fn text_multichunk_unknown_fields_stay_intact() {
    let source = lc_fixtures::text::streams().unwrap();
    let archives = iwa::decode_archives(&source).unwrap();
    let ri = archives
        .iter()
        .position(|a| a.identifier == Some(501))
        .unwrap();
    let payload = archives[ri].payloads[0];
    let mut modified = payload.to_vec();
    lc_fixtures::table::b(
        s::text_storage::CHUNKS.number,
        "추가".as_bytes(),
        &mut modified,
    );
    let raw = iwa::replace_payloads(
        &source,
        &std::collections::BTreeMap::from([((ri, 0), modified)]),
    )
    .unwrap();
    let compressed = iwa::encode_chunks(&raw).unwrap();
    let input =
        lc_fixtures::package(&[lc_fixtures::Item::stored("Index/Document.iwa", &compressed)])
            .unwrap();
    let (d, _) = check(
        input,
        &[EditOp::SetText {
            id: 101,
            text: "하나".into(),
            collapse_runs: false,
        }],
    );
    assert_eq!(d.texts[&501].text, "하나");
}
#[test]
fn cells_text_empty_existing_slot_and_control_domains() {
    let input = lc_fixtures::table::build().unwrap();
    let ops = [
        EditOp::SetCell {
            table: 101,
            row: 1,
            col: 0,
            value: json!("새 글 😀\n둘째"),
        },
        EditOp::SetCell {
            table: 101,
            row: 3,
            col: 1,
            value: json!(""),
        },
        EditOp::SetCellControl {
            table: 101,
            row: 2,
            col: 0,
            value: json!(false),
        },
        EditOp::SetCellControl {
            table: 101,
            row: 2,
            col: 1,
            value: json!(5),
        },
        EditOp::SetCellControl {
            table: 101,
            row: 2,
            col: 2,
            value: json!("셋째"),
        },
    ];
    let (d, _) = check(input, &ops);
    let t = &d.tables[&101];
    assert_eq!(
        t.cell(1, 0).unwrap().value,
        CellValue::Text("새 글 😀\n둘째".into())
    );
    assert_eq!(t.cell(3, 1).unwrap().value, CellValue::Text(String::new()));
    assert_eq!(
        t.cell(2, 0).unwrap().control,
        Some(CellControl::Checkbox { checked: false })
    );
    assert_eq!(
        t.cell(2, 1).unwrap().control,
        Some(CellControl::Rating { value: 5 })
    );
    assert_eq!(
        t.cell(2, 2).unwrap().control,
        Some(CellControl::Popup {
            option_count: 3,
            selected: Some(2)
        })
    );
    let (d, _) = check(
        lc_fixtures::table::build().unwrap(),
        &[EditOp::SetCellControl {
            table: 101,
            row: 2,
            col: 2,
            value: json!(0),
        }],
    );
    assert_eq!(
        d.tables[&101].cell(2, 2).unwrap().control,
        Some(CellControl::Popup {
            option_count: 3,
            selected: Some(0)
        })
    );
}
fn refused(input: Vec<u8>, op: EditOp, code: &str) {
    let p = Package::open(&input).unwrap();
    let e = plan(&input, &p, &[op]).unwrap_err();
    assert_eq!(e.code(), code);
}
#[test]
fn every_required_refusal_and_transaction_validation() {
    refused(
        lc_fixtures::geometry::build().unwrap(),
        EditOp::Move {
            id: 100,
            dx: 1.,
            dy: 0.,
        },
        "locked",
    );
    refused(
        lc_fixtures::geometry::build().unwrap(),
        EditOp::SetLocked {
            id: 103,
            locked: false,
        },
        "group-child",
    );
    refused(
        lc_fixtures::text::build().unwrap(),
        EditOp::SetText {
            id: 103,
            text: "x".into(),
            collapse_runs: true,
        },
        "locked-content",
    );
    refused(
        lc_fixtures::text::build().unwrap(),
        EditOp::SetText {
            id: 102,
            text: "x".into(),
            collapse_runs: false,
        },
        "mixed-run",
    );
    refused(
        lc_fixtures::table::build().unwrap(),
        EditOp::SetCell {
            table: 101,
            row: 1,
            col: 3,
            value: json!("x"),
        },
        "formula-cell",
    );
    refused(
        lc_fixtures::table::build().unwrap(),
        EditOp::SetCellControl {
            table: 101,
            row: 2,
            col: 1,
            value: json!(6),
        },
        "out-of-domain",
    );
    refused(
        lc_fixtures::table::build().unwrap(),
        EditOp::SetCellControl {
            table: 101,
            row: 2,
            col: 2,
            value: json!("없음"),
        },
        "out-of-domain",
    );
    refused(
        lc_fixtures::table::build().unwrap(),
        EditOp::SetCell {
            table: 101,
            row: 1,
            col: 0,
            value: json!(42),
        },
        "no-evidence",
    );
    refused(
        lc_fixtures::text::build().unwrap(),
        EditOp::Move {
            id: 999,
            dx: 0.,
            dy: 0.,
        },
        "no-evidence",
    );
    refused(
        lc_fixtures::text::build().unwrap(),
        EditOp::Move {
            id: 101,
            dx: f64::INFINITY,
            dy: 0.,
        },
        "out-of-domain",
    );
    refused(
        lc_fixtures::text::build().unwrap(),
        EditOp::Resize {
            id: 101,
            w: -1.,
            h: 0.,
        },
        "out-of-domain",
    );
}
#[test]
fn serde_tag_is_strict_and_roundtrips_fixed_schema() {
    let op: EditOp = serde_json::from_str(r#"{"op":"SetText","id":101,"text":"한글"}"#).unwrap();
    assert!(matches!(
        op,
        EditOp::SetText {
            collapse_runs: false,
            ..
        }
    ));
    assert!(
        serde_json::from_str::<EditOp>(r#"{"op":"Move","id":101,"dx":0,"dy":0,"extra":1}"#)
            .is_err()
    );
    let text = serde_json::to_string(&op).unwrap();
    assert!(serde_json::from_str::<EditOp>(&text).is_ok());
}
#[test]
fn all_four_paths_resize_with_dimensionless_arrow_ratio_preserved() {
    let streams = lc_fixtures::geometry::streams().unwrap();
    let source = iwa::decode_archives(&streams).unwrap();
    let mut authored = Vec::new();
    for a in &source {
        let id = a.identifier.unwrap();
        if ![1, 10, 100, 101, 102, 103, 500].contains(&id) {
            continue;
        }
        let mut body = a.payloads[0].to_vec();
        if id == 10 {
            body.clear();
            for id in 100..=103 {
                lc_fixtures::table::reference(s::sheet_root::DRAWABLES.number, id, &mut body);
            }
        }
        if (100..=103).contains(&id) {
            let mut m = lc_wire::decode(&body).unwrap();
            m.set(
                &[
                    s::shape_outer::STYLED.number,
                    s::styled_shape::BASE.number,
                    s::drawing_base::LOCKED.number,
                ],
                lc_wire::path::Replacement::Varint(0),
            )
            .unwrap();
            m.set(
                &[
                    s::shape_outer::STYLED.number,
                    s::styled_shape::BASE.number,
                    s::drawing_ownership::PARENT.number,
                    s::reference::ID.number,
                ],
                lc_wire::path::Replacement::Varint(10),
            )
            .unwrap();
            body = m.encode();
        }
        authored.extend(lc_fixtures::archive(id, a.messages[0].type_id, &body).unwrap());
    }
    let input = from_stream(&authored);
    let ops: Vec<_> = (100..=103)
        .map(|id| EditOp::Resize {
            id,
            w: 240.,
            h: 240.,
        })
        .collect();
    let (d, _) = check(input, &ops);
    for id in 100..=103 {
        assert_eq!(
            d.drawables[&id].shape.as_ref().unwrap().natural_size,
            [200., 180.]
        );
    }
    assert!(
        matches!(&d.drawables[&101].shape.as_ref().unwrap().path,lc_model::shape::Path::RoundedRect{radius} if *radius==20.)
    );
    assert!(
        matches!(&d.drawables[&102].shape.as_ref().unwrap().path,lc_model::shape::Path::Callout{tail_position,tail_size,corner_radius,..} if *tail_position==[100.,270.] && *tail_size==24. && *corner_radius==16.)
    );
    assert!(
        matches!(&d.drawables[&103].shape.as_ref().unwrap().path,lc_model::shape::Path::Arrow{point} if point[0]==130. && point[1]==f64::from(0.34f32))
    );
}
fn from_stream(raw: &[u8]) -> Vec<u8> {
    let compressed = iwa::encode_chunks(raw).unwrap();
    lc_fixtures::package(&[lc_fixtures::Item::stored("Index/Document.iwa", &compressed)]).unwrap()
}
#[test]
fn merge_shared_text_and_shared_tile_are_refused() {
    let mut raw = lc_fixtures::text::streams().unwrap();
    let a = iwa::decode_archives(&raw).unwrap();
    let shape = a
        .iter()
        .find(|a| a.identifier == Some(101))
        .unwrap()
        .payloads[0]
        .to_vec();
    raw.extend(lc_fixtures::archive(101, s::shape_item::TYPE_ID, &shape).unwrap());
    refused(
        from_stream(&raw),
        EditOp::Move {
            id: 101,
            dx: 1.,
            dy: 1.,
        },
        "merge-archive",
    );
    let raw = lc_fixtures::text::streams().unwrap();
    let a = iwa::decode_archives(&raw).unwrap();
    let i = a.iter().position(|a| a.identifier == Some(102)).unwrap();
    let mut m = lc_wire::decode(a[i].payloads[0]).unwrap();
    m.set(
        &[s::text_shape::STORAGE.number, s::reference::ID.number],
        lc_wire::path::Replacement::Varint(501),
    )
    .unwrap();
    let raw = iwa::replace_payloads(
        &raw,
        &std::collections::BTreeMap::from([((i, 0), m.encode())]),
    )
    .unwrap();
    refused(
        from_stream(&raw),
        EditOp::SetText {
            id: 101,
            text: "shared".into(),
            collapse_runs: false,
        },
        "no-evidence",
    );
    let mut raw = lc_fixtures::table::streams().unwrap();
    let models = iwa::decode_archives(&raw).unwrap();
    let body = models
        .iter()
        .find(|a| a.identifier == Some(501))
        .unwrap()
        .payloads[0]
        .to_vec();
    raw.extend(lc_fixtures::archive(502, s::table_model::TYPE_ID, &body).unwrap());
    refused(
        from_stream(&raw),
        EditOp::SetCell {
            table: 101,
            row: 1,
            col: 0,
            value: json!("x"),
        },
        "no-evidence",
    );
}
#[test]
fn unchanged_text_cells_and_controls_are_byte_identical() {
    let input = lc_fixtures::text::build().unwrap();
    let (_, saved) = check(
        input.clone(),
        &[EditOp::SetText {
            id: 101,
            text: "한글 Latin 😀\n둘째 줄".into(),
            collapse_runs: false,
        }],
    );
    assert_eq!(input, saved);
    let input = lc_fixtures::table::build().unwrap();
    let (_, saved) = check(
        input.clone(),
        &[
            EditOp::SetCell {
                table: 101,
                row: 1,
                col: 0,
                value: json!("한글 😀"),
            },
            EditOp::SetCellControl {
                table: 101,
                row: 2,
                col: 1,
                value: json!(4),
            },
        ],
    );
    assert_eq!(input, saved);
}
#[test]
fn text_lists_keep_noncanonical_untouched_entry_wrappers() {
    let raw = lc_fixtures::table::streams().unwrap();
    let a = iwa::decode_archives(&raw).unwrap();
    let i = a.iter().position(|a| a.identifier == Some(604)).unwrap();
    let body = a[i].payloads[0];
    let m = lc_wire::decode(body).unwrap();
    let mut altered = Vec::new();
    for field in m.fields() {
        let b = field.original_bytes();
        if field.number() == s::table_list::ENTRIES.number {
            altered.extend([0x9a, 0]);
            altered.extend(&b[1..]);
        } else {
            altered.extend(b);
        }
    }
    let raw = iwa::replace_payloads(&raw, &std::collections::BTreeMap::from([((i, 0), altered)]))
        .unwrap();
    check(
        from_stream(&raw),
        &[EditOp::SetCell {
            table: 101,
            row: 1,
            col: 0,
            value: json!("changed"),
        }],
    );
}
#[test]
fn merged_image_mask_alias_is_not_ignored() {
    let mut raw = lc_fixtures::media::streams().unwrap();
    let a = iwa::decode_archives(&raw).unwrap();
    let source = a
        .iter()
        .find(|a| a.identifier == Some(100))
        .unwrap()
        .payloads[0]
        .to_vec();
    // 101 already exists; this second record makes it noneditable. Its mask
    // reference must still prevent resizing 100's shared mask.
    raw.extend(lc_fixtures::archive(101, s::image_item::TYPE_ID, &source).unwrap());
    refused(
        from_stream(&raw),
        EditOp::Resize {
            id: 100,
            w: 200.,
            h: 180.,
        },
        "no-evidence",
    );
}
#[test]
fn popup_blank_releases_previous_string_reference() {
    let raw = lc_fixtures::table::streams().unwrap();
    let a = iwa::decode_archives(&raw).unwrap();
    let si = a.iter().position(|a| a.identifier == Some(604)).unwrap();
    let pi = a.iter().position(|a| a.identifier == Some(607)).unwrap();
    let m = lc_wire::decode(a[si].payloads[0]).unwrap();
    let mut strings = Vec::new();
    for f in m.fields() {
        if f.number() == s::table_list::ENTRIES.number {
            let lc_wire::Value::Bytes(b) = f.value().unwrap() else {
                unreachable!()
            };
            let mut b = b.to_vec();
            lc_fixtures::table::n(s::table_list_entry::REFERENCES.number, 1, &mut b);
            lc_fixtures::table::b(s::table_list::ENTRIES.number, &b, &mut strings);
        } else {
            strings.extend(f.original_bytes());
        }
    }
    let mut popup = a[pi].payloads[0].to_vec();
    let mut blank = Vec::new();
    lc_fixtures::table::n(
        s::table_popup_item::KIND.number,
        s::table_constants::POPUP_BLANK_KIND,
        &mut blank,
    );
    lc_fixtures::table::b(s::table_popup::ITEMS.number, &blank, &mut popup);
    let raw = iwa::replace_payloads(
        &raw,
        &std::collections::BTreeMap::from([((si, 0), strings), ((pi, 0), popup)]),
    )
    .unwrap();
    let (d, saved) = check(
        from_stream(&raw),
        &[EditOp::SetCellControl {
            table: 101,
            row: 2,
            col: 2,
            value: json!(null),
        }],
    );
    assert_eq!(d.tables[&101].cell(2, 2).unwrap().value, CellValue::Empty);
    assert_eq!(
        d.tables[&101].cell(2, 2).unwrap().control,
        Some(CellControl::Popup {
            option_count: 4,
            selected: Some(3)
        })
    );
    let p = Package::open(&saved).unwrap();
    let entries = read_entries(&p, &saved).unwrap();
    let g = graph(&entries).unwrap();
    let ri = g.objects[&604].records[0];
    let m = lc_wire::decode(g.records[ri].parts[0].payload).unwrap();
    for f in m
        .fields()
        .iter()
        .filter(|f| f.number() == s::table_list::ENTRIES.number)
    {
        let e = f.descend().unwrap();
        if e.get(&[s::table_list_entry::KEY.number]).unwrap() == lc_wire::Value::Varint(5) {
            assert_eq!(
                e.get(&[s::table_list_entry::REFERENCES.number]).unwrap(),
                lc_wire::Value::Varint(0)
            );
        }
    }
}
#[test]
fn rich_cells_do_not_bypass_locked_content_or_discard_styles() {
    let raw = lc_fixtures::table::streams().unwrap();
    let a = iwa::decode_archives(&raw).unwrap();
    let ti = a.iter().position(|a| a.identifier == Some(603)).unwrap();
    let mut tile = a[ti].payloads[0].to_vec();
    // Own rich-string record would be required to read this cell; protect the
    // binary writer directly through the schema's rich flag in the tile.
    let row = lc_fixtures::table::row(1, &[lc_fixtures::table::cell(9, None, &[(4, 1)])]);
    tile.clear();
    lc_fixtures::table::b(s::table_tile::ROWS.number, &row, &mut tile);
    // Rich entry -> rich object -> storage, using only our own fixed fields.
    let mut richlist = Vec::new();
    lc_fixtures::table::n(
        s::table_list::KIND.number,
        s::table_constants::RICH_STRINGS_KIND,
        &mut richlist,
    );
    let mut entry = Vec::new();
    lc_fixtures::table::n(s::table_list_entry::KEY.number, 1, &mut entry);
    lc_fixtures::table::reference(s::table_list_entry::RICH.number, 801, &mut entry);
    lc_fixtures::table::b(s::table_list::ENTRIES.number, &entry, &mut richlist);
    let mi = a.iter().position(|a| a.identifier == Some(501)).unwrap();
    let mut model = lc_wire::decode(a[mi].payloads[0]).unwrap();
    let store = match model.get(&[s::table_model::STORE.number]).unwrap() {
        lc_wire::Value::Bytes(b) => b.to_vec(),
        _ => unreachable!(),
    };
    let mut store = store;
    lc_fixtures::table::reference(s::table_store::RICH_STRINGS.number, 800, &mut store);
    model
        .set(
            &[s::table_model::STORE.number],
            lc_wire::path::Replacement::Bytes(&store),
        )
        .unwrap();
    let mut raw = iwa::replace_payloads(
        &raw,
        &std::collections::BTreeMap::from([((ti, 0), tile), ((mi, 0), model.encode())]),
    )
    .unwrap();
    raw.extend(lc_fixtures::archive(800, s::table_list::TYPE_ID, &richlist).unwrap());
    let mut rich = Vec::new();
    lc_fixtures::table::reference(s::table_rich::STORAGE.number, 802, &mut rich);
    raw.extend(lc_fixtures::archive(801, s::table_rich::TYPE_ID, &rich).unwrap());
    let mut storage = Vec::new();
    lc_fixtures::table::b(s::text_storage::CHUNKS.number, b"rich", &mut storage);
    raw.extend(lc_fixtures::archive(802, s::text_storage::TYPE_ID, &storage).unwrap());
    refused(
        from_stream(&raw),
        EditOp::SetCell {
            table: 101,
            row: 1,
            col: 0,
            value: json!("plain"),
        },
        "locked-content",
    );
}
#[test]
fn text_metadata_with_unknown_meaning_stays_identical_when_empty() {
    let raw = lc_fixtures::text::streams().unwrap();
    let a = iwa::decode_archives(&raw).unwrap();
    let i = a.iter().position(|a| a.identifier == Some(501)).unwrap();
    let mut b = a[i].payloads[0].to_vec();
    lc_fixtures::table::n(s::text_storage::HAS_TEXT.number, 1, &mut b);
    lc_fixtures::table::n(s::text_storage::FLAGS.number, 77, &mut b);
    let raw =
        iwa::replace_payloads(&raw, &std::collections::BTreeMap::from([((i, 0), b)])).unwrap();
    let (_, saved) = check(
        from_stream(&raw),
        &[EditOp::SetText {
            id: 101,
            text: String::new(),
            collapse_runs: false,
        }],
    );
    let p = Package::open(&saved).unwrap();
    let entries = read_entries(&p, &saved).unwrap();
    let g = graph(&entries).unwrap();
    let ri = g.objects[&501].records[0];
    let m = lc_wire::decode(g.records[ri].parts[0].payload).unwrap();
    assert_eq!(
        m.get(&[s::text_storage::HAS_TEXT.number]).unwrap(),
        lc_wire::Value::Varint(1)
    );
    assert_eq!(
        m.get(&[s::text_storage::FLAGS.number]).unwrap(),
        lc_wire::Value::Varint(77)
    );
}
#[test]
fn arbitrary_payloads_and_truncated_packages_never_panic() {
    let mut seed = 71u64;
    for size in 0..512usize {
        let mut body = Vec::new();
        for _ in 0..size {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            body.push((seed >> 32) as u8);
        }
        let mut raw = lc_fixtures::text::streams().unwrap();
        raw.extend(lc_fixtures::archive(999, s::shape_item::TYPE_ID, &body).unwrap());
        let input = from_stream(&raw);
        let p = Package::open(&input).unwrap();
        let _ = plan(
            &input,
            &p,
            &[EditOp::Move {
                id: 999,
                dx: 1.,
                dy: 1.,
            }],
        );
        let truncated = input[..size.min(input.len())].to_vec();
        if let Ok(p) = Package::open(&truncated) {
            let _ = plan(&truncated, &p, &[]);
        }
    }
}
#[test]
fn aggregate_payload_budget_counts_aliases_before_model_expansion() {
    let bytes = vec![0u8; 512 * 1024];
    let mut g = lc_model::graph::Graph::default();
    g.records.push(lc_model::graph::Record {
        entry: 0,
        identifier: None,
        should_merge: false,
        raw_header: &[],
        parts: (0..129)
            .map(|_| lc_model::graph::Part {
                type_id: 0,
                base_message_index: None,
                payload: bytes.as_slice(),
            })
            .collect(),
    });
    assert_eq!(lc_edit::apply(&g, &[]).unwrap_err().code(), "limit");
}
#[test]
fn geometric_noops_preserve_absent_fields_and_noncanonical_ancestors() {
    let raw = lc_fixtures::text::streams().unwrap();
    let archives = iwa::decode_archives(&raw).unwrap();
    let index = archives
        .iter()
        .position(|a| a.identifier == Some(101))
        .unwrap();
    let body = archives[index].payloads[0];
    let original = lc_wire::decode(body).unwrap();
    let geometry = match original
        .get(&[
            s::shape_outer::STYLED.number,
            s::styled_shape::BASE.number,
            s::drawing_base::GEOMETRY.number,
        ])
        .unwrap()
    {
        lc_wire::Value::Bytes(b) => b,
        _ => unreachable!(),
    };
    let geometry = lc_wire::decode(geometry).unwrap();
    let mut replacement = Vec::new();
    for f in geometry.fields() {
        if f.number() == s::item_placement::POSITION.number {
            replacement.extend([0x8a, 0, 0x80, 0]);
        } else {
            replacement.extend(f.original_bytes());
        }
    }
    // A deliberately noncanonical zero-length position has absent x/y; the
    // common base also omits the optional false lock flag.
    let mut changed = original;
    changed
        .set(
            &[
                s::shape_outer::STYLED.number,
                s::styled_shape::BASE.number,
                s::drawing_base::GEOMETRY.number,
            ],
            lc_wire::path::Replacement::Bytes(&replacement),
        )
        .unwrap();
    let mut body = changed.encode();
    // Retain a noncanonical outer key as well, to detect ancestor normalization.
    assert_eq!(body[0], 0x0a);
    body.splice(0..1, [0x8a, 0]);
    let raw = iwa::replace_payloads(
        &raw,
        &std::collections::BTreeMap::from([((index, 0), body)]),
    )
    .unwrap();
    let input = from_stream(&raw);
    let (_, saved) = check(
        input.clone(),
        &[
            EditOp::Move {
                id: 101,
                dx: 0.,
                dy: 0.,
            },
            EditOp::Resize {
                id: 101,
                w: 300.,
                h: 110.,
            },
            EditOp::SetLocked {
                id: 101,
                locked: false,
            },
        ],
    );
    assert_eq!(input, saved);
    // No-op operations still honor the normal locking refusal.
    refused(
        lc_fixtures::geometry::build().unwrap(),
        EditOp::Move {
            id: 100,
            dx: 0.,
            dy: 0.,
        },
        "locked",
    );
}
#[test]
fn group_resize_is_refused_without_dependent_scaling_evidence() {
    let input = lc_fixtures::geometry::build().unwrap();
    let p = Package::open(&input).unwrap();
    let result = plan(
        &input,
        &p,
        &[
            EditOp::SetLocked {
                id: 200,
                locked: false,
            },
            EditOp::Resize {
                id: 200,
                w: 240.,
                h: 160.,
            },
        ],
    );
    assert_eq!(result.unwrap_err().code(), "no-evidence");
    // Moving the unlocked group as a whole remains supported.
    check(
        input,
        &[
            EditOp::SetLocked {
                id: 200,
                locked: false,
            },
            EditOp::Move {
                id: 200,
                dx: 12.,
                dy: -20.,
            },
            EditOp::SetLocked {
                id: 200,
                locked: true,
            },
        ],
    );
}
#[test]
fn resizing_an_image_refuses_a_locked_dependent_mask() {
    let raw = lc_fixtures::media::streams().unwrap();
    let a = iwa::decode_archives(&raw).unwrap();
    let i = a.iter().position(|a| a.identifier == Some(500)).unwrap();
    let body = a[i].payloads[0];
    let m = lc_wire::decode(body).unwrap();
    let mut base = match m.get(&[s::mask_source::BASE.number]).unwrap() {
        lc_wire::Value::Bytes(b) => b.to_vec(),
        _ => unreachable!(),
    };
    lc_fixtures::table::n(s::drawing_base::LOCKED.number, 1, &mut base);
    let mut m = m;
    m.set(
        &[s::mask_source::BASE.number],
        lc_wire::path::Replacement::Bytes(&base),
    )
    .unwrap();
    let raw = iwa::replace_payloads(
        &raw,
        &std::collections::BTreeMap::from([((i, 0), m.encode())]),
    )
    .unwrap();
    refused(
        from_stream(&raw),
        EditOp::Resize {
            id: 100,
            w: 200.,
            h: 180.,
        },
        "locked",
    );
}

#[test]
fn table_resize_scales_the_grid_through_outer_geometry() {
    let (document, _) = check(
        lc_fixtures::table::build().unwrap(),
        &[EditOp::Resize {
            id: 101,
            w: 720.,
            h: 260.,
        }],
    );
    let geometry = document.drawables[&101].observation.geometry.unwrap();
    let table = &document.tables[&101];
    assert_eq!(geometry.size, [720., 260.]);
    assert_eq!(
        geometry.size[0] / table.column_widths.iter().sum::<f64>(),
        2.
    );
    assert_eq!(geometry.size[1] / table.row_heights.iter().sum::<f64>(), 2.);
}
