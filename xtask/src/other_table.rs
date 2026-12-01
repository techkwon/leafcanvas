//! Masked prerequisite counts for directly listed presentation tables.
use lc_container::{ByteSource, Package};
use lc_model::{Document, DrawableKind, graph::Graph, layout::VerifiedLayout, table::CellValue};
use lc_schema::{self as s, table_constants as c};
use lc_wire::{Message, Value};
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, BTreeSet};

struct Budget {
    bytes: usize,
    fields: usize,
}
impl Budget {
    fn parse<'a>(&mut self, bytes: &'a [u8]) -> Option<Message<'a>> {
        self.bytes = self.bytes.checked_sub(bytes.len())?;
        let msg = lc_wire::decode(bytes).ok()?;
        self.fields = self.fields.checked_sub(msg.fields().len())?;
        Some(msg)
    }
}
fn many<'a>(m: &'a Message<'_>, spec: s::FieldSpec) -> Option<Vec<&'a [u8]>> {
    spec.values(m)
        .ok()?
        .into_iter()
        .map(|v| {
            if let Value::Bytes(b) = v {
                Some(b)
            } else {
                None
            }
        })
        .collect()
}
fn single<'a>(m: &'a Message<'_>, spec: s::FieldSpec) -> Option<&'a [u8]> {
    let items = many(m, spec)?;
    match items.as_slice() {
        [one] => Some(*one),
        _ => None,
    }
}
fn uint(m: &Message<'_>, spec: s::FieldSpec, default: u64) -> Option<u64> {
    match spec.values(m).ok()?.as_slice() {
        [] => Some(default),
        [Value::Varint(v)] => Some(*v),
        _ => None,
    }
}
fn reference(m: &Message<'_>, spec: s::FieldSpec, b: &mut Budget) -> Option<u64> {
    let msg = b.parse(single(m, spec)?)?;
    let [field] = msg.fields() else { return None };
    if field.number() != s::reference::ID.number {
        return None;
    }
    match field.value().ok()? {
        Value::Varint(id) if id != 0 => Some(id),
        _ => None,
    }
}
fn body<'a>(g: &'a Graph<'_>, id: u64, kind: u64) -> Option<&'a [u8]> {
    let object = g.objects.get(&id)?;
    let [index] = object.records.as_slice() else {
        return None;
    };
    let record = g.records.get(*index)?;
    let [part] = record.parts.as_slice() else {
        return None;
    };
    (record.identifier == Some(id)
        && !record.should_merge
        && part.base_message_index.is_none()
        && part.type_id == kind)
        .then_some(part.payload)
}

#[derive(Default)]
struct Raw {
    tiles: usize,
    rows: usize,
    slots: usize,
    v5: usize,
    plain: usize,
    rich: usize,
    missing: usize,
    ambiguous: usize,
}

