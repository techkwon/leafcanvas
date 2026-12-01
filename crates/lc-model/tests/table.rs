#![allow(clippy::unwrap_used)]
use lc_model::{
    graph::Graph,
    table::{self, CellControl, CellValue},
};
use lc_schema as s;
fn read_with(id: u64, tid: u64, payload: &[u8]) -> lc_container::Result<table::Table> {
    let raw = lc_fixtures::table::streams().unwrap();
    let extra = lc_fixtures::archive(id, tid, payload).unwrap();
    let mut g = Graph::default();
    g.insert_entry(0, &extra).unwrap();
    g.insert_entry(1, &raw).unwrap();
    table::read(&g, 101)
}
fn decode_model(payload: &[u8]) -> lc_container::Result<table::Table> {
    read_with(501, s::table_model::TYPE_ID, payload)
}
#[test]
fn authored_cells_domains_sizes_merges_and_formula_results() {
    let raw = lc_fixtures::table::streams().unwrap();
    let mut g = Graph::default();
    g.insert_entry(0, &raw).unwrap();
    let t = table::read(&g, 101).unwrap();
    assert_eq!((t.rows, t.columns), (4, 4));
    assert_eq!(t.row_heights, [25., 35., 30., 40.]);
    assert_eq!(t.column_widths, [80., 100., 90., 90.]);
    assert_eq!(t.merges.len(), 1);
    assert_eq!(
        t.cell(1, 0).unwrap().value,
        CellValue::Text("한글 😀".into())
    );
    assert_eq!(t.cell(1, 2).unwrap().value, CellValue::Number(-12.5));
    assert_eq!(
        t.cell(1, 3).unwrap().value,
        CellValue::Formula {
            stored: Box::new(CellValue::Number(42.))
        }
    );
    assert_eq!(
        t.cell(2, 0).unwrap().control,
        Some(CellControl::Checkbox { checked: true })
    );
    assert_eq!(
        t.cell(2, 1).unwrap().control,
        Some(CellControl::Rating { value: 4 })
    );
    assert_eq!(
        t.cell(2, 2).unwrap().control,
        Some(CellControl::Popup {
            option_count: 3,
            selected: Some(1)
        })
    );
    g.verify_payload_roundtrips().unwrap();
}
#[test]
fn excessive_duplicate_and_wrong_wire_dimensions_fail() {
    let mut m = lc_fixtures::table::model();
    lc_fixtures::table::n(6, u64::MAX, &mut m);
    assert!(decode_model(&m).is_err());
    let mut m = Vec::new();
    lc_fixtures::table::n(6, 100001, &mut m);
    lc_fixtures::table::n(7, 100001, &mut m);
    assert!(decode_model(&m).is_err());
    let mut m = lc_fixtures::table::model();
    lc_fixtures::table::b(7, &[], &mut m);
    assert!(decode_model(&m).is_err());
}
fn tile_for(c: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    lc_fixtures::table::b(5, &lc_fixtures::table::row(1, &[c.to_vec()]), &mut out);
    out
}
#[test]
fn truncated_cells_invalid_numbers_booleans_strings_and_controls_fail() {
    for cell in [
        vec![5],
        lc_fixtures::table::cell(2, Some(f64::NAN), &[]),
        lc_fixtures::table::cell(6, Some(2.), &[]),
        lc_fixtures::table::cell(3, None, &[(3, 999)]),
        lc_fixtures::table::cell(2, Some(6.), &[(10, 2)]),
        lc_fixtures::table::cell(2, Some(2.5), &[(10, 2)]),
        lc_fixtures::table::cell(6, Some(1.), &[(10, 999)]),
    ] {
        assert!(read_with(603, s::table_tile::TYPE_ID, &tile_for(&cell)).is_err())
    }
}
#[test]
fn bad_row_offsets_and_duplicate_rows_fail() {
    let mut row = lc_fixtures::table::row(0, &[lc_fixtures::table::cell(0, None, &[])]);
    lc_fixtures::table::b(7, &[1], &mut row);
    let mut tile = Vec::new();
    lc_fixtures::table::b(5, &row, &mut tile);
    assert!(read_with(603, s::table_tile::TYPE_ID, &tile).is_err());
    let mut tile = tile_for(&lc_fixtures::table::cell(0, None, &[]));
    tile.extend(tile.clone());
    assert!(read_with(603, s::table_tile::TYPE_ID, &tile).is_err());
}
#[test]
fn invalid_header_size_and_duplicate_string_keys_fail() {
    let mut head = Vec::new();
    lc_fixtures::table::n(1, 0, &mut head);
    head.extend([21, 0, 0, 192, 127]);
    let mut headers = Vec::new();
    lc_fixtures::table::b(2, &head, &mut headers);
    assert!(read_with(601, s::table_headers::TYPE_ID, &headers).is_err());
    let mut entry = Vec::new();
    lc_fixtures::table::n(1, 1, &mut entry);
    lc_fixtures::table::b(3, b"authored", &mut entry);
    let mut strings = Vec::new();
    lc_fixtures::table::b(3, &entry, &mut strings);
    lc_fixtures::table::b(3, &entry, &mut strings);
    assert!(read_with(604, s::table_list::TYPE_ID, &strings).is_err());
}
#[test]
fn decimal_scaling_keeps_representable_small_values_and_rejects_specials() {
    let coefficient = 10u128.pow(33);
    let exponent = (6176 - 333) as u128;
    let encoded = coefficient | (exponent << 113);
    let mut cell = vec![5, 2, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0];
    cell.extend(encoded.to_le_bytes());
    let t = read_with(603, s::table_tile::TYPE_ID, &tile_for(&cell)).unwrap();
    let n = match t.cell(1, 0).unwrap().value {
        CellValue::Number(n) => Some(n),
        _ => None,
    }
    .unwrap();
    assert!((n - 1e-300).abs() < 1e-315);
    let mut cell = vec![5, 2, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0];
    cell.extend((0x6000_0000_0000_0000u128 << 64).to_le_bytes());
    assert!(read_with(603, s::table_tile::TYPE_ID, &tile_for(&cell)).is_err());
    let mut cell = lc_fixtures::table::cell(0, None, &[]);
    cell[11] = 128;
    assert!(read_with(603, s::table_tile::TYPE_ID, &tile_for(&cell)).is_err());
}
#[test]
fn legacy_only_and_count_offset_mismatch_never_become_empty_supported_rows() {
    let mut legacy = Vec::new();
    lc_fixtures::table::n(1, 0, &mut legacy);
    lc_fixtures::table::n(2, 1, &mut legacy);
    lc_fixtures::table::b(3, &[3, 0], &mut legacy);
    let mut tile = Vec::new();
    lc_fixtures::table::b(5, &legacy, &mut tile);
    assert!(read_with(603, s::table_tile::TYPE_ID, &tile).is_err());
    let mut row = Vec::new();
    lc_fixtures::table::n(1, 0, &mut row);
    lc_fixtures::table::n(2, 1, &mut row);
    lc_fixtures::table::b(6, &lc_fixtures::table::cell(0, None, &[]), &mut row);
    lc_fixtures::table::b(7, &[255, 255], &mut row);
    let mut tile = Vec::new();
    lc_fixtures::table::b(5, &row, &mut tile);
    assert!(read_with(603, s::table_tile::TYPE_ID, &tile).is_err());
}
#[test]
fn zero_header_sizes_inherit_model_defaults() {
    let mut entry = Vec::new();
    lc_fixtures::table::n(1, 0, &mut entry);
    entry.extend([21, 0, 0, 0, 0]);
    let mut headers = Vec::new();
    lc_fixtures::table::b(2, &entry, &mut headers);
    let t = read_with(601, s::table_headers::TYPE_ID, &headers).unwrap();
    assert_eq!(t.row_heights, [20.; 4]);
    let t = read_with(602, s::table_headers::TYPE_ID, &headers).unwrap();
    assert_eq!(t.column_widths, [80.; 4]);
}
#[test]
fn repeated_large_string_references_stop_at_materialized_text_budget() {
    let mut entry = Vec::new();
    lc_fixtures::table::n(1, 1, &mut entry);
    lc_fixtures::table::b(3, &vec![b'x'; 4 * 1024 * 1024], &mut entry);
    let mut strings = Vec::new();
    lc_fixtures::table::n(1, 1, &mut strings);
    lc_fixtures::table::b(3, &entry, &mut strings);
    let mut tile = Vec::new();
    for row in 0..4 {
        lc_fixtures::table::b(
            5,
            &lc_fixtures::table::row(row, &vec![lc_fixtures::table::cell(3, None, &[(3, 1)]); 4]),
            &mut tile,
        )
    }
    let mut extra = lc_fixtures::archive(604, s::table_list::TYPE_ID, &strings).unwrap();
    extra.extend(lc_fixtures::archive(603, s::table_tile::TYPE_ID, &tile).unwrap());
    let raw = lc_fixtures::table::streams().unwrap();
    let mut g = Graph::default();
    g.insert_entry(0, &extra).unwrap();
    g.insert_entry(1, &raw).unwrap();
    assert!(matches!(
        table::read(&g, 101),
        Err(lc_container::Error::Limit)
    ));
}
#[test]
fn nonzero_merge_origins_bounds_and_overlap_are_checked() {
    fn packed(n: u32) -> Vec<u8> {
        let mut out = vec![13];
        out.extend(n.to_le_bytes());
        out
    }
    fn merge(row: u32, col: u32, rows: u32, cols: u32) -> Vec<u8> {
        let mut out = Vec::new();
        lc_fixtures::table::b(1, &packed(row | (col << 16)), &mut out);
        lc_fixtures::table::b(2, &packed(rows | (cols << 16)), &mut out);
        let mut ranges = Vec::new();
        lc_fixtures::table::b(1, &out, &mut ranges);
        ranges
    }
    let ranges = merge(1, 1, 2, 2);
    let t = read_with(606, s::table_merges::TYPE_ID, &ranges).unwrap();
    assert_eq!(t.merges[0].row, 1);
    let mut overlap = ranges.clone();
    overlap.extend(merge(2, 2, 1, 1));
    assert!(read_with(606, s::table_merges::TYPE_ID, &overlap).is_err());
    assert!(read_with(606, s::table_merges::TYPE_ID, &merge(3, 3, 2, 2)).is_err());
}
#[test]
fn rich_strings_resolve_through_shared_storage_reference() {
    fn read(count: u32, text: &[u8]) -> lc_container::Result<table::Table> {
        let source = lc_fixtures::table::model();
        let mut model = lc_wire::decode(&source).unwrap();
        let lc_wire::Value::Bytes(store) = model.get(&[4]).unwrap() else {
            return Err(lc_container::Error::Corrupt("test store"));
        };
        let mut store = store.to_vec();
        lc_fixtures::table::reference(17, 608, &mut store);
        model
            .set(&[4], lc_wire::path::Replacement::Bytes(&store))
            .unwrap();
        let mut entries = Vec::new();
        lc_fixtures::table::n(1, 8, &mut entries);
        for key in 1..=count {
            let mut e = Vec::new();
            lc_fixtures::table::n(1, key as u64, &mut e);
            lc_fixtures::table::reference(9, 609, &mut e);
            lc_fixtures::table::b(3, &e, &mut entries)
        }
        let mut rich = Vec::new();
        lc_fixtures::table::reference(1, 610, &mut rich);
        let mut storage = Vec::new();
        lc_fixtures::table::b(3, text, &mut storage);
        let mut extra = Vec::new();
        for (id, tid, payload) in [
            (501, s::table_model::TYPE_ID, model.encode()),
            (608, s::table_list::TYPE_ID, entries),
            (609, s::table_rich::TYPE_ID, rich),
            (610, s::text_storage::TYPE_ID, storage),
            (
                603,
                s::table_tile::TYPE_ID,
                tile_for(&lc_fixtures::table::cell(9, None, &[(4, 1)])),
            ),
        ] {
            extra.extend(lc_fixtures::archive(id, tid, &payload).unwrap())
        }
        let raw = lc_fixtures::table::streams().unwrap();
        let mut g = Graph::default();
        g.insert_entry(0, &extra).unwrap();
        g.insert_entry(1, &raw).unwrap();
        table::read(&g, 101)
    }
    assert_eq!(
        read(1, "서식 글 😀".as_bytes())
            .unwrap()
            .cell(1, 0)
            .unwrap()
            .value,
        CellValue::Text("서식 글 😀".into())
    );
}
#[test]
fn repeated_shared_popup_options_are_bounded_before_cell_decoding() {
    let mut controls = Vec::new();
    for key in 1..=9 {
        let mut spec = Vec::new();
        lc_fixtures::table::n(1, 7, &mut spec);
        lc_fixtures::table::reference(6, 607, &mut spec);
        let mut e = Vec::new();
        lc_fixtures::table::n(1, key, &mut e);
        lc_fixtures::table::b(12, &spec, &mut e);
        lc_fixtures::table::b(3, &e, &mut controls)
    }
    let mut text = Vec::new();
    lc_fixtures::table::b(1, &vec![b'x'; 4 * 1024 * 1024], &mut text);
    let mut option = Vec::new();
    lc_fixtures::table::n(1, 5, &mut option);
    lc_fixtures::table::b(5, &text, &mut option);
    let mut popup = Vec::new();
    lc_fixtures::table::b(2, &option, &mut popup);
    let mut extra = lc_fixtures::archive(605, s::table_list::TYPE_ID, &controls).unwrap();
    extra.extend(lc_fixtures::archive(607, s::table_popup::TYPE_ID, &popup).unwrap());
    let raw = lc_fixtures::table::streams().unwrap();
    let mut g = Graph::default();
    g.insert_entry(0, &extra).unwrap();
    g.insert_entry(1, &raw).unwrap();
    assert!(matches!(
        table::read(&g, 101),
        Err(lc_container::Error::Limit)
    ));
}

