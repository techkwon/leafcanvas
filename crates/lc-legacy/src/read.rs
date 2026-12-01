//! Read-only legacy mapping with original XML token offsets preserved.
use crate::{Result, TokenIndex, read_fields as f, tags as t};
use lc_container::{ByteSource, Package};
use lc_model::{Document, Drawable, DrawableKind, Sheet, Unsupported, geometry::Observation};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentKind {
    Spreadsheet,
    WordProcessing,
    Presentation,
    Unknown,
}
#[derive(Debug, Default)]
pub struct Counts {
    pub sheets: usize,
    pub tables: usize,
    pub shapes: usize,
    pub beziers: usize,
    pub text_storages: usize,
    pub groups: usize,
    pub images: usize,
    pub sticky_notes: usize,
}
pub struct Legacy {
    pub document: Document,
    pub kind: DocumentKind,
    pub counts: Counts,
    pub index: TokenIndex,
}
fn id(index: usize) -> u64 {
    index as u64 + 1
}
fn empty() -> Document {
    Document {
        kind: lc_model::DocumentKind::Spreadsheet,
        estimated_view: false,
        verified_layout: None,
        preview: None,
        tables: BTreeMap::new(),
        texts: BTreeMap::new(),
        text_owners: BTreeMap::new(),
        text_boxes: BTreeSet::new(),
        media: Default::default(),
        images: BTreeMap::new(),
        id: 1,
        sheets: Vec::new(),
        drawables: BTreeMap::new(),
        unsupported: Vec::new(),
        unknown_type_ids: BTreeMap::new(),
        sheet_backgrounds: BTreeMap::new(),
        titles: BTreeMap::new(),
        list_labels: BTreeMap::new(),
    }
}
fn kind(index: &TokenIndex, node: usize) -> Option<DrawableKind> {
    match index.elements[node].name.as_str() {
        n if n == t::SHAPE || n == t::STICKY => Some(DrawableKind::Shape),
        n if n == t::MEDIA => Some(DrawableKind::Image),
        n if n == t::IMAGE
            && ancestor(index, node, |p| index.elements[p].name == t::MEDIA).is_none() =>
        {
            Some(DrawableKind::Image)
        }
        n if n == t::GROUP => Some(DrawableKind::Group),
        n if n == t::TABLE => Some(DrawableKind::Table),
        _ => None,
    }
}
fn ancestor(index: &TokenIndex, node: usize, predicate: impl Fn(usize) -> bool) -> Option<usize> {
    let mut parent = index.elements[node].parent;
    while let Some(i) = parent {
        if predicate(i) {
            return Some(i);
        }
        parent = index.elements[i].parent;
    }
    None
}
fn unsupported(
    doc: &mut Document,
    object_id: u64,
    sheet: Option<u64>,
    kind: DrawableKind,
    reason: &'static str,
) {
    if reason == "parse-error"
        && doc
            .unsupported
            .iter()
            .any(|u| u.object_id == object_id && u.reason == reason)
    {
        return;
    }
    doc.unsupported.push(Unsupported {
        object_id,
        sheet,
        kind,
        reason,
        bbox: None,
    });
}
/// Structural parsing and allocation limits remain fatal; semantic corruption
/// belongs to the affected object so its neighbours can still be viewed.
fn semantic<T>(result: Result<T>, failed: &mut bool) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(crate::Error::Corrupt(_)) => {
            *failed = true;
            Ok(None)
        }
        Err(error) => Err(error),
    }
}
pub fn open(source: &dyn ByteSource, package: &Package) -> Result<Legacy> {
    let mut legacy = from_index(crate::inflate::open(source, package)?)?;
    let ids: Vec<_> = legacy
        .document
        .drawables
        .values()
        .filter(|d| d.kind == DrawableKind::Image)
        .map(|d| d.id)
        .collect();
    let mut resolved = BTreeSet::new();
    legacy.document.media.data_entries = package
        .entries
        .iter()
        .filter(|e| e.name.starts_with("Data/") && !e.name.ends_with('/'))
        .count();
    for object_id in ids {
        let node = object_id as usize - 1;
        let data =
            f::descendants(&legacy.index, node).find(|i| legacy.index.elements[*i].name == t::DATA);
        let mut parse_error = false;
        let source_ref = semantic(
            (|| {
                let source_ref = if let Some(data) = data
                    && let Some(path) = f::attr(&legacy.index, data, t::ATTR_FILE)?
                {
                    let entries = package.find_all(&path);
                    let entries = if entries.is_empty() {
                        package.find_all(&format!("Data/{path}"))
                    } else {
                        entries
                    };
                    if entries.len() > 1 {
                        return Err(crate::Error::Corrupt("XML 미디어 이름 중복"));
                    }
                    if let Some(entry) = entries.first() {
                        let entry_id = package
                            .entries
                            .iter()
                            .position(|e| std::ptr::eq(e, *entry))
                            .ok_or(crate::Error::Corrupt("XML 미디어 항목"))?;
                        let kind = if entry.method == 0 {
                            let mut bytes = [0; 64];
                            let length = entry.compressed_size.min(64) as usize;
                            source.read_at(entry.data_offset, &mut bytes[..length])?;
                            lc_model::media::MediaKind::sniff(&bytes[..length])
                        } else {
                            lc_model::media::MediaKind::Opaque
                        };
                        resolved.insert(entry_id);
                        Some(lc_model::media::MediaRef {
                            entry: entry_id,
                            kind,
                            reduced: None,
                        })
                    } else {
                        None
                    }
                } else {
                    None
                };
                Ok(source_ref)
            })(),
            &mut parse_error,
        )?
        .flatten();
        let reason = if parse_error {
            Some("parse-error")
        } else {
            match source_ref.as_ref().map(|s| s.kind) {
                Some(
                    lc_model::media::MediaKind::Png
                    | lc_model::media::MediaKind::Jpeg
                    | lc_model::media::MediaKind::Gif,
                ) => None,
                Some(lc_model::media::MediaKind::Pdf) => Some("pdf-render-in-ui"),
                Some(_) => Some("decoder-needed"),
                None => Some("legacy-media-unresolved"),
            }
        };
        if let Some(source_ref) = &source_ref {
            legacy
                .document
                .media
                .assets
                .insert(object_id, source_ref.clone());
        }
        legacy.document.images.insert(
            object_id,
            lc_model::image::Image {
                gallery: None,
                source: source_ref,
                poster: None,
                mask: None,
                web_url: None,
                playable: false,
            },
        );
        if let Some(reason) = reason {
            let sheet = ancestor(&legacy.index, node, |p| {
                legacy.index.elements[p].name == t::WORKSPACE
            })
            .map(id);
            unsupported(
                &mut legacy.document,
                object_id,
                sheet,
                DrawableKind::Image,
                reason,
            );
        }
    }
    legacy.document.media.resolved_entries = resolved.len();
    Ok(legacy)
}
/// Interpret observed leaves only; every original range remains available for splicing.
pub fn from_index(index: TokenIndex) -> Result<Legacy> {
    let storage_bytes = index
        .elements
        .iter()
        .filter(|e| e.name == t::STORAGE)
        .fold(0usize, |size, e| size.saturating_add(e.content_range.len()));
    if storage_bytes > 64 * 1024 * 1024 {
        return Err(crate::Error::Limit);
    }
    let mut document = empty();
    document.id = id(index.root);
    let mut counts = Counts::default();
    let document_kind = if index.elements[index.root].name == t::SPREADSHEET_ROOT {
        DocumentKind::Spreadsheet
    } else {
        DocumentKind::Unknown
    };
    document.kind = match document_kind {
        DocumentKind::Spreadsheet => lc_model::kind::DocumentKind::Spreadsheet,
        DocumentKind::WordProcessing => lc_model::kind::DocumentKind::WordProcessing,
        DocumentKind::Presentation => lc_model::kind::DocumentKind::Presentation,
        DocumentKind::Unknown => lc_model::kind::DocumentKind::Unknown,
    };
    let mut sheet_indices = BTreeMap::new();
    let mut known = BTreeSet::new();
    for (i, e) in index.elements.iter().enumerate() {
        match e.name.as_str() {
            n if n == t::WORKSPACE => {
                sheet_indices.insert(i, document.sheets.len());
                document.sheets.push(Sheet {
                    id: id(i),
                    drawables: Vec::new(),
                    name: index
                        .attr(i, t::ATTR_WORKSPACE_NAME)?
                        .filter(|name| name.len() <= 4096),
                });
                counts.sheets += 1;
            }
            n if n == t::SHAPE => counts.shapes += 1,
            n if n == t::BEZIER => counts.beziers += 1,
            n if n == t::STORAGE => counts.text_storages += 1,
            n if n == t::TABLE => counts.tables += 1,
            n if n == t::GROUP => counts.groups += 1,
            n if n == t::IMAGE => counts.images += 1,
            n if n == t::STICKY => counts.sticky_notes += 1,
            _ => {}
        }
        if kind(&index, i).is_some() {
            known.insert(i);
        }
    }
    let fields = f::Fields::new(&index)?;
    for &i in &known {
        let k = kind(&index, i).ok_or(crate::Error::Corrupt("XML 객체 분류"))?;
        let parent = ancestor(&index, i, |p| known.contains(&p));
        let sheet = ancestor(&index, i, |p| sheet_indices.contains_key(&p));
        let mut parse_error = false;
        let geometry = semantic(f::geometry(&index, i), &mut parse_error)?.flatten();
        let shape = if k == DrawableKind::Shape {
            match semantic(fields.shape(i), &mut parse_error) {
                Ok(s) => s.flatten(),
                Err(crate::Error::Unsupported(_)) => None,
                Err(e) => return Err(e),
            }
        } else {
            None
        };
        let has_path = f::child(&index, i, t::PATH).is_some();
        if k == DrawableKind::Shape && has_path && shape.is_none() {
            unsupported(
                &mut document,
                id(i),
                sheet.map(id),
                k,
                "legacy-path-unsupported",
            );
        }
        if geometry.is_none() {
            unsupported(
                &mut document,
                id(i),
                sheet.map(id),
                k,
                "legacy-geometry-missing",
            );
        }
        document.drawables.insert(
            id(i),
            Drawable {
                id: id(i),
                type_id: 0,
                kind: k,
                children: Vec::new(),
                editable: geometry.is_some() && parent.is_none() && !parse_error,
                observation: Observation {
                    geometry,
                    parent: parent.map(id),
                    ..Default::default()
                },
                shape,
                owned_strokes: Vec::new(),
            },
        );
        if parent.is_none()
            && let Some(sheet) = sheet.and_then(|s| sheet_indices.get(&s)).copied()
        {
            document.sheets[sheet].drawables.push(id(i));
        }
        if k == DrawableKind::Table {
            if let Some(table) = semantic(fields.table(i, id(i)), &mut parse_error)?.flatten() {
                if table
                    .cells
                    .values()
                    .any(|c| matches!(c.value, lc_model::table::CellValue::Unsupported { .. }))
                {
                    unsupported(
                        &mut document,
                        id(i),
                        sheet.map(id),
                        k,
                        "legacy-cell-kind-unsupported",
                    );
                }
                document.tables.insert(id(i), table);
            } else {
                unsupported(
                    &mut document,
                    id(i),
                    sheet.map(id),
                    k,
                    "legacy-table-fields-missing",
                );
            }
        }
        if parse_error {
            unsupported(&mut document, id(i), sheet.map(id), k, "parse-error");
        }
    }
    for &i in &known {
        if let Some(parent) = document.drawables[&id(i)].observation.parent
            && let Some(d) = document.drawables.get_mut(&parent)
        {
            d.children.push(id(i));
        }
    }
    let structural = [
        t::SPREADSHEET_ROOT,
        t::WORKSPACE,
        t::STORAGE,
        t::BEZIER,
        t::GEOMETRY,
        t::NATURAL_SIZE,
        t::SIZE,
        t::POSITION,
        t::PATH,
        t::CURVE,
        t::MEDIA,
        t::CONTENT,
        t::IMAGE,
        t::FILTERED_IMAGE,
        t::UNFILTERED,
        t::DATA,
        t::TABLE_MODEL,
        t::GRID,
        t::COLUMNS,
        t::ROWS,
        t::GRID_COLUMN,
        t::GRID_ROW,
        t::DATASOURCE,
        t::TEXT_CELL,
        t::CELL_TEXT,
        t::EMPTY_CELL,
        t::PARAGRAPH,
        t::LINE_BREAK,
        t::TAB,
        t::TEXT_BODY,
        t::TEXT,
        t::PROPERTY_MAP,
        t::GRAPHIC_STYLE,
        t::GRAPHIC_STYLE_REF,
        t::PARAGRAPH_STYLE,
        t::CHARACTER_STYLE,
        t::STYLE,
        t::FILL,
        t::STROKE,
        t::COLOR,
        t::NULL,
        t::FONT_SIZE,
        t::FONT_NAME,
        t::FONT_COLOR,
        t::BOLD,
        t::ITALIC,
        t::NUMBER,
        t::STRING,
    ];
    let mut text_bytes = 0usize;
    for (i, e) in index.elements.iter().enumerate() {
        if !known.contains(&i) && !structural.contains(&e.name.as_str()) {
            unsupported(
                &mut document,
                id(i),
                ancestor(&index, i, |p| sheet_indices.contains_key(&p)).map(id),
                DrawableKind::Unknown,
                "unknown-xml-element",
            );
        }
        if e.name == t::STORAGE {
            let owner = ancestor(&index, i, |p| known.contains(&p));
            let mut parse_error = false;
            let Some(storage) = semantic(fields.storage(i, id(i)), &mut parse_error)? else {
                let object_id = owner.map(id).unwrap_or(id(i));
                let kind = owner
                    .and_then(|p| kind(&index, p))
                    .unwrap_or(DrawableKind::Unknown);
                unsupported(
                    &mut document,
                    object_id,
                    ancestor(&index, i, |p| sheet_indices.contains_key(&p)).map(id),
                    kind,
                    "parse-error",
                );
                continue;
            };
            text_bytes = text_bytes.saturating_add(storage.text.len());
            for paragraph in &storage.paragraphs {
                text_bytes =
                    text_bytes.saturating_add(paragraph.style.font.as_ref().map_or(0, String::len));
                for run in &paragraph.runs {
                    text_bytes =
                        text_bytes.saturating_add(run.style.font.as_ref().map_or(0, String::len));
                }
            }
            if text_bytes > 64 * 1024 * 1024 {
                return Err(crate::Error::Limit);
            }
            // Labels are decoration: an unreadable list style just leaves them out.
            if let Ok(labels) = fields.list_labels(i)
                && labels.len() == storage.paragraphs.len()
                && labels.iter().any(Option::is_some)
            {
                document.list_labels.insert(id(i), labels);
            }
            document.texts.insert(id(i), storage);
            if let Some(owner) = owner {
                document.text_owners.entry(id(owner)).or_insert(id(i));
            }
        }
    }
    Ok(Legacy {
        document,
        kind: document_kind,
        counts,
        index,
    })
}
pub fn load(source: &dyn ByteSource, package: &Package) -> Result<Document> {
    Ok(open(source, package)?.document)
}
#[cfg(test)]
#[path = "read_tests.rs"]
mod tests;
