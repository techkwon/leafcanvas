//! Structural verification keeps ZIP preservation, wire preservation, and
//! independently decoded edit intent as separate checks.
use super::*;
use lc_model::DrawableKind;

pub(super) fn verify(
    original: &dyn ByteSource,
    original_package: &Package,
    saved: &dyn ByteSource,
    saved_package: &Package,
    ops: &[EditOp],
    l0: bool,
) -> Result<VerificationReport> {
    let intended = crate::structure::execute(original_package, original, ops)?;
    let original_entries = read_entries(original_package, original)?;
    let original_graph = graph(&original_entries)?;
    let allowed: BTreeSet<_> = intended
        .entries
        .iter()
        .filter_map(|(&index, bytes)| {
            (original_entries.get(&index) != Some(bytes)).then_some(index)
        })
        .collect();
    let mut l1 = original_package.format() == saved_package.format()
        && saved_package.entries.len() == original_package.entries.len() + intended.appended.len();
    let mut changed_entries = 0;
    let mut replacements = BTreeMap::new();
    let mut replacement_bytes = 0u64;
    for (index, before) in original_package.entries.iter().enumerate() {
        let Some(after) = saved_package.entries.get(index) else {
            l1 = false;
            continue;
        };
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
                replacements.insert(index, after.read(saved)?);
            } else {
                l1 = false;
            }
        }
    }
    changed_entries += saved_package
        .entries
        .len()
        .saturating_sub(original_package.entries.len());
    for (after, expected) in saved_package
        .entries
        .iter()
        .skip(original_package.entries.len())
        .zip(&intended.appended)
    {
        if after.raw_name != expected.name.as_bytes()
            || after.method != 0
            || after.flags != 0
            || !after.name.starts_with("Data/")
            || !after.raw_name.is_ascii()
            || after.read(saved)? != expected.bytes
        {
            l1 = false;
        }
    }
    if l1 {
        l1 = match original_package.replacement_append_plan(
            original,
            &replacements,
            &intended.appended,
        ) {
            Ok(plan) => plan_matches(&plan, original, saved)?,
            Err(_) => false,
        };
    }
    let observed = read_entries(saved_package, saved)?;
    let observed_graph = graph(&observed)?;
    let deleted: BTreeSet<_> = ops
        .iter()
        .filter_map(|op| match op {
            EditOp::Delete { id } => Some(*id),
            _ => None,
        })
        .collect();
    let l2 = intended.entries == observed
        && records_preserved(&original_entries, &observed, &intended.changes, &deleted)?;
    let mut original_model = Document::from_graph(&original_graph)?;
    original_model.resolve_media(&original_graph, original_package, original)?;
    let mut observed_model = Document::from_graph(&observed_graph)?;
    observed_model.resolve_media(&observed_graph, saved_package, saved)?;
    let created: Vec<_> = intended.creation_paths.iter().map(|path| path.id).collect();
    let l3 = semantic_intent(
        &original_graph,
        &observed_graph,
        &mut original_model,
        &mut observed_model,
        saved_package,
        saved,
        ops,
        &created,
        &deleted,
        intended.appended.len(),
    )?;
    Ok(VerificationReport {
        l0,
        l1,
        l2: Some(l2),
        l3: Some(l3),
        changed_entries,
    })
}

