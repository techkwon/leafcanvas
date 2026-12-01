//! Replays a bounded op log against the immutable original. Media is range read
//! through the save plan; it is never flattened into a whole-file buffer.
use super::Viewer;
use lc_container::{ByteSource, Error, Format, Package, SavePlan, Segment};
use lc_edit::{EditOp, ImageSource};
use lc_model::table::{CellControl, CellValue};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveMode {
    ReplaceAllowed,
    NewCopy,
}

#[derive(Clone)]
struct Shared(Rc<dyn ByteSource>);
impl ByteSource for Shared {
    fn len(&self) -> lc_container::Result<u64> {
        self.0.len()
    }
    fn read_at(&self, offset: u64, out: &mut [u8]) -> lc_container::Result<()> {
        self.0.read_at(offset, out)
    }
    fn prefetch(&self, ranges: &mut dyn Iterator<Item = (u64, usize)>) {
        self.0.prefetch(ranges);
    }
}
struct Planned {
    original: Shared,
    segments: Vec<Segment>,
    len: u64,
}
fn segments(plan: &SavePlan) -> Vec<Segment> {
    plan.segments
        .iter()
        .map(|s| match s {
            Segment::CopyRange { offset, len } => Segment::CopyRange {
                offset: *offset,
                len: *len,
            },
            Segment::Bytes(b) => Segment::Bytes(b.clone()),
        })
        .collect()
}
impl ByteSource for Planned {
    fn len(&self) -> lc_container::Result<u64> {
        Ok(self.len)
    }
    fn read_at(&self, offset: u64, out: &mut [u8]) -> lc_container::Result<()> {
        if offset.checked_add(out.len() as u64).ok_or(Error::Limit)? > self.len {
            return Err(Error::Corrupt("저장 범위"));
        }
        let mut position = 0u64;
        let mut written = 0;
        for segment in &self.segments {
            let size = match segment {
                Segment::CopyRange { len, .. } => *len,
                Segment::Bytes(b) => b.len() as u64,
            };
            let end = position.checked_add(size).ok_or(Error::Limit)?;
            let start = offset.max(position);
            let stop = end.min(offset + out.len() as u64);
            if start < stop {
                let n = usize::try_from(stop - start).map_err(|_| Error::Limit)?;
                let local = start - position;
                match segment {
                    Segment::CopyRange { offset, .. } => self.original.read_at(
                        offset.checked_add(local).ok_or(Error::Limit)?,
                        &mut out[written..written + n],
                    )?,
                    Segment::Bytes(b) => {
                        let local = usize::try_from(local).map_err(|_| Error::Limit)?;
                        out[written..written + n].copy_from_slice(&b[local..local + n]);
                    }
                }
                written += n;
            }
            position = end;
            if written == out.len() {
                return Ok(());
            }
        }
        if written == out.len() {
            Ok(())
        } else {
            Err(Error::Corrupt("저장 조각 길이"))
        }
    }
}

