//! Experimental fixed-shape text replacement, not native-layout compatibility.
use super::{EditOp, Edits, FieldChange, Result, drawable_check, raw, record, refused};
use lc_model::{Document, DocumentKind, DrawableKind, graph::Graph, layout::VerifiedLayout};
use lc_schema as s;
use lc_wire::Value;

fn typed<'a>(g: &'a Graph<'_>, id: u64, expected: u64) -> Result<&'a [u8]> {
    let (index, bytes) = record(g, id)?;
    let object = &g.objects[&id];
    let physical = &g.records[index];
    let [part] = physical.parts.as_slice() else {
        return Err(refused("merge-archive"));
    };
    if object.records.len() != 1
        || physical.identifier != Some(id)
        || physical.should_merge
        || part.base_message_index.is_some()
        || part.type_id != expected
    {
        return Err(refused("no-evidence"));
    }
    Ok(bytes)
}

fn references(bytes: &[u8], field: s::FieldSpec, remaining: &mut usize) -> Result<Vec<u64>> {
    let envelopes = raw::list(bytes, field).map_err(|_| refused("no-evidence"))?;
    *remaining = remaining
        .checked_sub(envelopes.len())
        .ok_or(lc_container::Error::Limit)?;
    envelopes
        .into_iter()
        .map(|bytes| {
            let message = lc_wire::decode(bytes).map_err(|_| refused("no-evidence"))?;
            let [field] = message.fields() else {
                return Err(refused("no-evidence"));
            };
            if field.number() != s::reference::ID.number {
                return Err(refused("no-evidence"));
            }
            match field.value().map_err(|_| refused("no-evidence"))? {
                Value::Varint(id) if id != 0 => Ok(id),
                _ => Err(refused("no-evidence")),
            }
        })
        .collect()
}

fn one_reference(bytes: &[u8], field: s::FieldSpec, remaining: &mut usize) -> Result<u64> {
    let [id]: [u64; 1] = references(bytes, field, remaining)?
        .try_into()
        .map_err(|_| refused("no-evidence"))?;
    Ok(id)
}

fn unique_root(g: &Graph<'_>, id: u64, kind: u64) -> Result<()> {
    let mut roots = g
        .records
        .iter()
        .filter(|record| record.parts.iter().any(|part| part.type_id == kind));
    if roots.next().and_then(|record| record.identifier) != Some(id) || roots.next().is_some() {
        return Err(refused("no-evidence"));
    }
    Ok(())
}

fn shape_aliases(
    g: &Graph<'_>,
    storage: u64,
    allowed_owner: Option<u64>,
    remaining: &mut usize,
) -> Result<()> {
    let mut owners = 0;
    for physical in &g.records {
        if !physical
            .parts
            .iter()
            .any(|part| part.type_id == s::shape_item::TYPE_ID)
        {
            continue;
        }
        let id = physical.identifier.ok_or_else(|| refused("no-evidence"))?;
        let bytes = typed(g, id, s::shape_item::TYPE_ID)?;
        let main = references(bytes, s::text_shape::STORAGE, remaining)?;
        let deprecated = references(bytes, s::text_shape::DEPRECATED_STORAGE, remaining)?;
        if main.contains(&storage) || deprecated.contains(&storage) {
            if allowed_owner != Some(id)
                || main.as_slice() != [storage]
                || (!deprecated.is_empty() && deprecated.as_slice() != [storage])
            {
                return Err(refused("no-evidence"));
            }
            owners += 1;
        }
    }
    if allowed_owner.is_some() && owners != 1 {
        return Err(refused("no-evidence"));
    }
    Ok(())
}

// Add a static stage only to an otherwise opaque evidence refusal. Existing
// locked/group/merge/resource-limit errors retain their original policy codes.
fn primary_stage<T>(result: Result<T>, stage: &'static str) -> Result<T> {
    result.map_err(|error| match error {
        super::Error::Refused {
            code: "no-evidence",
        } => refused(stage),
        other => other,
    })
}