fn row_counts(
    row: &Message<'_>,
    raw: &mut Raw,
    keys: &BTreeMap<u32, usize>,
    budget: &mut Budget,
) -> Option<()> {
    if many(row, s::table_tile_row::DATA)?.is_empty() {
        return (uint(row, s::table_tile_row::COUNT, 0)? == 0
            && many(row, s::table_tile_row::LEGACY_DATA)?
                .iter()
                .all(|v| v.is_empty()))
        .then_some(());
    }
    let data = single(row, s::table_tile_row::DATA)?;
    let offsets = single(row, s::table_tile_row::OFFSETS)?;
    let scale = match uint(row, s::table_tile_row::WIDE_OFFSETS, 0)? {
        0 => 1,
        1 => c::WIDE_OFFSET_SCALE as usize,
        _ => return None,
    };
    let (pairs, tail) = offsets.as_chunks::<2>();
    if !tail.is_empty() {
        return None;
    }
    budget.fields = budget.fields.checked_sub(pairs.len())?;
    let starts: Vec<_> = pairs
        .iter()
        .map(|n| u16::from_le_bytes(*n))
        .filter(|n| *n != c::MISSING_OFFSET as u16)
        .map(|n| usize::from(n) * scale)
        .collect();
    if uint(row, s::table_tile_row::COUNT, starts.len() as u64)? != starts.len() as u64 {
        return None;
    }
    for (i, start) in starts.iter().copied().enumerate() {
        let slot = data.get(start..starts.get(i + 1).copied().unwrap_or(data.len()))?;
        let version = *slot.first()?;
        raw.slots += 1;
        if version != c::CELL_VERSION as u8 {
            continue;
        }
        let header = slot.get(..c::HEADER_SIZE as usize)?;
        raw.v5 += 1;
        let kind = header[c::TYPE_OFFSET as usize];
        if kind == c::RICH_KIND as u8 {
            raw.rich += 1
        }
        if kind != c::TEXT_KIND as u8 {
            continue;
        }
        let flags = u32::from_le_bytes(header[c::FLAGS_OFFSET as usize..].try_into().ok()?);
        if u64::from(flags) & !c::KNOWN_FLAGS_MASK != 0 {
            return None;
        }
        if flags & ((1 << c::FORMULA_BIT) | (1 << c::RICH_BIT) | (1 << c::CONTROL_BIT)) != 0 {
            continue;
        }
        raw.plain += 1;
        if flags & (1 << c::STRING_BIT) == 0 {
            raw.missing += 1;
            continue;
        }
        let mut off = header.len();
        for bit in 0..c::STRING_BIT {
            if flags & (1 << bit) != 0 {
                off += if bit == c::DECIMAL_BIT {
                    16
                } else if bit <= c::DATE_BIT {
                    8
                } else {
                    c::INDEXED_SLOT_BYTES as usize
                };
            }
        }
        let key = u32::from_le_bytes(slot.get(off..off + 4)?.try_into().ok()?);
        match keys.get(&key) {
            None => raw.missing += 1,
            Some(1) => {}
            Some(_) => raw.ambiguous += 1,
        }
    }
    Some(())
}

fn wire(g: &Graph<'_>, id: u64, b: &mut Budget) -> Option<(u64, u64, u64, Json)> {
    let outer = b.parse(body(g, id, s::table_item::TYPE_ID)?)?;
    let model_id = reference(&outer, s::table_outer::MODEL, b)?;
    let model = b.parse(body(g, model_id, s::table_model::TYPE_ID)?)?;
    let rows = uint(&model, s::table_model::ROWS, 0)?;
    let cols = uint(&model, s::table_model::COLUMNS, 0)?;
    if rows > 100000 || cols > 100000 || rows.checked_mul(cols)? > 1000000 {
        return None;
    }
    let mut stage = "store-unavailable";
    let raw = (|| {
        let store = b.parse(single(&model, s::table_model::STORE)?)?;
        stage = "string-list-unavailable";
        let mut keys = BTreeMap::new();
        if !many(&store, s::table_store::STRINGS)?.is_empty() {
            let id = reference(&store, s::table_store::STRINGS, b)?;
            let list = b.parse(body(g, id, s::table_list::TYPE_ID)?)?;
            for entry in many(&list, s::table_list::ENTRIES)? {
                let e = b.parse(entry)?;
                let k = u32::try_from(uint(&e, s::table_list_entry::KEY, u64::MAX)?).ok()?;
                single(&e, s::table_list_entry::TEXT)?;
                *keys.entry(k).or_insert(0) += 1;
            }
        }
        stage = "tiles-unavailable";
        let tiles = b.parse(single(&store, s::table_store::TILES)?)?;
        let mut raw = Raw::default();
        for entry in many(&tiles, s::table_tiles::ENTRIES)? {
            stage = "tile-reference-unavailable";
            let tile = b.parse(entry)?;
            let id = reference(&tile, s::table_tile_ref::REFERENCE, b)?;
            let tile = b.parse(body(g, id, s::table_tile::TYPE_ID)?)?;
            raw.tiles += 1;
            stage = "row-layout-unavailable";
            for r in many(&tile, s::table_tile::ROWS)? {
                let r = b.parse(r)?;
                row_counts(&r, &mut raw, &keys, b)?;
                raw.rows += 1;
            }
        }
        Some(
            json!({"status":"counted","tiles":raw.tiles,"rows":raw.rows,"slots":raw.slots,"v5_headers":raw.v5,
            "plain_text_slots":raw.plain,"rich_kind_slots":raw.rich,"missing_plain_keys":raw.missing,"ambiguous_plain_keys":raw.ambiguous}),
        )
    })();
    Some((
        model_id,
        rows,
        cols,
        raw.unwrap_or_else(|| json!({"status":stage})),
    ))
}