pub struct Editor {
    original: Shared,
    filename: String,
    pub(crate) viewer: Viewer,
    save: SavePlan,
    /// Final token ID -> stable logical ID, used only for legacy XML.
    ids: BTreeMap<u64, u64>,
    keynote_move_enabled: bool,
    resize_target: Option<u64>,
    placement_target: Option<u64>,
    placement_positions: BTreeMap<u64, [f64; 2]>,
    resize_sizes: BTreeMap<u64, [f64; 2]>,
    layout_text_enabled: bool,
    layout_text_targets: BTreeSet<u64>,
}
impl Editor {
    /// A document wrapped in an ordinary ZIP is edited as its rebuilt
    /// single-file package; saving never writes back into the wrapper.
    pub fn open(source: Box<dyn ByteSource>, filename: &str) -> lc_container::Result<Self> {
        let opened = lc_container::Opened::new(source, true)?;
        let name = opened.document_path(std::path::Path::new(filename));
        Self::open_parsed(opened.source, opened.package, &name.to_string_lossy())
    }
    pub(crate) fn open_parsed(
        source: Box<dyn ByteSource>,
        package: Package,
        filename: &str,
    ) -> lc_container::Result<Self> {
        let original = Shared(Rc::from(source));
        let viewer = Viewer::open_package(Box::new(original.clone()), package, filename, true)?;
        let mut editor = Self {
            save: SavePlan::unchanged(original.len()?),
            original,
            filename: filename.into(),
            viewer,
            ids: BTreeMap::new(),
            keynote_move_enabled: false,
            resize_target: None,
            placement_target: None,
            placement_positions: BTreeMap::new(),
            resize_sizes: BTreeMap::new(),
            layout_text_enabled: false,
            layout_text_targets: BTreeSet::new(),
        };
        editor.layout_text_targets = editor.discover_layout_text();
        (editor.resize_sizes, editor.placement_positions) = editor.discover_resize();
        Ok(editor)
    }
    fn discover_resize(&self) -> (BTreeMap<u64, [f64; 2]>, BTreeMap<u64, [f64; 2]>) {
        let mut targets = BTreeMap::new();
        let mut positions = BTreeMap::new();
        if self.viewer.saved_preview_only || !self.keynote_move_available() {
            return (targets, positions);
        }
        let doc = &self.viewer.document;
        let Some(lc_model::layout::VerifiedLayout::Presentation(deck)) = &doc.verified_layout
        else {
            return (targets, positions);
        };
        let candidates: BTreeSet<_> = deck
            .slides
            .iter()
            .flat_map(|s| &s.drawables)
            .take(131_072)
            .filter(|id| doc.images.contains_key(*id))
            .take(32)
            .copied()
            .collect();
        if candidates.is_empty() {
            return (targets, positions);
        }
        let Ok(entries) = self.iwa_entries() else {
            return (targets, positions);
        };
        let Ok(graph) = lc_edit::graph(entries.as_ref()) else {
            return (targets, positions);
        };
        for id in candidates
            .into_iter()
            .take(131_072 / graph.records.len().max(1))
        {
            if let Some(geometry) = doc.drawables.get(&id).and_then(|d| d.observation.geometry)
                && [2., 0.5].into_iter().any(|factor| {
                    lc_edit::keynote_resize_eligible(
                        &graph,
                        doc,
                        id,
                        geometry.size.map(|n| n * factor),
                    )
                })
            {
                targets.insert(id, geometry.size);
                if geometry
                    .position
                    .into_iter()
                    .all(|v| v.is_finite() && f64::from(v as f32) == v)
                    && lc_edit::keynote_move_refusal(&graph, doc, id).is_none()
                {
                    positions.insert(id, geometry.position);
                }
            }
        }
        (targets, positions)
    }

