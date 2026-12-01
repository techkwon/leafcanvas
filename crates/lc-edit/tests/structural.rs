#![allow(clippy::unwrap_used)]
//! Authored structural acceptance cases; never reads local sample files.
use lc_container::{Package, iwa};
use lc_edit::{EditOp, ImageSource};
use lc_fixtures::{Item, archive, package};
use lc_model::{Document, media::MediaKind};
use lc_schema as s;

fn model(bytes: &Vec<u8>) -> Document {
    let package = Package::open(bytes).unwrap();
    let entries = lc_edit::read_entries(&package, bytes).unwrap();
    let graph = lc_edit::graph(&entries).unwrap();
    let mut document = Document::from_graph(&graph).unwrap();
    document.resolve_media(&graph, &package, bytes).unwrap();
    document
}
fn physical_object_count(bytes: &Vec<u8>) -> usize {
    let p = Package::open(bytes).unwrap();
    let entries = lc_edit::read_entries(&p, bytes).unwrap();
    lc_edit::graph(&entries).unwrap().objects.len()
}
fn save(bytes: &Vec<u8>, ops: &[EditOp]) -> (Vec<u8>, Vec<lc_edit::CreationPath>) {
    let package = Package::open(bytes).unwrap();
    let plan = lc_edit::plan(bytes, &package, ops).unwrap();
    let mut output = Vec::new();
    plan.save.write(bytes, &mut output).unwrap();
    let report = lc_edit::verify::verify(
        bytes,
        &package,
        &output,
        &Package::open(&output).unwrap(),
        Some(ops),
    )
    .unwrap();
    assert!(report.l1);
    assert_eq!(report.l2, Some(true));
    assert_eq!(report.l3, Some(true));
    (output, plan.creation_paths)
}
fn reference(number: u32, id: u64, output: &mut Vec<u8>) {
    let mut body = Vec::new();
    iwa::put_varint(u64::from(s::reference::ID.number) << 3, &mut body);
    iwa::put_varint(id, &mut body);
    iwa::put_varint(u64::from(number) << 3 | 2, output);
    iwa::put_varint(body.len() as u64, output);
    output.extend(body);
}
fn empty() -> Vec<u8> {
    let mut root = Vec::new();
    reference(s::document_root::SHEETS.number, 20, &mut root);
    reference(s::document_root::SHEETS.number, 10, &mut root);
    let mut stream = archive(1, s::document_root::TYPE_ID, &root).unwrap();
    stream.extend(archive(20, s::sheet_root::TYPE_ID, &[]).unwrap());
    stream.extend(archive(10, s::sheet_root::TYPE_ID, &[]).unwrap());
    stream.extend(archive(2, s::package_index::TYPE_ID, &[]).unwrap());
    let iwa = iwa::encode_chunks(&stream).unwrap();
    package(&[
        Item::stored("Index/Document.iwa", &iwa),
        Item::stored("opaque.bin", b"authored private unknown bytes"),
    ])
    .unwrap()
}
fn text(sheet: u64, value: &str) -> EditOp {
    EditOp::AddTextBox {
        sheet,
        x: -12000.,
        y: 15000.,
        w: 160.,
        h: 70.,
        text: value.into(),
    }
}
fn image(sheet: u64) -> EditOp {
    EditOp::AddImage {
        sheet,
        x: -12000.,
        y: 15000.,
        w: 32.,
        h: 24.,
        source: ImageSource::Bytes(lc_fixtures::media::png()),
    }
}

#[test]
fn absent_exemplar_refuses_before_any_save_plan() {
    let original = empty();
    let package = Package::open(&original).unwrap();
    let entries = lc_edit::read_entries(&package, &original).unwrap();
    let graph = lc_edit::graph(&entries).unwrap();
    let mut doc = Document::from_graph(&graph).unwrap();
    for text in [false, true] {
        assert_eq!(
            lc_edit::creation_eligibility(&graph, &doc, 10, text),
            Some("no-safe-exemplar")
        );
        assert_eq!(
            lc_edit::creation_eligibility(&graph, &doc, u64::MAX, text),
            Some("no-evidence")
        );
    }
    for op in [text(10, "추가 금지"), image(10)] {
        assert_eq!(
            lc_edit::eligibility(&graph, &doc, &op),
            Some("no-safe-exemplar")
        );
        assert_eq!(
            lc_edit::plan(&original, &package, &[op])
                .unwrap_err()
                .code(),
            "no-safe-exemplar"
        );
    }
    doc.kind = lc_model::DocumentKind::WordProcessing;
    assert_eq!(
        lc_edit::creation_eligibility(&graph, &doc, u64::MAX, true),
        Some("kind-read-only")
    );
}