/// Compare retained physical records directly, rather than trusting a replayed
/// writer to preserve opaque records, their order, headers, and unknown fields.
fn records_preserved(
    original: &BTreeMap<usize, Vec<u8>>,
    observed: &BTreeMap<usize, Vec<u8>>,
    changes: &[FieldChange],
    deleted: &BTreeSet<u64>,
) -> Result<bool> {
    let original_graph = graph(original)?;
    let max_id = original_graph
        .objects
        .keys()
        .next_back()
        .copied()
        .unwrap_or(0);
    if original.keys().ne(observed.keys()) {
        return Ok(false);
    }
    for (&entry, before) in original {
        let before = iwa::decode_archives(before)?;
        let after = iwa::decode_archives(&observed[&entry])?;
        let retained_before: Vec<_> = before
            .iter()
            .filter(|record| !record.identifier.is_some_and(|id| deleted.contains(&id)))
            .collect();
        let retained_after: Vec<_> = after
            .iter()
            .filter(|record| !record.identifier.is_some_and(|id| id > max_id))
            .collect();
        if retained_before.len() != retained_after.len() {
            return Ok(false);
        }
        for (before, after) in retained_before.into_iter().zip(retained_after) {
            if before.identifier != after.identifier
                || before.payloads.len() != after.payloads.len()
            {
                return Ok(false);
            }
            let paths: Vec<_> = changes
                .iter()
                .filter(|change| Some(change.object) == before.identifier)
                .map(|change| change.path.as_slice())
                .collect();
            let mut payloads = BTreeMap::new();
            for (part, (a, b)) in before.payloads.iter().zip(&after.payloads).enumerate() {
                if a != b {
                    if !wire_changes_allowed(a, b, &paths, 0)?
                        || !retained_list_fields(
                            a,
                            b,
                            &paths,
                            deleted,
                            before.messages.get(part).map(|m| m.type_id),
                        )?
                    {
                        return Ok(false);
                    }
                    payloads.insert((0, part), b.to_vec());
                }
            }
            if iwa::replace_payloads(&before.encode(), &payloads)? != after.encode() {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

// A wildcard permits membership changes, never rewriting retained reference or
// asset envelopes. Compare their raw field wrappers in the original positions
// relative to opaque fields as well, including noncanonical wire encodings.
fn retained_list_fields(
    before: &[u8],
    after: &[u8],
    paths: &[&[(u32, usize)]],
    deleted: &BTreeSet<u64>,
    type_id: Option<u64>,
) -> Result<bool> {
    let lists: BTreeSet<_> = paths
        .iter()
        .filter_map(|path| match path {
            [(number, usize::MAX)] => Some(*number),
            _ => None,
        })
        .collect();
    if lists.is_empty() {
        return Ok(true);
    }
    let before = lc_wire::decode(before)?;
    let after = lc_wire::decode(after)?;
    let sheet = type_id == Some(lc_schema::sheet_root::TYPE_ID);
    let mut old_ids = BTreeSet::new();
    for field in before
        .fields()
        .iter()
        .filter(|field| lists.contains(&field.number()))
    {
        let lc_wire::Value::Bytes(value) = field.value()? else {
            return Ok(false);
        };
        let id = number_field(value, lc_schema::reference::ID, u64::MAX)?;
        if !(sheet && deleted.contains(&id)) {
            old_ids.insert((field.number(), id));
        }
    }
    let retained = |message: &lc_wire::Message<'_>| -> Result<Vec<Vec<u8>>> {
        let mut fields = Vec::new();
        for field in message.fields() {
            if lists.contains(&field.number()) {
                let lc_wire::Value::Bytes(value) = field.value()? else {
                    return Err(lc_container::Error::Corrupt("검증 목록").into());
                };
                let id = number_field(value, lc_schema::reference::ID, u64::MAX)?;
                if !old_ids.contains(&(field.number(), id)) {
                    continue;
                }
            } else if paths
                .iter()
                .any(|path| path.first().is_some_and(|(n, _)| *n == field.number()))
            {
                continue;
            }
            fields.push(field.original_bytes().to_vec());
        }
        Ok(fields)
    };
    Ok(retained(&before)? == retained(&after)?)
}

#[allow(clippy::too_many_arguments)]
fn semantic_intent(
    original_graph: &Graph<'_>,
    observed_graph: &Graph<'_>,
    original: &mut Document,
    observed: &mut Document,
    saved_package: &Package,
    saved: &dyn ByteSource,
    ops: &[EditOp],
    created: &[u64],
    deleted: &BTreeSet<u64>,
    appended: usize,
) -> Result<bool> {
    let max_id = id_ceiling(original_graph)?;
    let wanted_additions = ops
        .iter()
        .filter(|op| matches!(op, EditOp::AddTextBox { .. } | EditOp::AddImage { .. }))
        .count();
    let mut unique = BTreeSet::new();
    if created.len() != wanted_additions
        || !created.iter().all(|&id| id > max_id && unique.insert(id))
        || deleted
            .iter()
            .any(|id| observed_graph.objects.contains_key(id))
        || original.id != observed.id
        || original.sheets.len() != observed.sheets.len()
    {
        return Ok(false);
    }
    let mut additions = created.iter();
    let mut wanted_lists: BTreeMap<_, _> = original
        .sheets
        .iter()
        .map(|sheet| {
            (
                sheet.id,
                sheet
                    .drawables
                    .iter()
                    .copied()
                    .filter(|id| !deleted.contains(id))
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    let mut new_storages = observed.texts.keys().filter(|id| **id > max_id);
    let new_storage_ids: BTreeSet<_> = observed
        .texts
        .keys()
        .copied()
        .filter(|id| *id > max_id)
        .collect();
    let text_count = ops
        .iter()
        .filter(|op| matches!(op, EditOp::AddTextBox { .. }))
        .count();
    let expected_records = original_graph.objects.len()
        - deleted
            .iter()
            .filter(|id| original_graph.objects.contains_key(id))
            .count()
        + created.iter().filter(|id| !deleted.contains(id)).count()
        + text_count;
    let removed_records: usize = deleted
        .iter()
        .filter_map(|id| original_graph.objects.get(id))
        .map(|object| object.records.len())
        .sum();
    let expected_physical = original_graph.records.len() - removed_records
        + created.iter().filter(|id| !deleted.contains(id)).count()
        + text_count;
    if observed_graph.objects.len() != expected_records
        || observed_graph.records.len() != expected_physical
        || observed.texts.keys().filter(|id| **id > max_id).count() != text_count
    {
        return Ok(false);
    }
    for (op_index, op) in ops.iter().enumerate() {
        let (sheet, mut x, mut y, mut w, mut h, text, image) = match op {
            EditOp::AddTextBox {
                sheet,
                x,
                y,
                w,
                h,
                text,
            } => (*sheet, *x, *y, *w, *h, Some(text), None),
            EditOp::AddImage {
                sheet,
                x,
                y,
                w,
                h,
                source,
            } => (*sheet, *x, *y, *w, *h, None, Some(source)),
            _ => continue,
        };
        let Some(&id) = additions.next() else {
            return Ok(false);
        };
        let Some(list) = wanted_lists.get_mut(&sheet) else {
            return Ok(false);
        };
        list.push(id);
        let parent_entry = original_graph
            .objects
            .get(&sheet)
            .and_then(|o| o.records.first())
            .and_then(|&index| original_graph.records.get(index))
            .map(|r| r.entry);
        let mut text = text.cloned();
        let storage_id = if text.is_some() {
            let Some(&storage_id) = new_storages.next() else {
                return Ok(false);
            };
            Some(storage_id)
        } else {
            None
        };
        let mut locked = false;
        for later in &ops[op_index + 1..] {
            match later {
                EditOp::Move { id: target, dx, dy } if *target == id => {
                    x = ((x as f32 as f64) + dx) as f32 as f64;
                    y = ((y as f32 as f64) + dy) as f32 as f64;
                }
                EditOp::Resize {
                    id: target,
                    w: new_w,
                    h: new_h,
                } if *target == id => {
                    w = *new_w;
                    h = *new_h;
                }
                EditOp::SetText {
                    id: target,
                    text: value,
                    ..
                } if *target == id || Some(*target) == storage_id => text = Some(value.clone()),
                EditOp::SetLocked {
                    id: target,
                    locked: value,
                } if *target == id => locked = *value,
                _ => {}
            }
        }
        if let (Some(text), Some(storage_id)) = (&text, storage_id) {
            if !observed.texts.get(&storage_id).is_some_and(|value| {
                value.text == *text && value.utf16_len == text.encode_utf16().count()
            }) {
                return Ok(false);
            }
            if !observed_graph
                .objects
                .get(&storage_id)
                .is_some_and(|object| {
                    object.records.len() == 1
                        && observed_graph
                            .records
                            .get(object.records[0])
                            .is_some_and(|record| {
                                Some(record.entry) == parent_entry
                                    && record.parts.len() == 1
                                    && record.parts[0].type_id == lc_schema::text_storage::TYPE_ID
                            })
                })
            {
                return Ok(false);
            }
        }
        if deleted.contains(&id) {
            continue;
        }
        let Some(drawable) = observed.drawables.get(&id) else {
            return Ok(false);
        };
        let Some(geometry) = drawable.observation.geometry else {
            return Ok(false);
        };
        if geometry.position != [x as f32 as f64, y as f32 as f64]
            || geometry.size != [w as f32 as f64, h as f32 as f64]
            || drawable.observation.locked != locked
            || drawable.observation.freehand
            || drawable
                .observation
                .parent
                .is_some_and(|parent| parent != sheet)
            || !drawable.children.is_empty()
            || !drawable.owned_strokes.is_empty()
        {
            return Ok(false);
        }
        if let Some(text) = &text {
            let storage = observed
                .text_owners
                .get(&id)
                .and_then(|storage| observed.texts.get(storage));
            if drawable.kind != DrawableKind::Shape
                || !observed.text_boxes.contains(&id)
                || observed.text_owners.get(&id).copied() != storage_id
                || !storage.is_some_and(|value| {
                    value.text == *text && value.utf16_len == text.encode_utf16().count()
                })
            {
                return Ok(false);
            }
        }
        if let Some(source) = image {
            let Some(data_id) = reference_field(
                object_payload(observed_graph, id)?,
                lc_schema::image_source::DATA,
            )?
            else {
                return Ok(false);
            };
            if data_id <= max_id {
                return Ok(false);
            }
            let Some(image) = observed.images.get(&id) else {
                return Ok(false);
            };
            let Some(resource) = &image.source else {
                return Ok(false);
            };
            let Some(entry) = saved_package.entries.get(resource.entry) else {
                return Ok(false);
            };
            let source = source.bytes()?;
            let bytes = entry.read(saved)?;
            if drawable.kind != DrawableKind::Image
                || bytes != source
                || !image_asset_metadata(observed_graph, data_id, &entry.name, &source)?
                || image_dimensions(&bytes).is_none()
                || image_dimensions(&bytes) != image_dimensions(&source)
                || image.mask.is_some()
                || image.gallery.is_some()
                || image.web_url.is_some()
            {
                return Ok(false);
            }
        }
        // New records belong to the same IWA as their parent sheet.
        if !observed_graph.objects.get(&id).is_some_and(|o| {
            o.records.len() == 1
                && observed_graph.records.get(o.records[0]).map(|r| r.entry) == parent_entry
        }) {
            return Ok(false);
        }
    }
    for list in wanted_lists.values_mut() {
        list.retain(|id| !deleted.contains(id));
    }
    if !original
        .sheets
        .iter()
        .zip(&observed.sheets)
        .all(|(a, b)| a.id == b.id && wanted_lists.get(&a.id) == Some(&b.drawables))
    {
        return Ok(false);
    }
    if wanted_additions > 0 {
        let used = observed_graph
            .objects
            .keys()
            .copied()
            .chain(observed.media.assets.keys().copied())
            .max()
            .unwrap_or(0)
            .max(max_id);
        for part in observed_graph
            .records
            .iter()
            .flat_map(|record| &record.parts)
            .filter(|part| part.type_id == lc_schema::package_index::TYPE_ID)
        {
            if number_field(part.payload, lc_schema::package_index::LAST_ID, 0)? < used {
                return Ok(false);
            }
        }
    }
    let wanted_drawables: BTreeSet<_> = original
        .drawables
        .keys()
        .copied()
        .filter(|id| !deleted.contains(id))
        .chain(created.iter().copied().filter(|id| !deleted.contains(id)))
        .collect();
    if wanted_drawables.iter().ne(observed.drawables.keys()) {
        return Ok(false);
    }
    // Metadata additions may introduce resources, but every original resource
    // must retain precisely its original meaning and resolution.
    if !original
        .media
        .assets
        .iter()
        .all(|(id, asset)| observed.media.assets.get(id) == Some(asset))
        || !original
            .media
            .extensions
            .iter()
            .all(|(id, ext)| observed.media.extensions.get(id) == Some(ext))
        || observed.media.data_entries != original.media.data_entries + appended
        || observed.media.resolved_entries != original.media.resolved_entries + appended
    {
        return Ok(false);
    }
    // Reduce both models to the retained objects; Phase 8's independent semantic
    // simulator then proves all pre-existing text/style/path/table/mask values.
    let original_text_owners = original.text_owners.clone();
    for &id in deleted {
        original.drawables.remove(&id);
        original.images.remove(&id);
        original.tables.remove(&id);
        original.text_owners.remove(&id);
        original.text_boxes.remove(&id);
    }
    observed.drawables.retain(|id, _| !unique.contains(id));
    observed.images.retain(|id, _| !unique.contains(id));
    observed.text_owners.retain(|id, _| !unique.contains(id));
    observed.text_boxes.retain(|id| !unique.contains(id));
    observed
        .texts
        .retain(|id, _| original.texts.contains_key(id));
    observed
        .media
        .assets
        .retain(|id, _| original.media.assets.contains_key(id));
    observed
        .media
        .extensions
        .retain(|id, _| original.media.extensions.contains_key(id));
    observed.media.data_entries = original.media.data_entries;
    observed.media.resolved_entries = original.media.resolved_entries;
    let old_ops: Vec<_> = ops
        .iter()
        .filter_map(|op| {
            if crate::structure::is_structural(op) {
                return None;
            }
            match op {
                EditOp::Move { id, .. }
                | EditOp::Resize { id, .. }
                | EditOp::SetLocked { id, .. }
                    if unique.contains(id) || deleted.contains(id) =>
                {
                    None
                }
                EditOp::SetText {
                    id,
                    text,
                    collapse_runs,
                } => {
                    if unique.contains(id) || new_storage_ids.contains(id) {
                        None
                    } else {
                        Some(EditOp::SetText {
                            id: original_text_owners.get(id).copied().unwrap_or(*id),
                            text: text.clone(),
                            collapse_runs: *collapse_runs,
                        })
                    }
                }
                EditOp::SetCell { table, .. } | EditOp::SetCellControl { table, .. }
                    if deleted.contains(table) =>
                {
                    None
                }
                _ => Some(op.clone()),
            }
        })
        .collect();
    Ok(intent_matches(original, observed, &old_ops)
        && preserved_semantics(original_graph, original, observed, &old_ops)?
        && mask_geometry_matches(original_graph, observed_graph, original, &old_ops)?
        && original.drawables.iter().all(|(id, a)| {
            observed.drawables.get(id).is_some_and(|b| {
                a.id == b.id
                    && a.type_id == b.type_id
                    && a.kind == b.kind
                    && a.children == b.children
                    && a.owned_strokes == b.owned_strokes
                    && a.editable == b.editable
            })
        }))
}

fn image_asset_metadata(
    graph: &Graph<'_>,
    data_id: u64,
    entry_name: &str,
    source: &[u8],
) -> Result<bool> {
    let Some(basename) = entry_name.strip_prefix("Data/") else {
        return Ok(false);
    };
    let digest = crate::asset_digest(source);
    let mut matches = 0usize;
    for part in graph
        .records
        .iter()
        .flat_map(|record| &record.parts)
        .filter(|part| part.type_id == lc_schema::package_index::TYPE_ID)
    {
        for asset in byte_fields(part.payload, lc_schema::asset_catalog::ASSETS)? {
            if number_field(&asset, lc_schema::asset_record::ID, u64::MAX)? != data_id {
                continue;
            }
            matches += 1;
            if byte_fields(&asset, lc_schema::asset_write::CONTENT_HASH)?.as_slice()
                != [digest.as_slice()]
                || byte_fields(&asset, lc_schema::asset_write::SUGGESTED_FILE)?.as_slice()
                    != [basename.as_bytes()]
                || byte_fields(&asset, lc_schema::asset_record::FILE)?.as_slice()
                    != [basename.as_bytes()]
            {
                return Ok(false);
            }
        }
    }
    Ok(matches == 1)
}

fn id_ceiling(graph: &Graph<'_>) -> Result<u64> {
    let mut maximum = graph.objects.keys().next_back().copied().unwrap_or(0);
    for part in graph
        .records
        .iter()
        .flat_map(|record| &record.parts)
        .filter(|part| part.type_id == lc_schema::package_index::TYPE_ID)
    {
        maximum = maximum.max(number_field(
            part.payload,
            lc_schema::package_index::LAST_ID,
            0,
        )?);
        for asset in byte_fields(part.payload, lc_schema::asset_catalog::ASSETS)? {
            maximum = maximum.max(number_field(&asset, lc_schema::asset_record::ID, 0)?);
        }
    }
    Ok(maximum)
}

/// Header-only dimension reading is independent of the creation writer. Full
/// pixel decoding belongs to the codec layer; malformed/unsupported headers fail.
fn image_dimensions(bytes: &[u8]) -> Option<[u32; 2]> {
    let dimensions =
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.get(12..16) == Some(b"IHDR") {
            [
                u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?),
                u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?),
            ]
        } else if bytes.starts_with(&[0xff, 0xd8]) {
            let mut cursor = 2usize;
            loop {
                if bytes.get(cursor) != Some(&0xff) {
                    return None;
                }
                while bytes.get(cursor) == Some(&0xff) {
                    cursor += 1;
                }
                let marker = *bytes.get(cursor)?;
                cursor += 1;
                if marker == 0xda || marker == 0xd9 {
                    return None;
                }
                if marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
                    continue;
                }
                let length = usize::from(u16::from_be_bytes(
                    bytes.get(cursor..cursor.checked_add(2)?)?.try_into().ok()?,
                ));
                if length < 2 {
                    return None;
                }
                let segment = bytes.get(cursor..cursor.checked_add(length)?)?;
                if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
                    break [
                        u32::from(u16::from_be_bytes(segment.get(5..7)?.try_into().ok()?)),
                        u32::from(u16::from_be_bytes(segment.get(3..5)?.try_into().ok()?)),
                    ];
                }
                cursor += length;
            }
        } else {
            return None;
        };
    dimensions.iter().all(|&n| n > 0).then_some(dimensions)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn addition() -> EditOp {
        EditOp::AddTextBox {
            sheet: 20,
            x: -12000.,
            y: 15000.,
            w: 120.,
            h: 80.,
            text: "한글 😀\n둘째".into(),
        }
    }
    fn semantics(mutate: impl FnOnce(&mut Document, u64)) -> bool {
        let input = lc_fixtures::text::build().unwrap();
        let package = Package::open(&input).unwrap();
        let ops = [addition()];
        let plan = crate::plan(&input, &package, &ops).unwrap();
        let mut saved = Vec::new();
        plan.save.write(&input, &mut saved).unwrap();
        let saved_package = Package::open(&saved).unwrap();
        let original_entries = read_entries(&package, &input).unwrap();
        let observed_entries = read_entries(&saved_package, &saved).unwrap();
        let original_graph = graph(&original_entries).unwrap();
        let observed_graph = graph(&observed_entries).unwrap();
        let mut original = Document::from_graph(&original_graph).unwrap();
        original
            .resolve_media(&original_graph, &package, &input)
            .unwrap();
        let mut observed = Document::from_graph(&observed_graph).unwrap();
        observed
            .resolve_media(&observed_graph, &saved_package, &saved)
            .unwrap();
        let id = plan.creation_paths[0].id;
        mutate(&mut observed, id);
        semantic_intent(
            &original_graph,
            &observed_graph,
            &mut original,
            &mut observed,
            &saved_package,
            &saved,
            &ops,
            &[id],
            &BTreeSet::new(),
            0,
        )
        .unwrap()
    }
    #[test]
    fn independent_structural_check_rejects_wrong_values_and_collateral_style() {
        assert!(semantics(|_, _| {}));
        assert!(!semantics(|document, id| {
            document
                .drawables
                .get_mut(&id)
                .unwrap()
                .observation
                .geometry
                .as_mut()
                .unwrap()
                .position[0] += 1.;
        }));
        assert!(!semantics(|document, id| {
            let storage = document.text_owners[&id];
            document.texts.get_mut(&storage).unwrap().text.push('!');
        }));
        assert!(!semantics(|document, _| {
            document.texts.values_mut().next().unwrap().paragraphs[0].runs[0]
                .style
                .bold ^= true;
        }));
        assert!(!semantics(|document, id| {
            document
                .sheets
                .iter_mut()
                .find(|sheet| sheet.id == 20)
                .unwrap()
                .drawables
                .retain(|item| *item != id);
        }));
    }

    #[test]
    fn wildcard_membership_keeps_opaque_reference_bytes_and_field_order() {
        let reference = |id, out: &mut Vec<u8>| {
            iwa::put_varint(8, out);
            iwa::put_varint(id, out);
            iwa::put_varint(99 << 3, out);
            iwa::put_varint(7, out);
        };
        let mut first = Vec::new();
        reference(100, &mut first);
        let mut second = Vec::new();
        reference(101, &mut second);
        let number = lc_schema::sheet_root::DRAWABLES.number;
        let mut before = crate::raw::encode(number, lc_wire::Value::Bytes(&first)).unwrap();
        before.extend(crate::raw::encode(777, lc_wire::Value::Varint(42)).unwrap());
        before.extend(crate::raw::encode(number, lc_wire::Value::Bytes(&second)).unwrap());
        let path = [(number, usize::MAX)];
        let mut added = before.clone();
        added.extend(crate::raw::encode(number, lc_wire::Value::Bytes(&[8, 102])).unwrap());
        let paths = [path.as_slice()];
        assert!(
            retained_list_fields(
                &before,
                &added,
                &paths,
                &BTreeSet::new(),
                Some(lc_schema::sheet_root::TYPE_ID)
            )
            .unwrap()
        );
        let mut changed = first.clone();
        *changed.last_mut().unwrap() = 8;
        let mut tampered = crate::raw::encode(number, lc_wire::Value::Bytes(&changed)).unwrap();
        tampered.extend(crate::raw::encode(777, lc_wire::Value::Varint(42)).unwrap());
        tampered.extend(crate::raw::encode(number, lc_wire::Value::Bytes(&second)).unwrap());
        assert!(wire_changes_allowed(&before, &tampered, &paths, 0).unwrap());
        assert!(
            !retained_list_fields(
                &before,
                &tampered,
                &paths,
                &BTreeSet::new(),
                Some(lc_schema::sheet_root::TYPE_ID)
            )
            .unwrap()
        );
    }

    #[test]
    fn independently_reads_png_and_jpeg_dimensions() {
        assert_eq!(image_dimensions(&lc_fixtures::media::png()), Some([1, 1]));
        assert_eq!(
            image_dimensions(&[
                0xff, 0xd8, 0xff, 0xc0, 0, 11, 8, 0, 7, 0, 9, 1, 1, 0x11, 0, 0xff, 0xd9
            ]),
            Some([9, 7])
        );
        for bytes in [
            vec![],
            vec![0xff, 0xd8, 0xff, 0xc0, 0, 1],
            vec![0xff, 0xd8, 0xff],
        ] {
            assert_eq!(image_dimensions(&bytes), None);
        }
    }

    fn image_semantics(tamper: Option<(lc_schema::FieldSpec, Vec<u8>)>) -> bool {
        let input = lc_fixtures::media::build().unwrap();
        let package = Package::open(&input).unwrap();
        let ops = [EditOp::AddImage {
            sheet: 10,
            x: 1.,
            y: 2.,
            w: 30.,
            h: 40.,
            source: crate::ImageSource::Bytes(lc_fixtures::media::png()),
        }];
        let plan = crate::plan(&input, &package, &ops).unwrap();
        let id = plan.creation_paths[0].id;
        let mut saved = Vec::new();
        plan.save.write(&input, &mut saved).unwrap();
        let saved_package = Package::open(&saved).unwrap();
        let original_entries = read_entries(&package, &input).unwrap();
        let mut observed_entries = read_entries(&saved_package, &saved).unwrap();
        if let Some((field, value)) = tamper {
            let view = graph(&observed_entries).unwrap();
            let data_id = reference_field(
                object_payload(&view, id).unwrap(),
                lc_schema::image_source::DATA,
            )
            .unwrap()
            .unwrap();
            let record = view
                .records
                .iter()
                .find(|record| {
                    record
                        .parts
                        .iter()
                        .any(|part| part.type_id == lc_schema::package_index::TYPE_ID)
                })
                .unwrap();
            let entry = record.entry;
            let metadata_id = record.identifier;
            let archives = iwa::decode_archives(&observed_entries[&entry]).unwrap();
            let index = archives
                .iter()
                .position(|archive| archive.identifier == metadata_id)
                .unwrap();
            let payload = archives[index].payloads[0];
            let assets = byte_fields(payload, lc_schema::asset_catalog::ASSETS)
                .unwrap()
                .into_iter()
                .map(|asset| {
                    if number_field(&asset, lc_schema::asset_record::ID, 0).unwrap() == data_id {
                        crate::raw::set(&asset, field, lc_wire::Value::Bytes(&value)).unwrap()
                    } else {
                        asset
                    }
                })
                .collect::<Vec<_>>();
            let payload =
                crate::raw::replace_list(payload, lc_schema::asset_catalog::ASSETS, &assets)
                    .unwrap();
            let raw = iwa::replace_payloads(
                &observed_entries[&entry],
                &BTreeMap::from([((index, 0), payload)]),
            )
            .unwrap();
            observed_entries.insert(entry, raw);
        }
        let original_graph = graph(&original_entries).unwrap();
        let observed_graph = graph(&observed_entries).unwrap();
        let mut original = Document::from_graph(&original_graph).unwrap();
        original
            .resolve_media(&original_graph, &package, &input)
            .unwrap();
        let mut observed = Document::from_graph(&observed_graph).unwrap();
        observed
            .resolve_media(&observed_graph, &saved_package, &saved)
            .unwrap();
        // Call the independent semantic checker directly. There is no replayed
        // intended stream or L2 equality check to catch the corruption for us.
        semantic_intent(
            &original_graph,
            &observed_graph,
            &mut original,
            &mut observed,
            &saved_package,
            &saved,
            &ops,
            &[id],
            &BTreeSet::new(),
            1,
        )
        .unwrap()
    }

    #[test]
    fn independent_image_check_rejects_wrong_digest_and_suggested_name() {
        assert!(image_semantics(None));
        assert!(!image_semantics(Some((
            lc_schema::asset_write::CONTENT_HASH,
            vec![0; 20]
        ))));
        assert!(!image_semantics(Some((
            lc_schema::asset_write::SUGGESTED_FILE,
            b"wrong.png".to_vec()
        ))));
    }
}
