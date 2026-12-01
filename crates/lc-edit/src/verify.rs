//! Content-free round-trip verification. Expected edits are replayed against the
//! original, never inferred from the saved document's changed fields.
use crate::{EditOp, FieldChange, ReplayMode, Result};
use lc_container::{ByteSource, Package, SavePlan, Segment, iwa};
use lc_model::{Document, graph::Graph};
use std::collections::{BTreeMap, BTreeSet};
#[path = "verify_structure.rs"]
mod structure_verify;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerificationReport {
    pub l0: bool,
    pub l1: bool,
    /// None means there was no expected edit log to establish allowed fields.
    pub l2: Option<bool>,
    pub l3: Option<bool>,
    pub changed_entries: usize,
}
impl VerificationReport {
    pub fn passed(&self) -> bool {
        self.l1 && self.l2 != Some(false) && self.l3 != Some(false)
    }
}

/// Verify the complete package without returning names, text, or payload bytes.
/// Without an expected log, changed stored IWA entries are allowed at L1, but
/// object/semantic preservation is deliberately reported as unverified.
pub fn verify(
    original: &dyn ByteSource,
    original_package: &Package,
    saved: &dyn ByteSource,
    saved_package: &Package,
    expected: Option<&[EditOp]>,
) -> Result<VerificationReport> {
    verify_with_mode(
        original,
        original_package,
        saved,
        saved_package,
        expected,
        ReplayMode::Standard,
    )
}

/// Replay only the explicitly opted-in Pages or Keynote text operations.
pub fn verify_layout_text(
    original: &dyn ByteSource,
    original_package: &Package,
    saved: &dyn ByteSource,
    saved_package: &Package,
    expected: &[EditOp],
    path: &std::path::Path,
) -> Result<VerificationReport> {
    let mode = crate::layout_text_mode(original_package, expected, path)?;
    verify_with_mode(
        original,
        original_package,
        saved,
        saved_package,
        Some(expected),
        mode,
    )
}

/// Replay only explicitly opted-in movement on a verified Keynote slide.
pub fn verify_layout_move(
    original: &dyn ByteSource,
    original_package: &Package,
    saved: &dyn ByteSource,
    saved_package: &Package,
    expected: &[EditOp],
    path: &std::path::Path,
) -> Result<VerificationReport> {
    let mode = crate::layout_move_mode(original_package, expected, path)?;
    verify_with_mode(
        original,
        original_package,
        saved,
        saved_package,
        Some(expected),
        mode,
    )
}

pub fn verify_layout_resize(
    original: &dyn ByteSource,
    original_package: &Package,
    saved: &dyn ByteSource,
    saved_package: &Package,
    expected: &[EditOp],
    path: &std::path::Path,
) -> Result<VerificationReport> {
    let mode = crate::layout_resize_mode(original, original_package, expected, path)?;
    verify_with_mode(
        original,
        original_package,
        saved,
        saved_package,
        Some(expected),
        mode,
    )
}

pub fn verify_layout_placement(
    original: &dyn ByteSource,
    original_package: &Package,
    saved: &dyn ByteSource,
    saved_package: &Package,
    expected: &[EditOp],
    path: &std::path::Path,
) -> Result<VerificationReport> {
    let mode = crate::layout_placement_mode(original, original_package, expected, path)?;
    verify_with_mode(
        original,
        original_package,
        saved,
        saved_package,
        Some(expected),
        mode,
    )
}

fn verify_with_mode(
    original: &dyn ByteSource,
    original_package: &Package,
    saved: &dyn ByteSource,
    saved_package: &Package,
    expected: Option<&[EditOp]>,
    mode: ReplayMode,
) -> Result<VerificationReport> {
    let l0 = ranges_equal(original, 0, original.len()?, saved, 0, saved.len()?)?;
    if original_package.format() == lc_container::Format::LegacyXml {
        return crate::legacy_verify::verify(
            original,
            original_package,
            saved,
            saved_package,
            expected,
            l0,
        );
    }
    if let Some(ops) = expected.filter(|ops| ops.iter().any(crate::structure::is_structural)) {
        return structure_verify::verify(original, original_package, saved, saved_package, ops, l0);
    }
    if original_package.entries.len() != saved_package.entries.len()
        || original_package.format() != saved_package.format()
    {
        return Ok(VerificationReport {
            l0,
            l1: false,
            l2: expected.map(|_| false),
            l3: expected.map(|_| false),
            changed_entries: original_package
                .entries
                .len()
                .abs_diff(saved_package.entries.len()),
        });
    }
    let original_entries = if expected.is_some() {
        read_entries(original_package, original)?
    } else {
        BTreeMap::new()
    };
    let original_graph = graph(&original_entries)?;
    let edits = expected
        .map(|ops| crate::apply_with_mode(&original_graph, ops, mode))
        .transpose()?;
    let allowed: BTreeSet<_> = match &edits {
        Some(edits) => edits
            .payloads
            .keys()
            .filter_map(|i| original_graph.records.get(*i).map(|r| r.entry))
            .collect(),
        None => original_package
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| is_iwa(e) && e.method == 0)
            .map(|(i, _)| i)
            .collect(),
    };
    let mut replacements = BTreeMap::new();
    let mut replacement_bytes = 0u64;
    let mut l1 = true;
    let mut changed_entries = 0;
    for (index, (before, after)) in original_package
        .entries
        .iter()
        .zip(&saved_package.entries)
        .enumerate()
    {
        if before.raw_name != after.raw_name {
            l1 = false;
        }
        if !ranges_equal(
            original,
            before.data_offset,
            before.compressed_size,
            saved,
            after.data_offset,
            after.compressed_size,
        )? {
            changed_entries += 1;
            if allowed.contains(&index) && before.method == 0 && after.method == 0 {
                replacement_bytes = replacement_bytes
                    .checked_add(after.compressed_size)
                    .ok_or(lc_container::Error::Limit)?;
                if replacement_bytes > 64 * 1024 * 1024 {
                    return Err(lc_container::Error::Limit.into());
                }
                // read also validates the saved entry's CRC.
                replacements.insert(index, after.read(saved)?);
            } else {
                l1 = false;
            }
        }
    }
    if l1 {
        // Reconstruct the only authorized ZIP mutation from saved IWA bytes.
        // This also checks names/order, opaque data, unknown extras, comments,
        // preambles, gaps and descriptors, not just the parsed entry list.
        l1 = match original_package.replacement_plan(original, &replacements) {
            Ok(plan) => plan_matches(&plan, original, saved)?,
            Err(_) => false,
        };
    }
    let mut report = VerificationReport {
        l0,
        l1,
        l2: None,
        l3: None,
        changed_entries,
    };
    let Some(edits) = edits else {
        return Ok(report);
    };
    let intended = intended_entries(&original_entries, &original_graph, &edits.payloads)?;
    let observed = read_entries(saved_package, saved)?;
    let l2 = allowed_paths_only(&original_graph, &edits.payloads, &edits.changes)?
        && intended == observed;
    report.l2 = Some(l2);
    // Independently decode both complete semantic models. No serialization or
    // document content leaves this comparison.
    let intended_graph = graph(&intended)?;
    let observed_graph = graph(&observed)?;
    let mut intended_model = mode.document(&intended_graph)?;
    // Phase 8 changes no resource names or links, so intended graph metadata
    // resolves against original package resources without a virtual file copy.
    intended_model.resolve_media(&intended_graph, original_package, original)?;
    let mut observed_model = mode.document(&observed_graph)?;
    observed_model.resolve_media(&observed_graph, saved_package, saved)?;
    let mut original_model = mode.document(&original_graph)?;
    original_model.resolve_media(&original_graph, original_package, original)?;
    report.l3 = Some(
        models_equal(&intended_model, &observed_model)
            && intent_matches(
                &original_model,
                &observed_model,
                expected.unwrap_or_default(),
            )
            && preserved_semantics(
                &original_graph,
                &original_model,
                &observed_model,
                expected.unwrap_or_default(),
            )?
            && mask_geometry_matches(
                &original_graph,
                &observed_graph,
                &original_model,
                expected.unwrap_or_default(),
            )?,
    );
    Ok(report)
}