    pub fn enable_keynote_resize(&mut self, target: &str) -> lc_container::Result<Value> {
        let id = target
            .parse::<u64>()
            .ok()
            .filter(|id| id.to_string() == target && self.resize_sizes.contains_key(id))
            .ok_or(Error::Unsupported("크기를 변경할 수 없는 그림입니다"))?;
        if self.placement_target.is_some()
            || self.keynote_move_enabled
            || self.layout_text_enabled
            || self.resize_target.is_some_and(|selected| selected != id)
        {
            return Err(Error::Unsupported("다른 편집 시험이 활성화되어 있습니다"));
        }
        self.resize_target = Some(id);
        Ok(self.info())
    }
    pub fn enable_keynote_placement(&mut self, target: &str) -> lc_container::Result<Value> {
        let id = target
            .parse::<u64>()
            .ok()
            .filter(|id| id.to_string() == target && self.placement_positions.contains_key(id))
            .ok_or(Error::Unsupported("배치를 변경할 수 없는 그림입니다"))?;
        if self.keynote_move_enabled
            || self.layout_text_enabled
            || self.resize_target.is_some()
            || self.placement_target.is_some_and(|selected| selected != id)
        {
            return Err(Error::Unsupported("다른 편집 시험이 활성화되어 있습니다"));
        }
        self.placement_target = Some(id);
        Ok(self.info())
    }
    fn discover_layout_text(&self) -> BTreeSet<u64> {
        use lc_model::{DocumentKind, DrawableKind, layout::VerifiedLayout};
        let doc = &self.viewer.document;
        let hint = DocumentKind::from_path(std::path::Path::new(&self.filename));
        if self.viewer.saved_preview_only
            || self.viewer.package.format() != Format::Iwa
            || hint != doc.kind
        {
            return BTreeSet::new();
        }
        let mut ids = BTreeSet::new();
        match (hint, &doc.verified_layout) {
            (DocumentKind::WordProcessing, Some(VerifiedLayout::WordBody(body))) => {
                ids.insert(body.root);
            }
            (DocumentKind::Presentation, Some(VerifiedLayout::Presentation(deck))) => {
                for id in deck.slides.iter().flat_map(|s| &s.drawables) {
                    if doc.text_owners.contains_key(id)
                        && doc
                            .drawables
                            .get(id)
                            .is_some_and(|d| d.kind == DrawableKind::Shape)
                    {
                        ids.insert(*id);
                        // Enumerate the first distinct shape owners in slide order.
                        // Each selected owner is still checked against the entire graph.
                        if ids.len() == 32 {
                            break;
                        }
                    }
                }
            }
            _ => return ids,
        }
        if ids.is_empty() {
            return ids;
        }
        let Ok(entries) = self.iwa_entries() else {
            return BTreeSet::new();
        };
        let Ok(graph) = lc_edit::graph(entries.as_ref()) else {
            return BTreeSet::new();
        };
        // Try candidate IDs in stable order within the remaining scan budget.
        // Running out of work leaves earlier successful checks intact.
        let checks = 131_072 / graph.records.len().max(1);
        ids.into_iter()
            .take(checks)
            .filter(|id| lc_edit::layout_text_eligible(&graph, doc, *id))
            .collect()
    }
    pub fn enable_layout_text(&mut self) -> lc_container::Result<Value> {
        if self.placement_target.is_some()
            || self.resize_target.is_some()
            || self.layout_text_targets.is_empty()
            || self.keynote_move_enabled
        {
            return Err(Error::Unsupported(
                "이 문서는 글 편집 시험을 지원하지 않습니다",
            ));
        }
        self.layout_text_enabled = true;
        Ok(self.info())
    }
    pub fn layout_text(&self, target: &str) -> lc_container::Result<&str> {
        let id = target
            .parse::<u64>()
            .ok()
            .filter(|id| self.layout_text_enabled && self.layout_text_targets.contains(id))
            .ok_or(Error::Unsupported("확인된 글 편집 대상이 아닙니다"))?;
        self.viewer
            .document
            .text_owners
            .get(&id)
            .and_then(|s| self.viewer.document.texts.get(s))
            .map(|model| model.text.as_str())
            .ok_or(Error::Corrupt("글 편집 대상 누락"))
    }
    fn keynote_move_available(&self) -> bool {
        lc_model::DocumentKind::from_path(std::path::Path::new(&self.filename))
            == lc_model::DocumentKind::Presentation
            && self.viewer.package.format() == Format::Iwa
            && self.viewer.document.kind == lc_model::DocumentKind::Presentation
            && matches!(
                &self.viewer.document.verified_layout,
                Some(lc_model::layout::VerifiedLayout::Presentation(deck)) if !deck.slides.is_empty()
            )
    }
    pub fn enable_keynote_move(&mut self) -> lc_container::Result<Value> {
        if self.placement_target.is_some()
            || self.resize_target.is_some()
            || self.layout_text_enabled
            || self.viewer.saved_preview_only
            || !self.keynote_move_available()
        {
            return Err(Error::Unsupported(
                "이 파일은 실험적인 발표 객체 이동을 지원하지 않습니다",
            ));
        }
        self.keynote_move_enabled = true;
        Ok(self.info())
    }
    pub fn replay(&mut self, json: &str) -> lc_edit::Result<Value> {
        if self.viewer.saved_preview_only {
            return Err(lc_edit::Error::Refused {
                code: "kind-read-only",
            });
        }
        if json.len() > 80 * 1024 * 1024 {
            return Err(Error::Limit.into());
        }
        let ops: Vec<EditOp> =
            serde_json::from_str(json).map_err(|_| Error::Corrupt("편집 연산 형식"))?;
        if ops.len() > lc_edit::MAX_EDIT_OPS {
            return Err(Error::Limit.into());
        }
        let ops = if let Some(target) = self.placement_target {
            normalize_placement(
                target,
                self.placement_positions[&target],
                self.resize_sizes[&target],
                &ops,
            )?
        } else if let Some(target) = self.resize_target {
            let original = self.resize_sizes[&target];
            let mut current = original;
            for op in &ops {
                let EditOp::Resize { id, w, h } = op else {
                    return Err(lc_edit::Error::Refused {
                        code: "experimental-resize-only",
                    });
                };
                let wanted = [*w, *h];
                if *id != target
                    || !lc_edit::uniform_image_resize(current, wanted)
                    || (wanted != original && !lc_edit::uniform_image_resize(original, wanted))
                {
                    return Err(lc_edit::Error::Refused {
                        code: "layout-resize-image",
                    });
                }
                current = wanted;
            }
            if current == original {
                Vec::new()
            } else {
                vec![EditOp::Resize {
                    id: target,
                    w: current[0],
                    h: current[1],
                }]
            }
        } else {
            ops
        };
        if self.layout_text_enabled && !ops.iter().all(|op|matches!(op,EditOp::SetText{id,collapse_runs:false,..} if self.layout_text_targets.contains(id))) {
            return Err(lc_edit::Error::Refused{code:"kind-read-only"});
        }
        if self.keynote_move_enabled && !ops.iter().all(|op| matches!(op, EditOp::Move { .. })) {
            return Err(lc_edit::Error::Refused {
                code: "kind-read-only",
            });
        }
        if ops.iter().any(|op| {
            matches!(
                op,
                EditOp::AddImage {
                    source: ImageSource::Path(_),
                    ..
                }
            )
        }) {
            return Err(lc_edit::Error::Refused {
                code: "file-bytes-required",
            });
        }
        // Release the old edit buffers before building the replacement view.
        if self.placement_target.is_none()
            && self.resize_target.is_none()
            && !self.keynote_move_enabled
            && !self.layout_text_enabled
        {
            self.viewer.iwa_entries = None;
        }
        let package = Package::open(&self.original)?;
        let path = std::path::Path::new(&self.filename);
        let plan = if self.placement_target.is_some() && !ops.is_empty() {
            let planner = match ops.as_slice() {
                [EditOp::Move { .. }] => lc_edit::plan_layout_move,
                [EditOp::Resize { .. }] => lc_edit::plan_layout_resize,
                _ => lc_edit::plan_layout_placement,
            };
            planner(&self.original, &package, &ops, path)?
        } else if self.resize_target.is_some() && !ops.is_empty() {
            lc_edit::plan_layout_resize(&self.original, &package, &ops, path)?
        } else if self.layout_text_enabled && !ops.is_empty() {
            lc_edit::plan_layout_text(&self.original, &package, &ops, path)?
        } else if self.keynote_move_enabled && !ops.is_empty() {
            lc_edit::plan_layout_move(&self.original, &package, &ops, path)?
        } else {
            // The existing empty log restores the immutable original for undo.
            lc_edit::plan_with_path(&self.original, &package, &ops, path)?
        };
        let mut len = 0u64;
        for part in &plan.save.segments {
            len = len
                .checked_add(match part {
                    Segment::CopyRange { len, .. } => *len,
                    Segment::Bytes(b) => b.len() as u64,
                })
                .ok_or(Error::Limit)?;
        }
        let source = Planned {
            original: self.original.clone(),
            segments: segments(&plan.save),
            len,
        };
        if (self.placement_target.is_some() || self.resize_target.is_some()) && !ops.is_empty() {
            let saved = Package::open(&source)?;
            let verify = match ops.as_slice() {
                [EditOp::Move { .. }] => lc_edit::verify::verify_layout_move,
                [EditOp::Resize { .. }] => lc_edit::verify::verify_layout_resize,
                _ => lc_edit::verify::verify_layout_placement,
            };
            let report = verify(&self.original, &package, &source, &saved, &ops, path)?;
            if report.l0 || !report.l1 || report.l2 != Some(true) || report.l3 != Some(true) {
                return Err(Error::Corrupt("그림 크기 변경 사본 검증 실패").into());
            }
        }
        if self.layout_text_enabled && !ops.is_empty() {
            let saved = Package::open(&source)?;
            let report = lc_edit::verify::verify_layout_text(
                &self.original,
                &package,
                &source,
                &saved,
                &ops,
                path,
            )?;
            if !report.l1 || report.l2 != Some(true) || report.l3 != Some(true) {
                return Err(Error::Corrupt("글 편집 사본 검증 실패").into());
            }
        }
        let mut next = Viewer::open_document(Box::new(source), &self.filename, true)?;
        next.edited = !ops.is_empty();
        let paths = plan.creation_paths.iter().map(|c| json!({"id":c.id.to_string(), "path":c.path, "strategy":c.strategy,
            "exemplar":c.exemplar.map(|n|n.to_string()), "l4":if c.strategy=="same-entry-same-kind" || c.strategy=="legacy-clone" {"passed"} else {"unconfirmed"}})).collect::<Vec<_>>();
        self.ids = plan
            .object_ids
            .into_iter()
            .map(|(logical, physical)| (physical, logical))
            .collect();
        self.viewer = next;
        self.save = plan.save;
        Ok(json!({"info":self.info(),"creationPaths":paths}))
    }
    /// Document name after any wrapper was removed.
    pub fn filename(&self) -> &str {
        &self.filename
    }
    /// Length of the logical original that save ranges refer to.
    pub fn source_len(&self) -> lc_container::Result<u64> {
        self.original.len()
    }
    pub fn save_plan(&self) -> &SavePlan {
        &self.save
    }
    pub(crate) fn allow_save(&self) -> lc_container::Result<()> {
        if self.viewer.saved_preview_only {
            return Err(Error::Unsupported("저장된 미리보기는 읽기 전용입니다"));
        }
        Ok(())
    }
    /// Stream from the retained source handle, including when the input path was replaced.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn save_atomic(&self, path: &std::path::Path) -> lc_container::Result<()> {
        match self.save_mode(path)? {
            SaveMode::ReplaceAllowed => self.save.write_atomic(&self.original, path),
            SaveMode::NewCopy => self.save.write_atomic_new(&self.original, path),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn save_atomic_with(
        &self,
        path: &std::path::Path,
        publish: impl FnOnce(&std::path::Path, &std::path::Path, SaveMode) -> lc_container::Result<()>,
    ) -> lc_container::Result<()> {
        let mode = self.save_mode(path)?;
        self.save
            .write_atomic_with(&self.original, path, |temporary, destination| {
                publish(temporary, destination, mode)
            })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn save_mode(&self, path: &std::path::Path) -> lc_container::Result<SaveMode> {
        self.allow_save()?;
        if self.layout_text_enabled {
            if lc_model::DocumentKind::from_path(path) != self.viewer.document.kind {
                return Err(Error::Unsupported(
                    "원본과 같은 확장자의 새 사본으로 저장해 주세요",
                ));
            }
            return Ok(SaveMode::NewCopy);
        }
        if self.placement_target.is_some()
            || self.keynote_move_enabled
            || self.resize_target.is_some()
        {
            if lc_model::DocumentKind::from_path(path) != lc_model::DocumentKind::Presentation {
                return Err(Error::Unsupported(
                    "발표 편집 복사본은 새 .key 파일로 저장해 주세요",
                ));
            }
            return Ok(SaveMode::NewCopy);
        }
        if self.viewer.document.kind == lc_model::DocumentKind::Spreadsheet
            && !path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("numbers"))
        {
            return Err(Error::Unsupported("학습지는 .numbers 파일로 저장해 주세요"));
        }
        Ok(SaveMode::ReplaceAllowed)
    }
    fn stable(&self, physical: u64) -> String {
        self.ids
            .get(&physical)
            .copied()
            .unwrap_or(physical)
            .to_string()
    }
    fn iwa_entries(&self) -> lc_edit::Result<Cow<'_, BTreeMap<usize, Vec<u8>>>> {
        if let Some(entries) = &self.viewer.iwa_entries {
            return Ok(Cow::Borrowed(entries));
        }
        lc_edit::read_entries(&self.viewer.package, self.viewer.source.as_ref()).map(Cow::Owned)
    }

