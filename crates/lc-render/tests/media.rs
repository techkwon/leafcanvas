#![allow(clippy::unwrap_used)]
use lc_model::{
    Document, DrawableKind,
    graph::Graph,
    image::Image,
    media::{MediaKind, MediaRef},
};

#[test]
fn authored_media_fixture_renders_magic_kinds_masks_posters_and_safe_url() {
    let bytes = lc_fixtures::media::build().unwrap();
    let package = lc_container::Package::open(&bytes).unwrap();
    let doc = lc_model::document::load(&bytes, &package).unwrap().unwrap();
    let rendered = lc_render::render(&doc, &doc.sheets[0]).unwrap();
    assert_eq!(rendered.object_ids, (100..=112).collect::<Vec<_>>());
    assert_eq!(
        doc.images[&106].source.as_ref().unwrap().kind,
        MediaKind::Jpeg
    );
    assert_eq!(rendered.xml.matches("<image ").count(), 8);
    assert_eq!(
        rendered
            .xml
            .matches("data-lc-status=\"decoder-needed\"")
            .count(),
        3
    );
    assert!(rendered.xml.contains("clipPath id=\"lc-mask-100\""));
    assert!(rendered.xml.contains("data-lc-status=\"render-in-ui\""));
    assert_eq!(
        rendered
            .xml
            .matches("data-lc-status=\"playable-in-ui\"")
            .count(),
        2
    );
    assert!(rendered.xml.contains("data-lc-preview=\"lcmedia:"));
    assert!(
        rendered
            .xml
            .contains("data-lc-url=\"https://example.invalid/")
    );
    assert!(!rendered.xml.contains("href=\"https:"));
    assert!(!rendered.xml.contains("<clip>"));
}

#[test]
fn image_traversal_keeps_object_transform_and_deduplicates_transport_entries() {
    let raw = lc_fixtures::geometry::streams().unwrap();
    let mut graph = Graph::default();
    graph.insert_entry(0, &raw).unwrap();
    let mut doc = Document::from_graph(&graph).unwrap();
    let object = doc.drawables.get_mut(&100).unwrap();
    object.kind = DrawableKind::Image;
    object.shape = None;
    doc.images.insert(
        100,
        Image {
            gallery: None,
            source: Some(MediaRef {
                entry: 7,
                kind: MediaKind::Jpeg,
                reduced: Some(8),
            }),
            poster: None,
            mask: None,
            web_url: None,
            playable: false,
        },
    );
    let rendered = lc_render::render(&doc, &doc.sheets[0]).unwrap();
    assert_eq!(rendered.media_entries, [7, 8]);
    assert!(rendered.xml.contains("<image href=\"lcmedia:7\""));
    assert_eq!(rendered.xml.matches("data-lc-id=\"100\"").count(), 1);
    assert_eq!(rendered.object_ids, [100, 101, 200, 201, 103, 102]);
    assert_eq!(
        rendered.xml,
        lc_render::render(&doc, &doc.sheets[0]).unwrap().xml
    );
}

#[test]
fn gallery_displays_first_image_and_total_without_loading_other_images() {
    let bytes = lc_fixtures::media::build().unwrap();
    let package = lc_container::Package::open(&bytes).unwrap();
    let mut doc = lc_model::document::load(&bytes, &package).unwrap().unwrap();
    let first = doc.images[&100].source.as_ref().unwrap().clone();
    let second = doc.images[&101].source.as_ref().unwrap().clone();
    doc.images.get_mut(&100).unwrap().gallery = Some(lc_model::image::Gallery {
        images: vec![first.clone(), second],
    });
    let rendered = lc_render::render(&doc, &doc.sheets[0]).unwrap();
    assert!(rendered.xml.contains("data-lc-gallery-count=\"2\""));
    assert!(rendered.xml.contains("갤러리: 2장"));
    assert!(
        rendered
            .xml
            .contains(&format!("<image href=\"lcmedia:{}\"", first.entry))
    );
}

#[test]
fn caller_converted_entries_render_as_images_without_changing_default_or_masks() {
    let bytes = lc_fixtures::media::build().unwrap();
    let package = lc_container::Package::open(&bytes).unwrap();
    let mut doc = lc_model::document::load(&bytes, &package).unwrap().unwrap();
    let mask = doc.images[&100].mask.clone();
    doc.images.get_mut(&104).unwrap().mask = mask;
    let tiff = doc.images[&104].source.as_ref().unwrap().entry;
    let before = lc_render::render(&doc, &doc.sheets[0]).unwrap();
    let converted = lc_render::render_with_converted_media(
        &doc,
        &doc.sheets[0],
        &std::collections::BTreeSet::from([tiff]),
    )
    .unwrap();
    assert_eq!(before.media_entries, converted.media_entries);
    assert_eq!(before.object_ids, converted.object_ids);
    assert_eq!(before.view_box, converted.view_box);
    assert_eq!(
        converted
            .xml
            .matches("data-lc-status=\"converted\"")
            .count(),
        1
    );
    assert_eq!(
        converted
            .xml
            .matches("data-lc-status=\"decoder-needed\"")
            .count(),
        2
    );
    assert!(
        converted
            .xml
            .contains(&format!("<image href=\"lcmedia:{tiff}\""))
    );
    assert!(converted.xml.contains("clip-path=\"url(#lc-mask-104)\""));
    assert_eq!(
        before.xml,
        lc_render::render(&doc, &doc.sheets[0]).unwrap().xml
    );
}
