#![allow(clippy::unwrap_used)]
use lc_model::{Document, graph::Graph};
fn doc() -> Document {
    let raw = lc_fixtures::text::streams().unwrap();
    let mut g = Graph::default();
    g.insert_entry(0, &raw).unwrap();
    Document::from_graph(&g).unwrap()
}
#[test]
fn text_svg_matches_golden_and_stable_source_identity() {
    let d = doc();
    for (i, sheet) in d.sheets.iter().enumerate() {
        let svg = lc_render::render(&d, sheet).unwrap();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../fixtures/golden/text-{:04}.svg", i + 1));
        assert_eq!(svg.xml, std::fs::read_to_string(path).unwrap());
        assert_eq!(svg.xml, lc_render::render(&d, sheet).unwrap().xml);
        assert!(svg.xml.contains("http://www.w3.org/1999/xhtml"));
    }
}
#[test]
fn xhtml_escapes_content_and_uses_only_static_css() {
    let d = doc();
    let svg = lc_render::render(&d, &d.sheets[1]).unwrap();
    assert!(svg.xml.contains("&lt;&amp;&gt;&quot;&apos;�"));
    assert!(!svg.xml.contains('\u{1}'));
    assert!(!svg.xml.contains("font-family:&quot;;"));
    assert!(!svg.xml.contains("background:"));
    assert!(!svg.xml.contains("<script"));
    assert!(!svg.xml.contains("<a "));
    assert!(
        svg.xml.contains(
            "font-family:&quot;Malgun Gothic&quot;, &quot;Noto Sans KR&quot;, sans-serif"
        )
    );
    let svg = lc_render::render(&d, &d.sheets[0]).unwrap();
    assert!(!svg.xml.contains("https://"));
    assert!(!svg.xml.contains("href="));
    assert!(svg.xml.contains("data-lc-editability=\"locked-content\""));
    assert!(svg.xml.contains("font-weight:bold;font-style:italic"));
}
#[test]
fn malformed_public_text_styles_and_slices_return_errors() {
    for field in 0..4 {
        let mut d = doc();
        let run = &mut d.texts.get_mut(&501).unwrap().paragraphs[0].runs[0];
        match field {
            0 => run.style.size = f64::NAN,
            1 => run.style.color.0[0] = f64::INFINITY,
            2 => run.end = usize::MAX,
            _ => run.start = 1,
        };
        assert!(lc_render::render(&d, &d.sheets[0]).is_err());
    }
}
