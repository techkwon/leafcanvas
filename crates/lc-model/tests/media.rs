#![allow(clippy::unwrap_used)]
use lc_container::{Package, iwa};
use lc_fixtures::{Item, archive, media, package};
use lc_model::{Document, DrawableKind, document, media::MediaKind};
use lc_schema as s;

fn load(bytes: &Vec<u8>) -> Document {
    let package = Package::open(bytes).unwrap();
    document::load(bytes, &package).unwrap().unwrap()
}
fn field(number: u32, value: &[u8], out: &mut Vec<u8>) {
    iwa::put_varint(u64::from(number) * 8 + 2, out);
    iwa::put_varint(value.len() as u64, out);
    out.extend(value);
}
fn reference(number: u32, id: u64) -> Vec<u8> {
    let mut value = vec![8];
    iwa::put_varint(id, &mut value);
    let mut out = Vec::new();
    field(number, &value, &mut out);
    out
}
fn replace(id: u64, type_id: u64, payload: &[u8]) -> Vec<u8> {
    let mut raw = Vec::new();
    for item in iwa::decode_archives(&media::streams().unwrap()).unwrap() {
        if item.identifier == Some(id) {
            raw.extend(archive(id, type_id, payload).unwrap());
        } else {
            raw.extend(item.encode());
        }
    }
    raw
}
fn build(raw: &[u8], data: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let compressed = iwa::encode_chunks(raw).unwrap();
    let mut items = vec![Item::stored("Index/Document.iwa", &compressed)];
    items.extend(data.iter().map(|(name, bytes)| Item::stored(name, bytes)));
    package(&items).unwrap()
}

#[test]
fn complete_media_fixture_resolves_normalization_and_magic() {
    let bytes = media::build().unwrap();
    let package = Package::open(&bytes).unwrap();
    let doc = load(&bytes);
    assert_eq!(doc.sheets.len(), 1);
    assert_eq!(doc.count(DrawableKind::Image), 11);
    assert_eq!(doc.count(DrawableKind::Media), 2);
    assert_eq!(doc.images.len(), 13);
    assert_eq!(doc.media.data_entries, 12);
    assert_eq!(doc.media.resolved_entries, 12);
    assert_eq!(doc.media.assets.len(), 12);
    for (id, kind) in [
        (100, MediaKind::Png),
        (101, MediaKind::Jpeg),
        (102, MediaKind::Gif),
        (103, MediaKind::Pdf),
        (104, MediaKind::Tiff),
        (105, MediaKind::Heif),
        (106, MediaKind::Jpeg),
        (107, MediaKind::Jp2),
        (108, MediaKind::Movie),
        (109, MediaKind::Audio),
        (111, MediaKind::Unknown),
        (112, MediaKind::Png),
    ] {
        assert_eq!(
            doc.images[&id].source.as_ref().unwrap().kind,
            kind,
            "object {id}"
        );
    }
    let png = doc.images[&100].source.as_ref().unwrap();
    assert_eq!(package.entries[png.entry].name, "Data/그림.png");
    assert_eq!(doc.images[&112].source.as_ref().unwrap().entry, png.entry);
    let jpeg = doc.images[&106].source.as_ref().unwrap();
    assert!(package.entries[jpeg.entry].name.ends_with(".jp2"));
    assert!(
        package.entries[jpeg.entry]
            .read(&bytes)
            .unwrap()
            .starts_with(b"\xff\xd8\xff")
    );
    let fallback = doc.images[&105].source.as_ref().unwrap().reduced.unwrap();
    assert_eq!(
        fallback,
        package
            .entries
            .iter()
            .position(|e| e.name == "Data/축소.png")
            .unwrap()
    );
    assert!(
        package.entries[fallback]
            .read(&bytes)
            .unwrap()
            .starts_with(b"\x89PNG\r\n\x1a\n")
    );
}

#[test]
fn mask_posters_urls_and_unsupported_reasons_are_retained() {
    let doc = load(&media::build().unwrap());
    let mask = doc.images[&100].mask.as_ref().unwrap();
    assert_eq!(mask.shape.natural_size, [70., 50.]);
    assert_eq!(mask.geometry.unwrap().position, [5., 4.]);
    assert!(matches!(
        mask.shape.path,
        lc_model::shape::Path::RoundedRect { .. }
    ));
    for id in [108, 109] {
        assert!(doc.images[&id].playable);
        assert_eq!(
            doc.images[&id].poster.as_ref().unwrap().kind,
            MediaKind::Png
        );
    }
    assert_eq!(doc.images[&110].web_url.as_deref(), Some(media::WEB_URL));
    assert_eq!(
        doc.images[&110].poster.as_ref().unwrap().kind,
        MediaKind::Png
    );
    for id in [104, 105, 107, 111] {
        assert!(
            doc.unsupported
                .iter()
                .any(|u| u.object_id == id && u.reason == "decoder-needed"),
            "object {id}"
        );
    }
    for id in [100, 101, 102, 106, 112] {
        assert!(!doc.unsupported.iter().any(|u| u.object_id == id));
    }
}

#[test]
fn missing_and_malformed_media_references_are_local_errors() {
    let assets = media::assets();
    for body in [
        reference(s::image_source::DATA.number, 9000),
        vec![0x5a, 1, 0xff],
    ] {
        let raw = replace(100, s::image_item::TYPE_ID, &body);
        let doc = load(&build(&raw, &assets));
        assert!(doc.images.get(&100).is_none_or(|i| i.source.is_none()));
        assert!(doc.unsupported.iter().any(|u| u.object_id == 100));
        assert_eq!(
            doc.images[&101].source.as_ref().unwrap().kind,
            MediaKind::Jpeg
        );
    }
    let mut no_png = assets;
    no_png.remove(0);
    let doc = load(&build(&media::streams().unwrap(), &no_png));
    for id in [100, 112] {
        assert!(doc.unsupported.iter().any(|u| u.object_id == id));
    }
}

