//! Evidence-gated edits to existing objects. Unknown wire bytes remain unchanged.
mod metadata;
mod raw;
pub use metadata::asset_digest;
pub(crate) mod structure;
pub use structure::{CreationPath, ImageSource};
mod layout_text;
pub use layout_text::eligible as layout_text_eligible;
pub mod legacy;
mod legacy_verify;
mod table;
pub mod verify;
use lc_container::{ByteSource, Package, SavePlan, iwa};
use lc_model::{Document, DrawableKind, graph::Graph};
use lc_schema as s;
use lc_wire::Value;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_EDIT_OPS: usize = 100_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
pub enum EditOp {
    #[serde(alias = "delete")]
    Delete { id: u64 },
    #[serde(alias = "add_text_box")]
    AddTextBox {
        sheet: u64,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        text: String,
    },
    #[serde(alias = "add_image")]
    AddImage {
        sheet: u64,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        source: ImageSource,
    },
    #[serde(alias = "move")]
    Move { id: u64, dx: f64, dy: f64 },
    #[serde(alias = "resize")]
    Resize { id: u64, w: f64, h: f64 },
    #[serde(alias = "set_locked")]
    SetLocked { id: u64, locked: bool },
    #[serde(alias = "set_text")]
    SetText {
        id: u64,
        text: String,
        #[serde(default)]
        collapse_runs: bool,
    },
    #[serde(alias = "set_cell")]
    SetCell {
        table: u64,
        row: u32,
        col: u32,
        value: serde_json::Value,
    },
    #[serde(alias = "set_cell_control")]
    SetCellControl {
        table: u64,
        row: u32,
        col: u32,
        value: serde_json::Value,
    },
}
#[derive(Debug)]
pub enum Error {
    Container(lc_container::Error),
    Refused { code: &'static str },
}
pub type EditError = Error;
pub type Result<T> = std::result::Result<T, Error>;
pub(crate) fn refused(code: &'static str) -> Error {
    Error::Refused { code }
}
impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Refused { code } => code,
            Self::Container(lc_container::Error::Limit) => "limit",
            Self::Container(lc_container::Error::Unsupported(_)) => "unsupported",
            _ => "corrupt",
        }
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Container(e) => e.fmt(f),
            Self::Refused { code } => write!(f, "편집 거부: {code}"),
        }
    }
}
impl std::error::Error for Error {}
impl From<lc_container::Error> for Error {
    fn from(e: lc_container::Error) -> Self {
        Self::Container(e)
    }
}
impl From<lc_wire::Error> for Error {
    fn from(_: lc_wire::Error) -> Self {
        Self::Container(lc_container::Error::Corrupt("편집 와이어"))
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldChange {
    pub object: u64,
    pub path: Vec<(u32, usize)>,
}
#[derive(Debug, Default)]
pub struct Edits {
    pub payloads: BTreeMap<usize, Vec<u8>>,
    pub dirty_objects: BTreeSet<u64>,
    pub changes: Vec<FieldChange>,
}
#[derive(Debug)]
pub struct EditPlan {
    /// Legacy logical ID to final token ID; empty for IWA.
    pub object_ids: BTreeMap<u64, u64>,
    pub creation_paths: Vec<CreationPath>,
    pub save: SavePlan,
    pub dirty_objects: BTreeSet<u64>,
    pub dirty_entries: BTreeSet<usize>,
    pub changes: Vec<FieldChange>,
}

/// Load one saved outer preview from a Pages or Keynote package without direct IWA.
pub fn load_saved_preview(
    source: &dyn ByteSource,
    package: &Package,
    path: &std::path::Path,
) -> lc_container::Result<Option<Document>> {
    use lc_container::{Error, Format};
    use lc_model::{DocumentKind, media::MediaKind};

    if !matches!(
        DocumentKind::from_path(path),
        DocumentKind::WordProcessing | DocumentKind::Presentation
    ) || package.iwa_count() != 0
        || package.format() == Format::Iwa
    {
        return Ok(None);
    }
    let Some(mut document) = lc_model::document::load_with_path(source, package, path)? else {
        return Ok(None);
    };
    let Some(preview) = document.preview.as_mut() else {
        return Ok(None);
    };
    if !matches!(preview.kind, MediaKind::Png | MediaKind::Jpeg) {
        return Ok(None);
    }
    let entry = package
        .entries
        .get(preview.entry)
        .ok_or(Error::Corrupt("미리보기 항목 없음"))?;
    let image = entry.read(source)?;
    let (width, height, extension) = structure::image_dimensions(&image)
        .map_err(|_| Error::Corrupt("저장된 미리보기 그림 구조 오류"))?;
    let size = [f64::from(width), f64::from(height)];
    match (preview.kind, extension) {
        (MediaKind::Png, "png") if preview.size == size => {}
        (MediaKind::Jpeg, "jpg") => preview.size = size,
        _ => return Err(Error::Corrupt("저장된 미리보기 종류 또는 크기 불일치")),
    }
    document.sheets.retain(|sheet| sheet.id == preview.sheet);
    if document.sheets.len() != 1 {
        return Err(Error::Corrupt("저장된 미리보기 화면이 모호합니다"));
    }
    Ok(Some(document))
}

pub fn read_entries(
    package: &Package,
    source: &dyn ByteSource,
) -> Result<BTreeMap<usize, Vec<u8>>> {
    if package.format() != lc_container::Format::Iwa {
        return Err(lc_container::Error::Unsupported("현재 형식 편집만 지원").into());
    }
    let mut out = BTreeMap::new();
    let mut total = 0usize;
    for (i, e) in package
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.name.starts_with("Index/") && e.name.ends_with(".iwa"))
    {
        if e.method != 0 {
            return Err(lc_container::Error::Unsupported("압축된 IWA 항목").into());
        }
        let bytes = iwa::decode_chunks(&e.read(source)?)?;
        total = total
            .checked_add(bytes.len())
            .ok_or(lc_container::Error::Limit)?;
        if total > 64 * 1024 * 1024 {
            return Err(lc_container::Error::Limit.into());
        }
        out.insert(i, bytes);
    }
    Ok(out)
}
pub fn graph(entries: &BTreeMap<usize, Vec<u8>>) -> Result<Graph<'_>> {
    let mut g = Graph::default();
    for (i, b) in entries {
        g.insert_entry(*i, b)?;
    }
    Ok(g)
}
pub(crate) fn record<'a>(g: &'a Graph<'_>, id: u64) -> Result<(usize, &'a [u8])> {
    let o = g.objects.get(&id).ok_or_else(|| refused("no-evidence"))?;
    if !o.editable {
        return Err(refused("merge-archive"));
    }
    let &index = o.records.first().ok_or_else(|| refused("no-evidence"))?;
    let b = g
        .records
        .get(index)
        .and_then(|r| r.parts.first())
        .ok_or_else(|| refused("no-evidence"))?;
    Ok((index, b.payload))
}
fn storage_owner(d: &Document, id: u64) -> Result<(u64, u64)> {
    if let Some(&storage) = d.text_owners.get(&id) {
        return Ok((id, storage));
    }
    if !d.texts.contains_key(&id) {
        return Err(refused("no-evidence"));
    }
    let mut owners = d.text_owners.iter().filter(|(_, storage)| **storage == id);
    let (&owner, _) = owners.next().ok_or_else(|| refused("no-evidence"))?;
    if owners.next().is_some() {
        return Err(refused("no-evidence"));
    }
    Ok((owner, id))
}
fn drawable_check(g: &Graph<'_>, d: &Document, id: u64, unlock: bool) -> Result<()> {
    record(g, id)?;
    let draw = d.drawables.get(&id).ok_or_else(|| refused("no-evidence"))?;
    if draw.observation.locked && !unlock {
        return Err(refused("locked"));
    }
    if d.drawables.values().any(|p| {
        p.kind == DrawableKind::Group && (p.children.contains(&id) || p.owned_strokes.contains(&id))
    }) || draw.observation.parent.is_some_and(|p| {
        d.drawables
            .get(&p)
            .is_some_and(|p| p.kind == DrawableKind::Group)
    }) {
        return Err(refused("group-child"));
    }
    if draw.kind == DrawableKind::Unknown {
        return Err(refused("no-evidence"));
    }
    Ok(())
}
/// Validate against a preloaded semantic model and physical object aliases.
pub fn eligibility(g: &Graph<'_>, d: &Document, op: &EditOp) -> Option<&'static str> {
    validate(g, d, op).err().map(|e| e.code())
}
/// Document-level creation availability, before an image is chosen. The full
/// operation still validates geometry, image bytes and metadata at apply time.
pub fn creation_eligibility(
    g: &Graph<'_>,
    d: &Document,
    sheet: u64,
    text: bool,
) -> Option<&'static str> {
    if d.kind != lc_model::DocumentKind::Spreadsheet {
        return Some("kind-read-only");
    }
    structure::creation_check(g, d, sheet, [0., 0., 1., 1.])
        .and_then(|()| structure::require_exemplar(g, d, text))
        .err()
        .map(|e| e.code())
}
pub fn refusal(g: &Graph<'_>, op: &EditOp) -> Option<&'static str> {
    match Document::from_graph(g) {
        Ok(d) => eligibility(g, &d, op),
        Err(_) => Some("no-evidence"),
    }
}
fn validate_move_delta(g: &Graph<'_>, d: &Document, id: u64, dx: f64, dy: f64) -> Result<()> {
    if !dx.is_finite() || !dy.is_finite() {
        return Err(refused("out-of-domain"));
    }
    let drawable = d.drawables.get(&id).ok_or_else(|| refused("no-evidence"))?;
    let geometry = drawable
        .observation
        .geometry
        .ok_or_else(|| refused("no-evidence"))?;
    let mut prefix = base_path(drawable.kind);
    prefix.push(s::drawing_base::GEOMETRY.number);
    prefix.push(s::item_placement::POSITION.number);
    let mut dry = Edits::default();
    patch_float(
        g,
        &mut dry,
        id,
        &joined(&prefix, s::position_pair::X.number),
        geometry.position[0] + dx,
    )?;
    patch_float(
        g,
        &mut dry,
        id,
        &joined(&prefix, s::position_pair::Y.number),
        geometry.position[1] + dy,
    )
}

fn validate_keynote_move(g: &Graph<'_>, d: &Document, id: u64, dx: f64, dy: f64) -> Result<()> {
    layout_text::presentation_target(g, d, id)?;
    validate_move_delta(g, d, id, dx, dy).map_err(|error| {
        if error.code() == "no-evidence" {
            refused("layout-move-position")
        } else {
            error
        }
    })
}

/// Check the immutable geometry and ownership requirements of a Keynote trial.
pub fn keynote_move_refusal(g: &Graph<'_>, d: &Document, id: u64) -> Option<&'static str> {
    validate_keynote_move(g, d, id, 0., 0.)
        .err()
        .map(|error| error.code())
}

fn validate(g: &Graph<'_>, d: &Document, op: &EditOp) -> Result<()> {
    if d.kind != lc_model::DocumentKind::Spreadsheet {
        return Err(refused("kind-read-only"));
    }
    match op {
        EditOp::Delete { id } => structure::deletion_check(g, d, *id)?,
        EditOp::AddTextBox {
            sheet,
            x,
            y,
            w,
            h,
            text,
        } => {
            structure::creation_check(g, d, *sheet, [*x, *y, *w, *h])?;
            if text.len() > 1024 * 1024 {
                return Err(lc_container::Error::Limit.into());
            }
            structure::exemplar(g, d, *sheet, true)?;
        }
        EditOp::AddImage {
            sheet,
            x,
            y,
            w,
            h,
            source,
        } => {
            structure::creation_check(g, d, *sheet, [*x, *y, *w, *h])?;
            structure::image_dimensions(&source.bytes()?)?;
            structure::exemplar(g, d, *sheet, false)?;
        }
        EditOp::Move { id, dx, dy } => {
            drawable_check(g, d, *id, false)?;
            validate_move_delta(g, d, *id, *dx, *dy)?;
        }
        EditOp::Resize { id, w, h } => {
            drawable_check(g, d, *id, false)?;
            if d.drawables[id].kind == DrawableKind::Group {
                return Err(refused("no-evidence"));
            }
            if !w.is_finite() || !h.is_finite() || *w < 0. || *h < 0. {
                return Err(refused("out-of-domain"));
            }
            if d.drawables[id].observation.geometry.is_none() {
                return Err(refused("no-evidence"));
            }
            resize(g, d, &mut Edits::default(), *id, *w, *h)?;
        }
        EditOp::SetLocked { id, .. } => {
            drawable_check(g, d, *id, true)?;
            let (_, body) = record(g, *id)?;
            let base = at(body, &base_path(d.drawables[id].kind))?;
            raw::values(base, s::drawing_base::LOCKED)?;
        }
        EditOp::SetText {
            id,
            text,
            collapse_runs,
        } => {
            let (owner, storage) = storage_owner(d, *id)?;
            drawable_check(g, d, owner, false)?;
            record(g, storage)?;
            let mut owners = 0usize;
            for part in g
                .records
                .iter()
                .flat_map(|r| &r.parts)
                .filter(|p| p.type_id == s::shape_item::TYPE_ID)
            {
                if raw::reference(part.payload, s::text_shape::STORAGE)? == Some(storage) {
                    owners += 1;
                }
            }
            if owners != 1 {
                return Err(refused("no-evidence"));
            }
            let t = d
                .texts
                .get(&storage)
                .ok_or_else(|| refused("no-evidence"))?;
            match t.editability {
                lc_model::text::Editability::LockedContent => {
                    return Err(refused("locked-content"));
                }
                lc_model::text::Editability::Collapsible if !collapse_runs => {
                    return Err(refused("mixed-run"));
                }
                _ => {}
            }
            if t.attributes
                .iter()
                .any(|a| a.indices.first().is_some_and(|i| *i != 0))
            {
                return Err(refused("no-evidence"));
            }
            if text.len() > lc_wire::MAX_BYTES {
                return Err(lc_container::Error::Limit.into());
            }
        }
        EditOp::SetCell {
            table,
            row,
            col,
            value,
        }
        | EditOp::SetCellControl {
            table,
            row,
            col,
            value,
        } => {
            drawable_check(g, d, *table, false)?;
            let t = d.tables.get(table).ok_or_else(|| refused("no-evidence"))?;
            if *row >= t.rows || *col >= t.columns {
                return Err(refused("out-of-domain"));
            }
            if let Some(cell) = t.cell(*row, *col) {
                if matches!(cell.value, lc_model::table::CellValue::Formula { .. }) {
                    return Err(refused("formula-cell"));
                }
                if matches!(op, EditOp::SetCell { .. }) {
                    if !value.is_string() {
                        return Err(refused("no-evidence"));
                    }
                    if cell.control.is_some() {
                        return Err(refused("out-of-domain"));
                    }
                } else {
                    use lc_model::table::CellControl;
                    let valid = match &cell.control {
                        Some(CellControl::Checkbox { .. }) => value.is_boolean(),
                        Some(CellControl::Rating { .. }) => value.as_u64().is_some_and(|n| n <= 5),
                        Some(CellControl::Popup { option_count, .. }) => {
                            value.is_string()
                                || value.is_null()
                                || value.as_u64().is_some_and(|n| n < u64::from(*option_count))
                        }
                        None => false,
                    };
                    if !valid {
                        return Err(refused("out-of-domain"));
                    }
                }
            } else if !matches!(op, EditOp::SetCell { .. }) || !value.is_string() {
                return Err(refused("no-evidence"));
            }
            table::eligible(g, d, *table, *row, *col, op)?;
        }
    }
    Ok(())
}
/// Apply transactionally; returned replacements use global Graph record indices.
pub fn apply(g: &Graph<'_>, ops: &[EditOp]) -> Result<Edits> {
    apply_with_mode(g, ops, ReplayMode::Standard)
}

#[derive(Clone, Copy)]
enum ReplayMode {
    Standard,
    LayoutText(lc_model::DocumentKind),
    LayoutMove,
    LayoutResize,
    LayoutPlacement,
}

impl ReplayMode {
    fn document(self, g: &Graph<'_>) -> Result<Document> {
        let hint = match self {
            Self::Standard => lc_model::DocumentKind::Unknown,
            Self::LayoutText(kind) => kind,
            Self::LayoutMove | Self::LayoutResize | Self::LayoutPlacement => {
                lc_model::DocumentKind::Presentation
            }
        };
        Ok(Document::from_graph_with_kind(g, hint)?)
    }
}

fn layout_text_mode(
    package: &Package,
    ops: &[EditOp],
    path: &std::path::Path,
) -> Result<ReplayMode> {
    let kind = lc_model::DocumentKind::from_path(path);
    if kind == lc_model::DocumentKind::Unknown
        || package.format() != lc_container::Format::Iwa
        || ops.is_empty()
        || !ops.iter().all(|op| matches!(op, EditOp::SetText { .. }))
    {
        return Err(refused("kind-read-only"));
    }
    Ok(ReplayMode::LayoutText(kind))
}

fn layout_move_mode(
    package: &Package,
    ops: &[EditOp],
    path: &std::path::Path,
) -> Result<ReplayMode> {
    if lc_model::DocumentKind::from_path(path) != lc_model::DocumentKind::Presentation
        || package.format() != lc_container::Format::Iwa
        || ops.is_empty()
        || !ops.iter().all(|op| matches!(op, EditOp::Move { .. }))
    {
        return Err(refused("kind-read-only"));
    }
    Ok(ReplayMode::LayoutMove)
}

fn apply_with_mode(g: &Graph<'_>, ops: &[EditOp], mode: ReplayMode) -> Result<Edits> {
    if ops.len() > MAX_EDIT_OPS {
        return Err(lc_container::Error::Limit.into());
    }
    let mut body_total = g
        .records
        .iter()
        .flat_map(|r| &r.parts)
        .try_fold(0usize, |sum, p| {
            sum.checked_add(p.payload.len())
                .ok_or(lc_container::Error::Limit)
        })?;
    if body_total > 64 * 1024 * 1024 {
        return Err(lc_container::Error::Limit.into());
    }
    let mut edits = Edits::default();
    for op in ops {
        // Borrow original metadata, substitute only the bodies edited so far.
        let mut current = Graph::default();
        for r in &g.records {
            current.records.push(lc_model::graph::Record {
                entry: r.entry,
                identifier: r.identifier,
                should_merge: r.should_merge,
                raw_header: r.raw_header,
                parts: r
                    .parts
                    .iter()
                    .enumerate()
                    .map(|(i, p)| lc_model::graph::Part {
                        type_id: p.type_id,
                        base_message_index: p.base_message_index,
                        payload: if i == 0 {
                            edits
                                .payloads
                                .get(&(current.records.len()))
                                .map_or(p.payload, Vec::as_slice)
                        } else {
                            p.payload
                        },
                    })
                    .collect(),
            });
        }
        for (&id, o) in &g.objects {
            current.objects.insert(
                id,
                lc_model::graph::Object {
                    records: o.records.clone(),
                    editable: o.editable,
                },
            );
        }
        let document = mode.document(&current)?;
        match mode {
            ReplayMode::Standard => validate(&current, &document, op)?,
            ReplayMode::LayoutText(_) => {}
            ReplayMode::LayoutPlacement => match op {
                EditOp::Move { id, dx, dy } => {
                    validate_keynote_move(&current, &document, *id, *dx, *dy)?;
                    let old = document.drawables[id]
                        .observation
                        .geometry
                        .ok_or_else(|| refused("no-evidence"))?
                        .position;
                    let new = [(old[0] + dx) as f32, (old[1] + dy) as f32];
                    if !new.iter().all(|value| value.is_finite()) || new.map(f64::from) == old {
                        return Err(refused("placement-move-ineffective"));
                    }
                }
                EditOp::Resize { id, w, h } => {
                    validate_layout_resize_geometry(&current, &document, *id, [*w, *h])?
                }
                _ => return Err(refused("experimental-placement-only")),
            },
            ReplayMode::LayoutResize => {
                let EditOp::Resize { id, w, h } = op else {
                    return Err(refused("kind-read-only"));
                };
                validate_layout_resize_geometry(&current, &document, *id, [*w, *h])?;
            }
            ReplayMode::LayoutMove => {
                let EditOp::Move { id, dx, dy } = op else {
                    return Err(refused("kind-read-only"));
                };
                validate_keynote_move(&current, &document, *id, *dx, *dy)?;
            }
        }
        let unchanged = match op {
            EditOp::Move { dx, dy, .. } => *dx == 0. && *dy == 0.,
            EditOp::Resize { id, w, h } => document.drawables[id]
                .observation
                .geometry
                .is_some_and(|geometry| geometry.size == [*w, *h]),
            EditOp::SetLocked { id, locked } => {
                document.drawables[id].observation.locked == *locked
            }
            _ => false,
        };
        if unchanged {
            continue;
        }
        let mut next = Edits::default();
        match op {
            EditOp::Delete { .. } | EditOp::AddTextBox { .. } | EditOp::AddImage { .. } => {
                return Err(refused("package-required"));
            }
            EditOp::Move { id, dx, dy } => {
                let draw = &document.drawables[id];
                let geo = draw
                    .observation
                    .geometry
                    .ok_or_else(|| refused("no-evidence"))?;
                let mut prefix = base_path(draw.kind);
                prefix.push(s::drawing_base::GEOMETRY.number);
                prefix.push(s::item_placement::POSITION.number);
                patch_float(
                    &current,
                    &mut next,
                    *id,
                    &joined(&prefix, s::position_pair::X.number),
                    geo.position[0] + dx,
                )?;
                patch_float(
                    &current,
                    &mut next,
                    *id,
                    &joined(&prefix, s::position_pair::Y.number),
                    geo.position[1] + dy,
                )?;
            }
            EditOp::Resize { id, w, h } => resize(&current, &document, &mut next, *id, *w, *h)?,
            EditOp::SetLocked { id, locked } => {
                let mut p = base_path(document.drawables[id].kind);
                p.push(s::drawing_base::LOCKED.number);
                let (i, b) = record(&current, *id)?;
                let (last, parent) = p.split_last().ok_or_else(|| refused("no-evidence"))?;
                let parent_data = at(b, parent)?;
                let updated = raw::set(
                    parent_data,
                    s::drawing_base::LOCKED,
                    Value::Varint(u64::from(*locked)),
                )?;
                let body = if parent.is_empty() {
                    updated
                } else {
                    raw::replace(b, &indexed(parent), Value::Bytes(&updated))?
                };
                let _ = last;
                next.payloads.insert(i, body);
                next.dirty_objects.insert(*id);
                next.changes.push(FieldChange {
                    object: *id,
                    path: indexed(&p),
                });
            }
            EditOp::SetText { id, text, .. } => match mode {
                ReplayMode::Standard => set_text(&current, &document, &mut next, *id, text)?,
                ReplayMode::LayoutText(_) => {
                    layout_text::apply(&current, &document, &mut next, op, ops.len() == 1)?;
                }
                ReplayMode::LayoutMove | ReplayMode::LayoutResize | ReplayMode::LayoutPlacement => {
                    return Err(refused("kind-read-only"));
                }
            },
            EditOp::SetCell {
                table,
                row,
                col,
                value,
            }
            | EditOp::SetCellControl {
                table,
                row,
                col,
                value,
            } => table::edit(
                &current,
                &document,
                &mut next,
                *table,
                (*row, *col),
                value,
                matches!(op, EditOp::SetCellControl { .. }),
            )?,
        }
        // No-op values do not make an entry dirty or trigger recompression.
        let changed: Vec<_> = next
            .payloads
            .into_iter()
            .filter(|(i, b)| b.as_slice() != current.records[*i].parts[0].payload)
            .collect();
        for (i, b) in &changed {
            body_total = body_total
                .checked_sub(current.records[*i].parts[0].payload.len())
                .and_then(|sum| sum.checked_add(b.len()))
                .ok_or(lc_container::Error::Limit)?;
            if body_total > 64 * 1024 * 1024 {
                return Err(lc_container::Error::Limit.into());
            }
        }
        if edits
            .changes
            .len()
            .checked_add(next.changes.len())
            .is_none_or(|n| n > 1_000_000)
        {
            return Err(lc_container::Error::Limit.into());
        }
        drop(current);
        for (i, b) in changed {
            edits.payloads.insert(i, b);
        }
        edits.dirty_objects.extend(next.dirty_objects);
        edits.changes.extend(next.changes);
    }
    edits
        .payloads
        .retain(|i, b| g.records[*i].parts[0].payload != b);
    edits.dirty_objects.retain(|id| {
        g.objects
            .get(id)
            .is_some_and(|o| o.records.iter().any(|i| edits.payloads.contains_key(i)))
    });
    edits
        .changes
        .retain(|c| edits.dirty_objects.contains(&c.object));
    Ok(edits)
}
pub fn plan(source: &dyn ByteSource, package: &Package, ops: &[EditOp]) -> Result<EditPlan> {
    plan_with_path(source, package, ops, std::path::Path::new(""))
}
pub fn plan_with_path(
    source: &dyn ByteSource,
    package: &Package,
    ops: &[EditOp],
    path: &std::path::Path,
) -> Result<EditPlan> {
    if !ops.is_empty() && lc_model::DocumentKind::from_path(path) != lc_model::DocumentKind::Unknown
    {
        return Err(refused("kind-read-only"));
    }
    if package.format() == lc_container::Format::LegacyXml {
        return legacy::plan(source, package, ops);
    }
    if ops.iter().any(structure::is_structural) {
        let entries = read_entries(package, source)?;
        if Document::from_graph(&graph(&entries)?)?.kind != lc_model::DocumentKind::Spreadsheet {
            return Err(refused("kind-read-only"));
        }
        return structure::plan(source, package, ops);
    }
    plan_iwa(source, package, ops, ReplayMode::Standard)
}

/// Produce a copy plan for explicit Pages or Keynote text trials. Native app
/// compatibility must be verified separately before enabling normal editing.
pub fn plan_layout_text(
    source: &dyn ByteSource,
    package: &Package,
    ops: &[EditOp],
    path: &std::path::Path,
) -> Result<EditPlan> {
    let mode = layout_text_mode(package, ops, path)?;
    plan_iwa(source, package, ops, mode)
}

/// Produce a copy plan for explicit Keynote movement trials on the verified
/// primary slide list.
pub fn plan_layout_move(
    source: &dyn ByteSource,
    package: &Package,
    ops: &[EditOp],
    path: &std::path::Path,
) -> Result<EditPlan> {
    plan_iwa(source, package, ops, layout_move_mode(package, ops, path)?)
}

fn validate_layout_resize_geometry(
    g: &Graph<'_>,
    d: &Document,
    id: u64,
    size: [f64; 2],
) -> Result<()> {
    layout_text::presentation_target(g, d, id)?;
    let drawable = d.drawables.get(&id).ok_or_else(|| refused("no-evidence"))?;
    let geometry = drawable
        .observation
        .geometry
        .ok_or_else(|| refused("no-evidence"))?;
    let (_, body) = record(g, id)?;
    if drawable.kind != DrawableKind::Image
        || raw::reference(body, s::image_source::MASK)?.is_some()
        || !uniform_image_resize(geometry.size, size)
    {
        return Err(refused("layout-resize-image"));
    }
    Ok(())
}

fn validate_layout_resize_image(document: &Document, id: u64) -> Result<()> {
    let image = document
        .images
        .get(&id)
        .ok_or_else(|| refused("layout-resize-image"))?;
    if !image
        .source
        .as_ref()
        .is_some_and(|asset| asset.kind.inline_image())
        || image.mask.is_some()
        || image.gallery.is_some()
        || image.web_url.is_some()
        || image.playable
    {
        return Err(refused("layout-resize-image"));
    }
    Ok(())
}

/// Probe a concrete size without changing document bytes; use a media-resolved document.
pub fn keynote_resize_eligible(g: &Graph<'_>, d: &Document, id: u64, size: [f64; 2]) -> bool {
    validate_layout_resize_image(d, id).is_ok()
        && validate_layout_resize_geometry(g, d, id, size).is_ok()
        && resize(g, d, &mut Edits::default(), id, size[0], size[1]).is_ok()
}

pub fn uniform_image_resize(old: [f64; 2], new: [f64; 2]) -> bool {
    old.into_iter()
        .chain(new)
        .all(|n| n.is_finite() && n > 0. && f64::from(n as f32) == n)
        && old != new
        && new[0] * old[1] == new[1] * old[0]
}

fn layout_resize_mode(
    source: &dyn ByteSource,
    package: &Package,
    ops: &[EditOp],
    path: &std::path::Path,
) -> Result<ReplayMode> {
    let [EditOp::Resize { id, .. }] = ops else {
        return Err(refused("experimental-resize-only"));
    };
    if package.format() != lc_container::Format::Iwa
        || lc_model::DocumentKind::from_path(path) != lc_model::DocumentKind::Presentation
    {
        return Err(refused("kind-read-only"));
    }
    let entries = read_entries(package, source)?;
    let graph = graph(&entries)?;
    let mut document = ReplayMode::LayoutResize.document(&graph)?;
    layout_text::presentation_target(&graph, &document, *id)?;
    document.resolve_media(&graph, package, source)?;
    validate_layout_resize_image(&document, *id)?;
    Ok(ReplayMode::LayoutResize)
}

pub fn plan_layout_resize(
    source: &dyn ByteSource,
    package: &Package,
    ops: &[EditOp],
    path: &std::path::Path,
) -> Result<EditPlan> {
    plan_iwa(
        source,
        package,
        ops,
        layout_resize_mode(source, package, ops, path)?,
    )
}

#[cfg(test)]
#[test]
fn primary_image_requires_exact_positive_uniform_new_extents() {
    assert!(uniform_image_resize([32., 48.], [64., 96.]));
    for new in [
        [0., 0.],
        [32., 48.],
        [64., 95.],
        [f64::INFINITY, 1.],
        [32.000000001, 48.],
    ] {
        assert!(!uniform_image_resize([32., 48.], new));
    }
}

fn layout_placement_mode(
    source: &dyn ByteSource,
    package: &Package,
    ops: &[EditOp],
    path: &std::path::Path,
) -> Result<ReplayMode> {
    let [
        EditOp::Move { id: first, .. },
        EditOp::Resize { id: second, .. },
    ] = ops
    else {
        return Err(refused("experimental-placement-only"));
    };
    if first != second {
        return Err(refused("experimental-placement-only"));
    }
    layout_resize_mode(source, package, &ops[1..], path)?;
    Ok(ReplayMode::LayoutPlacement)
}
pub fn plan_layout_placement(
    source: &dyn ByteSource,
    package: &Package,
    ops: &[EditOp],
    path: &std::path::Path,
) -> Result<EditPlan> {
    plan_iwa(
        source,
        package,
        ops,
        layout_placement_mode(source, package, ops, path)?,
    )
}

fn plan_iwa(
    source: &dyn ByteSource,
    package: &Package,
    ops: &[EditOp],
    mode: ReplayMode,
) -> Result<EditPlan> {
    let entries = read_entries(package, source)?;
    let g = graph(&entries)?;
    let edited = apply_with_mode(&g, ops, mode)?;
    let mut by_entry: BTreeMap<usize, BTreeMap<(usize, usize), Vec<u8>>> = BTreeMap::new();
    let mut local = BTreeMap::new();
    for (i, r) in g.records.iter().enumerate() {
        let cursor = local.entry(r.entry).or_insert(0);
        if let Some(b) = edited.payloads.get(&i) {
            by_entry
                .entry(r.entry)
                .or_default()
                .insert((*cursor, 0), b.clone());
        }
        *cursor += 1;
    }
    let mut replacements = BTreeMap::new();
    for (i, parts) in by_entry {
        let raw = entries.get(&i).ok_or_else(|| refused("no-evidence"))?;
        replacements.insert(i, iwa::encode_chunks(&iwa::replace_payloads(raw, &parts)?)?);
    }
    Ok(EditPlan {
        object_ids: BTreeMap::new(),
        creation_paths: Vec::new(),
        dirty_entries: replacements.keys().copied().collect(),
        save: package.replacement_plan(source, &replacements)?,
        dirty_objects: edited.dirty_objects,
        changes: edited.changes,
    })
}
fn indexed(path: &[u32]) -> Vec<(u32, usize)> {
    path.iter().map(|n| (*n, 0)).collect()
}
fn joined(path: &[u32], last: u32) -> Vec<u32> {
    let mut p = path.to_vec();
    p.push(last);
    p
}
fn base_path(kind: DrawableKind) -> Vec<u32> {
    if kind == DrawableKind::Shape {
        vec![s::shape_outer::STYLED.number, s::styled_shape::BASE.number]
    } else {
        vec![s::other_outer::BASE.number]
    }
}
fn at<'a>(data: &'a [u8], path: &[u32]) -> Result<&'a [u8]> {
    let mut out = data;
    for &n in path {
        let spec = s::FieldSpec {
            number: n,
            wire: 2,
            repeated: false,
        };
        out = raw::bytes(out, spec)?.ok_or_else(|| refused("no-evidence"))?;
    }
    Ok(out)
}
pub(crate) fn patch(
    g: &Graph<'_>,
    e: &mut Edits,
    id: u64,
    path: &[(u32, usize)],
    value: Value<'_>,
) -> Result<()> {
    let (i, original) = record(g, id)?;
    let body = e.payloads.get(&i).map_or(original, Vec::as_slice);
    let body = raw::replace(body, path, value)?;
    e.payloads.insert(i, body);
    e.dirty_objects.insert(id);
    e.changes.push(FieldChange {
        object: id,
        path: path.to_vec(),
    });
    Ok(())
}
fn patch_float(g: &Graph<'_>, e: &mut Edits, id: u64, path: &[u32], value: f64) -> Result<()> {
    let value = value as f32;
    if !value.is_finite() {
        return Err(refused("out-of-domain"));
    }
    let (&number, parent) = path.split_last().ok_or_else(|| refused("no-evidence"))?;
    let (i, original) = record(g, id)?;
    let body = e.payloads.get(&i).map_or(original, Vec::as_slice);
    let data = at(body, parent)?;
    let spec = s::FieldSpec {
        number,
        wire: 5,
        repeated: false,
    };
    if raw::values(data, spec)?.is_empty() && value == 0. {
        return Ok(());
    }
    let updated = raw::set(data, spec, Value::Fixed32(value.to_bits()))?;
    let body = raw::replace(body, &indexed(parent), Value::Bytes(&updated))?;
    e.payloads.insert(i, body);
    e.dirty_objects.insert(id);
    e.changes.push(FieldChange {
        object: id,
        path: indexed(path),
    });
    Ok(())
}
fn set_text(g: &Graph<'_>, d: &Document, e: &mut Edits, id: u64, text: &str) -> Result<()> {
    let (_, storage) = storage_owner(d, id)?;
    let (i, b) = record(g, storage)?;
    let t = &d.texts[&storage];
    if t.text == text && t.editability == lc_model::text::Editability::SingleRun {
        return Ok(());
    }
    let mut body = raw::replace_list(b, s::text_storage::CHUNKS, &[text.as_bytes().to_vec()])?;
    for occurrence in 0..raw::list(b, s::text_storage::CHUNKS)?.len().max(1) {
        e.changes.push(FieldChange {
            object: storage,
            path: vec![(s::text_storage::CHUNKS.number, occurrence)],
        });
    }
    for attr in &t.attributes {
        let spec = s::FieldSpec {
            number: attr.field_number,
            wire: 2,
            repeated: false,
        };
        let table = raw::bytes(&body, spec)?.ok_or_else(|| refused("no-evidence"))?;
        let rows = raw::list(table, s::text_table::ENTRIES)?;
        let entries = if let Some(first) = rows.first() {
            vec![raw::set(first, s::text_entry::INDEX, Value::Varint(0))?]
        } else {
            Vec::new()
        };
        let updated = raw::replace_list(table, s::text_table::ENTRIES, &entries)?;
        body = raw::set(&body, spec, Value::Bytes(&updated))?;
        e.changes.push(FieldChange {
            object: storage,
            path: vec![(attr.field_number, 0)],
        });
    }
    e.payloads.insert(i, body);
    e.dirty_objects.insert(storage);
    Ok(())
}
fn resize(g: &Graph<'_>, d: &Document, e: &mut Edits, id: u64, w: f64, h: f64) -> Result<()> {
    let draw = &d.drawables[&id];
    let old = draw
        .observation
        .geometry
        .ok_or_else(|| refused("no-evidence"))?
        .size;
    let ratio = [ratio(old[0], w)?, ratio(old[1], h)?];
    let mut p = base_path(draw.kind);
    p.push(s::drawing_base::GEOMETRY.number);
    p.push(s::item_placement::SIZE.number);
    patch_float(g, e, id, &joined(&p, s::extent_pair::WIDTH.number), w)?;
    patch_float(g, e, id, &joined(&p, s::extent_pair::HEIGHT.number), h)?;
    if draw.kind == DrawableKind::Shape {
        scale_source(
            g,
            e,
            id,
            &[s::shape_outer::STYLED.number, s::shape_detail::PATH.number],
            ratio,
        )?;
    }
    if draw.kind == DrawableKind::Image {
        let (_, b) = record(g, id)?;
        if let Some(mask) = raw::reference(b, s::image_source::MASK)? {
            // Shared masks must never change another object's visible crop.
            let mut aliases = 0usize;
            for part in g
                .records
                .iter()
                .flat_map(|r| &r.parts)
                .filter(|p| p.type_id == s::image_item::TYPE_ID)
            {
                if raw::reference(part.payload, s::image_source::MASK)? == Some(mask) {
                    aliases += 1;
                }
            }
            if aliases != 1 {
                return Err(refused("no-evidence"));
            }
            record(g, mask)?;
            let obs = lc_model::geometry::observe(g, mask, DrawableKind::Image)?;
            if obs.locked {
                return Err(refused("locked"));
            }
            if let Some(m) = obs.geometry {
                let p = [
                    s::mask_source::BASE.number,
                    s::drawing_base::GEOMETRY.number,
                ];
                for (leaf, v) in [
                    (s::item_placement::POSITION, m.position),
                    (s::item_placement::SIZE, m.size),
                ] {
                    let prefix = joined(&p, leaf.number);
                    patch_float(g, e, mask, &joined(&prefix, 1), v[0] * ratio[0])?;
                    patch_float(g, e, mask, &joined(&prefix, 2), v[1] * ratio[1])?;
                }
            }
            scale_source(g, e, mask, &[s::mask_source::PATH.number], ratio)?;
        }
    }
    Ok(())
}
fn ratio(old: f64, new: f64) -> Result<f64> {
    if old == 0. {
        if new == 0. {
            Ok(1.)
        } else {
            Err(refused("no-evidence"))
        }
    } else {
        Ok(new / old)
    }
}
fn scale_source(
    g: &Graph<'_>,
    e: &mut Edits,
    id: u64,
    prefix: &[u32],
    ratio: [f64; 2],
) -> Result<()> {
    let (_, original) = record(g, id)?;
    let (&number, parent) = prefix.split_last().ok_or_else(|| refused("no-evidence"))?;
    let source = raw::bytes(
        at(original, parent)?,
        s::FieldSpec {
            number,
            wire: 2,
            repeated: false,
        },
    )?;
    let Some(source) = source else {
        return if prefix.len() > 1 {
            Ok(())
        } else {
            Err(refused("no-evidence"))
        };
    };
    let variants = [
        (s::path_source::ARROW, s::arrow_source::NATURAL_SIZE),
        (s::path_source::ROUNDED, s::rounded_source::NATURAL_SIZE),
        (s::path_source::BEZIER, s::bezier_source::NATURAL_SIZE),
        (s::path_source::CALLOUT, s::callout_source::NATURAL_SIZE),
    ];
    for (variant, size) in variants {
        if let Some(inner) = raw::bytes(source, variant)? {
            let mut p = joined(prefix, variant.number);
            p.push(size.number);
            scale_pair(g, e, id, &p, ratio)?;
            if variant.number == s::path_source::ARROW.number {
                let point = raw::bytes(inner, s::arrow_source::POINT)?
                    .ok_or_else(|| refused("no-evidence"))?;
                let mut p = joined(prefix, variant.number);
                p.push(s::arrow_source::POINT.number);
                p.push(s::position_pair::X.number);
                patch_float(g, e, id, &p, float(point, s::position_pair::X)? * ratio[0])?;
            }
            if variant.number == s::path_source::BEZIER.number
                && let Some(path) = raw::bytes(inner, s::bezier_source::PATH)?
            {
                for (ei, element) in raw::list(path, s::curve_path::ELEMENTS)?.iter().enumerate() {
                    for (pi, point) in raw::list(element, s::curve_element::POINTS)?
                        .iter()
                        .enumerate()
                    {
                        for (axis, spec) in [s::position_pair::X, s::position_pair::Y]
                            .iter()
                            .enumerate()
                        {
                            let old = float(point, *spec)?;
                            let mut p = indexed(prefix);
                            p.extend([
                                (variant.number, 0),
                                (s::bezier_source::PATH.number, 0),
                                (s::curve_path::ELEMENTS.number, ei),
                                (s::curve_element::POINTS.number, pi),
                                (spec.number, 0),
                            ]);
                            let v = (old * ratio[axis]) as f32;
                            if !v.is_finite() {
                                return Err(refused("out-of-domain"));
                            }
                            patch(g, e, id, &p, Value::Fixed32(v.to_bits()))?;
                        }
                    }
                }
            }
            if variant.number == s::path_source::ROUNDED.number {
                scale_scalar(
                    g,
                    e,
                    id,
                    &joined(
                        &joined(prefix, variant.number),
                        s::rounded_source::RADIUS.number,
                    ),
                    ratio[0].min(ratio[1]),
                )?;
            }
            if variant.number == s::path_source::CALLOUT.number {
                scale_pair(
                    g,
                    e,
                    id,
                    &joined(
                        &joined(prefix, variant.number),
                        s::callout_source::TAIL_POSITION.number,
                    ),
                    ratio,
                )?;
                for spec in [
                    s::callout_source::TAIL_SIZE,
                    s::callout_source::CORNER_RADIUS,
                ] {
                    scale_scalar(
                        g,
                        e,
                        id,
                        &joined(&joined(prefix, variant.number), spec.number),
                        ratio[0].min(ratio[1]),
                    )?;
                }
            }
        }
    }
    Ok(())
}
fn float(data: &[u8], spec: s::FieldSpec) -> Result<f64> {
    match raw::values(data, spec)?.as_slice() {
        [] => Ok(0.),
        [Value::Fixed32(n)] => Ok(f32::from_bits(*n) as f64),
        _ => Err(refused("no-evidence")),
    }
}
fn scale_pair(g: &Graph<'_>, e: &mut Edits, id: u64, p: &[u32], ratio: [f64; 2]) -> Result<()> {
    let (_, b) = record(g, id)?;
    let data = at(b, p)?;
    for (axis, spec) in [s::extent_pair::WIDTH, s::extent_pair::HEIGHT]
        .iter()
        .enumerate()
    {
        patch_float(
            g,
            e,
            id,
            &joined(p, spec.number),
            float(data, *spec)? * ratio[axis],
        )?;
    }
    Ok(())
}
fn scale_scalar(g: &Graph<'_>, e: &mut Edits, id: u64, p: &[u32], ratio: f64) -> Result<()> {
    let (_, b) = record(g, id)?;
    let (&n, parent) = p.split_last().ok_or_else(|| refused("no-evidence"))?;
    let spec = s::FieldSpec {
        number: n,
        wire: 5,
        repeated: false,
    };
    let data = at(b, parent)?;
    if raw::values(data, spec)?.is_empty() {
        return Ok(());
    }
    patch_float(g, e, id, p, float(data, spec)? * ratio)
}
