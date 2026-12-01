//! Read-only semantic views. Every physical byte remains owned by Graph/source.
use crate::{
    drawable::{Drawable, DrawableKind, Unsupported},
    graph::Graph,
    layout::VerifiedLayout,
    sheet::Sheet,
};
use lc_container::{Error, Result};
use lc_schema as s;
use lc_wire::Value;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Debug)]
pub struct Document {
    pub kind: crate::DocumentKind,
    pub estimated_view: bool,
    pub verified_layout: Option<VerifiedLayout>,
    pub preview: Option<Preview>,
    pub tables: BTreeMap<u64, crate::table::Table>,
    pub texts: BTreeMap<u64, crate::text::TextStorage>,
    pub text_owners: BTreeMap<u64, u64>,
    pub text_boxes: BTreeSet<u64>,
    pub media: crate::media::MediaCatalog,
    pub images: BTreeMap<u64, crate::image::Image>,
    pub id: u64,
    pub sheets: Vec<Sheet>,
    pub drawables: BTreeMap<u64, Drawable>,
    pub unsupported: Vec<Unsupported>,
    pub unknown_type_ids: BTreeMap<u64, usize>,
    /// Plain background colour (8-bit RGB) of the sheets that have one.
    pub sheet_backgrounds: BTreeMap<u64, [u8; 3]>,
    /// Text storage of the title shown above a drawable, by drawable.
    pub titles: BTreeMap<u64, u64>,
    /// List labels (such as "1.") shown before the paragraphs of a text storage.
    pub list_labels: BTreeMap<u64, Vec<Option<String>>>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Preview {
    pub entry: usize,
    pub kind: crate::media::MediaKind,
    pub size: [f64; 2],
    pub sheet: u64,
}
fn body<'a>(graph: &'a Graph<'_>, id: u64) -> Result<(u64, &'a [u8])> {
    let part = graph
        .objects
        .get(&id)
        .and_then(|o| o.records.first())
        .and_then(|i| graph.records.get(*i))
        .and_then(|r| r.parts.first())
        .ok_or(Error::Corrupt("참조 대상 없음"))?;
    Ok((part.type_id, part.payload))
}
fn refs(bytes: &[u8], field: s::FieldSpec) -> Result<Vec<u64>> {
    let m = lc_wire::decode(bytes).map_err(|_| Error::Corrupt("모델 와이어"))?;
    let mut ids = Vec::new();
    for value in field.values(&m).map_err(|_| Error::Corrupt("참조 목록"))? {
        let Value::Bytes(b) = value else {
            return Err(Error::Corrupt("참조 종류"));
        };
        let reference = lc_wire::decode(b).map_err(|_| Error::Corrupt("참조 봉투"))?;
        let values = s::reference::id(&reference).map_err(|_| Error::Corrupt("참조 ID"))?;
        let [Value::Varint(id)] = values.as_slice() else {
            return Err(Error::Corrupt("참조 ID"));
        };
        ids.push(*id);
    }
    Ok(ids)
}
impl Document {
    fn resolve_tables(&mut self, graph: &Graph<'_>) -> Result<()> {
        fn text_length(mut value: &crate::table::CellValue) -> Option<usize> {
            for _ in 0..64 {
                match value {
                    crate::table::CellValue::Formula { stored } => value = stored,
                    crate::table::CellValue::Unsupported { .. } => return None,
                    crate::table::CellValue::Text(text) => return Some(text.len()),
                    _ => return Some(0),
                }
            }
            None
        }
        let ids: Vec<_> = self
            .drawables
            .values()
            .filter(|d| d.kind == DrawableKind::Table)
            .map(|d| d.id)
            .collect();
        let mut remaining_text = 64usize * 1024 * 1024;
        let mut remaining_entries = 1_000_000usize;
        for id in ids {
            let observed = if remaining_entries == 0 || remaining_text == 0 {
                Err(Error::Limit)
            } else {
                crate::table::read(graph, id).and_then(|table| {
                    let size = table.cells.values().try_fold(0usize, |size, cell| {
                        size.checked_add(text_length(&cell.value).unwrap_or(0))
                            .ok_or(Error::Limit)
                    })?;
                    let entries = [
                        table.cells.len(),
                        table.merges.len(),
                        table.row_heights.len(),
                        table.column_widths.len(),
                    ]
                    .into_iter()
                    .try_fold(1usize, |sum, n| sum.checked_add(n).ok_or(Error::Limit))?;
                    if size > remaining_text || entries > remaining_entries {
                        // Stop expanding aliases once the retained document budget is exhausted.
                        remaining_entries = 0;
                        return Err(Error::Limit);
                    }
                    remaining_text -= size;
                    remaining_entries -= entries;
                    Ok(table)
                })
            };
            match observed {
                Ok(table) => {
                    if table
                        .cells
                        .values()
                        .any(|cell| text_length(&cell.value).is_none())
                    {
                        let d = self
                            .drawables
                            .get_mut(&id)
                            .ok_or(Error::Corrupt("표 객체 없음"))?;
                        d.editable = false;
                        self.unsupported.push(Unsupported {
                            object_id: id,
                            sheet: None,
                            kind: DrawableKind::Table,
                            reason: "unsupported-cell",
                            bbox: d
                                .observation
                                .geometry
                                .map(|g| [g.position[0], g.position[1], g.size[0], g.size[1]]),
                        });
                    }
                    self.tables.insert(id, table);
                }
                Err(_) => {
                    let d = self
                        .drawables
                        .get_mut(&id)
                        .ok_or(Error::Corrupt("표 객체 없음"))?;
                    d.editable = false;
                    self.unsupported.push(Unsupported {
                        object_id: id,
                        sheet: None,
                        kind: DrawableKind::Table,
                        reason: "unsupported-table",
                        bbox: d
                            .observation
                            .geometry
                            .map(|g| [g.position[0], g.position[1], g.size[0], g.size[1]]),
                    });
                }
            }
        }
        Ok(())
    }
    pub fn from_graph(graph: &Graph<'_>) -> Result<Self> {
        Self::from_graph_with_kind(graph, crate::DocumentKind::Unknown)
    }
    pub fn from_graph_with_kind(graph: &Graph<'_>, hint: crate::DocumentKind) -> Result<Self> {
        let roots: Vec<_> = graph
            .objects
            .keys()
            .copied()
            .filter(|id| {
                body(graph, *id).is_ok_and(|(t, bytes)| {
                    t == s::document_root::TYPE_ID
                        && refs(bytes, s::document_root::SHEETS).is_ok_and(|ids| {
                            !ids.is_empty()
                                && ids.iter().any(|id| {
                                    body(graph, *id).is_ok_and(|(t, _)| t == s::sheet_root::TYPE_ID)
                                })
                        })
                })
            })
            .collect();
        if !roots.is_empty()
            && graph
                .objects
                .keys()
                .filter(|id| body(graph, **id).is_ok_and(|(t, _)| t == s::document_root::TYPE_ID))
                .count()
                > 1
            && hint == crate::DocumentKind::Unknown
        {
            return Err(Error::Corrupt("문서 루트 개수"));
        }
        // A presentation root uses the same numeric type, but lacks the
        // spreadsheet's field-1 references and has a distinct deck chain.
        let deck = graph.objects.keys().copied().any(|id| {
            body(graph, id).is_ok_and(|(t, bytes)| {
                t == s::document_constants::VIEW_DECK_ROOT_TYPE
                    && refs(bytes, s::view_deck_root::DECK).is_ok_and(|ids| {
                        ids.iter().any(|id| {
                            body(graph, *id).is_ok_and(|(t, bytes)| {
                                t == s::document_constants::VIEW_DECK_TYPE
                                    && crate::geometry::bytes(bytes, s::view_deck::ORDER)
                                        .is_ok_and(|v| v.is_some())
                            })
                        })
                    })
            })
        });
        let hint = if hint != crate::DocumentKind::Unknown {
            hint
        } else if graph
            .objects
            .keys()
            .any(|id| body(graph, *id).is_ok_and(|(t, _)| t == s::view_word_root::TYPE_ID))
        {
            crate::DocumentKind::WordProcessing
        } else if deck {
            crate::DocumentKind::Presentation
        } else {
            hint
        };
        let spreadsheet = hint == crate::DocumentKind::Unknown && roots.len() == 1;
        let kind = if spreadsheet {
            crate::DocumentKind::Spreadsheet
        } else {
            hint
        };
        let verified_layout = VerifiedLayout::read(graph, kind);
        let estimated_root = verified_layout
            .as_ref()
            .map(VerifiedLayout::root)
            .or_else(|| {
                graph.records.iter().find_map(|r| {
                    let id = r.identifier?;
                    let part = r.parts.first()?;
                    if hint == crate::DocumentKind::WordProcessing
                        && part.type_id == s::view_word_root::TYPE_ID
                    {
                        return Some(id);
                    }
                    if hint == crate::DocumentKind::Presentation
                        && part.type_id == s::document_constants::VIEW_DECK_ROOT_TYPE
                        && refs(part.payload, s::view_deck_root::DECK).is_ok_and(|ids| {
                            ids.iter().any(|id| {
                                body(graph, *id).is_ok_and(|(t, bytes)| {
                                    t == s::document_constants::VIEW_DECK_TYPE
                                        && crate::geometry::bytes(bytes, s::view_deck::ORDER)
                                            .is_ok_and(|v| v.is_some())
                                })
                            })
                        })
                    {
                        return Some(id);
                    }
                    None
                })
            });
        let id = if spreadsheet {
            roots[0]
        } else {
            estimated_root
                .or_else(|| graph.records.iter().find_map(|r| r.identifier))
                .unwrap_or(0)
        };
        let mut doc = Self {
            kind,
            estimated_view: !spreadsheet,
            verified_layout,
            preview: None,
            tables: BTreeMap::new(),
            texts: BTreeMap::new(),
            text_owners: BTreeMap::new(),
            text_boxes: BTreeSet::new(),
            media: Default::default(),
            images: BTreeMap::new(),
            id,
            sheets: Vec::new(),
            drawables: BTreeMap::new(),
            unsupported: Vec::new(),
            unknown_type_ids: BTreeMap::new(),
            sheet_backgrounds: BTreeMap::new(),
            titles: BTreeMap::new(),
            list_labels: BTreeMap::new(),
        };
        for record in &graph.records {
            for part in &record.parts {
                if part.type_id != 0
                    && part.type_id != s::document_root::TYPE_ID
                    && part.type_id != s::sheet_root::TYPE_ID
                    && part.type_id != s::package_index::TYPE_ID
                    && part.type_id != s::mask_source::TYPE_ID
                    && DrawableKind::from_type(part.type_id) == DrawableKind::Unknown
                {
                    *doc.unknown_type_ids.entry(part.type_id).or_default() += 1;
                }
            }
        }
        let sheet_ids = if spreadsheet {
            refs(body(graph, id)?.1, s::document_root::SHEETS)?
        } else {
            Vec::new()
        };
        doc.titles = crate::shape::titles(graph);
        let mut edges = sheet_ids.len();
        for id in sheet_ids {
            let sheet = body(graph, id).and_then(|(tid, b)| {
                if tid != s::sheet_root::TYPE_ID {
                    return Err(Error::Corrupt("시트 형식"));
                }
                Ok(Sheet {
                    id,
                    drawables: refs(b, s::sheet_root::DRAWABLES)?,
                    name: crate::style::string(b, s::sheet_root::NAME)
                        .ok()
                        .flatten()
                        .map(str::trim)
                        .filter(|n| !n.is_empty() && n.len() <= 1024)
                        .map(str::to_owned),
                })
            });
            match sheet {
                Ok(sheet) => {
                    edges = edges
                        .checked_add(sheet.drawables.len())
                        .ok_or(Error::Limit)?;
                    if edges > 131072 {
                        return Err(Error::Limit);
                    }
                    if let Some(colour) = body(graph, id)
                        .ok()
                        .and_then(|(_, b)| crate::shape::sheet_background(graph, b))
                    {
                        doc.sheet_backgrounds.insert(id, colour);
                    }
                    doc.sheets.push(sheet);
                }
                Err(_) => doc.unsupported.push(Unsupported {
                    object_id: id,
                    sheet: Some(id),
                    kind: DrawableKind::Unknown,
                    reason: "parse-error",
                    bbox: None,
                }),
            }
        }
        // Include detached known drawables too; never attach them to an invented sheet.
        for (&id, object) in &graph.objects {
            let (tid, b) = body(graph, id)?;
            let kind = DrawableKind::from_type(tid);
            if kind == DrawableKind::Unknown {
                continue;
            }
            let mut editable = object.editable;
            let children = if kind == DrawableKind::Group {
                match refs(b, s::group_item::CHILDREN) {
                    Ok(children) => children,
                    Err(_) => {
                        editable = false;
                        doc.unsupported.push(Unsupported {
                            object_id: id,
                            sheet: None,
                            kind,
                            reason: "parse-error",
                            bbox: None,
                        });
                        Vec::new()
                    }
                }
            } else {
                Vec::new()
            };
            edges = edges.checked_add(children.len()).ok_or(Error::Limit)?;
            if edges > 131072 {
                return Err(Error::Limit);
            }
            let mut observation = match crate::geometry::observe(graph, id, kind) {
                Ok(o) => o,
                Err(_) => {
                    editable = false;
                    doc.unsupported.push(Unsupported {
                        object_id: id,
                        sheet: None,
                        kind,
                        reason: "parse-error",
                        bbox: None,
                    });
                    Default::default()
                }
            };
            let shape = if kind == DrawableKind::Shape {
                match crate::shape::observe(graph, id) {
                    Ok((shape, flips)) => {
                        if let Some(g) = &mut observation.geometry {
                            g.flip_x = flips[0];
                            g.flip_y = flips[1];
                        }
                        shape
                    }
                    Err(_) => {
                        doc.unsupported.push(Unsupported {
                            object_id: id,
                            sheet: None,
                            kind,
                            reason: "unsupported-shape",
                            bbox: observation
                                .geometry
                                .map(|g| [g.position[0], g.position[1], g.size[0], g.size[1]]),
                        });
                        None
                    }
                }
            } else {
                None
            };
            doc.drawables.insert(
                id,
                Drawable {
                    id,
                    type_id: tid,
                    kind,
                    children,
                    editable,
                    observation,
                    shape,
                    owned_strokes: Vec::new(),
                },
            );
        }
        let owners: Vec<_> = doc
            .drawables
            .values()
            .filter(|d| d.kind == DrawableKind::Shape)
            .filter_map(|d| d.observation.parent.map(|p| (p, d.id)))
            .collect();
        for (parent, stroke) in owners {
            if let Some(group) = doc.drawables.get_mut(&parent)
                && group.observation.freehand
            {
                group.owned_strokes.push(stroke);
                if !group.children.contains(&stroke) {
                    doc.unsupported.push(Unsupported {
                        object_id: stroke,
                        sheet: None,
                        kind: DrawableKind::Shape,
                        reason: "unknown-z-order",
                        bbox: None,
                    });
                }
            }
        }
        let mut membership = BTreeMap::new();
        if doc.estimated_view {
            doc.sheets = crate::canvas_guess::canvases(graph, &doc.drawables, estimated_root)?;
            for drawable in doc.drawables.values_mut() {
                drawable.editable = false;
            }
        }
        let mut visits = 0usize;
        for sheet in &doc.sheets {
            let mut stack: Vec<_> = sheet.drawables.iter().rev().copied().collect();
            let mut seen = BTreeSet::new();
            while let Some(id) = stack.pop() {
                visits += 1;
                if visits > 131072 {
                    return Err(Error::Limit);
                }
                if !seen.insert(id) {
                    continue;
                }
                membership.entry(id).or_insert(sheet.id);
                if let std::collections::btree_map::Entry::Vacant(entry) = doc.drawables.entry(id) {
                    let (tid, _) = body(graph, id).unwrap_or((0, &[]));
                    entry.insert(Drawable {
                        id,
                        type_id: tid,
                        kind: DrawableKind::Unknown,
                        children: Vec::new(),
                        editable: false,
                        observation: Default::default(),
                        shape: None,
                        owned_strokes: Vec::new(),
                    });
                    doc.unsupported.push(Unsupported {
                        object_id: id,
                        sheet: Some(sheet.id),
                        kind: DrawableKind::Unknown,
                        reason: if tid == 0 {
                            "parse-error"
                        } else {
                            "unknown-type"
                        },
                        bbox: None,
                    });
                }
                if let Some(d) = doc.drawables.get(&id) {
                    stack.extend(d.owned_strokes.iter().rev());
                    stack.extend(d.children.iter().rev());
                }
            }
        }
        for d in doc.drawables.values() {
            if matches!(d.kind, DrawableKind::Media | DrawableKind::Chart) {
                doc.unsupported.push(Unsupported {
                    object_id: d.id,
                    sheet: membership.get(&d.id).copied(),
                    kind: d.kind,
                    reason: "not-in-v1",
                    bbox: d
                        .observation
                        .geometry
                        .map(|g| [g.position[0], g.position[1], g.size[0], g.size[1]]),
                });
            }
        }
        doc.resolve_text(graph)?;
        if doc.kind == crate::DocumentKind::WordProcessing {
            // This is an explicitly estimated wrapping canvas, not page layout.
            // The storage identity and body association come from field evidence.
            for record in &graph.records {
                let Some(root_id) = record.identifier else {
                    continue;
                };
                let Some(part) = record.parts.first() else {
                    continue;
                };
                if part.type_id != s::view_word_root::TYPE_ID {
                    continue;
                }
                let Ok(ids) = refs(part.payload, s::view_word_root::BODY) else {
                    continue;
                };
                let [storage_id] = ids.as_slice() else {
                    continue;
                };
                let Some(storage) = doc.texts.get(storage_id) else {
                    continue;
                };
                let lines = storage.text.chars().filter(|c| *c == '\n').count()
                    + storage.text.chars().count() / 35
                    + 1;
                let size = [600., (lines as f64 * 24. + 48.).clamp(120., 100_000.)];
                // The evidenced root is not a shared drawable, so its own source
                // ID is safe and keeps the fallback identity stable.
                if doc.drawables.contains_key(&root_id) {
                    continue;
                }
                doc.text_owners.insert(root_id, *storage_id);
                doc.drawables.insert(
                    root_id,
                    Drawable {
                        id: root_id,
                        type_id: part.type_id,
                        kind: DrawableKind::Shape,
                        children: Vec::new(),
                        editable: false,
                        observation: crate::geometry::Observation {
                            geometry: Some(crate::geometry::Geometry {
                                position: [0., 0.],
                                size,
                                rotation_degrees: 0.,
                                flip_x: false,
                                flip_y: false,
                            }),
                            ..Default::default()
                        },
                        shape: None,
                        owned_strokes: Vec::new(),
                    },
                );
                doc.sheets.insert(
                    0,
                    Sheet {
                        id: root_id,
                        drawables: vec![root_id],
                        name: None,
                    },
                );
                membership.insert(root_id, root_id);
            }
        }
        doc.resolve_tables(graph)?;
        for u in &mut doc.unsupported {
            if u.sheet.is_none() {
                u.sheet = membership.get(&u.object_id).copied();
            }
        }
        Ok(doc)
    }
    pub fn count(&self, kind: DrawableKind) -> usize {
        self.drawables.values().filter(|d| d.kind == kind).count()
    }
}

