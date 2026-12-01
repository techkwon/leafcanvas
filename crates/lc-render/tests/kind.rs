#![allow(clippy::unwrap_used)]
use lc_model::{Document, graph::Graph};
#[test]
fn estimated_cycles_render_an_inert_marker_without_looping() {
    let raw = lc_fixtures::geometry::streams().unwrap();
    let mut graph = Graph::default();
    graph.insert_entry(0, &raw).unwrap();
    let mut doc = Document::from_graph(&graph).unwrap();
    doc.estimated_view = true;
    doc.drawables.get_mut(&200).unwrap().children = vec![200];
    doc.sheets = vec![lc_model::Sheet {
        id: 200,
        drawables: vec![200],
        name: None,
    }];
    let svg = lc_render::render(&doc, &doc.sheets[0]).unwrap();
    assert_eq!(svg.object_ids, [200]);
    assert!(svg.xml.contains("<metadata>추정 보기</metadata>"));
    assert!(svg.xml.contains("data-lc-cycle=\"200\""));
}