fn is_iwa(entry: &lc_container::Entry) -> bool {
    entry.name.starts_with("Index/") && entry.name.ends_with(".iwa")
}
fn read_entries(package: &Package, source: &dyn ByteSource) -> Result<BTreeMap<usize, Vec<u8>>> {
    let mut total = 0usize;
    package
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| is_iwa(e))
        .map(|(i, e)| {
            if e.method != 0 {
                return Err(lc_container::Error::Unsupported("압축된 IWA 검증").into());
            }
            let bytes = iwa::decode_chunks(&e.read(source)?)?;
            total = total
                .checked_add(bytes.len())
                .ok_or(lc_container::Error::Limit)?;
            if total > 64 * 1024 * 1024 {
                return Err(lc_container::Error::Limit.into());
            }
            Ok((i, bytes))
        })
        .collect()
}
fn graph(entries: &BTreeMap<usize, Vec<u8>>) -> Result<Graph<'_>> {
    let mut graph = Graph::default();
    for (&entry, bytes) in entries {
        graph.insert_entry(entry, bytes)?;
    }
    Ok(graph)
}
fn intended_entries(
    entries: &BTreeMap<usize, Vec<u8>>,
    original: &Graph<'_>,
    payloads: &BTreeMap<usize, Vec<u8>>,
) -> Result<BTreeMap<usize, Vec<u8>>> {
    let mut local_indices = BTreeMap::<usize, usize>::new();
    let mut per_entry = BTreeMap::<usize, BTreeMap<(usize, usize), Vec<u8>>>::new();
    for (index, record) in original.records.iter().enumerate() {
        let local = local_indices.entry(record.entry).or_default();
        if let Some(payload) = payloads.get(&index) {
            per_entry
                .entry(record.entry)
                .or_default()
                .insert((*local, 0), payload.clone());
        }
        *local += 1;
    }
    entries
        .iter()
        .map(|(&entry, bytes)| {
            Ok((
                entry,
                match per_entry.get(&entry) {
                    Some(replacements) => iwa::replace_payloads(bytes, replacements)?,
                    None => bytes.clone(),
                },
            ))
        })
        .collect()
}

pub(crate) fn ranges_equal(
    left: &dyn ByteSource,
    left_offset: u64,
    left_len: u64,
    right: &dyn ByteSource,
    right_offset: u64,
    right_len: u64,
) -> Result<bool> {
    if left_len != right_len {
        return Ok(false);
    }
    let mut a = [0; 65536];
    let mut b = [0; 65536];
    let mut offset = 0;
    while offset < left_len {
        let n = (left_len - offset).min(a.len() as u64) as usize;
        left.read_at(left_offset + offset, &mut a[..n])?;
        right.read_at(right_offset + offset, &mut b[..n])?;
        if a[..n] != b[..n] {
            return Ok(false);
        }
        offset += n as u64;
    }
    Ok(true)
}
pub(crate) fn plan_matches(
    plan: &SavePlan,
    original: &dyn ByteSource,
    saved: &dyn ByteSource,
) -> Result<bool> {
    let mut offset = 0u64;
    let saved_len = saved.len()?;
    for segment in &plan.segments {
        let len = match segment {
            Segment::CopyRange { len, .. } => *len,
            Segment::Bytes(bytes) => bytes.len() as u64,
        };
        let Some(end) = offset.checked_add(len) else {
            return Ok(false);
        };
        if end > saved_len {
            return Ok(false);
        }
        let equal = match segment {
            Segment::CopyRange { offset: from, len } => {
                ranges_equal(original, *from, *len, saved, offset, *len)?
            }
            Segment::Bytes(bytes) => {
                let mut buffer = [0; 65536];
                let mut equal = true;
                for (index, chunk) in bytes.chunks(buffer.len()).enumerate() {
                    saved.read_at(
                        offset + (index * buffer.len()) as u64,
                        &mut buffer[..chunk.len()],
                    )?;
                    if &buffer[..chunk.len()] != chunk {
                        equal = false;
                        break;
                    }
                }
                equal
            }
        };
        if !equal {
            return Ok(false);
        }
        offset = end;
    }
    Ok(offset == saved_len)
}