#[test]
fn text_bearing_shape_is_cloned_with_opaque_fields_and_independent_storage() {
    let original = lc_fixtures::text::build().unwrap();
    let deletes: Vec<_> = [101, 103, 104, 105].map(|id| EditOp::Delete { id }).into();
    let (only_shape, _) = save(&original, &deletes);
    assert!(model(&only_shape).text_boxes.is_empty());
    let (added, paths) = save(&only_shape, &[text(20, "새 답안 😀\n둘째 줄")]);
    assert_eq!(paths[0].exemplar, Some(102));
    assert_eq!(paths[0].strategy, "text-bearing-shape");
    let before = model(&only_shape);
    let after = model(&added);
    assert_eq!(after.texts[&502].text, before.texts[&502].text);
    assert_ne!(after.text_owners[&paths[0].id], 502);
    assert!(after.text_boxes.contains(&paths[0].id));
}

#[test]
fn same_kind_exemplar_can_come_from_another_sheet_entry() {
    let original = lc_fixtures::text::build().unwrap();
    let package_before = Package::open(&original).unwrap();
    let raw = iwa::decode_chunks(&package_before.entries[0].read(&original).unwrap()).unwrap();
    let mut parent = Vec::new();
    let mut others = Vec::new();
    for archive in iwa::decode_archives(&raw).unwrap() {
        if archive.identifier == Some(10) {
            parent.extend(archive.encode());
        } else {
            others.extend(archive.encode());
        }
    }
    let parent = iwa::encode_chunks(&parent).unwrap();
    let others = iwa::encode_chunks(&others).unwrap();
    let original = package(&[
        Item::stored("Index/Document.iwa", &others),
        Item::stored("Index/Other.iwa", &parent),
    ])
    .unwrap();
    let package = Package::open(&original).unwrap();
    let entries = lc_edit::read_entries(&package, &original).unwrap();
    let graph = lc_edit::graph(&entries).unwrap();
    let doc = Document::from_graph(&graph).unwrap();
    assert_eq!(lc_edit::creation_eligibility(&graph, &doc, 10, true), None);
    let (added, paths) = save(&original, &[text(10, "다른 시트의 본")]);
    assert_eq!(paths[0].exemplar, Some(101));
    assert_eq!(paths[0].strategy, "cross-entry-same-kind");
    assert_eq!(model(&added).sheets[1].drawables.last(), Some(&paths[0].id));
}

#[test]
fn clone_text_roundtrip_supplied_values_and_add_delete_count() {
    {
        let (original, path) = (lc_fixtures::text::build().unwrap(), "clone");
        for value in ["한글 😀\n둘째 줄", ""] {
            let before = model(&original);
            let (added, creations) = save(&original, &[text(20, value)]);
            assert_eq!(creations.len(), 1);
            assert_eq!(creations[0].path, path);
            let id = creations[0].id;
            let after = model(&added);
            assert_eq!(after.drawables.len(), before.drawables.len() + 1);
            assert!(after.text_boxes.contains(&id));
            assert_eq!(after.texts[&after.text_owners[&id]].text, value);
            let geometry = after.drawables[&id].observation.geometry.unwrap();
            assert_eq!(geometry.position, [-12000., 15000.]);
            assert_eq!(geometry.size, [160., 70.]);
            let (deleted, _) = save(&added, &[EditOp::Delete { id }]);
            assert_eq!(model(&deleted).drawables.len(), before.drawables.len());
            let (sequential, paths) = save(&original, &[text(20, value), EditOp::Delete { id }]);
            assert_eq!(paths[0].path, path);
            assert_eq!(model(&sequential).drawables.len(), before.drawables.len());
            // Delete rule 6 removes the drawable itself, retaining its separate storage.
            assert_eq!(
                physical_object_count(&sequential),
                physical_object_count(&original) + 1
            );
            assert_eq!(
                physical_object_count(&deleted),
                physical_object_count(&original) + 1
            );
        }
    }
}

#[test]
fn clone_image_roundtrip_pixels_and_add_delete_count() {
    {
        let (original, sheet, path) = (lc_fixtures::media::build().unwrap(), 10, "clone");
        let before = model(&original);
        let (added, creations) = save(&original, &[image(sheet)]);
        assert_eq!(creations.len(), 1);
        assert_eq!(creations[0].path, path);
        let id = creations[0].id;
        let after = model(&added);
        assert_eq!(after.drawables.len(), before.drawables.len() + 1);
        let geometry = after.drawables[&id].observation.geometry.unwrap();
        assert_eq!(geometry.position, [-12000., 15000.]);
        assert_eq!(geometry.size, [32., 24.]);
        let source = after.images[&id].source.as_ref().unwrap();
        assert_eq!(source.kind, MediaKind::Png);
        let package = Package::open(&added).unwrap();
        let pixels = package.entries[source.entry].read(&added).unwrap();
        assert_eq!(pixels, lc_fixtures::media::png());
        assert_eq!(u32::from_be_bytes(pixels[16..20].try_into().unwrap()), 1);
        assert_eq!(u32::from_be_bytes(pixels[20..24].try_into().unwrap()), 1);
        let original_package = Package::open(&original).unwrap();
        assert_eq!(package.entries.len(), original_package.entries.len() + 1);
        assert!(package.entries.last().unwrap().name.starts_with("Data/"));
        assert_eq!(package.entries.last().unwrap().method, 0);
        let (deleted, _) = save(&added, &[EditOp::Delete { id }]);
        assert_eq!(model(&deleted).drawables.len(), before.drawables.len());
        assert_eq!(
            Package::open(&deleted).unwrap().entries.len(),
            package.entries.len()
        );
        let (sequential, paths) = save(&original, &[image(sheet), EditOp::Delete { id }]);
        assert_eq!(paths[0].path, path);
        assert_eq!(model(&sequential).drawables.len(), before.drawables.len());
        assert_eq!(
            physical_object_count(&sequential),
            physical_object_count(&original)
        );
        assert_eq!(
            physical_object_count(&deleted),
            physical_object_count(&original)
        );
    }
}