/// Verify exclusive primary-slide ownership before an opted-in operation.
pub(super) fn presentation_target(g: &Graph<'_>, d: &Document, id: u64) -> Result<()> {
    presentation_target_with_budget(g, d, id, &mut 131_072)
}

fn presentation_target_with_budget(
    g: &Graph<'_>,
    d: &Document,
    id: u64,
    remaining: &mut usize,
) -> Result<()> {
    let (DocumentKind::Presentation, Some(VerifiedLayout::Presentation(deck))) =
        (&d.kind, &d.verified_layout)
    else {
        return Err(refused("kind-read-only"));
    };
    if d.id != deck.root {
        return Err(refused("primary-root-mismatch"));
    }
    primary_stage(
        unique_root(g, deck.root, s::document_constants::VIEW_DECK_ROOT_TYPE),
        "primary-root-selection",
    )?;
    let root = primary_stage(
        typed(g, deck.root, s::document_constants::VIEW_DECK_ROOT_TYPE),
        "primary-root-record",
    )?;
    let deck_id = primary_stage(
        one_reference(root, s::view_deck_root::DECK, remaining),
        "primary-deck-reference",
    )?;
    let bytes = primary_stage(
        typed(g, deck_id, s::document_constants::VIEW_DECK_TYPE),
        "primary-deck-record",
    )?;
    let order = primary_stage(
        raw::bytes(bytes, s::view_deck::ORDER),
        "primary-order-field",
    )?
    .ok_or_else(|| refused("primary-order-missing"))?;
    let list = primary_stage(
        one_reference(order, s::view_deck_order::LIST, remaining),
        "primary-list-reference",
    )?;
    let bytes = primary_stage(
        typed(g, list, s::document_constants::VIEW_LIST_TYPE),
        "primary-list-record",
    )?;
    if primary_stage(
        references(bytes, s::view_slide_list::SLIDES, remaining),
        "primary-order-references",
    )? != deck.slides.iter().map(|slide| slide.id).collect::<Vec<_>>()
    {
        return Err(refused("primary-order-mismatch"));
    }
    let mut primary = deck
        .slides
        .iter()
        .filter(|slide| slide.drawables.contains(&id));
    let slide = primary
        .next()
        .ok_or_else(|| refused("primary-target-detached"))?;
    if primary.next().is_some() {
        return Err(refused("primary-target-shared"));
    }
    if slide
        .drawables
        .iter()
        .filter(|target| **target == id)
        .count()
        != 1
    {
        return Err(refused("primary-target-duplicate"));
    }
    if d.sheets
        .iter()
        .filter(|sheet| sheet.drawables.contains(&id))
        .count()
        > 1
    {
        return Err(refused("primary-guessed-canvas-shared"));
    }
    primary_stage(drawable_check(g, d, id, false), "primary-target-drawable")?;
    let draw = d
        .drawables
        .get(&id)
        .ok_or_else(|| refused("primary-target-model-missing"))?;
    let expected = match draw.kind {
        DrawableKind::Shape => s::shape_item::TYPE_ID,
        DrawableKind::Image => s::image_item::TYPE_ID,
        DrawableKind::Table => s::table_item::TYPE_ID,
        _ => return Err(refused("primary-target-kind")),
    };
    if draw.type_id != expected {
        return Err(refused("primary-target-model-type"));
    }
    if draw
        .observation
        .parent
        .is_some_and(|parent| parent != slide.id)
    {
        return Err(refused("primary-target-parent"));
    }
    primary_stage(typed(g, id, expected), "primary-target-physical-type")?;
    let mut memberships = 0;
    // Detached/master slide records can still alias a primary shape.
    // Unknown or merged membership is not evidence of exclusive ownership.
    for physical in &g.records {
        for kind in [
            s::document_constants::VIEW_SLIDE_TYPE,
            s::group_item::TYPE_ID,
        ] {
            if !physical.parts.iter().any(|part| part.type_id == kind) {
                continue;
            }
            let owner = physical
                .identifier
                .ok_or_else(|| refused("primary-membership-anonymous"))?;
            let bytes = primary_stage(typed(g, owner, kind), "primary-membership-record")?;
            let field = if kind == s::group_item::TYPE_ID {
                s::group_item::CHILDREN
            } else {
                s::view_slide::DRAWABLES
            };
            let targets = primary_stage(
                references(bytes, field, remaining),
                "primary-membership-references",
            )?;
            let count = targets.iter().filter(|target| **target == id).count();
            if count != 0 {
                if kind == s::group_item::TYPE_ID {
                    return Err(refused("group-child"));
                }
                if owner != slide.id {
                    return Err(refused("primary-membership-other-slide"));
                }
                if count != 1 {
                    return Err(refused("primary-membership-duplicate"));
                }
                if targets != slide.drawables {
                    return Err(refused("primary-membership-model-mismatch"));
                }
                memberships += 1;
            }
        }
    }
    if memberships != 1 {
        return Err(refused("primary-membership-count"));
    }
    Ok(())
}