fn allowed_paths_only(
    original: &Graph<'_>,
    payloads: &BTreeMap<usize, Vec<u8>>,
    changes: &[FieldChange],
) -> Result<bool> {
    for (&index, payload) in payloads {
        let Some(record) = original.records.get(index) else {
            return Ok(false);
        };
        let [part] = record.parts.as_slice() else {
            return Ok(false);
        };
        let paths: Vec<_> = changes
            .iter()
            .filter(|c| Some(c.object) == record.identifier)
            .map(|c| c.path.as_slice())
            .collect();
        if !wire_changes_allowed(part.payload, payload, &paths, 0)? {
            return Ok(false);
        }
    }
    Ok(true)
}
type IndexedFields<'a> = Vec<((u32, usize), &'a [u8])>;
fn indexed_fields<'a>(message: &lc_wire::Message<'a>) -> IndexedFields<'a> {
    let mut counts = BTreeMap::<u32, usize>::new();
    message
        .fields()
        .iter()
        .map(|field| {
            let occurrence = counts.entry(field.number()).or_default();
            let key = (field.number(), *occurrence);
            *occurrence += 1;
            (key, field.original_bytes())
        })
        .collect()
}
fn wire_changes_allowed(
    before: &[u8],
    after: &[u8],
    allowed: &[&[(u32, usize)]],
    depth: usize,
) -> Result<bool> {
    if before == after {
        return Ok(true);
    }
    if allowed.iter().any(|p| p.is_empty()) {
        return Ok(true);
    }
    if depth >= lc_wire::MAX_DEPTH {
        return Ok(false);
    }
    let a = lc_wire::decode(before)?;
    let b = lc_wire::decode(after)?;
    let a_fields = indexed_fields(&a);
    let b_fields = indexed_fields(&b);
    let a_lookup: BTreeMap<_, _> = a_fields.iter().copied().collect();
    let b_lookup: BTreeMap<_, _> = b_fields.iter().copied().collect();
    let keys: BTreeSet<_> = a_fields.iter().chain(&b_fields).map(|(k, _)| *k).collect();
    // Unmodified field order, including duplicate unknown fields, is fixed.
    let retained = |fields: &IndexedFields<'_>| {
        fields
            .iter()
            .filter(|(k, _)| {
                !allowed
                    .iter()
                    .any(|p| p.len() == 1 && path_key_matches(p[0], *k))
            })
            .map(|(k, _)| *k)
            .collect::<Vec<_>>()
    };
    if retained(&a_fields) != retained(&b_fields) {
        return Ok(false);
    }
    for key in keys {
        let children: Vec<_> = allowed
            .iter()
            .filter(|p| p.first().is_some_and(|head| path_key_matches(*head, key)))
            .map(|p| &p[1..])
            .collect();
        if children.iter().any(|p| p.is_empty()) {
            continue;
        }
        let left = a_lookup.get(&key).copied();
        let right = b_lookup.get(&key).copied();
        let (Some(left), Some(right)) = (left, right) else {
            return Ok(false);
        };
        if left == right {
            continue;
        }
        if children.is_empty() {
            return Ok(false);
        }
        let left_message = lc_wire::decode(left)?;
        let right_message = lc_wire::decode(right)?;
        let (Some(left_field), Some(right_field)) = (
            left_message.fields().first(),
            right_message.fields().first(),
        ) else {
            return Ok(false);
        };
        if left_field.wire_type() != right_field.wire_type() {
            return Ok(false);
        }
        let mut left_key_len = 0;
        let mut right_key_len = 0;
        iwa::varint(left, &mut left_key_len)?;
        iwa::varint(right, &mut right_key_len)?;
        if left[..left_key_len] != right[..right_key_len] {
            return Ok(false);
        }
        match (left_field.value()?, right_field.value()?) {
            (lc_wire::Value::Group(l), lc_wire::Value::Group(r)) => {
                if left[left_key_len + l.len()..] != right[right_key_len + r.len()..]
                    || !wire_changes_allowed(l, r, &children, depth + 1)?
                {
                    return Ok(false);
                }
            }
            (lc_wire::Value::Bytes(l), lc_wire::Value::Bytes(r)) => {
                if !wire_changes_allowed(l, r, &children, depth + 1)? {
                    return Ok(false);
                }
            }
            _ => return Ok(false),
        }
    }
    Ok(true)
}

// A repeated structural list is one evidenced field. MAX covers every original
// and final occurrence, including indices shifted by deletion.
fn path_key_matches(allowed: (u32, usize), actual: (u32, usize)) -> bool {
    allowed.0 == actual.0 && (allowed.1 == actual.1 || allowed.1 == usize::MAX)
}

fn same_document_classification(a: &Document, b: &Document) -> bool {
    a.kind == b.kind && a.estimated_view == b.estimated_view
}

fn models_equal(a: &Document, b: &Document) -> bool {
    same_document_classification(a, b)
        && a.verified_layout == b.verified_layout
        && a.id == b.id
        && a.tables == b.tables
        && a.texts == b.texts
        && a.text_owners == b.text_owners
        && a.text_boxes == b.text_boxes
        && a.images == b.images
        && a.unknown_type_ids == b.unknown_type_ids
        && a.media.assets == b.media.assets
        && a.media.extensions == b.media.extensions
        && a.media.data_entries == b.media.data_entries
        && a.media.resolved_entries == b.media.resolved_entries
        && a.sheets.len() == b.sheets.len()
        && a.sheets
            .iter()
            .zip(&b.sheets)
            .all(|(a, b)| a.id == b.id && a.drawables == b.drawables)
        && a.drawables.len() == b.drawables.len()
        && a.drawables.iter().all(|(id, a)| {
            b.drawables.get(id).is_some_and(|b| {
                a.id == b.id
                    && a.type_id == b.type_id
                    && a.kind == b.kind
                    && a.children == b.children
                    && a.editable == b.editable
                    && a.observation == b.observation
                    && a.shape == b.shape
                    && a.owned_strokes == b.owned_strokes
            })
        })
        && a.unsupported.len() == b.unsupported.len()
        && a.unsupported.iter().zip(&b.unsupported).all(|(a, b)| {
            a.object_id == b.object_id
                && a.sheet == b.sheet
                && a.kind == b.kind
                && a.reason == b.reason
                && a.bbox == b.bbox
        })
}