pub(super) fn describe(source: &dyn ByteSource, package: &Package, d: &Document) -> Option<String> {
    let Some(VerifiedLayout::Presentation(deck)) = &d.verified_layout else {
        return None;
    };
    let mut ids = BTreeSet::new();
    let mut visits = 131072usize;
    for id in deck.slides.iter().flat_map(|slide| &slide.drawables) {
        visits = visits.checked_sub(1)?;
        if d.drawables
            .get(id)
            .is_some_and(|item| item.kind == DrawableKind::Table)
        {
            ids.insert(*id);
        }
    }
    if ids.is_empty() {
        return None;
    }
    if ids.len() > 128 {
        return Some("주표진단=한도초과".into());
    }
    let entries = lc_edit::read_entries(package, source).ok()?;
    let graph = lc_edit::graph(&entries).ok()?;
    let mut budget = Budget {
        bytes: 16 * 1024 * 1024,
        fields: 131072,
    };
    let mut output = Vec::new();
    let mut modeled_owners = BTreeMap::new();
    for t in d.tables.values() {
        visits = visits.checked_sub(1)?;
        *modeled_owners.entry(t.model_id).or_insert(0usize) += 1;
    }
    for id in ids {
        let m = d.tables.get(&id);
        let mut kinds = [0usize; 6];
        let mut controls = 0;
        if let Some(t) = m {
            visits = visits.checked_sub(t.cells.len())?;
            for cell in t.cells.values() {
                kinds[match cell.value {
                    CellValue::Text(_) => 0,
                    CellValue::Number(_) => 1,
                    CellValue::Bool(_) => 2,
                    CellValue::Formula { .. } => 3,
                    CellValue::Unsupported { .. } => 4,
                    CellValue::Empty => 5,
                }] += 1;
                controls += usize::from(cell.control.is_some());
            }
        }
        let raw = wire(&graph, id, &mut budget);
        output.push(json!({"model_decoded":m.is_some(),"model_cells":m.map(|t|t.cells.len()),"model_cell_kinds":m.map(|_|kinds),
            "model_control_cells":m.map(|_|controls),"dimensions":raw.as_ref().map(|(_,r,c,_)|[r,c]),
            "modeled_tables_using_model":raw.as_ref().map(|(mid,_,_,_)|modeled_owners.get(mid).copied().unwrap_or(0)),
            "raw":raw.map(|(_,_,_,counts)|counts),"exclusive_ownership":"unverified"}));
    }
    Some(format!("주표진단={}", json!(output)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[allow(clippy::unwrap_used)]
    fn materialized_slots_distinguish_missing_and_duplicate_plain_keys() {
        use lc_fixtures::table::{cell, row};
        let cells = [4, 5, 6].map(|k| cell(c::TEXT_KIND as u8, None, &[(c::STRING_BIT as u8, k)]));
        let bytes = row(0, &cells);
        let msg = lc_wire::decode(&bytes).unwrap();
        let mut raw = Raw::default();
        let keys = BTreeMap::from([(4, 1), (5, 2)]);
        let mut budget = Budget {
            bytes: 2048,
            fields: 128,
        };
        row_counts(&msg, &mut raw, &keys, &mut budget).unwrap();
        assert_eq!(
            [raw.slots, raw.v5, raw.plain, raw.missing, raw.ambiguous],
            [3, 3, 3, 1, 1]
        );
        budget.fields = 2;
        assert!(row_counts(&msg, &mut raw, &keys, &mut budget).is_none());
    }
}