fn storage_target(g: &Graph<'_>, d: &Document, id: u64) -> Result<u64> {
    let mut remaining = 131_072usize;
    let storage = match (&d.kind, &d.verified_layout) {
        (DocumentKind::WordProcessing, Some(VerifiedLayout::WordBody(body))) => {
            if id != body.root || d.id != body.root {
                return Err(refused("no-evidence"));
            }
            unique_root(g, body.root, s::view_word_root::TYPE_ID)?;
            let root = typed(g, body.root, s::view_word_root::TYPE_ID)?;
            let layout = one_reference(root, s::view_word_root::LAYOUT, &mut remaining)?;
            typed(g, layout, s::view_word_layout::TYPE_ID)?;
            let storage = one_reference(root, s::view_word_root::BODY, &mut remaining)?;
            let flow = one_reference(root, s::view_word_root::FLOW, &mut remaining)?;
            let flow = typed(g, flow, s::view_word_flow::TYPE_ID)?;
            if storage != body.storage
                || one_reference(flow, s::view_word_flow::BODY, &mut remaining)? != storage
            {
                return Err(refused("no-evidence"));
            }
            shape_aliases(g, storage, None, &mut remaining)?;
            storage
        }
        (DocumentKind::Presentation, Some(VerifiedLayout::Presentation(_))) => {
            presentation_target_with_budget(g, d, id, &mut remaining)?;
            if d.drawables
                .get(&id)
                .is_none_or(|draw| draw.kind != DrawableKind::Shape)
            {
                return Err(refused("no-evidence"));
            }
            let shape = typed(g, id, s::shape_item::TYPE_ID)?;
            let storage = one_reference(shape, s::text_shape::STORAGE, &mut remaining)?;
            shape_aliases(g, storage, Some(id), &mut remaining)?;
            storage
        }
        _ => return Err(refused("kind-read-only")),
    };
    if d.text_owners.get(&id) != Some(&storage)
        || d.text_owners
            .iter()
            .any(|(owner, target)| *target == storage && *owner != id)
    {
        return Err(refused("no-evidence"));
    }
    typed(g, storage, s::text_storage::TYPE_ID)?;
    Ok(storage)
}

fn fixed_control(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
                | '\u{feff}' | '\u{fff9}'..='\u{fffb}'
        )
}

fn same_text_shape(before: &str, after: &str) -> bool {
    let mut before = before.chars();
    let mut after = after.chars();
    loop {
        match (before.next(), after.next()) {
            (None, None) => return true,
            (Some(a), Some(b))
                if a.len_utf8() == b.len_utf8()
                    && a.len_utf16() == b.len_utf16()
                    && (!(fixed_control(a) || fixed_control(b)) || a == b) => {}
            _ => return false,
        }
    }
}

pub(super) fn apply(
    g: &Graph<'_>,
    d: &Document,
    e: &mut Edits,
    op: &EditOp,
    single_edit: bool,
) -> Result<()> {
    let EditOp::SetText {
        id,
        text,
        collapse_runs: false,
    } = op
    else {
        return Err(refused("no-evidence"));
    };
    replace(g, d, e, *id, text, single_edit)
}