    pub fn info(&self) -> Value {
        let mut info = self.viewer.info();
        let entries = if self.viewer.package.format() == Format::Iwa {
            self.iwa_entries().ok()
        } else {
            None
        };
        let graph = entries
            .as_ref()
            .and_then(|entries| lc_edit::graph(entries.as_ref()).ok());
        if let Some(sheets) = info["sheets"].as_array_mut() {
            for sheet in sheets {
                if let Some(id) = sheet["id"].as_str().and_then(|s| s.parse().ok()) {
                    if let Some(g) = &graph {
                        sheet["insertions"] = json!({"text":lc_edit::creation_eligibility(g,&self.viewer.document,id,true),"image":lc_edit::creation_eligibility(g,&self.viewer.document,id,false)});
                    }
                    sheet["id"] = json!(self.stable(id));
                }
            }
        }
        info["keynoteResizeTargets"] = json!(
            self.resize_sizes
                .keys()
                .map(u64::to_string)
                .collect::<Vec<_>>()
        );
        info["keynotePlacementTargets"] = json!(
            self.placement_positions
                .keys()
                .map(u64::to_string)
                .collect::<Vec<_>>()
        );
        info["keynotePlacementTarget"] = json!(self.placement_target.map(|id| id.to_string()));
        info["keynoteResizeTarget"] = json!(self.resize_target.map(|id| id.to_string()));
        info["keynoteMoveAvailable"] = json!(self.keynote_move_available());
        info["keynoteMoveEnabled"] = json!(self.keynote_move_enabled);
        info["layoutTextEnabled"] = json!(self.layout_text_enabled);
        info["layoutTextTargets"] = json!(
            self.layout_text_targets
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
        );
        info["readOnly"] = json!(
            self.placement_target.is_none()
                && self.resize_target.is_none()
                && !self.keynote_move_enabled
                && !self.layout_text_enabled
                && self.viewer.document.kind != lc_model::DocumentKind::Spreadsheet
        );
        info
    }
    pub fn sheet_svg(&self, n: usize) -> lc_container::Result<Value> {
        Ok(self.stabilize_sheet_svg(self.viewer.sheet_svg(n)?))
    }
    fn stabilize_sheet_svg(&self, mut value: Value) -> Value {
        if !self.ids.is_empty() {
            // One pass over the markup: a legacy edit can renumber every later
            // object, so replacing per identifier would rescan the sheet each time.
            let xml = value["svg"].as_str().unwrap_or_default();
            let mut out = String::with_capacity(xml.len());
            let mut rest = xml;
            while let Some(at) = ["data-lc-id=\"", "data-lc-table=\""]
                .iter()
                .filter_map(|name| rest.find(name).map(|i| i + name.len()))
                .min()
            {
                out.push_str(&rest[..at]);
                rest = &rest[at..];
                let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
                match rest[..digits].parse::<u64>() {
                    Ok(physical) if rest[digits..].starts_with('"') => {
                        out.push_str(&self.stable(physical));
                    }
                    _ => out.push_str(&rest[..digits]),
                }
                rest = &rest[digits..];
            }
            out.push_str(rest);
            value["svg"] = json!(out);
            if let Some(ids) = value["objectIds"].as_array_mut() {
                for id in ids {
                    if let Some(n) = id.as_str().and_then(|s| s.parse().ok()) {
                        *id = json!(self.stable(n));
                    }
                }
            }
        }
        value
    }
    pub fn unsupported(&self) -> Value {
        let mut value = self.viewer.unsupported();
        if let Some(items) = value.as_array_mut() {
            for item in items {
                for key in ["objectId", "sheetId"] {
                    if let Some(n) = item[key].as_str().and_then(|s| s.parse().ok()) {
                        item[key] = json!(self.stable(n));
                    }
                }
            }
        }
        value
    }
    fn original_media_range(&self, media: &mut Value) {
        let Some(start) = media["start"].as_u64() else {
            return;
        };
        let Some(end) = media["end"].as_u64() else {
            return;
        };
        let Some(entry) = media["entry"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .and_then(|n| self.viewer.package.entries.get(n))
        else {
            return;
        };
        if entry.method != 0 {
            return;
        }
        let mut position = 0u64;
        for part in &self.save.segments {
            let len = match part {
                Segment::CopyRange { len, .. } => *len,
                Segment::Bytes(b) => b.len() as u64,
            };
            let Some(stop) = position.checked_add(len) else {
                return;
            };
            if let Segment::CopyRange { offset, .. } = part
                && start >= position
                && end >= start
                && end <= stop
                && let Some(original) = offset.checked_add(start - position)
                && let Some(original_end) = original.checked_add(end - start)
            {
                media["start"] = json!(original);
                media["end"] = json!(original_end);
                media["compressed"] = json!(false);
                return;
            }
            position = stop;
        }
    }
    /// Print uses the rendered drawable order and one source or poster per image.
    /// The editor's object and cell permissions are only needed by the canvas.
    pub fn print_page(&self, n: usize) -> lc_container::Result<Value> {
        let sheet = self.viewer.sheet(n)?;
        let rendered = self.viewer.render_sheet(sheet)?;
        let original_ranges = !self.viewer.saved_preview_only && !self.layout_text_enabled;
        let mut pictures = Vec::new();
        for id in &rendered.object_ids {
            let Some(image) = self.viewer.document.images.get(id) else {
                continue;
            };
            let selected =
                if image.playable || image.web_url.as_ref().is_some_and(|url| !url.is_empty()) {
                    &image.poster
                } else {
                    &image.source
                };
            let Some(selected) = selected else {
                continue;
            };
            let mut media = self.viewer.media_ref(selected)?;
            if original_ranges {
                self.original_media_range(&mut media);
            }
            let size = self
                .viewer
                .document
                .drawables
                .get(id)
                .and_then(|d| d.observation.geometry)
                .map(|g| g.size);
            pictures.push(json!({"id": self.stable(*id), "size": size, "media": media}));
        }
        if let Some(preview) = &self.viewer.document.preview
            && preview.sheet == sheet.id
        {
            let mut media = self.viewer.descriptor(preview.entry, preview.kind)?;
            if original_ranges {
                self.original_media_range(&mut media);
            }
            pictures.push(json!({"id":"preview", "size":preview.size, "media":media}));
        }
        let sheet = self.stabilize_sheet_svg(Viewer::sheet_json(rendered));
        Ok(json!({"sheet":sheet, "pictures":pictures}))
    }
    pub fn objects(&self, n: usize) -> lc_container::Result<Value> {
        let mut value = self.viewer.objects(n)?;
        if self.viewer.saved_preview_only || self.layout_text_enabled {
            return Ok(value);
        }
        let source = self.viewer.source.as_ref();
        let package = &self.viewer.package;
        let legacy = if package.format() == Format::LegacyXml {
            Some(lc_legacy::read::open(source, package)?)
        } else {
            None
        };
        let entries = if legacy.is_none() {
            Some(
                self.iwa_entries()
                    .map_err(|_| Error::Corrupt("편집 상태"))?,
            )
        } else {
            None
        };
        let graph = entries
            .as_ref()
            .map(|entries| lc_edit::graph(entries.as_ref()))
            .transpose()
            .map_err(|_| Error::Corrupt("편집 객체"))?;
        let refusal = |op: &EditOp| -> Option<&'static str> {
            if let Some(target) = self.placement_target {
                return if matches!(op,EditOp::Move{id,..}|EditOp::Resize{id,..} if *id==target) {
                    None
                } else {
                    Some("kind-read-only")
                };
            }
            if let Some(target) = self.resize_target {
                return if matches!(op,EditOp::Resize{id,..} if *id==target) {
                    None
                } else {
                    Some("kind-read-only")
                };
            }
            if self.keynote_move_enabled {
                return match op {
                    EditOp::Move { id, .. } => graph.as_ref().map_or(Some("no-evidence"), |g| {
                        lc_edit::keynote_move_refusal(g, &self.viewer.document, *id)
                    }),
                    _ => Some("kind-read-only"),
                };
            }
            if self.viewer.document.kind != lc_model::DocumentKind::Spreadsheet {
                return Some("kind-read-only");
            }
            if let Some(legacy) = &legacy {
                lc_edit::legacy::eligibility(legacy, op)
            } else {
                graph
                    .as_ref()
                    .and_then(|g| lc_edit::eligibility(g, &self.viewer.document, op))
            }
        };
        if let Some(items) = value.as_array_mut() {
            for item in items {
                for key in ["source", "poster"] {
                    if let Some(media) = item.get_mut(key) {
                        self.original_media_range(media);
                    }
                }
                if let Some(gallery) = item["gallery"].as_array_mut() {
                    for media in gallery {
                        self.original_media_range(media);
                    }
                }
                let Some(id) = item["id"].as_str().and_then(|s| s.parse::<u64>().ok()) else {
                    continue;
                };
                let Some(draw) = self.viewer.document.drawables.get(&id) else {
                    continue;
                };
                item["id"] = json!(self.stable(id));
                item["position"] = json!(draw.observation.geometry.map(|g| g.position));
                item["rotation"] =
                    json!(draw.observation.geometry.map_or(0., |g| g.rotation_degrees));
                item["flips"] = json!(
                    draw.observation
                        .geometry
                        .map_or([false, false], |g| [g.flip_x, g.flip_y])
                );
                let size = draw.observation.geometry.map_or([0., 0.], |g| g.size);
                let mut permissions = json!({});
                for (name, op) in [
                    ("Move", EditOp::Move { id, dx: 1., dy: 1. }),
                    (
                        "Resize",
                        EditOp::Resize {
                            id,
                            w: size[0] + 1.,
                            h: size[1] + 1.,
                        },
                    ),
                    ("Delete", EditOp::Delete { id }),
                    ("SetLocked", EditOp::SetLocked { id, locked: false }),
                    (
                        "SetText",
                        EditOp::SetText {
                            id,
                            text: "편집 확인".into(),
                            collapse_runs: false,
                        },
                    ),
                ] {
                    permissions[name] = json!(refusal(&op));
                }
                item["permissions"] = permissions;
                if self.placement_target.is_some()
                    || self.resize_target.is_some()
                    || self.keynote_move_enabled
                {
                    // Move routing never exposes text/cell editing controls.
                    continue;
                }
                if let Some(text) = self
                    .viewer
                    .document
                    .text_owners
                    .get(&id)
                    .and_then(|s| self.viewer.document.texts.get(s))
                {
                    item["text"] = json!(text.text);
                }
                if let Some(table) = self.viewer.document.tables.get(&id) {
                    let mut cells = Vec::new();
                    for row in 0..table.rows {
                        for col in 0..table.columns {
                            let blank = lc_model::table::Cell {
                                value: CellValue::Empty,
                                control: None,
                                fill: None,
                                text: None,
                            };
                            let cell = table.cell(row, col).unwrap_or(&blank);
                            let control = cell.control.as_ref().map(|c| match c {
                                CellControl::Checkbox { checked } => {
                                    json!({"kind":"checkbox","value":checked})
                                }
                                CellControl::Rating { value } => {
                                    json!({"kind":"rating","value":value})
                                }
                                CellControl::Popup {
                                    option_count,
                                    selected,
                                } => json!({"kind":"popup","count":option_count,"value":selected}),
                            });
                            let probe = match &cell.control {
                                Some(CellControl::Checkbox { checked }) => json!(!checked),
                                Some(CellControl::Rating { value }) => json!((value + 1) % 6),
                                _ => json!(0),
                            };
                            let op = if control.is_some() {
                                EditOp::SetCellControl {
                                    table: id,
                                    row,
                                    col,
                                    value: probe,
                                }
                            } else {
                                EditOp::SetCell {
                                    table: id,
                                    row,
                                    col,
                                    value: json!("편집 확인"),
                                }
                            };
                            cells.push(json!({"row":row,"col":col,"text":cell.value.display(),"formula":matches!(cell.value,CellValue::Formula{..}),"control":control,"refusal":refusal(&op)}));
                        }
                    }
                    item["cells"] = json!(cells);
                }
            }
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::cell::Cell;

    struct CountingSource {
        bytes: Vec<u8>,
        reads: Rc<Cell<usize>>,
    }

    impl ByteSource for CountingSource {
        fn len(&self) -> lc_container::Result<u64> {
            ByteSource::len(&self.bytes)
        }

        fn read_at(&self, offset: u64, out: &mut [u8]) -> lc_container::Result<()> {
            self.reads.set(self.reads.get() + 1);
            self.bytes.read_at(offset, out)
        }
    }

    #[test]
    fn editor_metadata_reuses_current_iwa_without_reading_the_source_again() {
        let reads = Rc::new(Cell::new(0));
        let source = CountingSource {
            bytes: lc_fixtures::text::build().unwrap(),
            reads: reads.clone(),
        };
        let mut editor = Editor::open(Box::new(source), "text.numbers").unwrap();
        assert!(reads.replace(0) > 0);

        let info = editor.info();
        assert_eq!(info["kind"], "Spreadsheet");
        assert_eq!(info["sheets"][0]["id"], "20");
        assert_eq!(
            info["sheets"][0]["insertions"],
            json!({"text": null, "image": "no-safe-exemplar"})
        );
        assert!(
            editor
                .objects(0)
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .any(|object| {
                    object["id"] == "101" && object["permissions"]["SetText"].is_null()
                })
        );
        assert_eq!(reads.get(), 0);

        editor
            .replay(r#"[{"op":"SetText","id":101,"text":"편집한 글"}]"#)
            .unwrap();
        assert!(reads.replace(0) > 0);
        assert_eq!(editor.info(), info);
        assert!(
            editor
                .objects(0)
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .any(|object| { object["id"] == "101" && object["text"] == "편집한 글" })
        );
        assert_eq!(reads.get(), 0);
    }
}

fn normalize_placement(
    target: u64,
    start: [f64; 2],
    original: [f64; 2],
    ops: &[EditOp],
) -> lc_edit::Result<Vec<EditOp>> {
    let refused = || lc_edit::Error::Refused {
        code: "experimental-placement-only",
    };
    let mut position = start;
    let mut size = original;
    for op in ops {
        match *op {
            EditOp::Move { id, dx, dy } if id == target => {
                // Each stored coordinate is binary32. Round every intermediate write.
                let next = [
                    f64::from((position[0] + dx) as f32),
                    f64::from((position[1] + dy) as f32),
                ];
                if !next.iter().all(|v| v.is_finite()) || next == position {
                    return Err(refused());
                }
                position = next;
            }
            EditOp::Resize { id, w, h } if id == target => {
                let next = [w, h];
                if !lc_edit::uniform_image_resize(size, next)
                    || (next != original && !lc_edit::uniform_image_resize(original, next))
                {
                    return Err(refused());
                }
                size = next;
            }
            _ => return Err(refused()),
        }
    }
    let mut effective = Vec::new();
    if position != start {
        let dx = position[0] - start[0];
        let dy = position[1] - start[1];
        // Cancellation at extreme exponents can make a single f64 delta insufficient.
        if [
            f64::from((start[0] + dx) as f32),
            f64::from((start[1] + dy) as f32),
        ] != position
        {
            return Err(refused());
        }
        effective.push(EditOp::Move { id: target, dx, dy });
    }
    if size != original {
        effective.push(EditOp::Resize {
            id: target,
            w: size[0],
            h: size[1],
        });
    }
    Ok(effective)
}

#[cfg(test)]
#[test]
fn placement_history_rounds_each_write_and_checks_delta_reconstruction() -> lc_edit::Result<()> {
    let movement = |dx| EditOp::Move { id: 1, dx, dy: 0. };
    let ops = normalize_placement(1, [16777216., 0.], [1., 1.], &[movement(3.), movement(3.)])?;
    assert!(matches!(ops.as_slice(),[EditOp::Move{dx,..}] if *dx==8.));
    let large = f64::from(f32::MAX);
    assert!(
        normalize_placement(1, [large, 0.], [1., 1.], &[movement(-large), movement(1.)]).is_err()
    );
    Ok(())
}