// This check deliberately does not use the wire writer's expected payloads.
// It catches a writer that round-trips consistently but sets the wrong value.
fn intent_matches(original: &Document, observed: &Document, ops: &[EditOp]) -> bool {
    use lc_model::table::{CellControl, CellValue};
    let mut geometry: BTreeMap<_, _> = original
        .drawables
        .iter()
        .map(|(&id, d)| (id, d.observation))
        .collect();
    let mut texts = BTreeMap::new();
    let mut cells = BTreeMap::new();
    let mut controls = BTreeMap::new();
    for op in ops {
        match op {
            EditOp::Move { id, dx, dy } => {
                let Some(g) = geometry.get_mut(id).and_then(|o| o.geometry.as_mut()) else {
                    return false;
                };
                g.position = [
                    (g.position[0] + dx) as f32 as f64,
                    (g.position[1] + dy) as f32 as f64,
                ];
            }
            EditOp::Resize { id, w, h } => {
                let Some(g) = geometry.get_mut(id).and_then(|o| o.geometry.as_mut()) else {
                    return false;
                };
                g.size = [*w as f32 as f64, *h as f32 as f64];
            }
            EditOp::SetLocked { id, locked } => {
                let Some(g) = geometry.get_mut(id) else {
                    return false;
                };
                g.locked = *locked;
            }
            EditOp::SetText { id, text, .. } => {
                let storage = original.text_owners.get(id).copied().unwrap_or(*id);
                texts.insert(storage, text);
            }
            EditOp::SetCell {
                table,
                row,
                col,
                value,
            } => {
                cells.insert((*table, *row, *col), value);
            }
            EditOp::SetCellControl {
                table,
                row,
                col,
                value,
            } => {
                controls.insert((*table, *row, *col), value);
            }
            EditOp::Delete { .. } | EditOp::AddTextBox { .. } | EditOp::AddImage { .. } => {
                return false;
            }
        }
    }
    // Drawable placement is checked here; dependent mask placement and paths
    // are simulated independently in the checks below.
    if !geometry.iter().all(|(id, g)| {
        observed
            .drawables
            .get(id)
            .is_some_and(|d| d.observation == *g)
    }) {
        return false;
    }
    if !texts.iter().all(|(id, text)| {
        observed
            .texts
            .get(id)
            .is_some_and(|t| &t.text == *text && t.utf16_len == text.encode_utf16().count())
    }) {
        return false;
    }
    for ((table, row, col), value) in cells {
        let Some(cell) = observed.tables.get(&table).and_then(|t| t.cell(row, col)) else {
            return false;
        };
        if !matches!((&cell.value,value.as_str()), (CellValue::Text(actual),Some(wanted)) if actual == wanted)
        {
            return false;
        }
    }
    for ((table, row, col), value) in controls {
        let Some(cell) = observed.tables.get(&table).and_then(|t| t.cell(row, col)) else {
            return false;
        };
        let valid = match &cell.control {
            Some(CellControl::Checkbox { checked }) => value.as_bool() == Some(*checked),
            Some(CellControl::Rating { value: actual }) => {
                value.as_u64() == Some(u64::from(*actual))
            }
            Some(CellControl::Popup { selected, .. }) => {
                if let Some(index) = value.as_u64() {
                    selected.map(u64::from) == Some(index)
                } else if let Some(wanted) = value.as_str() {
                    matches!(&cell.value,CellValue::Text(actual) if actual == wanted)
                } else {
                    value.is_null() && matches!(cell.value, CellValue::Empty)
                }
            }
            None => false,
        };
        if !valid {
            return false;
        }
    }
    true
}

