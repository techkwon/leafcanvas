//! Thin, local-only viewer adapter shared by native contract tests and WASM.
use lc_container::{ByteSource, Error, Format, Package, Result};
use lc_model::{
    Document, DrawableKind, Sheet, Unsupported, layout::VerifiedLayout, media::MediaKind,
    table::CellValue,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
pub mod cache;
mod editing;
pub use editing::Editor;
#[cfg(not(target_arch = "wasm32"))]
pub mod native;

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::*;

pub struct Viewer {
    source: Box<dyn ByteSource>,
    package: Package,
    document: Document,
    iwa_entries: Option<BTreeMap<usize, Vec<u8>>>,
    media_entries: BTreeSet<usize>,
    primary_object_count: Option<usize>,
    saved_preview_only: bool,
    edited: bool,
}

impl Viewer {
    pub fn open(source: Box<dyn ByteSource>, filename: &str) -> Result<Self> {
        let opened = lc_container::Opened::new(source, true)?;
        let name = opened.document_path(std::path::Path::new(filename));
        Self::open_package(
            opened.source,
            opened.package,
            &name.to_string_lossy(),
            false,
        )
    }

    fn open_document(
        source: Box<dyn ByteSource>,
        filename: &str,
        retain_iwa_entries: bool,
    ) -> Result<Self> {
        let package = Package::open_with_media_probe(source.as_ref())?;
        Self::open_package(source, package, filename, retain_iwa_entries)
    }

    fn open_package(
        source: Box<dyn ByteSource>,
        package: Package,
        filename: &str,
        retain_iwa_entries: bool,
    ) -> Result<Self> {
        let path = std::path::Path::new(filename);
        let preview = if package.format() == Format::Iwa {
            None
        } else {
            lc_edit::load_saved_preview(source.as_ref(), &package, path)?
        };
        let saved_preview_only = preview.is_some();
        let (mut document, iwa_entries) = if let Some(document) = preview {
            (document, None)
        } else {
            match package.format() {
                Format::Iwa => {
                    let loaded = if retain_iwa_entries {
                        lc_model::document::load_with_entry_snapshot(
                            source.as_ref(),
                            &package,
                            path,
                        )?
                        .map(|loaded| (loaded.document, loaded.entries))
                    } else {
                        lc_model::document::load_with_path(source.as_ref(), &package, path)?
                            .map(|document| (document, None))
                    };
                    loaded.ok_or(Error::Unsupported("표시할 문서 없음"))?
                }
                Format::LegacyXml => {
                    let legacy = lc_legacy::read::open(source.as_ref(), &package)?;
                    if legacy.kind != lc_legacy::read::DocumentKind::Spreadsheet {
                        return Err(Error::Unsupported("문서·발표 구형 XML 변형"));
                    }
                    let mut document = legacy.document;
                    let hint = lc_model::DocumentKind::from_path(path);
                    if hint != lc_model::DocumentKind::Unknown {
                        document.kind = hint;
                    }
                    (document, None)
                }
                _ => return Err(Error::Unsupported("이 문서 형식")),
            }
        };
        let primary = if matches!(&document.verified_layout, Some(VerifiedLayout::Presentation(deck)) if !deck.slides.is_empty())
        {
            lc_render::svg::prepare_primary_presentation(&mut document)?
        } else {
            None
        };
        if let Some(membership) = &primary {
            document.preview = None;
            document.unsupported.retain_mut(|item| {
                let Some(&slide) = membership.get(&item.object_id) else {
                    return false;
                };
                item.sheet = Some(slide);
                true
            });
            let reported: BTreeSet<_> = document
                .unsupported
                .iter()
                .map(|item| item.object_id)
                .collect();
            for (&id, &slide) in membership {
                if !reported.contains(&id)
                    && document
                        .drawables
                        .get(&id)
                        .is_some_and(|object| object.kind == DrawableKind::Unknown)
                {
                    document.unsupported.push(Unsupported {
                        object_id: id,
                        sheet: Some(slide),
                        kind: DrawableKind::Unknown,
                        reason: "unknown-type",
                        bbox: None,
                    });
                }
            }
        }
        let mut media_entries = BTreeSet::new();
        for (&id, image) in &document.images {
            if primary
                .as_ref()
                .is_some_and(|membership| !membership.contains_key(&id))
            {
                continue;
            }
            for media in image
                .source
                .iter()
                .chain(image.poster.iter())
                .chain(image.gallery.iter().flat_map(|g| g.images.iter()))
            {
                media_entries.insert(media.entry);
                media_entries.extend(media.reduced);
            }
        }
        if let Some(preview) = &document.preview {
            if saved_preview_only {
                media_entries.clear();
            }
            media_entries.insert(preview.entry);
        }
        Ok(Self {
            source,
            package,
            document,
            iwa_entries,
            media_entries,
            primary_object_count: primary.as_ref().map(BTreeMap::len),
            saved_preview_only,
            edited: false,
        })
    }

    pub fn info(&self) -> Value {
        let has_formula_results = self.document.tables.values().any(|table| {
            table
                .cells
                .values()
                .any(|cell| matches!(cell.value, CellValue::Formula { .. }))
        });
        let mut info = json!({
            "format":self.package.format().label(), "kind":format!("{:?}",self.document.kind),
            "estimated":self.document.estimated_view, "objectCount":self.primary_object_count.unwrap_or(self.document.drawables.len()),
            "hasFormulaResults":has_formula_results,
            "sheets":self.sheets().iter().map(|s|json!({"id":s.id.to_string(),"objectCount":s.drawables.len(),"name":s.name})).collect::<Vec<_>>()
        });
        if self.primary_object_count.is_some() {
            info["primarySlides"] = json!(true);
        }
        if self.saved_preview_only {
            info["savedPreviewOnly"] = json!(true);
            info["readOnly"] = json!(true);
        }
        info
    }

    fn sheets(&self) -> &[Sheet] {
        if self.primary_object_count.is_some()
            && let Some(VerifiedLayout::Presentation(deck)) = &self.document.verified_layout
        {
            return &deck.slides;
        }
        &self.document.sheets
    }

    fn sheet(&self, n: usize) -> Result<&Sheet> {
        self.sheets().get(n).ok_or(Error::Corrupt("시트 번호 범위"))
    }

    pub fn sheet_svg(&self, n: usize) -> Result<Value> {
        Ok(Self::sheet_json(self.render_sheet(self.sheet(n)?)?))
    }

    fn render_sheet(&self, sheet: &Sheet) -> Result<lc_render::RenderedSheet> {
        // UI fills these image slots lazily. The renderer retains masks/transforms.
        let converted = self
            .document
            .images
            .values()
            .flat_map(|i| {
                i.source
                    .iter()
                    .chain(i.poster.iter())
                    .chain(i.gallery.iter().flat_map(|g| g.images.iter()))
            })
            .filter(|m| matches!(m.kind, MediaKind::Tiff | MediaKind::Pdf))
            .map(|m| m.entry)
            .collect();
        if self.primary_object_count.is_some() {
            lc_render::svg::render_primary_with_converted_media(&self.document, sheet, &converted)
        } else {
            lc_render::render_with_converted_media(&self.document, sheet, &converted)
        }
    }

    fn sheet_json(rendered: lc_render::RenderedSheet) -> Value {
        json!({"svg":rendered.xml,"viewBox":rendered.view_box,
            "objectIds":rendered.object_ids.iter().map(u64::to_string).collect::<Vec<_>>()})
    }

    fn descriptor(&self, index: usize, kind: MediaKind) -> Result<Value> {
        let entry = self
            .package
            .entries
            .get(index)
            .ok_or(Error::Corrupt("미디어 항목 범위"))?;
        let mut prefix = [0; 128];
        let size = entry.compressed_size.min(prefix.len() as u64) as usize;
        let mime = if entry.method == 0 {
            self.source
                .read_at(entry.data_offset, &mut prefix[..size])?;
            lc_model::media::transport_type(&prefix[..size]).0
        } else {
            kind.mime()
        };
        let end = entry
            .data_offset
            .checked_add(entry.compressed_size)
            .ok_or(Error::Limit)?;
        Ok(json!({"entry":index,"start":entry.data_offset,"end":end,
            "size":entry.uncompressed_size,"compressed":self.edited || entry.method!=0,
            "kind":kind.label(),"mime":mime}))
    }

    fn media_ref(&self, media: &lc_model::media::MediaRef) -> Result<Value> {
        self.descriptor(media.entry, media.kind)
    }

    pub fn objects(&self, n: usize) -> Result<Value> {
        let sheet = self.sheet(n)?;
        let ids = lc_render::render(&self.document, sheet)?.object_ids;
        let mut objects = Vec::new();
        for id in ids {
            if let Some(drawable) = self.document.drawables.get(&id) {
                let mut object = json!({"id":id.to_string(),"kind":drawable.kind.label(),
                    "size":drawable.observation.geometry.map(|g|g.size),"locked":drawable.observation.locked});
                if let Some(image) = self.document.images.get(&id) {
                    object["source"] = image
                        .source
                        .as_ref()
                        .map(|m| self.media_ref(m))
                        .transpose()?
                        .unwrap_or(Value::Null);
                    object["poster"] = image
                        .poster
                        .as_ref()
                        .map(|m| self.media_ref(m))
                        .transpose()?
                        .unwrap_or(Value::Null);
                    object["gallery"] = image
                        .gallery
                        .as_ref()
                        .map(|g| {
                            g.images
                                .iter()
                                .map(|m| self.media_ref(m))
                                .collect::<Result<Vec<_>>>()
                        })
                        .transpose()?
                        .map_or(Value::Null, |g| json!(g));
                    object["webUrl"] = json!(image.web_url);
                    object["playable"] = json!(image.playable);
                }
                objects.push(object);
            }
        }
        if let Some(preview) = &self.document.preview
            && preview.sheet == sheet.id
        {
            objects.push(json!({"id":"preview","source":self.descriptor(preview.entry,preview.kind)?,"size":preview.size}));
        }
        Ok(json!(objects))
    }

    pub fn unsupported(&self) -> Value {
        json!(
            self.document
                .unsupported
                .iter()
                .map(|u| json!({
                    "objectId":u.object_id.to_string(),"sheetId":u.sheet.map(|s|s.to_string()),
                    "kind":u.kind.label(),"reason":u.reason,"bbox":u.bbox
                }))
                .collect::<Vec<_>>()
        )
    }

    /// Only referenced resources can cross the worker boundary. Stored media uses
    /// Blob slices on the main thread; this path handles compressed legacy media.
    pub fn media(&self, index: usize) -> Result<Vec<u8>> {
        if !self.media_entries.contains(&index) {
            return Err(Error::Corrupt("미디어 참조 없음"));
        }
        let entry = self
            .package
            .entries
            .get(index)
            .ok_or(Error::Corrupt("미디어 항목 범위"))?;
        lc_legacy::inflate::entry(self.source.as_ref(), entry)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn primary_keynote(empty_deck: bool) -> Vec<u8> {
        use lc_container::iwa;
        use lc_fixtures::{Item, archive, package, table};

        let mut raw = Vec::new();
        let authored = lc_fixtures::other_kinds::streams().unwrap();
        for record in iwa::decode_archives(&authored).unwrap() {
            if record.identifier == Some(200) {
                let mut group = record.payloads[0].to_vec();
                table::reference(2, 778, &mut group);
                raw.extend(archive(200, record.messages[0].type_id, &group).unwrap());
            } else {
                raw.extend(record.encode());
            }
        }
        let mut root = Vec::new();
        table::reference(2, 12, &mut root);
        let mut order = Vec::new();
        table::reference(2, 13, &mut order);
        let mut deck = Vec::new();
        table::b(3, &order, &mut deck);
        let mut list = Vec::new();
        if !empty_deck {
            for id in [40, 30] {
                table::reference(2, id, &mut list);
            }
        }
        let mut placed = Vec::new();
        for id in [200, 103, 777] {
            table::reference(7, id, &mut placed);
        }
        let mut detached = Vec::new();
        table::reference(7, 104, &mut detached);
        for (id, kind, body) in [
            (11, 1, root),
            (12, 2, deck),
            (13, 4, list),
            (30, 5, placed),
            (40, 5, Vec::new()),
            (50, 5, detached),
            (777, 910_004, Vec::new()),
            (778, 910_004, Vec::new()),
        ] {
            raw.extend(archive(id, kind, &body).unwrap());
        }
        let chunks = iwa::encode_chunks(&raw).unwrap();
        let png = lc_fixtures::media::png();
        package(&[
            Item::stored("Index/Document.iwa", &chunks),
            Item::stored("Data/authored.png", &png),
            Item::stored("QuickLook/Preview.png", &png),
        ])
        .unwrap()
    }

    #[test]
    fn verified_keynote_view_keeps_order_empty_slots_and_visible_object_metadata() {
        let bytes = primary_keynote(false);
        let viewer = Viewer::open(Box::new(bytes.clone()), "authored.key").unwrap();
        let info = viewer.info();
        assert_eq!(info["kind"], "Presentation");
        assert_eq!(info["estimated"], true);
        assert_eq!(info["primarySlides"], true);
        assert_eq!(info["objectCount"], 5);
        assert_eq!(
            info["sheets"],
            json!([
                {"id":"40","objectCount":0,"name":null}, {"id":"30","objectCount":3,"name":null}
            ])
        );
        assert_eq!(viewer.objects(0).unwrap(), json!([]));
        let first = viewer.sheet_svg(0).unwrap();
        assert_eq!(first["objectIds"], json!([]));
        assert!(!first["svg"].as_str().unwrap().contains("data-lc-preview"));

        let slide = viewer.sheet_svg(1).unwrap();
        let xml = slide["svg"].as_str().unwrap();
        assert!(xml.contains("<metadata>추정 보기</metadata>"));
        assert!(xml.contains("data-lc-unresolved-count=\"2\""));
        assert!(!xml.contains("data-lc-id=\"104\""));
        assert_eq!(
            slide["objectIds"],
            json!(["200", "101", "778", "103", "777"])
        );
        let objects = viewer.objects(1).unwrap();
        let ids: Vec<_> = objects
            .as_array()
            .unwrap()
            .iter()
            .map(|item| &item["id"])
            .collect();
        assert_eq!(json!(ids), slide["objectIds"]);
        let image = objects
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == "103")
            .unwrap();
        let entry = image["source"]["entry"].as_u64().unwrap() as usize;
        assert_eq!(viewer.media(entry).unwrap(), lc_fixtures::media::png());
        let preview = viewer
            .package
            .entries
            .iter()
            .position(|item| item.name == "QuickLook/Preview.png")
            .unwrap();
        assert!(viewer.media(preview).is_err());

        let unsupported = viewer.unsupported();
        let items = unsupported.as_array().unwrap();
        assert!(items.iter().all(|item| item["sheetId"] == "30"));
        for id in ["777", "778"] {
            assert!(items.iter().any(|item| item["objectId"] == id
                && item["reason"] == "unknown-type"
                && item["bbox"].is_null()));
        }
        assert!(viewer.sheet_svg(2).is_err());
        assert!(viewer.objects(2).is_err());
        let editor = Editor::open(Box::new(bytes), "authored.key").unwrap();
        assert_eq!(editor.info()["readOnly"], true);
        assert_eq!(editor.info()["primarySlides"], true);
    }

    #[test]
    fn empty_verified_deck_keeps_estimated_preview_fallback() {
        let viewer = Viewer::open(Box::new(primary_keynote(true)), "empty.key").unwrap();
        assert!(
            matches!(&viewer.document.verified_layout, Some(VerifiedLayout::Presentation(deck)) if deck.slides.is_empty())
        );
        assert!(viewer.info().get("primarySlides").is_none());
        let first = viewer.sheet_svg(0).unwrap();
        assert!(first["svg"].as_str().unwrap().contains("data-lc-preview"));
    }

    #[test]
    fn current_legacy_and_estimated_contracts_match_model() {
        for name in [
            "media.numbers",
            "legacy-model.numbers",
            "estimated.pages",
            "estimated.key",
        ] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/synthetic")
                .join(name);
            let viewer = Viewer::open(
                Box::new(lc_container::FileSource::open(path).unwrap()),
                name,
            )
            .unwrap();
            assert_eq!(
                viewer.info()["objectCount"],
                viewer.document.drawables.len()
            );
            assert_eq!(
                viewer.info()["estimated"],
                name.ends_with(".pages") || name.ends_with(".key")
            );
            assert!(viewer.info().get("primarySlides").is_none());
            for n in 0..viewer.document.sheets.len() {
                assert!(
                    viewer.sheet_svg(n).unwrap()["svg"]
                        .as_str()
                        .unwrap()
                        .contains("<svg")
                );
                assert!(viewer.objects(n).unwrap().is_array());
            }
            assert!(viewer.sheet_svg(usize::MAX).is_err());
            assert!(viewer.media(usize::MAX).is_err());
        }
    }
    #[test]
    fn corrupt_inputs_return_errors() {
        for length in 0..128 {
            assert!(Viewer::open(Box::new(vec![0; length]), "문서").is_err());
        }
    }
}