/// Exercise the same chunk, owner and field gates as a real edit. Borrowing the
/// current value avoids constructing an EditOp containing a second text copy.
pub fn eligible(g: &Graph<'_>, d: &Document, id: u64) -> bool {
    let Some(text) = d.text_owners.get(&id).and_then(|s| d.texts.get(s)) else {
        return false;
    };
    text.text.chars().any(|ch| !fixed_control(ch))
        && replace(g, d, &mut Edits::default(), id, &text.text, true).is_ok()
}

fn replace(
    g: &Graph<'_>,
    d: &Document,
    e: &mut Edits,
    id: u64,
    text: &str,
    single_edit: bool,
) -> Result<()> {
    if text.len() > lc_wire::MAX_BYTES {
        return Err(lc_container::Error::Limit.into());
    }
    let storage = storage_target(g, d, id)?;
    let model = d
        .texts
        .get(&storage)
        .ok_or_else(|| refused("no-evidence"))?;
    let locked = model.editability == lc_model::text::Editability::LockedContent;
    if locked
        && (d.kind != DocumentKind::WordProcessing
            || model.text.contains('\u{fffc}')
            || text.contains('\u{fffc}')
            || !lc_model::text::word_body_reference_editable(g, model))
    {
        return Err(refused("locked-content"));
    }
    if model.id != storage || model.utf16_len != model.text.encode_utf16().count() {
        return Err(refused("no-evidence"));
    }
    if !same_text_shape(&model.text, text) {
        return Err(refused("text-shape"));
    }
    if locked
        && (!single_edit
            || model
                .text
                .chars()
                .zip(text.chars())
                .filter(|(a, b)| a != b)
                .nth(1)
                .is_some())
    {
        return Err(refused("word-body-single-change"));
    }
    let (index, bytes) = record(g, storage)?;
    let message = lc_wire::decode(bytes)?;
    let mut updated = Vec::with_capacity(bytes.len());
    let mut original = model.text.as_bytes();
    let mut replacement = text;
    let mut occurrence = 0;
    let mut changed = false;
    for field in message.fields() {
        let raw = field.original_bytes();
        if field.number() != s::text_storage::CHUNKS.number {
            updated.extend_from_slice(raw);
            continue;
        }
        let Value::Bytes(chunk) = field.value()? else {
            return Err(refused("no-evidence"));
        };
        original = original
            .strip_prefix(chunk)
            .ok_or_else(|| refused("no-evidence"))?;
        let (wanted, remaining) = replacement
            .split_at_checked(chunk.len())
            .ok_or_else(|| refused("no-evidence"))?;
        // Keep the original key and length encoding, including noncanonical bytes.
        updated.extend_from_slice(&raw[..raw.len() - chunk.len()]);
        updated.extend_from_slice(wanted.as_bytes());
        if wanted.as_bytes() != chunk {
            changed = true;
            e.changes.push(FieldChange {
                object: storage,
                path: vec![(s::text_storage::CHUNKS.number, occurrence)],
            });
        }
        occurrence += 1;
        replacement = remaining;
    }
    if occurrence == 0 || !original.is_empty() || !replacement.is_empty() {
        return Err(refused("no-evidence"));
    }
    if changed {
        e.payloads.insert(index, updated);
        e.dirty_objects.insert(storage);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::same_text_shape;

    #[test]
    fn fixed_scalar_widths_allow_authored_korean_and_emoji_replacements() {
        assert!(same_text_shape("한글 😀\nAB\t가", "새글 😃\nCD\t나"));
        assert!(same_text_shape("", ""));
    }

    #[test]
    fn equal_total_lengths_do_not_allow_changed_scalar_boundaries() {
        assert!(!same_text_shape("éA", "Aé"));
        assert!(!same_text_shape("😀", "가a"));
        assert!(!same_text_shape("abc", "ab"));
    }

    #[test]
    fn line_control_and_direction_mark_positions_are_immutable() {
        for (before, after) in [
            ("a\nb", "a b"),
            ("abc", "a\tb"),
            ("\r\n", "\n\r"),
            ("\u{2028}", "\u{2029}"),
            ("\u{200e}", "\u{200f}"),
        ] {
            assert!(!same_text_shape(before, after));
        }
    }
}