/// Simulate semantic deltas from the original reader model, independently of
/// apply()/FieldChange. In particular, a broad row-data or attribute-table
/// replacement cannot hide collateral cell, style, path or mask changes.
fn preserved_semantics(
    g: &Graph<'_>,
    original: &Document,
    observed: &Document,
    ops: &[EditOp],
) -> Result<bool> {
    use lc_model::{
        shape::Shape,
        table::{Cell, CellControl, CellValue},
        text::{Editability, Paragraph, Run},
    };
    if !same_document_classification(original, observed)
        || original.verified_layout != observed.verified_layout
    {
        return Ok(false);
    }
    let mut texts = original.texts.clone();
    let mut tables = original.tables.clone();
    let mut images = original.images.clone();
    let mut shapes: BTreeMap<u64, Option<Shape>> = original
        .drawables
        .iter()
        .map(|(&id, d)| (id, d.shape.clone()))
        .collect();
    let mut sizes: BTreeMap<_, _> = original
        .drawables
        .iter()
        .filter_map(|(&id, d)| d.observation.geometry.map(|g| (id, g.size)))
        .collect();
    for op in ops {
        match op {
            EditOp::Resize { id, w, h } => {
                let Some(old) = sizes.get_mut(id) else {
                    return Ok(false);
                };
                if *old == [*w, *h] {
                    continue;
                }
                let Some(ratio) = resize_ratio(*old, [*w, *h]) else {
                    return Ok(false);
                };
                *old = [*w as f32 as f64, *h as f32 as f64];
                if let Some(Some(shape)) = shapes.get_mut(id) {
                    scale_shape(shape, ratio);
                }
                if let Some(mask) = images.get_mut(id).and_then(|i| i.mask.as_mut()) {
                    if let Some(geometry) = &mut mask.geometry {
                        scale_pair(&mut geometry.position, ratio);
                        scale_pair(&mut geometry.size, ratio);
                    }
                    scale_shape(&mut mask.shape, ratio);
                }
            }
            EditOp::SetText { id, text, .. } => {
                let storage = original.text_owners.get(id).copied().unwrap_or(*id);
                let Some(value) = texts.get_mut(&storage) else {
                    return Ok(false);
                };
                if original.verified_layout.is_some() {
                    // This operation preserves every UTF-8/UTF-16 boundary.
                    // Compare all original style and paragraph positions as-is.
                    value.text.clone_from(text);
                    continue;
                }
                if value.text == *text && value.editability == Editability::SingleRun {
                    continue;
                }
                let Some(first) = value.paragraphs.first() else {
                    return Ok(false);
                };
                let Some(first_run) = first.runs.first() else {
                    return Ok(false);
                };
                let paragraph_style = first.style.clone();
                let run_style = first_run.style.clone();
                let mut start = 0;
                value.paragraphs = text
                    .split('\n')
                    .map(|line| {
                        let end = start + line.len();
                        let paragraph = Paragraph {
                            start,
                            end,
                            style: paragraph_style.clone(),
                            runs: vec![Run {
                                start,
                                end,
                                style: run_style.clone(),
                            }],
                        };
                        start = end + 1;
                        paragraph
                    })
                    .collect();
                value.text = text.clone();
                value.utf16_len = text.encode_utf16().count();
                value.editability = Editability::SingleRun;
                for attribute in &mut value.attributes {
                    if !attribute.indices.is_empty() {
                        attribute.indices = vec![0];
                    }
                }
            }
            EditOp::SetCell {
                table,
                row,
                col,
                value,
            } => {
                let (Some(table), Some(text)) = (tables.get_mut(table), value.as_str()) else {
                    return Ok(false);
                };
                // Replacing the text keeps the look the cell already had.
                let (fill, look) = table
                    .cells
                    .get(&(*row, *col))
                    .map_or((None, None), |cell| (cell.fill, cell.text.clone()));
                table.cells.insert(
                    (*row, *col),
                    Cell {
                        value: CellValue::Text(text.into()),
                        control: None,
                        fill,
                        text: look,
                    },
                );
            }
            EditOp::SetCellControl {
                table,
                row,
                col,
                value,
            } => {
                let Some(cell) = tables
                    .get_mut(table)
                    .and_then(|t| t.cells.get_mut(&(*row, *col)))
                else {
                    return Ok(false);
                };
                match cell.control.as_mut() {
                    Some(CellControl::Checkbox { checked }) => {
                        let Some(wanted) = value.as_bool() else {
                            return Ok(false);
                        };
                        *checked = wanted;
                        cell.value = CellValue::Bool(wanted);
                    }
                    Some(CellControl::Rating { value: rating }) => {
                        let Some(wanted) = value.as_u64().and_then(|n| u8::try_from(n).ok()) else {
                            return Ok(false);
                        };
                        *rating = wanted;
                        cell.value = CellValue::Number(f64::from(wanted));
                    }
                    Some(CellControl::Popup { selected, .. }) => {
                        let Some(options) = popup_options(g, original, *table, *row, *col)? else {
                            return Ok(false);
                        };
                        let wanted = if let Some(index) =
                            value.as_u64().and_then(|n| usize::try_from(n).ok())
                        {
                            options.get(index)
                        } else {
                            options.iter().find(|option| match option {
                                CellValue::Text(t) => value.as_str() == Some(t.as_str()),
                                CellValue::Empty => value.is_null(),
                                _ => false,
                            })
                        };
                        let Some(wanted) = wanted else {
                            return Ok(false);
                        };
                        *selected = options
                            .iter()
                            .position(|v| v == wanted)
                            .and_then(|i| u32::try_from(i).ok());
                        cell.value = wanted.clone();
                    }
                    None => return Ok(false),
                }
            }
            EditOp::Move { .. } | EditOp::SetLocked { .. } => {}
            EditOp::Delete { .. } | EditOp::AddTextBox { .. } | EditOp::AddImage { .. } => {
                return Ok(false);
            }
        }
    }
    Ok(texts == observed.texts
        && tables == observed.tables
        && images == observed.images
        && shapes.len() == observed.drawables.len()
        && shapes.iter().all(|(id, shape)| {
            observed
                .drawables
                .get(id)
                .is_some_and(|d| &d.shape == shape)
        })
        && original.media.assets == observed.media.assets
        && original.media.extensions == observed.media.extensions
        && original.media.data_entries == observed.media.data_entries
        && original.media.resolved_entries == observed.media.resolved_entries
        && original.text_owners == observed.text_owners
        && original.text_boxes == observed.text_boxes)
}

fn resize_ratio(old: [f64; 2], wanted: [f64; 2]) -> Option<[f64; 2]> {
    let mut ratio = [1.; 2];
    for axis in 0..2 {
        if old[axis] == 0. {
            if wanted[axis] != 0. {
                return None;
            }
        } else {
            ratio[axis] = wanted[axis] / old[axis];
        }
    }
    Some(ratio)
}
fn scale_pair(pair: &mut [f64; 2], ratio: [f64; 2]) {
    for axis in 0..2 {
        pair[axis] = (pair[axis] * ratio[axis]) as f32 as f64;
    }
}
fn scale_shape(shape: &mut lc_model::shape::Shape, ratio: [f64; 2]) {
    use lc_model::shape::{Path, PathCommand};
    scale_pair(&mut shape.natural_size, ratio);
    let scalar = ratio[0].min(ratio[1]);
    match &mut shape.path {
        Path::Bezier(commands) => {
            for command in commands {
                match command {
                    PathCommand::Move(p) | PathCommand::Line(p) => scale_pair(p, ratio),
                    PathCommand::Quad(a, b) => {
                        scale_pair(a, ratio);
                        scale_pair(b, ratio);
                    }
                    PathCommand::Cubic(a, b, c) => {
                        scale_pair(a, ratio);
                        scale_pair(b, ratio);
                        scale_pair(c, ratio);
                    }
                    PathCommand::Close => {}
                }
            }
        }
        Path::RoundedRect { radius } => *radius = (*radius * scalar) as f32 as f64,
        Path::Callout {
            tail_position,
            tail_size,
            corner_radius,
            ..
        } => {
            scale_pair(tail_position, ratio);
            *tail_size = (*tail_size * scalar) as f32 as f64;
            *corner_radius = (*corner_radius * scalar) as f32 as f64;
        }
        // E-0005: x is a natural-coordinate length; y is dimensionless.
        Path::Arrow { point } => point[0] = (point[0] * ratio[0]) as f32 as f64,
    }
}