#[test]
fn popup_unknown_numeric_and_blank_with_payload_never_select_empty() {
    fn read_option(option: &[u8]) -> lc_container::Result<table::Table> {
        let mut popup = Vec::new();
        lc_fixtures::table::b(2, option, &mut popup);
        read_with(607, s::table_popup::TYPE_ID, &popup)
    }
    let mut blank = Vec::new();
    lc_fixtures::table::n(1, 1, &mut blank);
    let t = read_option(&blank).unwrap();
    assert_eq!(
        t.cell(2, 2).unwrap().control,
        Some(CellControl::Popup {
            option_count: 1,
            selected: None
        })
    );
    let mut unknown = Vec::new();
    lc_fixtures::table::n(1, 2, &mut unknown);
    unknown.push(17);
    unknown.extend(42f64.to_le_bytes());
    assert!(matches!(
        read_option(&unknown),
        Err(lc_container::Error::Unsupported(_))
    ));
    let mut malformed_blank = blank;
    malformed_blank.push(17);
    malformed_blank.extend(42f64.to_le_bytes());
    assert!(matches!(
        read_option(&malformed_blank),
        Err(lc_container::Error::Unsupported(_))
    ));
    let mut missing_text = Vec::new();
    lc_fixtures::table::n(1, 5, &mut missing_text);
    assert!(read_option(&missing_text).is_err());
}
