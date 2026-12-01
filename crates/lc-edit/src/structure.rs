//! Transactional structural edits; all creations stay in the parent sheet entry.
use crate::{EditOp, EditPlan, FieldChange, Result, raw, record, refused};
use lc_container::{ByteSource, Package, StoredEntry, iwa};
use lc_model::{Document, Drawable, DrawableKind, graph::Graph};
use lc_schema as s;
use lc_wire::Value;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const IMAGE_LIMIT: usize = 16 * 1024 * 1024;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ImageSource {
    Bytes(Vec<u8>),
    Path(String),
}
impl ImageSource {
    pub fn bytes(&self) -> Result<Vec<u8>> {
        match self {
            Self::Bytes(b) if b.len() <= IMAGE_LIMIT => Ok(b.clone()),
            Self::Bytes(_) => Err(lc_container::Error::Limit.into()),
            Self::Path(p) => {
                use std::io::Read;
                let p = std::path::Path::new(p)
                    .canonicalize()
                    .map_err(lc_container::Error::Io)?;
                let mut roots = vec![
                    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../samples"),
                ];
                if let Some(root) = std::env::var_os("LEAFCANVAS_SAMPLES") {
                    roots.push(root.into());
                }
                for root in roots {
                    if let Ok(root) = root.canonicalize() {
                        #[cfg(windows)]
                        let inside = p
                            .to_string_lossy()
                            .to_lowercase()
                            .starts_with(&(root.to_string_lossy().to_lowercase() + "\\"))
                            || p.to_string_lossy()
                                .eq_ignore_ascii_case(&root.to_string_lossy());
                        #[cfg(not(windows))]
                        let inside = p.starts_with(root);
                        if inside {
                            return Err(refused("sample-content"));
                        }
                    }
                }
                let f = std::fs::File::open(p).map_err(lc_container::Error::Io)?;
                if f.metadata().map_err(lc_container::Error::Io)?.len() > IMAGE_LIMIT as u64 {
                    return Err(lc_container::Error::Limit.into());
                }
                let mut b = Vec::new();
                f.take(IMAGE_LIMIT as u64 + 1)
                    .read_to_end(&mut b)
                    .map_err(lc_container::Error::Io)?;
                if b.len() > IMAGE_LIMIT {
                    return Err(lc_container::Error::Limit.into());
                }
                Ok(b)
            }
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CreationPath {
    pub id: u64,
    pub path: &'static str,
    pub kind: &'static str,
    pub exemplar: Option<u64>,
    pub strategy: &'static str,
}
fn is_exemplar(g: &Graph<'_>, d: &Document, candidate: &Drawable, text: bool) -> bool {
    if !candidate.editable
        || candidate.observation.geometry.is_none()
        || candidate.observation.freehand
    {
        return false;
    }
    let Ok((_, body)) = record(g, candidate.id) else {
        return false;
    };
    if text {
        candidate.kind == DrawableKind::Shape
            && d.text_owners.get(&candidate.id).is_some_and(|sid| {
                record(g, *sid).is_ok()
                    && d.texts.get(sid).is_some_and(|t| {
                        t.editability != lc_model::text::Editability::LockedContent
                    })
            })
    } else {
        candidate.kind == DrawableKind::Image
            && raw::bytes(body, s::image_source::WEB).is_ok_and(|v| v.is_none())
            && raw::bytes(body, s::image_gallery::GALLERY).is_ok_and(|v| v.is_none())
    }
}

/// Availability uses the same safety rules as selection, without ranking.
pub(crate) fn require_exemplar(g: &Graph<'_>, d: &Document, text: bool) -> Result<()> {
    d.drawables
        .values()
        .any(|candidate| is_exemplar(g, d, candidate, text))
        .then_some(())
        .ok_or_else(|| refused("no-safe-exemplar"))
}

/// Prefer the established same-entry/same-kind path, then same-document
/// exemplars. References remain in their original document; no fields inferred.
pub(crate) fn exemplar(g: &Graph<'_>, d: &Document, sheet: u64, text: bool) -> Result<u64> {
    let (si, _) = record(g, sheet)?;
    let entry = g.records[si].entry;
    d.drawables
        .values()
        .filter(|candidate| is_exemplar(g, d, candidate, text))
        .min_by_key(|candidate| {
            let same_entry = g
                .objects
                .get(&candidate.id)
                .and_then(|o| o.records.first())
                .is_some_and(|i| g.records[*i].entry == entry);
            (
                text && !d.text_boxes.contains(&candidate.id),
                !same_entry,
                candidate.id,
            )
        })
        .map(|candidate| candidate.id)
        .ok_or_else(|| refused("no-safe-exemplar"))
}
pub(crate) struct StructuralResult {
    pub entries: BTreeMap<usize, Vec<u8>>,
    pub appended: Vec<StoredEntry>,
    pub changes: Vec<FieldChange>,
    pub dirty_objects: BTreeSet<u64>,
    pub creation_paths: Vec<CreationPath>,
}
pub(crate) fn is_structural(op: &EditOp) -> bool {
    matches!(
        op,
        EditOp::Delete { .. } | EditOp::AddTextBox { .. } | EditOp::AddImage { .. }
    )
}
pub(crate) fn creation_check(
    g: &Graph<'_>,
    d: &Document,
    sheet: u64,
    rect: [f64; 4],
) -> Result<()> {
    if !d.sheets.iter().any(|x| x.id == sheet) {
        return Err(refused("no-evidence"));
    }
    record(g, sheet)?;
    if rect
        .iter()
        .any(|v| !v.is_finite() || !(*v as f32).is_finite())
        || rect[2] < 0.
        || rect[3] < 0.
    {
        return Err(refused("out-of-domain"));
    }
    Ok(())
}
pub(crate) fn deletion_check(g: &Graph<'_>, d: &Document, id: u64) -> Result<()> {
    crate::drawable_check(g, d, id, false)?;
    // A group owns a subtree, whose independent/shared references need their own policy.
    if d.drawables[&id].kind == DrawableKind::Group {
        return Err(refused("no-evidence"));
    }
    let owners = d
        .sheets
        .iter()
        .filter(|x| x.drawables.contains(&id))
        .count();
    if owners != 1
        || d.sheets
            .iter()
            .flat_map(|x| &x.drawables)
            .filter(|x| **x == id)
            .count()
            != 1
    {
        return Err(refused("no-evidence"));
    }
    let parent = d
        .sheets
        .iter()
        .find(|x| x.drawables.contains(&id))
        .ok_or_else(|| refused("no-evidence"))?;
    record(g, parent.id)?;
    Ok(())
}
fn bytes(f: s::FieldSpec, b: &[u8]) -> Result<Vec<u8>> {
    raw::encode(f.number, Value::Bytes(b))
}
fn reference(id: u64) -> Result<Vec<u8>> {
    raw::encode(s::reference::ID.number, Value::Varint(id))
}
fn with_ref(b: &[u8], f: s::FieldSpec, id: u64) -> Result<Vec<u8>> {
    raw::set(b, f, Value::Bytes(&reference(id)?))
}
fn remove(b: &[u8], f: s::FieldSpec) -> Result<Vec<u8>> {
    let m = lc_wire::decode(b)?;
    let mut out = Vec::new();
    for field in m.fields() {
        if field.number() != f.number {
            out.extend(field.original_bytes());
        }
    }
    Ok(out)
}
fn placement(rect: [f64; 4]) -> Result<Vec<u8>> {
    let pair = |a: f64, b: f64| -> Result<Vec<u8>> {
        let mut out = raw::encode(
            s::position_pair::X.number,
            Value::Fixed32((a as f32).to_bits()),
        )?;
        out.extend(raw::encode(
            s::position_pair::Y.number,
            Value::Fixed32((b as f32).to_bits()),
        )?);
        Ok(out)
    };
    let mut out = bytes(s::item_placement::POSITION, &pair(rect[0], rect[1])?)?;
    out.extend(bytes(s::item_placement::SIZE, &pair(rect[2], rect[3])?)?);
    Ok(out)
}
fn set_base(body: &[u8], kind: DrawableKind, sheet: u64, rect: [f64; 4]) -> Result<Vec<u8>> {
    let p = crate::base_path(kind);
    let mut base = if body.is_empty() {
        Vec::new()
    } else {
        crate::at(body, &p)?.to_vec()
    };
    let old_geometry = raw::bytes(&base, s::drawing_base::GEOMETRY)?.unwrap_or(&[]);
    let mut geometry = old_geometry.to_vec();
    let new = placement(rect)?;
    for f in [s::item_placement::POSITION, s::item_placement::SIZE] {
        geometry = raw::set(
            &geometry,
            f,
            Value::Bytes(raw::bytes(&new, f)?.ok_or_else(|| refused("no-evidence"))?),
        )?;
    }
    geometry = raw::set(&geometry, s::item_placement::ROTATION, Value::Fixed32(0))?;
    base = raw::set(&base, s::drawing_base::GEOMETRY, Value::Bytes(&geometry))?;
    base = raw::set(&base, s::drawing_base::LOCKED, Value::Varint(0))?;
    base = with_ref(&base, s::drawing_ownership::PARENT, sheet)?;
    if kind == DrawableKind::Shape {
        let styled = raw::bytes(body, s::shape_outer::STYLED)?.unwrap_or(&[]);
        let styled = raw::set(styled, s::styled_shape::BASE, Value::Bytes(&base))?;
        raw::set(body, s::shape_outer::STYLED, Value::Bytes(&styled))
    } else {
        raw::set(body, s::other_outer::BASE, Value::Bytes(&base))
    }
}
fn rewrite(
    entries: &mut BTreeMap<usize, Vec<u8>>,
    g: &Graph<'_>,
    payloads: &BTreeMap<usize, Vec<u8>>,
    removed: &BTreeSet<u64>,
) -> Result<()> {
    let mut per_entry = BTreeMap::<usize, BTreeMap<(usize, usize), Vec<u8>>>::new();
    let mut locals = BTreeMap::<usize, usize>::new();
    for (i, r) in g.records.iter().enumerate() {
        let n = locals.entry(r.entry).or_default();
        if let Some(b) = payloads.get(&i) {
            per_entry
                .entry(r.entry)
                .or_default()
                .insert((*n, 0), b.clone());
        }
        *n += 1;
    }
    for (&entry, raw) in entries.iter_mut() {
        if let Some(p) = per_entry.get(&entry) {
            *raw = iwa::replace_payloads(raw, p)?;
        }
        if !removed.is_empty() {
            let mut out = Vec::new();
            for a in iwa::decode_archives(raw)? {
                if !a.identifier.is_some_and(|id| removed.contains(&id)) {
                    out.extend(a.encode());
                }
            }
            *raw = out;
        }
    }
    Ok(())
}
fn counter(g: &Graph<'_>) -> Result<(Option<u64>, u64)> {
    let mut high = g.objects.keys().next_back().copied().unwrap_or(0);
    let mut meta = None;
    for r in &g.records {
        for p in &r.parts {
            if p.type_id == s::package_index::TYPE_ID {
                let id = r.identifier.ok_or_else(|| refused("no-evidence"))?;
                record(g, id)?;
                if meta.replace(id).is_some() {
                    return Err(refused("no-evidence"));
                }
                high = high.max(raw::uint(p.payload, s::package_index::LAST_ID, 0)?);
                for a in raw::list(p.payload, s::asset_catalog::ASSETS)? {
                    high = high.max(raw::uint(a, s::asset_record::ID, 0)?);
                }
            }
        }
    }
    Ok((meta, high))
}
pub(crate) fn execute(
    package: &Package,
    source: &dyn ByteSource,
    ops: &[EditOp],
) -> Result<StructuralResult> {
    if ops.len() > 100_000 {
        return Err(lc_container::Error::Limit.into());
    }
    let mut result = StructuralResult {
        entries: crate::read_entries(package, source)?,
        appended: Vec::new(),
        changes: Vec::new(),
        dirty_objects: BTreeSet::new(),
        creation_paths: Vec::new(),
    };
    let initial = crate::graph(&result.entries)?;
    let (_, mut high) = counter(&initial)?;
    drop(initial);
    for op in ops {
        let g = crate::graph(&result.entries)?;
        let d = Document::from_graph(&g)?;
        if !is_structural(op) {
            let edited = crate::apply(&g, std::slice::from_ref(op))?;
            let mut next = result.entries.clone();
            rewrite(&mut next, &g, &edited.payloads, &BTreeSet::new())?;
            result.entries = next;
            result.changes.extend(edited.changes);
            result.dirty_objects.extend(edited.dirty_objects);
            continue;
        }
        crate::validate(&g, &d, op)?;
        let mut edits = crate::Edits::default();
        let mut removed = BTreeSet::new();
        let mut additions = Vec::new();
        match op {
            EditOp::Delete { id } => {
                let sheet = d
                    .sheets
                    .iter()
                    .find(|x| x.drawables.contains(id))
                    .ok_or_else(|| refused("no-evidence"))?;
                let (i, b) = record(&g, sheet.id)?;
                let mut parent = Vec::new();
                for field in lc_wire::decode(b)?.fields() {
                    let delete = if field.number() == s::sheet_root::DRAWABLES.number {
                        let Value::Bytes(r) = field.value()? else {
                            return Err(refused("no-evidence"));
                        };
                        raw::uint(r, s::reference::ID, 0)? == *id
                    } else {
                        false
                    };
                    if !delete {
                        parent.extend(field.original_bytes());
                    }
                }
                edits.payloads.insert(i, parent);
                edits.changes.push(FieldChange {
                    object: sheet.id,
                    path: vec![(s::sheet_root::DRAWABLES.number, usize::MAX)],
                });
                edits.dirty_objects.extend([sheet.id, *id]);
                removed.insert(*id);
            }
            EditOp::AddTextBox {
                sheet,
                x,
                y,
                w,
                h,
                text: _,
            }
            | EditOp::AddImage {
                sheet,
                x,
                y,
                w,
                h,
                source: _,
            } => {
                let is_text = matches!(op, EditOp::AddTextBox { .. });
                let (si, sb) = record(&g, *sheet)?;
                let entry = g.records[si].entry;
                let (meta, observed_high) = counter(&g)?;
                high = high.max(observed_high);
                high = high.checked_add(1).ok_or(lc_container::Error::Limit)?;
                let id = high;
                high = high.checked_add(1).ok_or(lc_container::Error::Limit)?;
                let child = high;
                u32::try_from(high).map_err(|_| lc_container::Error::Limit)?;
                let rect = [*x, *y, *w, *h];
                let exemplar = exemplar(&g, &d, *sheet, is_text)?;
                let mut body = record(&g, exemplar)?.1.to_vec();
                body = set_base(
                    &body,
                    if is_text {
                        DrawableKind::Shape
                    } else {
                        DrawableKind::Image
                    },
                    *sheet,
                    rect,
                )?;
                if let EditOp::AddTextBox { text, .. } = op {
                    let mut storage = {
                        let owner = exemplar;
                        let mut e = crate::Edits::default();
                        crate::set_text(&g, &d, &mut e, owner, text)?;
                        let sid = d.text_owners[&owner];
                        let (i, b) = record(&g, sid)?;
                        e.payloads.remove(&i).unwrap_or_else(|| b.to_vec())
                    };
                    // New storage identity retains style/context references but never aliases original content.
                    if raw::list(&storage, s::text_storage::CHUNKS)?.is_empty() {
                        storage = raw::replace_list(
                            &storage,
                            s::text_storage::CHUNKS,
                            &[text.as_bytes().to_vec()],
                        )?;
                    }
                    body = with_ref(&body, s::text_shape::STORAGE, child)?;
                    body = with_ref(&body, s::text_shape::DEPRECATED_STORAGE, child)?;
                    body = raw::set(&body, s::text_shape::IS_BOX, Value::Varint(1))?;
                    additions.push((entry, id, s::shape_item::TYPE_ID, body));
                    additions.push((entry, child, s::text_storage::TYPE_ID, storage));
                } else if let EditOp::AddImage { source, .. } = op {
                    let b = source.bytes()?;
                    let (_, _, extension) = image_dimensions(&b)?;
                    let mut suffix = 0u32;
                    let name = loop {
                        let name = format!("Data/lc-{child}-{suffix}.{extension}");
                        if package.find_all(&name).is_empty()
                            && !result.appended.iter().any(|e| e.name == name)
                        {
                            break name;
                        }
                        suffix = suffix.checked_add(1).ok_or(lc_container::Error::Limit)?;
                    };
                    for f in [
                        s::image_source::MASK,
                        s::image_source::PREVIEW,
                        s::image_source::WEB,
                        s::image_gallery::GALLERY,
                    ] {
                        body = remove(&body, f)?;
                    }
                    body = with_ref(&body, s::image_source::DATA, child)?;
                    let mid = meta.ok_or_else(|| refused("no-evidence"))?;
                    let (mi, mb) = record(&g, mid)?;
                    let mut asset = raw::encode(s::asset_record::ID.number, Value::Varint(child))?;
                    asset.extend(bytes(
                        s::asset_write::CONTENT_HASH,
                        &crate::asset_digest(&b),
                    )?);
                    asset.extend(bytes(
                        s::asset_write::SUGGESTED_FILE,
                        name.trim_start_matches("Data/").as_bytes(),
                    )?);
                    asset.extend(bytes(
                        s::asset_record::FILE,
                        name.trim_start_matches("Data/").as_bytes(),
                    )?);
                    let mut registered = mb.to_vec();
                    registered.extend(bytes(s::asset_catalog::ASSETS, &asset)?);
                    edits.payloads.insert(mi, registered);
                    edits.changes.push(FieldChange {
                        object: mid,
                        path: vec![(s::asset_catalog::ASSETS.number, usize::MAX)],
                    });
                    edits.dirty_objects.insert(mid);
                    result.appended.push(StoredEntry { name, bytes: b });
                    additions.push((entry, id, s::image_item::TYPE_ID, body));
                }
                let mut parent = sb.to_vec();
                parent.extend(bytes(s::sheet_root::DRAWABLES, &reference(id)?)?);
                edits.payloads.insert(si, parent);
                edits.changes.push(FieldChange {
                    object: *sheet,
                    path: vec![(s::sheet_root::DRAWABLES.number, usize::MAX)],
                });
                edits.dirty_objects.insert(*sheet);
                if let Some(mid) = meta {
                    let (mi, mb) = record(&g, mid)?;
                    let mb = edits.payloads.get(&mi).map_or(mb, Vec::as_slice);
                    edits.payloads.insert(
                        mi,
                        raw::set(mb, s::package_index::LAST_ID, Value::Varint(high))?,
                    );
                    edits.changes.push(FieldChange {
                        object: mid,
                        path: vec![(s::package_index::LAST_ID.number, 0)],
                    });
                    edits.dirty_objects.insert(mid);
                }
                result.creation_paths.push(CreationPath {
                    id,
                    path: "clone",
                    kind: if is_text { "text" } else { "image" },
                    exemplar: Some(exemplar),
                    strategy: if is_text && !d.text_boxes.contains(&exemplar) {
                        "text-bearing-shape"
                    } else if g.records[record(&g, exemplar)?.0].entry != entry {
                        "cross-entry-same-kind"
                    } else {
                        "same-entry-same-kind"
                    },
                });
            }
            _ => return Err(refused("no-evidence")),
        }
        let mut next = result.entries.clone();
        rewrite(&mut next, &g, &edits.payloads, &removed)?;
        for (entry, id, kind, body) in additions {
            next.get_mut(&entry)
                .ok_or_else(|| refused("no-evidence"))?
                .extend(iwa::new_archive(id, kind, &body)?);
            edits.dirty_objects.insert(id);
        }
        if next.values().map(Vec::len).sum::<usize>() > 64 * 1024 * 1024
            || result.appended.iter().map(|e| e.bytes.len()).sum::<usize>() > 64 * 1024 * 1024
        {
            return Err(lc_container::Error::Limit.into());
        }
        result.entries = next;
        result.changes.extend(edits.changes);
        result.dirty_objects.extend(edits.dirty_objects);
    }
    Ok(result)
}
pub(crate) fn plan(source: &dyn ByteSource, package: &Package, ops: &[EditOp]) -> Result<EditPlan> {
    let edited = execute(package, source, ops)?;
    let original = crate::read_entries(package, source)?;
    let mut replacements = BTreeMap::new();
    for (i, b) in &edited.entries {
        if original.get(i) != Some(b) {
            replacements.insert(*i, iwa::encode_chunks(b)?);
        }
    }
    Ok(EditPlan {
        object_ids: BTreeMap::new(),
        dirty_entries: replacements.keys().copied().collect(),
        save: package.replacement_append_plan(source, &replacements, &edited.appended)?,
        dirty_objects: edited.dirty_objects,
        changes: edited.changes,
        creation_paths: edited.creation_paths,
    })
}

/// Header-level image validation, never codec execution. Dimensions have a pixel cap.
pub fn image_dimensions(b: &[u8]) -> Result<(u32, u32, &'static str)> {
    if b.len() > IMAGE_LIMIT {
        return Err(lc_container::Error::Limit.into());
    }
    let valid = |w: u32, h: u32, ext| {
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 64 * 1024 * 1024 {
            Err(refused("out-of-domain"))
        } else {
            Ok((w, h, ext))
        }
    };
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        if b.len() < 33
            || b.get(12..16) != Some(b"IHDR")
            || b.get(8..12) != Some(&13u32.to_be_bytes())
        {
            return Err(refused("invalid-image"));
        }
        let w = u32::from_be_bytes(b[16..20].try_into().map_err(|_| refused("invalid-image"))?);
        let h = u32::from_be_bytes(b[20..24].try_into().map_err(|_| refused("invalid-image"))?);
        let mut at = 8usize;
        let mut data = false;
        let mut ended = false;
        while at < b.len() {
            let n = b.get(at..at + 4).ok_or_else(|| refused("invalid-image"))?;
            let n =
                u32::from_be_bytes(n.try_into().map_err(|_| refused("invalid-image"))?) as usize;
            let end = at
                .checked_add(n)
                .and_then(|v| v.checked_add(12))
                .ok_or(lc_container::Error::Limit)?;
            if end > b.len() {
                return Err(refused("invalid-image"));
            }
            let kind = &b[at + 4..at + 8];
            let crc = u32::from_be_bytes(
                b[end - 4..end]
                    .try_into()
                    .map_err(|_| refused("invalid-image"))?,
            );
            if crc32fast::hash(&b[at + 4..end - 4]) != crc {
                return Err(refused("invalid-image"));
            }
            if kind == b"IDAT" {
                data = true;
            }
            if kind == b"IEND" {
                if n != 0 || end != b.len() {
                    return Err(refused("invalid-image"));
                }
                ended = true;
            }
            at = end;
        }
        if !data || !ended {
            return Err(refused("invalid-image"));
        }
        return valid(w, h, "png");
    }
    if b.starts_with(&[0xff, 0xd8]) && b.ends_with(&[0xff, 0xd9]) {
        let mut at = 2usize;
        while at + 4 <= b.len() {
            if b[at] != 0xff {
                return Err(refused("invalid-image"));
            }
            while at < b.len() && b[at] == 0xff {
                at += 1;
            }
            let marker = *b.get(at).ok_or_else(|| refused("invalid-image"))?;
            at += 1;
            if marker == 0xda || marker == 0xd9 {
                break;
            }
            if marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
                continue;
            }
            let n = b.get(at..at + 2).ok_or_else(|| refused("invalid-image"))?;
            let n = u16::from_be_bytes([n[0], n[1]]) as usize;
            if n < 2 || at + n > b.len() {
                return Err(refused("invalid-image"));
            }
            if matches!(marker,0xc0..=0xc3|0xc5..=0xc7|0xc9..=0xcb|0xcd..=0xcf) {
                if n < 8 {
                    return Err(refused("invalid-image"));
                }
                return valid(
                    u32::from(u16::from_be_bytes([b[at + 5], b[at + 6]])),
                    u32::from(u16::from_be_bytes([b[at + 3], b[at + 4]])),
                    "jpg",
                );
            }
            at += n;
        }
    }
    Err(refused("invalid-image"))
}
#[cfg(test)]
mod guard_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use lc_fixtures::{Item, archive, package};
    fn authored(high: u64, with_exemplar: bool) -> Vec<u8> {
        let root = bytes(s::document_root::SHEETS, &reference(10).unwrap()).unwrap();
        let mut stream = archive(1, s::document_root::TYPE_ID, &root).unwrap();
        let sheet = if with_exemplar {
            bytes(s::sheet_root::DRAWABLES, &reference(30).unwrap()).unwrap()
        } else {
            vec![]
        };
        stream.extend(archive(10, s::sheet_root::TYPE_ID, &sheet).unwrap());
        if with_exemplar {
            let shape = set_base(&[], DrawableKind::Shape, 10, [0., 0., 50., 40.]).unwrap();
            let shape = with_ref(&shape, s::text_shape::STORAGE, 98).unwrap();
            let shape = raw::set(&shape, s::text_shape::IS_BOX, Value::Varint(1)).unwrap();
            stream.extend(archive(30, s::shape_item::TYPE_ID, &shape).unwrap());
            stream.extend(
                archive(
                    98,
                    s::text_storage::TYPE_ID,
                    &bytes(s::text_storage::CHUNKS, b"authored").unwrap(),
                )
                .unwrap(),
            );
        }
        let mut metadata =
            raw::encode(s::package_index::LAST_ID.number, Value::Varint(high)).unwrap();
        metadata.extend(raw::encode(11111, Value::Bytes(b"AUTHORED-OPAQUE")).unwrap());
        stream.extend(archive(2, s::package_index::TYPE_ID, &metadata).unwrap());
        package(&[Item::stored(
            "Index/Document.iwa",
            &iwa::encode_chunks(&stream).unwrap(),
        )])
        .unwrap()
    }
    fn add() -> EditOp {
        EditOp::AddTextBox {
            sheet: 10,
            x: -12000.,
            y: 20000.,
            w: 50.,
            h: 40.,
            text: "가😀\n나".into(),
        }
    }
    #[test]
    fn ids_follow_metadata_high_water_and_never_reuse_in_transaction() {
        let original = authored(1_000_000, true);
        let package = Package::open(&original).unwrap();
        let plan = super::plan(
            &original,
            &package,
            &[add(), EditOp::Delete { id: 1_000_001 }, add()],
        )
        .unwrap();
        assert_eq!(
            plan.creation_paths.iter().map(|p| p.id).collect::<Vec<_>>(),
            [1_000_001, 1_000_003]
        );
        let mut saved = Vec::new();
        plan.save.write(&original, &mut saved).unwrap();
        let p = Package::open(&saved).unwrap();
        let entries = crate::read_entries(&p, &saved).unwrap();
        let g = crate::graph(&entries).unwrap();
        let (_, b) = record(&g, 2).unwrap();
        assert_eq!(
            raw::uint(b, s::package_index::LAST_ID, 0).unwrap(),
            1_000_004
        );
        assert!(
            b.windows(b"AUTHORED-OPAQUE".len())
                .any(|b| b == b"AUTHORED-OPAQUE")
        );
    }
    #[test]
    fn overflowing_id_space_refuses_before_save() {
        for high in [u64::MAX, u64::from(u32::MAX), u64::from(u32::MAX) - 1] {
            let original = authored(high, true);
            let p = Package::open(&original).unwrap();
            assert_eq!(
                super::plan(&original, &p, &[add()]).unwrap_err().code(),
                "limit"
            );
        }
    }
    #[test]
    fn malformed_exemplar_never_falls_back_to_minimal_creation() {
        let original = authored(1000, false);
        let p = Package::open(&original).unwrap();
        let raw = iwa::decode_chunks(&p.entries[0].read(&original).unwrap()).unwrap();
        let archives = iwa::decode_archives(&raw).unwrap();
        let index = archives
            .iter()
            .position(|a| a.identifier == Some(10))
            .unwrap();
        let raw = iwa::replace_payloads(
            &raw,
            &BTreeMap::from([(
                (index, 0),
                bytes(s::sheet_root::DRAWABLES, &reference(20).unwrap()).unwrap(),
            )]),
        )
        .unwrap();
        let mut shape = bytes(s::shape_outer::STYLED, &[]).unwrap();
        shape = with_ref(&shape, s::text_shape::STORAGE, 99).unwrap();
        shape = raw::set(&shape, s::text_shape::IS_BOX, Value::Varint(1)).unwrap();
        let mut raw = raw;
        raw.extend(archive(20, s::shape_item::TYPE_ID, &shape).unwrap());
        raw.extend(
            archive(
                99,
                s::text_storage::TYPE_ID,
                &bytes(s::text_storage::CHUNKS, b"authored").unwrap(),
            )
            .unwrap(),
        );
        let b = package(&[Item::stored(
            "Index/Document.iwa",
            &iwa::encode_chunks(&raw).unwrap(),
        )])
        .unwrap();
        let p = Package::open(&b).unwrap();
        assert_eq!(
            super::plan(&b, &p, &[add()]).unwrap_err().code(),
            "no-safe-exemplar"
        );
    }
    #[test]
    fn arbitrary_image_headers_return_without_panics() {
        for seed in 0..512u64 {
            let mut state = seed + 1;
            let mut b = Vec::new();
            for _ in 0..(seed as usize % 300) {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                b.push((state >> 32) as u8);
            }
            let _ = image_dimensions(&b);
            for prefix in [b"\x89PNG\r\n\x1a\n".as_slice(), &[0xff, 0xd8]] {
                let mut v = prefix.to_vec();
                v.extend(&b);
                let _ = image_dimensions(&v);
            }
        }
    }
    #[test]
    fn raster_guard_checks_crc_dimensions_magic_and_limit() {
        let b = lc_fixtures::media::png();
        assert_eq!(image_dimensions(&b).unwrap(), (1, 1, "png"));
        for n in 0..b.len() {
            assert!(image_dimensions(&b[..n]).is_err());
        }
        let mut broken = b.clone();
        broken[29] ^= 1;
        assert!(image_dimensions(&broken).is_err());
        assert!(image_dimensions(b"GIF89a").is_err());
        assert!(image_dimensions(&vec![0; IMAGE_LIMIT + 1]).is_err());
        let mut zero = b.clone();
        zero[16..20].fill(0);
        let crc = crc32fast::hash(&zero[12..29]);
        zero[29..33].copy_from_slice(&crc.to_be_bytes());
        assert!(image_dimensions(&zero).is_err());
    }
}