fn object_payload<'a>(graph: &Graph<'a>, id: u64) -> Result<&'a [u8]> {
    graph
        .objects
        .get(&id)
        .and_then(|o| o.records.first())
        .and_then(|i| graph.records.get(*i))
        .and_then(|r| r.parts.first())
        .map(|p| p.payload)
        .ok_or_else(|| lc_container::Error::Corrupt("검증 객체 참조").into())
}
fn byte_fields(data: &[u8], spec: lc_schema::FieldSpec) -> Result<Vec<Vec<u8>>> {
    let message = lc_wire::decode(data)?;
    spec.values(&message)?
        .into_iter()
        .map(|v| match v {
            lc_wire::Value::Bytes(bytes) => Ok(bytes.to_vec()),
            _ => Err(lc_container::Error::Corrupt("검증 바이트 필드").into()),
        })
        .collect()
}
fn byte_field(data: &[u8], spec: lc_schema::FieldSpec) -> Result<Option<Vec<u8>>> {
    Ok(byte_fields(data, spec)?.into_iter().next())
}
fn number_field(data: &[u8], spec: lc_schema::FieldSpec, default: u64) -> Result<u64> {
    let message = lc_wire::decode(data)?;
    match spec.values(&message)?.as_slice() {
        [] => Ok(default),
        [lc_wire::Value::Varint(n)] => Ok(*n),
        _ => Err(lc_container::Error::Corrupt("검증 숫자 필드").into()),
    }
}
fn reference_field(data: &[u8], spec: lc_schema::FieldSpec) -> Result<Option<u64>> {
    byte_field(data, spec)?
        .map(|bytes| number_field(&bytes, lc_schema::reference::ID, u64::MAX))
        .transpose()
}

// Mask placement is read directly from both graphs, even when an unresolved
// image resource prevents the higher-level reader from constructing Image.
fn mask_geometry_matches(
    original: &Graph<'_>,
    observed: &Graph<'_>,
    document: &Document,
    ops: &[EditOp],
) -> Result<bool> {
    use lc_model::DrawableKind;
    let mut image_masks = BTreeMap::new();
    let mut masks = BTreeMap::new();
    let mut paths = BTreeMap::new();
    let mut sizes: BTreeMap<_, _> = document
        .drawables
        .iter()
        .filter_map(|(&id, d)| d.observation.geometry.map(|g| (id, g.size)))
        .collect();
    for (&id, draw) in &document.drawables {
        if draw.kind != DrawableKind::Image {
            continue;
        }
        let mask = reference_field(object_payload(original, id)?, lc_schema::image_source::MASK)?;
        if mask != reference_field(object_payload(observed, id)?, lc_schema::image_source::MASK)? {
            return Ok(false);
        }
        if let Some(mask) = mask {
            image_masks.insert(id, mask);
            if let std::collections::btree_map::Entry::Vacant(entry) = masks.entry(mask) {
                entry.insert(lc_model::geometry::observe(
                    original,
                    mask,
                    DrawableKind::Image,
                )?);
                paths.insert(mask, mask_path(original, mask)?);
            }
        }
    }
    for op in ops {
        if let EditOp::Resize { id, w, h } = op {
            let Some(size) = sizes.get_mut(id) else {
                return Ok(false);
            };
            if *size == [*w, *h] {
                continue;
            }
            let Some(ratio) = resize_ratio(*size, [*w, *h]) else {
                return Ok(false);
            };
            *size = [*w as f32 as f64, *h as f32 as f64];
            if let Some(mask) = image_masks
                .get(id)
                .and_then(|id| masks.get_mut(id))
                .and_then(|m| m.geometry.as_mut())
            {
                scale_pair(&mut mask.position, ratio);
                scale_pair(&mut mask.size, ratio);
            }
            if let Some(Some((shape, _))) = image_masks.get(id).and_then(|id| paths.get_mut(id)) {
                scale_shape(shape, ratio);
            }
        }
    }
    for (id, expected) in masks {
        if lc_model::geometry::observe(observed, id, DrawableKind::Image)? != expected {
            return Ok(false);
        }
    }
    for (id, expected) in paths {
        if mask_path(observed, id)? != expected {
            return Ok(false);
        }
    }
    Ok(true)
}

// E-0005/E-0006 give masks the same shared path envelope as drawable shapes.
// Feed that envelope to the public shape reader without requiring media data,
// a resolved image, or the edit writer's path transformation.
fn mask_path(graph: &Graph<'_>, id: u64) -> Result<Option<(lc_model::shape::Shape, [bool; 2])>> {
    use lc_model::graph::{Object, Part, Record};
    use lc_schema as s;
    let Some(source) = byte_field(object_payload(graph, id)?, s::mask_source::PATH)? else {
        return Ok(None);
    };
    fn field(number: u32, bytes: &[u8], output: &mut Vec<u8>) {
        iwa::put_varint((u64::from(number) << 3) | 2, output);
        iwa::put_varint(bytes.len() as u64, output);
        output.extend_from_slice(bytes);
    }
    let mut styled = Vec::new();
    field(s::shape_detail::PATH.number, &source, &mut styled);
    let mut payload = Vec::new();
    field(s::shape_outer::STYLED.number, &styled, &mut payload);
    let mut view = Graph::default();
    view.records.push(Record {
        entry: 0,
        identifier: Some(id),
        should_merge: false,
        raw_header: &[],
        parts: vec![Part {
            type_id: s::shape_item::TYPE_ID,
            base_message_index: None,
            payload: &payload,
        }],
    });
    view.objects.insert(
        id,
        Object {
            records: vec![0],
            editable: false,
        },
    );
    Ok(lc_model::shape::observe(&view, id)
        .ok()
        .and_then(|(shape, flips)| shape.map(|shape| (shape, flips))))
}

