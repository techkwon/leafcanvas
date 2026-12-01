#![allow(clippy::unwrap_used)]
use lc_model::{Document, graph::Graph};
fn check(raw: Vec<u8>, stem: &str) {
    let mut graph = Graph::default();
    graph.insert_entry(0, &raw).unwrap();
    let doc = Document::from_graph(&graph).unwrap();
    for (i, sheet) in doc.sheets.iter().enumerate() {
        let svg = lc_render::render(&doc, sheet).unwrap();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../fixtures/golden/{stem}-{:04}.svg", i + 1));
        assert_eq!(svg.xml, std::fs::read_to_string(path).unwrap());
        assert_eq!(svg.xml, lc_render::render(&doc, sheet).unwrap().xml);
        assert_eq!(
            svg.object_ids
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            svg.object_ids.len()
        );
    }
}
#[test]
fn synthetic_skeleton_svg_golden() {
    check(lc_fixtures::model::streams().unwrap(), "model");
}
#[test]
fn synthetic_geometry_svg_golden() {
    check(lc_fixtures::geometry::streams().unwrap(), "geometry");
}
