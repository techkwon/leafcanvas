#![allow(clippy::unwrap_used)]
use lc_model::{
    Document,
    graph::Graph,
    table::{Cell, CellControl, CellValue, Merge},
};

fn doc() -> Document {
    let raw = lc_fixtures::table::streams().unwrap();
    let mut graph = Graph::default();
    graph.insert_entry(0, &raw).unwrap();
    Document::from_graph(&graph).unwrap()
}

#[test]
fn grid_preserves_dimensions_merges_and_source_identity() {
    let doc = doc();
    let svg = lc_render::render(&doc, &doc.sheets[0]).unwrap();
    assert_eq!(
        svg.xml,
        lc_render::render(&doc, &doc.sheets[0]).unwrap().xml
    );
    assert!(svg.object_ids.contains(&101));
    assert!(
        svg.xml
            .contains("data-lc-table=\"101\" data-lc-rows=\"4\" data-lc-columns=\"4\"")
    );
    assert_eq!(svg.xml.matches("data-lc-row=\"").count(), 15);
    assert!(svg.xml.contains(
        "data-lc-row=\"0\" data-lc-column=\"0\" data-lc-rowspan=\"1\" data-lc-colspan=\"2\""
    ));
    assert!(!svg.xml.contains("data-lc-row=\"0\" data-lc-column=\"1\""));
    assert!(svg.xml.contains("width=\"180\" height=\"25\""));
    assert!(svg.xml.contains("translate(180 25)"));
    assert!(svg.xml.contains("data-lc-control=\"checkbox\""));
    assert!(svg.xml.contains("data-lc-control=\"rating\""));
    assert!(svg.xml.contains("data-lc-control=\"popup\""));
    for kind in ["empty", "text", "number", "bool", "formula-result"] {
        assert!(svg.xml.contains(&format!("data-lc-value-kind=\"{kind}\"")));
    }
}

#[test]
fn stored_formula_results_and_malicious_cell_text_are_inert() {
    let mut doc = doc();
    let table = doc.tables.get_mut(&101).unwrap();
    table.cells.insert(
        (3, 0),
        Cell {
            value: CellValue::Text("<script onload=\"bad\">'&\u{1} 한글 😀".to_owned()),
            control: None,
            fill: None,
            text: None,
        },
    );
    table.cells.insert(
        (3, 1),
        Cell {
            value: CellValue::Formula {
                stored: Box::new(CellValue::Number(42.)),
            },
            control: None,
            fill: None,
            text: None,
        },
    );
    table.cells.insert(
        (3, 2),
        Cell {
            value: CellValue::Bool(true),
            control: None,
            fill: None,
            text: None,
        },
    );
    table.cells.insert(
        (3, 3),
        Cell {
            value: CellValue::Empty,
            control: None,
            fill: None,
            text: None,
        },
    );
    let svg = lc_render::render(&doc, &doc.sheets[0]).unwrap();
    assert!(
        svg.xml
            .contains("&lt;script onload=&quot;bad&quot;&gt;&apos;&amp;� 한글 😀")
    );
    assert!(!svg.xml.contains("<script"));
    assert!(!svg.xml.contains(" onload=\""));
    assert!(!svg.xml.contains('\u{1}'));
    assert!(svg.xml.contains("data-lc-value-kind=\"formula-result\""));
    assert!(svg.xml.contains(">42</div>"));
    assert!(svg.xml.contains(">참</div>"));
    assert!(!svg.xml.contains("href="));
    assert!(!svg.xml.contains("src="));
}

#[test]
fn unsupported_stored_cell_values_stay_visible() {
    let mut doc = doc();
    doc.tables.get_mut(&101).unwrap().cells.insert(
        (3, 3),
        Cell {
            value: CellValue::Unsupported { kind: 255 },
            control: None,
            fill: None,
            text: None,
        },
    );
    let svg = lc_render::render(&doc, &doc.sheets[0]).unwrap();
    assert!(svg.xml.contains("data-lc-value-kind=\"unsupported\""));
    assert!(svg.xml.contains(">지원하지 않는 셀</div>"));
}

#[test]
fn charts_keep_an_explicit_placeholder() {
    let mut doc = doc();
    let geometry = doc.drawables.get(&101).unwrap().observation.geometry;
    doc.drawables.get_mut(&102).unwrap().observation.geometry = geometry;
    let svg = lc_render::render(&doc, &doc.sheets[0]).unwrap();
    assert!(svg.object_ids.contains(&102));
    assert!(svg.xml.contains("<title>차트</title>"));
    assert!(
        doc.unsupported
            .iter()
            .any(|item| item.object_id == 102 && item.reason == "not-in-v1")
    );
}