// Resolve the requested popup choice using only original records and format
// evidence. The writer's replacement or the saved cell value is never used.
fn popup_options(
    g: &Graph<'_>,
    document: &Document,
    table: u64,
    row: u32,
    col: u32,
) -> Result<Option<Vec<lc_model::table::CellValue>>> {
    use lc_model::table::CellValue;
    use lc_schema::{self as s, table_constants as c};
    let Some(table) = document.tables.get(&table) else {
        return Ok(None);
    };
    let Some(store) = byte_field(object_payload(g, table.model_id)?, s::table_model::STORE)? else {
        return Ok(None);
    };
    let Some(tiles) = byte_field(&store, s::table_store::TILES)? else {
        return Ok(None);
    };
    let tile_size = number_field(&tiles, s::table_tiles::TILE_SIZE, 256)?;
    if tile_size == 0 {
        return Ok(None);
    }
    let mut control_key = None;
    for tile in byte_fields(&tiles, s::table_tiles::ENTRIES)? {
        if number_field(&tile, s::table_tile_ref::INDEX, 0)? != u64::from(row) / tile_size {
            continue;
        }
        let Some(id) = reference_field(&tile, s::table_tile_ref::REFERENCE)? else {
            continue;
        };
        for candidate in byte_fields(object_payload(g, id)?, s::table_tile::ROWS)? {
            if number_field(&candidate, s::table_tile_row::INDEX, u64::MAX)?
                != u64::from(row) % tile_size
            {
                continue;
            }
            let (Some(data), Some(offsets)) = (
                byte_field(&candidate, s::table_tile_row::DATA)?,
                byte_field(&candidate, s::table_tile_row::OFFSETS)?,
            ) else {
                return Ok(None);
            };
            let Some(offset) = offsets.get(col as usize * 2..col as usize * 2 + 2) else {
                return Ok(None);
            };
            let offset = u16::from_le_bytes([offset[0], offset[1]]);
            if offset == c::MISSING_OFFSET as u16 {
                return Ok(None);
            }
            let scale = if number_field(&candidate, s::table_tile_row::WIDE_OFFSETS, 0)? == 1 {
                c::WIDE_OFFSET_SCALE as usize
            } else {
                1
            };
            let Some(cell) = data.get(usize::from(offset) * scale..) else {
                return Ok(None);
            };
            let Some(flags) = cell.get(c::FLAGS_OFFSET as usize..c::HEADER_SIZE as usize) else {
                return Ok(None);
            };
            let Ok(flags) = <[u8; 4]>::try_from(flags) else {
                return Ok(None);
            };
            let flags = u32::from_le_bytes(flags);
            if flags & (1 << c::CONTROL_BIT) == 0 {
                return Ok(None);
            }
            let mut offset = c::HEADER_SIZE as usize;
            for bit in 0..c::CONTROL_BIT {
                if flags & (1 << bit) != 0 {
                    offset += if bit == c::DECIMAL_BIT {
                        16
                    } else if bit <= c::DATE_BIT {
                        8
                    } else {
                        c::INDEXED_SLOT_BYTES as usize
                    };
                }
            }
            let Some(key) = cell.get(offset..offset + 4) else {
                return Ok(None);
            };
            control_key = Some(u64::from(u32::from_le_bytes([
                key[0], key[1], key[2], key[3],
            ])));
        }
    }
    let (Some(key), Some(list)) = (
        control_key,
        reference_field(&store, s::table_store::CONTROLS)?,
    ) else {
        return Ok(None);
    };
    for entry in byte_fields(object_payload(g, list)?, s::table_list::ENTRIES)? {
        if number_field(&entry, s::table_list_entry::KEY, u64::MAX)? != key {
            continue;
        }
        let Some(control) = byte_field(&entry, s::table_list_entry::CONTROL)? else {
            return Ok(None);
        };
        let Some(popup) = reference_field(&control, s::table_control::POPUP)? else {
            return Ok(None);
        };
        let mut options = Vec::new();
        for item in byte_fields(object_payload(g, popup)?, s::table_popup::ITEMS)? {
            if number_field(&item, s::table_popup_item::KIND, 0)? == c::POPUP_BLANK_KIND {
                options.push(CellValue::Empty);
            } else {
                let Some(value) = byte_field(&item, s::table_popup_item::VALUE)? else {
                    return Ok(None);
                };
                let Some(text) = byte_field(&value, s::table_popup_text::TEXT)? else {
                    return Ok(None);
                };
                options.push(CellValue::Text(
                    String::from_utf8(text)
                        .map_err(|_| lc_container::Error::Corrupt("검증 팝업 글"))?,
                ));
            }
        }
        return Ok(Some(options));
    }
    Ok(None)
}