#[test]
fn delete_preserves_linked_storage_and_unrelated_sheet() {
    let original = lc_fixtures::text::build().unwrap();
    let before = model(&original);
    let storage = before.text_owners[&101];
    let (output, paths) = save(&original, &[EditOp::Delete { id: 101 }]);
    assert!(paths.is_empty());
    let after = model(&output);
    assert!(!after.drawables.contains_key(&101));
    assert_eq!(after.drawables.len() + 1, before.drawables.len());
    assert!(after.texts.contains_key(&storage));
    assert_eq!(after.sheets[1].drawables, before.sheets[1].drawables);
}

#[test]
fn structural_json_variants_are_strict_and_roundtrip() {
    for op in [text(20, "한글 😀"), image(20), EditOp::Delete { id: 101 }] {
        let json = serde_json::to_value(&op).unwrap();
        let decoded: EditOp = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), json);
        let mut unexpected = json;
        unexpected
            .as_object_mut()
            .unwrap()
            .insert("extra".into(), serde_json::json!(true));
        assert!(serde_json::from_value::<EditOp>(unexpected).is_err());
    }
}
#[test]
fn structural_refusals_reject_locked_unknown_sheet_bad_geometry_and_non_png_jpeg() {
    let original = lc_fixtures::text::build().unwrap();
    let (locked, _) = save(
        &original,
        &[EditOp::SetLocked {
            id: 101,
            locked: true,
        }],
    );
    let package = Package::open(&locked).unwrap();
    assert_eq!(
        lc_edit::plan(&locked, &package, &[EditOp::Delete { id: 101 }])
            .unwrap_err()
            .code(),
        "locked"
    );
    let original = empty();
    let package = Package::open(&original).unwrap();
    for op in [
        text(9999, "invalid sheet"),
        EditOp::AddTextBox {
            sheet: 10,
            x: f64::NAN,
            y: 0.,
            w: 1.,
            h: 1.,
            text: String::new(),
        },
        EditOp::AddTextBox {
            sheet: 10,
            x: 0.,
            y: 0.,
            w: -1.,
            h: 1.,
            text: String::new(),
        },
        EditOp::AddImage {
            sheet: 10,
            x: 0.,
            y: 0.,
            w: 1.,
            h: 1.,
            source: ImageSource::Bytes(b"GIF89a".to_vec()),
        },
        EditOp::AddImage {
            sheet: 10,
            x: 0.,
            y: 0.,
            w: 1.,
            h: 1.,
            source: ImageSource::Bytes(lc_fixtures::media::png()[..24].to_vec()),
        },
    ] {
        assert!(lc_edit::plan(&original, &package, &[op]).is_err());
    }
}

#[test]
fn image_path_source_saves_the_same_authored_pixels_as_byte_source() {
    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let temp = Temp(std::env::temp_dir().join(format!(
            "lc-structural-pixel-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )));
    std::fs::write(&temp.0, lc_fixtures::media::png()).unwrap();
    let original = lc_fixtures::media::build().unwrap();
    let EditOp::AddImage {
        sheet, x, y, w, h, ..
    } = image(10)
    else {
        unreachable!()
    };
    let (from_path, _) = save(
        &original,
        &[EditOp::AddImage {
            sheet,
            x,
            y,
            w,
            h,
            source: ImageSource::Path(temp.0.to_string_lossy().into_owned()),
        }],
    );
    let (from_bytes, _) = save(&original, &[image(10)]);
    assert_eq!(from_path, from_bytes);
}
#[test]
fn jpeg_input_is_selected_by_magic_and_roundtrips_exact_bytes() {
    let jpeg = lc_fixtures::media::assets()
        .into_iter()
        .find(|(name, _)| *name == "Data/photo.jpg")
        .unwrap()
        .1;
    let original = lc_fixtures::media::build().unwrap();
    let op = EditOp::AddImage {
        sheet: 10,
        x: 0.,
        y: 0.,
        w: 30.,
        h: 20.,
        source: ImageSource::Bytes(jpeg.clone()),
    };
    let (saved, paths) = save(&original, &[op]);
    let document = model(&saved);
    let media = document.images[&paths[0].id].source.as_ref().unwrap();
    assert_eq!(media.kind, MediaKind::Jpeg);
    let p = Package::open(&saved).unwrap();
    assert_eq!(p.entries[media.entry].read(&saved).unwrap(), jpeg);
    assert!(p.entries[media.entry].name.ends_with(".jpg"));
}