#[test]
fn ambiguous_normalized_entries_are_not_chosen_arbitrarily() {
    let mut assets = media::assets();
    assets.push(("Data/그림.png", media::png()));
    let bytes = build(&media::streams().unwrap(), &assets);
    let package = Package::open(&bytes).unwrap();
    assert!(matches!(
        document::load(&bytes, &package),
        Err(lc_container::Error::Corrupt("정규화된 미디어 이름 중복"))
    ));
}

#[test]
fn duplicate_asset_ids_are_rejected() {
    let raw = media::streams().unwrap();
    let archives = iwa::decode_archives(&raw).unwrap();
    let mut catalog = archives
        .iter()
        .find(|a| a.identifier == Some(2))
        .unwrap()
        .payloads[0]
        .to_vec();
    let mut record = vec![8];
    iwa::put_varint(1000, &mut record);
    field(s::asset_record::FILE.number, b"photo.jpg", &mut record);
    field(s::asset_catalog::ASSETS.number, &record, &mut catalog);
    let bytes = build(
        &replace(2, s::package_index::TYPE_ID, &catalog),
        &media::assets(),
    );
    let package = Package::open(&bytes).unwrap();
    assert!(matches!(
        document::load(&bytes, &package),
        Err(lc_container::Error::Corrupt("중복 데이터 ID"))
    ));
}

#[test]
fn missing_mask_and_unknown_object_preserve_other_media() {
    let mut raw = replace(500, 987655, &[]);
    raw.extend(archive(900, 987654, b"\x08\x01").unwrap());
    let doc = load(&build(&raw, &media::assets()));
    assert!(doc.unsupported.iter().any(|u| u.object_id == 100));
    assert_eq!(doc.unknown_type_ids.get(&987654), Some(&1));
    assert_eq!(
        doc.images[&101].source.as_ref().unwrap().kind,
        MediaKind::Jpeg
    );
}

#[test]
fn malformed_asset_catalogs_and_payloads_never_panic() {
    let data = media::assets();
    // Includes truncated varints, wrong wire types, and invalid nested UTF-8.
    for len in 0..128 {
        let payload: Vec<_> = (0..len).map(|i| (i * 73 + len) as u8).collect();
        for (id, kind) in [
            (2, s::package_index::TYPE_ID),
            (100, s::image_item::TYPE_ID),
            (500, s::mask_source::TYPE_ID),
        ] {
            let bytes = build(&replace(id, kind, &payload), &data);
            let package = Package::open(&bytes).unwrap();
            let _ = document::load(&bytes, &package);
        }
    }
}

fn gallery_raw(references: &[u64], selected: u64) -> Vec<u8> {
    let mut gallery = Vec::new();
    for id in references {
        gallery.extend(reference(s::gallery_list::ITEMS.number, *id));
    }
    // Unknown selection metadata deliberately differs from first picture.
    gallery.extend([16, selected as u8]);
    // A stale current-selection source must not hide the valid first gallery picture.
    let mut image = reference(s::image_source::DATA.number, 999_999);
    field(s::image_gallery::GALLERY.number, &gallery, &mut image);
    let mut raw = replace(100, s::image_item::TYPE_ID, &image);
    for (id, data, preview) in [(800, 1000, 1010), (801, 1001, 1001)] {
        let mut picture = reference(s::gallery_picture::DATA.number, data);
        picture.extend(reference(s::gallery_picture::PREVIEW.number, preview));
        raw.extend(archive(id, s::gallery_picture::TYPE_ID, &picture).unwrap());
    }
    raw
}

#[test]
fn gallery_first_image_and_order_are_resolved_without_changing_bytes() {
    let raw = gallery_raw(&[800, 801], 1);
    let mut graph = lc_model::graph::Graph::default();
    graph.insert_entry(0, &raw).unwrap();
    let bytes = build(&raw, &media::assets());
    let doc = load(&bytes);
    let image = &doc.images[&100];
    let gallery = image.gallery.as_ref().unwrap();
    assert_eq!(gallery.images.len(), 2);
    assert_eq!(gallery.images[0].kind, MediaKind::Png);
    assert_eq!(gallery.images[1].kind, MediaKind::Jpeg);
    assert_eq!(image.source.as_ref(), gallery.images.first());
    assert!(image.source.as_ref().unwrap().reduced.is_some());
    assert!(gallery.images[1].reduced.is_none());
    graph.verify_payload_roundtrips().unwrap();
    assert_eq!(
        iwa::decode_archives(&raw)
            .unwrap()
            .iter()
            .flat_map(|a| a.encode())
            .collect::<Vec<_>>(),
        raw
    );
}

#[test]
fn gallery_bad_references_are_object_local_errors() {
    for ids in [vec![], vec![999_999]] {
        let raw = gallery_raw(&ids, 0);
        let doc = load(&build(&raw, &media::assets()));
        assert!(!doc.images.contains_key(&100));
        assert!(doc.images.contains_key(&101));
        assert!(
            doc.unsupported
                .iter()
                .any(|u| u.object_id == 100 && u.reason == "media-parse-error")
        );
    }
}
