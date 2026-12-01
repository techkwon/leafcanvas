#![allow(clippy::unwrap_used)]
use lc_container::{Package, iwa};
use lc_fixtures::{Item, archive, package};
use lc_model::{Document, DocumentKind, document, graph::Graph};
use std::path::Path;

fn graph_document(raw: &[u8]) -> Document {
    let mut graph = Graph::default();
    graph.insert_entry(0, raw).unwrap();
    let doc = Document::from_graph(&graph).unwrap();
    graph.verify_payload_roundtrips().unwrap();
    doc
}
#[test]
fn unknown_parent_canvases_follow_physical_order_and_preserve_children() {
    let raw = lc_fixtures::other_kinds::streams().unwrap();
    let doc = graph_document(&raw);
    assert_eq!(doc.kind, DocumentKind::Unknown);
    assert!(doc.estimated_view);
    assert_eq!(
        doc.sheets.iter().map(|s| s.id).collect::<Vec<_>>(),
        [20, 10]
    );
    assert_eq!(doc.sheets[0].drawables, [200, 102]);
    assert_eq!(doc.sheets[1].drawables, [103, 104]);
    assert_eq!(doc.drawables[&200].children, [101]);
    assert!(doc.drawables.values().all(|d| !d.editable));
}
#[test]
fn root_reference_order_precedes_reverse_physical_parent_records() {
    let raw = lc_fixtures::other_kinds::streams().unwrap();
    let archives = iwa::decode_archives(&raw).unwrap();
    let mut reversed = Vec::new();
    for id in [10, 20, 1] {
        reversed.extend(
            archives
                .iter()
                .find(|a| a.identifier == Some(id))
                .unwrap()
                .encode(),
        );
    }
    for item in archives {
        if !matches!(item.identifier, Some(1 | 10 | 20)) {
            reversed.extend(item.encode());
        }
    }
    let doc = graph_document(&reversed);
    assert_eq!(
        doc.sheets.iter().map(|s| s.id).collect::<Vec<_>>(),
        [20, 10]
    );
}
#[test]
fn bare_scalars_and_cycles_do_not_attach_unrelated_objects() {
    let mut raw = archive(1, 910000, &[10, 2, 8, 2]).unwrap();
    raw.extend(archive(2, 910001, &[10, 2, 8, 1, 8, 101]).unwrap());
    raw.extend(archive(101, lc_schema::shape_item::TYPE_ID, &[]).unwrap());
    let doc = graph_document(&raw);
    assert_eq!(doc.sheets.len(), 1);
    assert_eq!(doc.sheets[0].id, 101);
    assert_eq!(doc.sheets[0].drawables, [101]);
}
#[test]
fn shared_drawable_is_retained_in_each_parent_canvas() {
    let mut raw = archive(1, 910000, &[10, 2, 8, 20, 10, 2, 8, 10]).unwrap();
    for id in [20, 10] {
        raw.extend(archive(id, 910001, &[10, 2, 8, 101]).unwrap());
    }
    raw.extend(archive(101, lc_schema::shape_item::TYPE_ID, &[]).unwrap());
    let doc = graph_document(&raw);
    assert_eq!(doc.sheets.len(), 2);
    assert!(doc.sheets.iter().all(|s| s.drawables == [101]));
}
#[test]
fn empty_colliding_root_does_not_grant_spreadsheet_edits() {
    let mut raw = archive(1, lc_schema::document_root::TYPE_ID, &[]).unwrap();
    raw.extend(archive(101, lc_schema::shape_item::TYPE_ID, &[]).unwrap());
    let doc = graph_document(&raw);
    assert_eq!(doc.kind, DocumentKind::Unknown);
    assert!(doc.estimated_view);
}
#[test]
fn word_root_takes_precedence_over_a_complete_deck_chain() {
    let mut root = Vec::new();
    lc_fixtures::table::reference(lc_schema::view_deck_root::DECK.number, 2, &mut root);
    let mut deck = Vec::new();
    lc_fixtures::table::b(lc_schema::view_deck::ORDER.number, &[], &mut deck);
    let mut raw = archive(1, lc_schema::document_constants::VIEW_DECK_ROOT_TYPE, &root).unwrap();
    raw.extend(archive(2, lc_schema::document_constants::VIEW_DECK_TYPE, &deck).unwrap());
    assert_eq!(graph_document(&raw).kind, DocumentKind::Presentation);
    let word_id = 30;
    raw.extend(archive(word_id, lc_schema::view_word_root::TYPE_ID, &[]).unwrap());
    raw.extend(archive(3, lc_schema::view_word_root::TYPE_ID, &[]).unwrap());
    let doc = graph_document(&raw);
    assert_eq!(doc.kind, DocumentKind::WordProcessing);
    assert_eq!(doc.id, word_id);
}
#[test]
fn cyclic_group_component_keeps_a_canvas() {
    let mut group = Vec::new();
    lc_fixtures::table::reference(lc_schema::group_item::CHILDREN.number, 200, &mut group);
    let raw = archive(200, lc_schema::group_item::TYPE_ID, &group).unwrap();
    let doc = graph_document(&raw);
    assert_eq!(doc.sheets.len(), 1);
    assert_eq!(doc.sheets[0].drawables, [200]);
}
#[test]
fn kind_hint_overrides_colliding_root_and_extension_never_creates_spreadsheet() {
    let bytes = lc_fixtures::other_kinds::build().unwrap();
    let package = Package::open(&bytes).unwrap();
    for (path, kind) in [
        ("authored.PAGES", DocumentKind::WordProcessing),
        ("authored.Key", DocumentKind::Presentation),
        ("authored.numbers", DocumentKind::Unknown),
    ] {
        let doc = document::load_with_path(&bytes, &package, Path::new(path))
            .unwrap()
            .unwrap();
        assert_eq!(doc.kind, kind);
        assert!(doc.estimated_view);
        let preview = doc.preview.unwrap();
        assert_eq!(doc.sheets[0].id, preview.sheet);
        assert_eq!(preview.size, [1., 1.]);
    }
    let mut graph = Graph::default();
    let raw = lc_fixtures::model::streams().unwrap();
    graph.insert_entry(0, &raw).unwrap();
    assert_eq!(
        Document::from_graph_with_kind(&graph, DocumentKind::Presentation)
            .unwrap()
            .kind,
        DocumentKind::Presentation
    );
}
#[test]
fn preview_only_packages_open_and_never_expose_external_names() {
    let png = lc_fixtures::media::png();
    let bytes = package(&[Item::stored("QuickLook/Preview.png", &png)]).unwrap();
    let package = Package::open(&bytes).unwrap();
    let doc = document::load_with_path(&bytes, &package, Path::new("authored.pages"))
        .unwrap()
        .unwrap();
    assert_eq!(doc.sheets.len(), 1);
    assert!(doc.preview.is_some());
    assert!(doc.drawables.is_empty());
    assert!(
        document::load(&bytes, &package)
            .unwrap()
            .unwrap()
            .estimated_view
    );
}
#[test]
fn evidenced_word_body_gets_wrapping_canvas_with_real_source_identity() {
    let mut root = Vec::new();
    lc_fixtures::table::reference(lc_schema::view_word_root::BODY.number, 2001, &mut root);
    let mut raw = archive(u64::MAX, lc_schema::view_word_root::TYPE_ID, &root).unwrap();
    let fixture = lc_fixtures::other_kinds::streams().unwrap();
    let mut storage = None;
    for item in iwa::decode_archives(&fixture).unwrap() {
        if item.identifier == Some(501) {
            storage = Some(item.payloads[0].to_vec());
        }
        if item.identifier == Some(601) {
            raw.extend(item.encode());
        }
    }
    raw.extend(archive(2001, lc_schema::text_storage::TYPE_ID, &storage.unwrap()).unwrap());
    let doc = graph_document(&raw);
    assert_eq!(doc.kind, DocumentKind::WordProcessing);
    assert_eq!(doc.sheets[0].id, u64::MAX);
    assert_eq!(doc.sheets[0].drawables, [u64::MAX]);
    assert_eq!(doc.text_owners[&u64::MAX], 2001);
    assert!(!doc.drawables[&u64::MAX].editable);
    assert!(doc.texts[&2001].text.contains("추정 보기"));
    assert_eq!(doc.id, u64::MAX);
    let streams = iwa::encode_chunks(&raw).unwrap();
    let png = lc_fixtures::media::png();
    let bytes = package(&[
        Item::stored("Index/Document.iwa", &streams),
        Item::stored("QuickLook/Preview.png", &png),
    ])
    .unwrap();
    let package = Package::open(&bytes).unwrap();
    let doc = document::load_with_path(&bytes, &package, Path::new("renamed.numbers"))
        .unwrap()
        .unwrap();
    assert_eq!(doc.kind, DocumentKind::WordProcessing);
    assert_eq!(doc.id, u64::MAX);
    assert_eq!(doc.preview.unwrap().sheet, u64::MAX - 1);
}

#[test]
fn child_before_group_is_only_rendered_through_the_group_in_same_canvas() {
    let raw = lc_fixtures::other_kinds::streams().unwrap();
    let mut changed = Vec::new();
    for item in iwa::decode_archives(&raw).unwrap() {
        if item.identifier == Some(20) {
            let mut parent = Vec::new();
            for id in [101, 200, 102] {
                lc_fixtures::table::reference(42, id, &mut parent);
            }
            changed.extend(archive(20, 910001, &parent).unwrap());
        } else {
            changed.extend(item.encode());
        }
    }
    let doc = graph_document(&changed);
    assert_eq!(doc.sheets[0].id, 20);
    assert_eq!(doc.sheets[0].drawables, [200, 102]);
}