/// Container-only fixtures need not contain semantic wire payloads.
pub fn load(
    source: &dyn lc_container::ByteSource,
    package: &lc_container::Package,
) -> Result<Option<Document>> {
    load_with_path(source, package, std::path::Path::new(""))
}
pub fn load_with_path(
    source: &dyn lc_container::ByteSource,
    package: &lc_container::Package,
    path: &std::path::Path,
) -> Result<Option<Document>> {
    Ok(load_iwa(source, package, path, false)?.map(|loaded| loaded.document))
}

#[derive(Debug)]
pub struct LoadedIwa {
    pub document: Document,
    /// Decoded IWA streams by physical package entry, when small enough to retain.
    pub entries: Option<BTreeMap<usize, Vec<u8>>>,
}

/// Load a model and optionally keep its validated, decoded IWA streams.
/// Large inputs still return the model. Media bytes are not retained here.
pub fn load_with_entry_snapshot(
    source: &dyn lc_container::ByteSource,
    package: &lc_container::Package,
    path: &std::path::Path,
) -> Result<Option<LoadedIwa>> {
    load_iwa(source, package, path, true)
}

fn load_iwa(
    source: &dyn lc_container::ByteSource,
    package: &lc_container::Package,
    path: &std::path::Path,
    retain_entries: bool,
) -> Result<Option<LoadedIwa>> {
    use lc_container::iwa;

    // Count entries, archives and messages to bound retained framing metadata.
    // Larger inputs still use the same framing and object validation limits.
    const FRAME_CACHE_UNITS: usize = 16_384;
    const SNAPSHOT_MAX_ENTRIES: usize = 2_048;
    const SNAPSHOT_MAX_CAPACITY: usize = 4 * 1024 * 1024;
    const PREFETCH_ENTRIES: usize = 32;
    let entries = package
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.name.starts_with("Index/") && e.name.ends_with(".iwa"));
    // Set each disjoint slot once before borrowing its bytes for the graph.
    let mut streams = vec![Vec::new(); entries.clone().count()];
    let mut raw_entries = Vec::with_capacity(streams.len());
    let mut frame_cache = Some(Vec::new());
    let mut cache_units = 0usize;
    let mut size = 0usize;
    let mut has_root = false;
    let mut has_drawables = false;
    let mut remaining = entries.clone();
    for (ordinal, slot) in streams.iter_mut().enumerate() {
        if ordinal.is_multiple_of(PREFETCH_ENTRIES) {
            source.prefetch(&mut remaining.clone().take(PREFETCH_ENTRIES).filter_map(
                |(_, entry)| {
                    let range = entry.stored_range()?;
                    Some((range.start, usize::try_from(range.end - range.start).ok()?))
                },
            ));
        }
        let (index, entry) = remaining.next().ok_or(Error::Corrupt("문서 항목 누락"))?;
        if entry.method != 0 {
            return Err(Error::Unsupported("압축된 IWA 항목"));
        }
        *slot = iwa::decode_chunks(&entry.read(source)?)?;
        let raw = slot.as_slice();
        size = size.checked_add(raw.len()).ok_or(Error::Limit)?;
        if size > 64 * 1024 * 1024 {
            return Err(Error::Limit);
        }
        let archives = iwa::decode_archives(raw)?;
        has_root |= archives.iter().any(|a| {
            a.messages.iter().any(|m| {
                m.type_id == s::document_root::TYPE_ID || m.type_id == s::view_word_root::TYPE_ID
            })
        });
        has_drawables |= archives.iter().any(|a| {
            a.messages
                .iter()
                .any(|m| DrawableKind::from_type(m.type_id) != DrawableKind::Unknown)
        });
        if let Some(cached) = &mut frame_cache {
            cache_units +=
                1 + archives.len() + archives.iter().map(|a| a.messages.len()).sum::<usize>();
            if cache_units <= FRAME_CACHE_UNITS {
                cached.push((index, archives));
            } else {
                frame_cache = None;
            }
        }
        raw_entries.push((index, raw));
    }
    let hint = crate::DocumentKind::from_path(path);
    if !has_root
        && !has_drawables
        && hint == crate::DocumentKind::Unknown
        && crate::canvas_guess::preview(source, package, &Graph::default())?.is_none()
    {
        return Ok(None);
    }
    let mut graph = Graph::default();
    // Defer payload validation until every entry's framing is checked and
    // container-only inputs have returned.
    if let Some(cached) = frame_cache {
        for (index, archives) in cached {
            graph.insert_archives(index, archives)?;
        }
    } else {
        for (index, raw) in raw_entries {
            graph.insert_entry(index, raw)?;
        }
    }
    let mut document = Document::from_graph_with_kind(&graph, hint)?;
    document.resolve_media(&graph, package, source)?;
    if document.estimated_view {
        document.preview = crate::canvas_guess::preview(source, package, &graph)?;
        if let Some(preview) = &document.preview {
            document.sheets.insert(
                0,
                Sheet {
                    id: preview.sheet,
                    drawables: Vec::new(),
                    name: None,
                },
            );
        }
    }
    drop(graph);
    let entries = if retain_entries
        && streams.len() <= SNAPSHOT_MAX_ENTRIES
        && streams
            .iter()
            .try_fold(0usize, |total, stream| {
                let capacity = total.checked_add(stream.capacity())?;
                (capacity <= SNAPSHOT_MAX_CAPACITY).then_some(capacity)
            })
            .is_some()
    {
        Some(entries.map(|(index, _)| index).zip(streams).collect())
    } else {
        None
    };
    Ok(Some(LoadedIwa { document, entries }))
}
