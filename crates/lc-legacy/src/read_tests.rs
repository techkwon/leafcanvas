#![allow(clippy::unwrap_used)]
use super::*;
use lc_model::text::Editability;
#[test]
fn corrupt_semantic_leaves_preserve_the_object_and_healthy_neighbours() {
    let geometry = "<sf:geometry><sf:size sfa:w=\"20\" sfa:h=\"10\"/><sf:position sfa:x=\"5\" sfa:y=\"6\"/></sf:geometry>";
    let broken = [
        "<sf:shape><sf:geometry><sf:size sfa:w=\"bad\" sfa:h=\"10\"/><sf:position sfa:x=\"0\" sfa:y=\"0\"/></sf:geometry></sf:shape>".to_owned(),
        format!("<sf:shape>{geometry}<sf:path><sf:bezier-path><sf:bezier sfa:path=\"M0 0 C1\"/></sf:bezier-path></sf:path></sf:shape>"),
        format!("<sf:tabular-info>{geometry}<sf:tabular-model><sf:grid sf:numrows=\"bad\" sf:numcols=\"1\"/></sf:tabular-model></sf:tabular-info>"),
        format!("<sf:shape>{geometry}<sf:text-storage><sf:p sf:style=\"invalid\">bad style</sf:p></sf:text-storage></sf:shape>"),
    ];
    for broken in broken {
        let xml = format!(
            "<ls:document><sf:paragraphstyle sfa:ID=\"invalid\"><sf:property-map><sf:fontSize><sf:number sfa:number=\"bad\"/></sf:fontSize></sf:property-map></sf:paragraphstyle><ls:workspace>{broken}<sf:shape>{geometry}<sf:text-storage><sf:p>healthy</sf:p></sf:text-storage></sf:shape></ls:workspace></ls:document>"
        );
        let legacy = from_index(TokenIndex::parse(xml.as_bytes().to_vec()).unwrap()).unwrap();
        assert_eq!(legacy.index.bytes, xml.as_bytes());
        let objects = &legacy.document.sheets[0].drawables;
        assert_eq!(objects.len(), 2);
        assert!(
            legacy
                .document
                .unsupported
                .iter()
                .any(|u| u.object_id == objects[0] && u.reason == "parse-error")
        );
        assert!(
            !legacy
                .document
                .unsupported
                .iter()
                .any(|u| u.object_id == objects[1] && u.reason == "parse-error")
        );
        assert_eq!(
            legacy.document.drawables[&objects[1]]
                .observation
                .geometry
                .unwrap()
                .position,
            [5., 6.]
        );
        let storage = legacy.document.text_owners[&objects[1]];
        assert_eq!(legacy.document.texts[&storage].text, "healthy");
    }
}
#[test]
fn authored_model_and_original_ranges() {
    let bytes = lc_fixtures::legacy::build().unwrap();
    let package = Package::open(&bytes).unwrap();
    let original = crate::inflate::open(&bytes, &package).unwrap();
    let original_bytes = original.bytes.clone();
    let legacy = open(&bytes, &package).unwrap();
    assert_eq!(legacy.kind, DocumentKind::Spreadsheet);
    let counts = legacy.counts;
    assert_eq!(
        [
            counts.sheets,
            counts.tables,
            counts.shapes,
            counts.beziers,
            counts.text_storages,
            counts.groups,
            counts.images,
            counts.sticky_notes
        ],
        [2, 1, 3, 1, 3, 1, 1, 1]
    );
    assert_eq!(legacy.index.bytes, original_bytes);
    assert_eq!(legacy.document.sheets.len(), 2);
    assert_eq!(legacy.document.drawables.len(), 7);
    let table = legacy.document.tables.values().next().unwrap();
    assert_eq!((table.rows, table.columns), (2, 2));
    assert_eq!(table.row_heights, [30., 30.]);
    assert_eq!(table.column_widths, [90., 90.]);
    assert_eq!(
        table.cell(0, 0).unwrap().value,
        lc_model::table::CellValue::Text("가 < 나".into())
    );
    assert_eq!(
        table.cell(1, 1).unwrap().value,
        lc_model::table::CellValue::Text("42".into())
    );
    let image = legacy.document.images.values().next().unwrap();
    let source = image.source.as_ref().unwrap();
    assert_eq!(source.kind, lc_model::media::MediaKind::Png);
    assert_eq!(source.entry, 1);
    assert_eq!(
        legacy
            .document
            .texts
            .values()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>(),
        vec!["한글 & English 😀", "그룹 안", "둘째 줄\nSecond"]
    );
    assert!(
        legacy
            .document
            .texts
            .values()
            .all(|t| t.editability == Editability::SingleRun)
    );
    assert!(legacy.document.drawables.values().all(|d| {
        d.editable == d.observation.parent.is_none() && d.observation.geometry.is_some()
    }));
    let first = &legacy.document.drawables[&legacy.document.sheets[0].drawables[0]];
    let geometry = first.observation.geometry.unwrap();
    assert_eq!(geometry.position, [-25., 10.]);
    assert_eq!(geometry.size, [180., 50.]);
    let curve = legacy
        .document
        .drawables
        .values()
        .find_map(|d| d.shape.as_ref())
        .unwrap();
    assert_eq!(curve.natural_size, [100., 40.]);
    assert_eq!(
        curve.path,
        lc_model::shape::Path::Bezier(vec![
            lc_model::shape::PathCommand::Move([0., 0.]),
            lc_model::shape::PathCommand::Cubic([20., 0.], [70., 40.], [100., 40.]),
        ])
    );
    assert_eq!(
        curve.fill,
        Some(lc_model::shape::Color([0.5, 0., 1., 0.25]))
    );
    assert_eq!(
        curve.stroke,
        Some(lc_model::shape::Stroke {
            width: 2.,
            color: lc_model::shape::Color([0.2, 0.3, 0.4, 1.]),
        })
    );
    let group = legacy
        .document
        .drawables
        .values()
        .find(|d| d.kind == DrawableKind::Group)
        .unwrap();
    assert_eq!(group.children.len(), 1);
    assert_eq!(group.observation.geometry.unwrap().position, [240., 100.]);
    assert_eq!(
        legacy.document.drawables[&group.children[0]]
            .observation
            .geometry
            .unwrap()
            .position,
        [0., 0.]
    );
    assert_eq!(
        legacy.document.drawables[&group.children[0]]
            .observation
            .parent,
        Some(group.id)
    );
    let future = legacy
        .index
        .elements
        .iter()
        .find(|e| e.name == "lc:future")
        .unwrap();
    assert!(
        std::str::from_utf8(&legacy.index.bytes[future.range.clone()])
            .unwrap()
            .contains("preserve &amp; do not interpret")
    );
    assert!(
        legacy
            .document
            .unsupported
            .iter()
            .any(|u| u.reason == "unknown-xml-element")
    );
}
#[test]
fn unobserved_root_and_synthetic_attributes_remain_uninterpreted() {
    let xml = r#"<other xmlns:lc="urn:leafcanvas:fixture"><ls:workspace><sf:shape lc:x="NaN" lc:width="500"/></ls:workspace></other>"#;
    let legacy = from_index(TokenIndex::parse(xml.as_bytes().to_vec()).unwrap()).unwrap();
    assert_eq!(legacy.kind, DocumentKind::Unknown);
    assert_eq!(legacy.counts.shapes, 1);
    assert!(
        legacy
            .document
            .drawables
            .values()
            .all(|d| d.observation.geometry.is_none())
    );
    assert_eq!(legacy.index.bytes, xml.as_bytes());
}
#[test]
fn storage_text_is_decoded_once_in_original_order() {
    let xml = "<ls:document><ls:workspace><sf:shape><sf:text-storage>A&amp;<![CDATA[<B>]]>&#x1F600;<future>한글</future></sf:text-storage></sf:shape></ls:workspace></ls:document>";
    let legacy = from_index(TokenIndex::parse(xml.as_bytes().to_vec()).unwrap()).unwrap();
    let t = legacy.document.texts.values().next().unwrap();
    assert_eq!(t.text, "A&<B>😀한글");
    assert_eq!(t.utf16_len, 9);
    assert_eq!(t.slice(0, t.text.len()).unwrap(), t.text);
}