#[test]
fn controls_publish_exact_domains_and_check_public_model_values() {
    let mut doc = doc();
    let table = doc.tables.get_mut(&101).unwrap();
    for (column, control) in [
        CellControl::Checkbox { checked: false },
        CellControl::Rating { value: 0 },
        CellControl::Popup {
            option_count: 3,
            selected: Some(2),
        },
    ]
    .into_iter()
    .enumerate()
    {
        table.cells.insert(
            (2, column as u32),
            Cell {
                value: CellValue::Empty,
                control: Some(control),
                fill: None,
                text: None,
            },
        );
    }
    let svg = lc_render::render(&doc, &doc.sheets[0]).unwrap();
    assert!(
        svg.xml
            .contains("data-lc-checked=\"false\" data-lc-domain=\"bool\"")
    );
    assert!(
        svg.xml
            .contains("data-lc-value=\"0\" data-lc-min=\"0\" data-lc-max=\"5\"")
    );
    assert!(
        svg.xml
            .contains("data-lc-option-count=\"3\" data-lc-selected=\"2\"")
    );
    for control in [
        CellControl::Checkbox { checked: true },
        CellControl::Rating { value: 5 },
        CellControl::Popup {
            option_count: 0,
            selected: None,
        },
    ] {
        doc.tables.get_mut(&101).unwrap().cells.insert(
            (2, 0),
            Cell {
                value: CellValue::Empty,
                control: Some(control),
                fill: None,
                text: None,
            },
        );
        assert!(lc_render::render(&doc, &doc.sheets[0]).is_ok());
    }
    for control in [
        CellControl::Rating { value: 6 },
        CellControl::Popup {
            option_count: 3,
            selected: Some(3),
        },
        CellControl::Popup {
            option_count: 0,
            selected: Some(0),
        },
    ] {
        doc.tables.get_mut(&101).unwrap().cells.insert(
            (2, 0),
            Cell {
                value: CellValue::Empty,
                control: Some(control),
                fill: None,
                text: None,
            },
        );
        assert!(lc_render::render(&doc, &doc.sheets[0]).is_err());
    }
}

#[test]
fn malformed_merges_sizes_and_stored_results_return_errors() {
    for bad in 0..10 {
        let mut doc = doc();
        let table = doc.tables.get_mut(&101).unwrap();
        match bad {
            0 => table.row_heights[0] = f64::NAN,
            1 => table.column_widths[0] = f64::INFINITY,
            2 => table.column_widths[0] = -1.,
            3 => {
                table.row_heights.pop();
            }
            4 => table.merges.push(Merge {
                row: 0,
                column: 0,
                rows: 1,
                columns: 1,
            }),
            5 => table.merges.push(Merge {
                row: 3,
                column: 3,
                rows: 2,
                columns: 1,
            }),
            6 => table.merges.push(Merge {
                row: 2,
                column: 0,
                rows: 0,
                columns: 1,
            }),
            7 => {
                table.cells.insert(
                    (4, 0),
                    Cell {
                        value: CellValue::Empty,
                        control: None,
                        fill: None,
                        text: None,
                    },
                );
            }
            8 => {
                table.cells.insert(
                    (0, 1),
                    Cell {
                        value: CellValue::Formula {
                            stored: Box::new(CellValue::Number(f64::NAN)),
                        },
                        control: None,
                        fill: None,
                        text: None,
                    },
                );
            }
            _ => table.rows = u32::MAX,
        }
        assert!(
            lc_render::render(&doc, &doc.sheets[0]).is_err(),
            "case {bad}"
        );
    }
}

#[test]
fn excessive_formula_nesting_and_table_scaling_are_bounded() {
    let mut doc = doc();
    let mut stored = CellValue::Number(5.);
    for _ in 0..66 {
        stored = CellValue::Formula {
            stored: Box::new(stored),
        };
    }
    doc.tables.get_mut(&101).unwrap().cells.insert(
        (3, 3),
        Cell {
            value: stored,
            control: None,
            fill: None,
            text: None,
        },
    );
    assert!(lc_render::render(&doc, &doc.sheets[0]).is_err());
    let mut doc = self::doc();
    doc.drawables
        .get_mut(&101)
        .unwrap()
        .observation
        .geometry
        .as_mut()
        .unwrap()
        .size = [720., 260.];
    // The grid keeps its own sizes: a larger drawable size does not stretch it.
    let xml = lc_render::render(&doc, &doc.sheets[0]).unwrap().xml;
    assert!(!xml.contains("scale(2 2)"));
    assert!(xml.contains("transform=\"translate(0 0)\""));
}