#[cfg(test)]
mod semantic_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use lc_model::{shape::Path, table::CellValue};

    fn pair(
        input: &Vec<u8>,
        ops: &[EditOp],
    ) -> (BTreeMap<usize, Vec<u8>>, Document, Document, Vec<u8>) {
        let package = Package::open(input).unwrap();
        let entries = read_entries(&package, input).unwrap();
        let graph = graph(&entries).unwrap();
        let mut original = Document::from_graph(&graph).unwrap();
        original.resolve_media(&graph, &package, input).unwrap();
        let mut saved = Vec::new();
        crate::plan(input, &package, ops)
            .unwrap()
            .save
            .write(input, &mut saved)
            .unwrap();
        let observed = lc_model::document::load(&saved, &Package::open(&saved).unwrap())
            .unwrap()
            .unwrap();
        assert!(preserved_semantics(&graph, &original, &observed, ops).unwrap());
        (entries, original, observed, saved)
    }

    #[test]
    fn verification_rejects_changed_document_classification() {
        let input = lc_fixtures::text::build().unwrap();
        let (entries, original, mut observed, _) = pair(&input, &[]);
        let graph = graph(&entries).unwrap();
        assert!(models_equal(&original, &observed));
        observed.kind = lc_model::DocumentKind::WordProcessing;
        assert!(!models_equal(&original, &observed));
        assert!(!preserved_semantics(&graph, &original, &observed, &[]).unwrap());
        observed.kind = original.kind;
        observed.estimated_view = !original.estimated_view;
        assert!(!models_equal(&original, &observed));
        assert!(!preserved_semantics(&graph, &original, &observed, &[]).unwrap());
        observed.estimated_view = original.estimated_view;
        observed.verified_layout = Some(lc_model::layout::VerifiedLayout::WordBody(
            lc_model::layout::WordBody {
                root: 1,
                storage: 2,
            },
        ));
        assert!(!models_equal(&original, &observed));
        assert!(!preserved_semantics(&graph, &original, &observed, &[]).unwrap());
    }

    #[test]
    fn independent_table_check_rejects_collateral_values_and_dimensions() {
        let input = lc_fixtures::table::build().unwrap();
        let ops = [EditOp::SetCell {
            table: 101,
            row: 0,
            col: 0,
            value: serde_json::json!("expected"),
        }];
        let (entries, original, mut observed, _) = pair(&input, &ops);
        let graph = graph(&entries).unwrap();
        let table = observed.tables.get_mut(&101).unwrap();
        table.cells.get_mut(&(1, 0)).unwrap().value = CellValue::Text("collateral".into());
        // The requested target is correct, but another cell changed as well.
        assert!(intent_matches(&original, &observed, &ops));
        assert!(!preserved_semantics(&graph, &original, &observed, &ops).unwrap());
        observed
            .tables
            .get_mut(&101)
            .unwrap()
            .cells
            .insert((1, 0), original.tables[&101].cells[&(1, 0)].clone());
        observed.tables.get_mut(&101).unwrap().row_heights[0] += 1.;
        assert!(!preserved_semantics(&graph, &original, &observed, &ops).unwrap());
    }

    #[test]
    fn independent_text_check_rejects_target_style_and_unrelated_text_changes() {
        let input = lc_fixtures::text::build().unwrap();
        let ops = [EditOp::SetText {
            id: 102,
            text: "first\n😀".into(),
            collapse_runs: true,
        }];
        let (entries, original, mut observed, _) = pair(&input, &ops);
        let graph = graph(&entries).unwrap();
        let correct = observed.texts.clone();
        let style = &mut observed.texts.get_mut(&502).unwrap().paragraphs[0].runs[0].style;
        style.bold = !style.bold;
        assert!(intent_matches(&original, &observed, &ops));
        assert!(!preserved_semantics(&graph, &original, &observed, &ops).unwrap());
        observed.texts = correct;
        observed
            .texts
            .get_mut(&501)
            .unwrap()
            .text
            .push_str("collateral");
        assert!(!preserved_semantics(&graph, &original, &observed, &ops).unwrap());
    }

    #[test]
    fn independent_resize_check_rejects_incorrect_curve_and_paint() {
        let input = lc_fixtures::geometry::build().unwrap();
        let ops = [
            EditOp::SetLocked {
                id: 100,
                locked: false,
            },
            EditOp::Resize {
                id: 100,
                w: 240.,
                h: 240.,
            },
        ];
        let (entries, original, mut observed, _) = pair(&input, &ops);
        let graph = graph(&entries).unwrap();
        let correct = observed.drawables[&100].shape.clone();
        observed
            .drawables
            .get_mut(&100)
            .unwrap()
            .shape
            .as_mut()
            .unwrap()
            .natural_size[0] += 1.;
        assert!(intent_matches(&original, &observed, &ops));
        assert!(!preserved_semantics(&graph, &original, &observed, &ops).unwrap());
        observed.drawables.get_mut(&100).unwrap().shape = correct.clone();
        if let Path::Bezier(commands) = &mut observed
            .drawables
            .get_mut(&100)
            .unwrap()
            .shape
            .as_mut()
            .unwrap()
            .path
            && let Some(lc_model::shape::PathCommand::Move(point)) = commands.first_mut()
        {
            point[0] += 1.;
        }
        assert!(!preserved_semantics(&graph, &original, &observed, &ops).unwrap());
        observed.drawables.get_mut(&100).unwrap().shape = correct;
        observed
            .drawables
            .get_mut(&100)
            .unwrap()
            .shape
            .as_mut()
            .unwrap()
            .stroke
            .as_mut()
            .unwrap()
            .width += 1.;
        assert!(!preserved_semantics(&graph, &original, &observed, &ops).unwrap());
    }

    #[test]
    fn independent_mask_check_reads_resolved_images_and_graph_paths() {
        let input = lc_fixtures::media::build().unwrap();
        let ops = [EditOp::Resize {
            id: 100,
            w: 180.,
            h: 180.,
        }];
        let (entries, original, mut observed, saved) = pair(&input, &ops);
        let graph = graph(&entries).unwrap();
        assert!(original.images[&100].mask.is_some());
        assert!(observed.images[&100].mask.is_some());
        let correct = observed.images.clone();
        observed
            .images
            .get_mut(&100)
            .unwrap()
            .mask
            .as_mut()
            .unwrap()
            .geometry
            .as_mut()
            .unwrap()
            .position[0] += 1.;
        assert!(!preserved_semantics(&graph, &original, &observed, &ops).unwrap());
        observed.images = correct;
        if let Path::RoundedRect { radius } = &mut observed
            .images
            .get_mut(&100)
            .unwrap()
            .mask
            .as_mut()
            .unwrap()
            .shape
            .path
        {
            *radius += 1.;
        }
        assert!(!preserved_semantics(&graph, &original, &observed, &ops).unwrap());

        let saved_package = Package::open(&saved).unwrap();
        let mut saved_entries = read_entries(&saved_package, &saved).unwrap();
        let correct_graph = super::graph(&saved_entries).unwrap();
        assert!(mask_geometry_matches(&graph, &correct_graph, &original, &ops).unwrap());
        let mask = object_payload(&correct_graph, 500).unwrap();
        let mut message = lc_wire::decode(mask).unwrap();
        message
            .set(
                &[
                    lc_schema::mask_source::PATH.number,
                    lc_schema::path_source::ROUNDED.number,
                    lc_schema::rounded_source::RADIUS.number,
                ],
                lc_wire::path::Replacement::Fixed32(999f32.to_bits()),
            )
            .unwrap();
        let archives = iwa::decode_archives(&saved_entries[&0]).unwrap();
        let index = archives
            .iter()
            .position(|a| a.identifier == Some(500))
            .unwrap();
        let raw = iwa::replace_payloads(
            &saved_entries[&0],
            &BTreeMap::from([((index, 0), message.encode())]),
        )
        .unwrap();
        saved_entries.insert(0, raw);
        let corrupt_graph = super::graph(&saved_entries).unwrap();
        // Direct graph checking still catches this if image-resource resolution
        // is unavailable and therefore no Image/Mask semantic model exists.
        let mut no_media = original;
        no_media.images.clear();
        assert!(!mask_geometry_matches(&graph, &corrupt_graph, &no_media, &ops).unwrap());
    }
}
