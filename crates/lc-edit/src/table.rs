//! Existing v5 table cells: slot-preserving updates and fresh text-list keys.
use crate::{EditOp, Edits, FieldChange, Result, raw, record, refused};
use lc_model::{
    Document,
    graph::Graph,
    table::{CellControl, CellValue},
};
use lc_schema::{self as s, table_constants as c};
use lc_wire::Value;
use std::collections::BTreeMap;
struct Target<'a> {
    tile: u64,
    row_index: usize,
    row: &'a [u8],
    store: &'a [u8],
    data: &'a [u8],
    offsets: &'a [u8],
    scale: usize,
    starts: Vec<(u32, usize)>,
}
fn target<'a>(g: &'a Graph<'_>, d: &Document, table: u64, row: u32) -> Result<Target<'a>> {
    let t = d.tables.get(&table).ok_or_else(|| refused("no-evidence"))?;
    if d.tables
        .values()
        .filter(|o| o.model_id == t.model_id)
        .count()
        != 1
    {
        return Err(refused("no-evidence"));
    }
    let (_, model) = record(g, t.model_id)?;
    let store = raw::bytes(model, s::table_model::STORE)?.ok_or_else(|| refused("no-evidence"))?;
    let tiles = raw::bytes(store, s::table_store::TILES)?.ok_or_else(|| refused("no-evidence"))?;
    let tile_size = raw::uint(tiles, s::table_tiles::TILE_SIZE, 256)?;
    if tile_size == 0 {
        return Err(refused("no-evidence"));
    }
    for tile in raw::list(tiles, s::table_tiles::ENTRIES)? {
        let ti = raw::uint(tile, s::table_tile_ref::INDEX, 0)?;
        if u64::from(row) / tile_size != ti {
            continue;
        }
        let id = raw::reference(tile, s::table_tile_ref::REFERENCE)?
            .ok_or_else(|| refused("no-evidence"))?;
        let (_, body) = record(g, id)?;
        for (row_index, r) in raw::list(body, s::table_tile::ROWS)?.iter().enumerate() {
            if raw::uint(r, s::table_tile_row::INDEX, u64::MAX)? != u64::from(row) % tile_size {
                continue;
            }
            let data =
                raw::bytes(r, s::table_tile_row::DATA)?.ok_or_else(|| refused("no-evidence"))?;
            let offsets =
                raw::bytes(r, s::table_tile_row::OFFSETS)?.ok_or_else(|| refused("no-evidence"))?;
            let scale = match raw::uint(r, s::table_tile_row::WIDE_OFFSETS, 0)? {
                0 => 1,
                1 => c::WIDE_OFFSET_SCALE as usize,
                _ => return Err(refused("no-evidence")),
            };
            let mut starts = Vec::new();
            for (col, b) in offsets.as_chunks::<2>().0.iter().enumerate() {
                let at = u16::from_le_bytes([b[0], b[1]]);
                if at == c::MISSING_OFFSET as u16 {
                    continue;
                }
                let at = usize::from(at) * scale;
                if at >= data.len() || starts.last().is_some_and(|(_, p)| *p >= at) {
                    return Err(refused("no-evidence"));
                }
                starts.push((col as u32, at));
            }
            return Ok(Target {
                tile: id,
                row_index,
                row: r,
                store,
                data,
                offsets,
                scale,
                starts,
            });
        }
    }
    Err(refused("no-evidence"))
}
fn old_cell<'a>(target: &Target<'a>, col: u32) -> Option<&'a [u8]> {
    let i = target.starts.iter().position(|(c, _)| *c == col)?;
    let start = target.starts[i].1;
    let end = target
        .starts
        .get(i + 1)
        .map_or(target.data.len(), |(_, o)| *o);
    target.data.get(start..end)
}
fn slot_size(bit: u64) -> usize {
    if bit == c::DECIMAL_BIT {
        16
    } else if bit <= c::DATE_BIT {
        8
    } else {
        c::INDEXED_SLOT_BYTES as usize
    }
}
struct Slots {
    header: Vec<u8>,
    slots: BTreeMap<u64, Vec<u8>>,
    tail: Vec<u8>,
}
fn blank_slots(data: &[u8]) -> Result<Slots> {
    if data.len() < c::HEADER_SIZE as usize || data[0] != c::CELL_VERSION as u8 {
        return Err(refused("no-evidence"));
    }
    Ok(Slots {
        header: data[..c::HEADER_SIZE as usize].to_vec(),
        slots: BTreeMap::new(),
        tail: Vec::new(),
    })
}
fn slots(data: &[u8]) -> Result<Slots> {
    if data.len() < c::HEADER_SIZE as usize || data[0] != c::CELL_VERSION as u8 {
        return Err(refused("no-evidence"));
    }
    let flags = u32::from_le_bytes(
        data[c::FLAGS_OFFSET as usize..c::HEADER_SIZE as usize]
            .try_into()
            .map_err(|_| refused("no-evidence"))?,
    );
    if u64::from(flags) & !c::KNOWN_FLAGS_MASK != 0 {
        return Err(refused("no-evidence"));
    }
    if flags & (1 << c::FORMULA_BIT) != 0 {
        return Err(refused("formula-cell"));
    }
    if flags & (1 << c::RICH_BIT) != 0 {
        return Err(refused("locked-content"));
    }
    let mut values = BTreeMap::new();
    let mut at = c::HEADER_SIZE as usize;
    for bit in 0..32 {
        if flags & (1 << bit) != 0 {
            let end = at
                .checked_add(slot_size(bit))
                .ok_or(lc_container::Error::Limit)?;
            let b = data.get(at..end).ok_or_else(|| refused("no-evidence"))?;
            values.insert(bit, b.to_vec());
            at = end;
        }
    }
    Ok(Slots {
        header: data[..c::HEADER_SIZE as usize].to_vec(),
        slots: values,
        tail: data[at..].to_vec(),
    })
}
fn key(slots: &Slots, bit: u64) -> Option<u32> {
    let b = slots.slots.get(&bit)?;
    Some(u32::from_le_bytes(b.as_slice().try_into().ok()?))
}
fn model_alias(g: &Graph<'_>, tile: u64) -> Result<()> {
    let mut aliases = 0;
    for r in &g.records {
        for p in &r.parts {
            if p.type_id != s::table_model::TYPE_ID {
                continue;
            }
            if let Some(store) = raw::bytes(p.payload, s::table_model::STORE)?
                && let Some(tiles) = raw::bytes(store, s::table_store::TILES)?
            {
                for entry in raw::list(tiles, s::table_tiles::ENTRIES)? {
                    if raw::reference(entry, s::table_tile_ref::REFERENCE)? == Some(tile) {
                        aliases += 1;
                    }
                }
            }
        }
    }
    if aliases != 1 {
        return Err(refused("no-evidence"));
    }
    Ok(())
}
pub(crate) fn eligible(
    g: &Graph<'_>,
    d: &Document,
    table: u64,
    row: u32,
    col: u32,
    op: &EditOp,
) -> Result<()> {
    let target = target(g, d, table, row)?;
    model_alias(g, target.tile)?;
    // Merged cells are writable only at their visible anchor.
    if d.tables[&table].merges.iter().any(|m| {
        row >= m.row
            && row < m.row + m.rows
            && col >= m.column
            && col < m.column + m.columns
            && (row != m.row || col != m.column)
    }) {
        return Err(refused("out-of-domain"));
    }
    let data = old_cell(&target, col)
        .or_else(|| {
            target
                .starts
                .first()
                .and_then(|(c, _)| old_cell(&target, *c))
        })
        .ok_or_else(|| refused("no-evidence"))?;
    let values = if old_cell(&target, col).is_some() {
        slots(data)?
    } else {
        blank_slots(data)?
    };
    match op {
        EditOp::SetCell { value, .. } => {
            let text = value.as_str().ok_or_else(|| refused("no-evidence"))?;
            check_text_list(g, target.store, text)?;
        }
        EditOp::SetCellControl { value, .. } => {
            if matches!(
                d.tables[&table]
                    .cell(row, col)
                    .and_then(|c| c.control.as_ref()),
                Some(CellControl::Popup { .. })
            ) {
                let choice = popup(g, target.store, &values, value)?;
                if let CellValue::Text(text) = choice {
                    check_text_list(g, target.store, &text)?;
                }
            }
        }
        _ => return Err(refused("no-evidence")),
    }
    Ok(())
}
fn check_text_list(g: &Graph<'_>, store: &[u8], text: &str) -> Result<()> {
    if text.len() > 16 * 1024 * 1024 {
        return Err(lc_container::Error::Limit.into());
    }
    let id =
        raw::reference(store, s::table_store::STRINGS)?.ok_or_else(|| refused("no-evidence"))?;
    let (_, list) = record(g, id)?;
    if raw::list(list, s::table_list::ENTRIES)?.is_empty() {
        return Err(refused("no-evidence"));
    }
    Ok(())
}
fn popup(
    g: &Graph<'_>,
    store: &[u8],
    slots: &Slots,
    value: &serde_json::Value,
) -> Result<CellValue> {
    let control_key = key(slots, c::CONTROL_BIT).ok_or_else(|| refused("no-evidence"))?;
    let list =
        raw::reference(store, s::table_store::CONTROLS)?.ok_or_else(|| refused("no-evidence"))?;
    let (_, body) = record(g, list)?;
    for entry in raw::list(body, s::table_list::ENTRIES)? {
        if raw::uint(entry, s::table_list_entry::KEY, u64::MAX)? != u64::from(control_key) {
            continue;
        }
        let control = raw::bytes(entry, s::table_list_entry::CONTROL)?
            .ok_or_else(|| refused("no-evidence"))?;
        let id = raw::reference(control, s::table_control::POPUP)?
            .ok_or_else(|| refused("no-evidence"))?;
        let (_, body) = record(g, id)?;
        for (index, item) in raw::list(body, s::table_popup::ITEMS)?.iter().enumerate() {
            let choice = if raw::uint(item, s::table_popup_item::KIND, 0)? == c::POPUP_BLANK_KIND {
                CellValue::Empty
            } else {
                let wrapper = raw::bytes(item, s::table_popup_item::VALUE)?
                    .ok_or_else(|| refused("no-evidence"))?;
                let text = raw::bytes(wrapper, s::table_popup_text::TEXT)?
                    .ok_or_else(|| refused("no-evidence"))?;
                CellValue::Text(
                    std::str::from_utf8(text)
                        .map_err(|_| refused("no-evidence"))?
                        .to_string(),
                )
            };
            let matches = value.as_u64().is_some_and(|n| n == index as u64)
                || match &choice {
                    CellValue::Empty => value.is_null(),
                    CellValue::Text(t) => value.as_str() == Some(t.as_str()),
                    _ => false,
                };
            if matches {
                return Ok(choice);
            }
        }
    }
    Err(refused("out-of-domain"))
}
pub(crate) fn edit(
    g: &Graph<'_>,
    d: &Document,
    e: &mut Edits,
    table: u64,
    position: (u32, u32),
    value: &serde_json::Value,
    control: bool,
) -> Result<()> {
    let (row, col) = position;
    let target = target(g, d, table, row)?;
    let existing = old_cell(&target, col);
    let exemplar = existing
        .or_else(|| {
            target
                .starts
                .first()
                .and_then(|(c, _)| old_cell(&target, *c))
        })
        .ok_or_else(|| refused("no-evidence"))?;
    let mut slots = if existing.is_some() {
        slots(exemplar)?
    } else {
        blank_slots(exemplar)?
    };
    let old_string = key(&slots, c::STRING_BIT);
    let desired = if !control {
        CellValue::Text(
            value
                .as_str()
                .ok_or_else(|| refused("no-evidence"))?
                .to_string(),
        )
    } else {
        match d.tables[&table]
            .cell(row, col)
            .and_then(|c| c.control.as_ref())
        {
            Some(CellControl::Checkbox { .. }) => {
                CellValue::Bool(value.as_bool().ok_or_else(|| refused("out-of-domain"))?)
            }
            Some(CellControl::Rating { .. }) => CellValue::Number(
                value
                    .as_u64()
                    .filter(|n| *n <= 5)
                    .ok_or_else(|| refused("out-of-domain"))? as f64,
            ),
            Some(CellControl::Popup { .. }) => popup(g, target.store, &slots, value)?,
            _ => return Err(refused("out-of-domain")),
        }
    };
    if d.tables[&table]
        .cell(row, col)
        .is_some_and(|cell| cell.value == desired)
    {
        return Ok(());
    }
    if !matches!(desired, CellValue::Text(_))
        && let Some(old) = old_string
    {
        release_string(g, e, target.store, old)?;
    }
    for bit in [
        c::DECIMAL_BIT,
        c::FLOAT_BIT,
        c::DATE_BIT,
        c::STRING_BIT,
        c::RICH_BIT,
    ] {
        slots.slots.remove(&bit);
    }
    let kind = match desired {
        CellValue::Text(ref text) => {
            let key = append_string(g, e, target.store, text, old_string)?;
            slots
                .slots
                .insert(c::STRING_BIT, key.to_le_bytes().to_vec());
            c::TEXT_KIND
        }
        CellValue::Bool(value) => {
            slots.slots.insert(
                c::FLOAT_BIT,
                f64::from(u8::from(value)).to_le_bytes().to_vec(),
            );
            c::BOOL_KIND
        }
        CellValue::Number(n) => {
            slots.slots.insert(c::FLOAT_BIT, n.to_le_bytes().to_vec());
            c::NUMBER_KIND
        }
        CellValue::Empty => c::EMPTY_KIND,
        _ => return Err(refused("no-evidence")),
    };
    slots.header[c::TYPE_OFFSET as usize] = kind as u8;
    let flags = slots.slots.keys().fold(0u32, |a, b| a | (1 << b));
    slots.header[c::FLAGS_OFFSET as usize..c::HEADER_SIZE as usize]
        .copy_from_slice(&flags.to_le_bytes());
    let mut cell = slots.header;
    for b in slots.slots.into_values() {
        cell.extend(b);
    }
    cell.extend(slots.tail);
    let mut cells: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
    for (c, _) in &target.starts {
        if let Some(b) = old_cell(&target, *c) {
            cells.insert(*c, b.to_vec());
        }
    }
    cells.insert(col, cell);
    let mut data = Vec::new();
    let mut offsets = vec![
        255u8;
        target
            .offsets
            .len()
            .max((col as usize + 1) * c::OFFSET_BYTES as usize)
    ];
    // A prefix before the first cell is opaque and remains byte-identical.
    if let Some((_, first)) = target.starts.first() {
        data.extend(&target.data[..*first]);
    }
    for (&col, cell) in &cells {
        if target.scale > 1 {
            while data.len() % target.scale != 0 {
                data.push(0);
            }
        }
        let offset = data.len() / target.scale;
        if offset >= c::MISSING_OFFSET as usize {
            return Err(refused("out-of-domain"));
        }
        let at = col as usize * c::OFFSET_BYTES as usize;
        offsets[at..at + 2].copy_from_slice(&(offset as u16).to_le_bytes());
        data.extend(cell);
    }
    if data.len() > lc_wire::MAX_BYTES {
        return Err(lc_container::Error::Limit.into());
    }
    let mut updated = raw::set(target.row, s::table_tile_row::DATA, Value::Bytes(&data))?;
    updated = raw::set(&updated, s::table_tile_row::OFFSETS, Value::Bytes(&offsets))?;
    updated = raw::set(
        &updated,
        s::table_tile_row::COUNT,
        Value::Varint(cells.len() as u64),
    )?;
    crate::patch(
        g,
        e,
        target.tile,
        &[(s::table_tile::ROWS.number, target.row_index)],
        Value::Bytes(&updated),
    )?;
    // Replace broad row declaration by exact leaf declarations for L2 auditing.
    e.changes.pop();
    for field in [
        s::table_tile_row::DATA,
        s::table_tile_row::OFFSETS,
        s::table_tile_row::COUNT,
    ] {
        e.changes.push(FieldChange {
            object: target.tile,
            path: vec![
                (s::table_tile::ROWS.number, target.row_index),
                (field.number, 0),
            ],
        });
    }
    Ok(())
}
fn append_string(
    g: &Graph<'_>,
    e: &mut Edits,
    store: &[u8],
    text: &str,
    old_key: Option<u32>,
) -> Result<u32> {
    let id =
        raw::reference(store, s::table_store::STRINGS)?.ok_or_else(|| refused("no-evidence"))?;
    if let Some(old) = old_key {
        release_string(g, e, store, old)?;
    }
    let (ri, original) = record(g, id)?;
    let list = e.payloads.get(&ri).map_or(original, Vec::as_slice);
    let entries = raw::list(list, s::table_list::ENTRIES)?;
    let exemplar = entries.first().ok_or_else(|| refused("no-evidence"))?;
    let mut maximum = 0u64;
    for b in &entries {
        maximum = maximum.max(raw::uint(b, s::table_list_entry::KEY, 0)?);
    }
    let next = u32::try_from(maximum.checked_add(1).ok_or(lc_container::Error::Limit)?)
        .map_err(|_| refused("no-evidence"))?;
    let mut entry = raw::set(
        exemplar,
        s::table_list_entry::KEY,
        Value::Varint(u64::from(next)),
    )?;
    entry = raw::set(
        &entry,
        s::table_list_entry::TEXT,
        Value::Bytes(text.as_bytes()),
    )?;
    if !raw::values(exemplar, s::table_list_entry::REFERENCES)?.is_empty() {
        entry = raw::set(&entry, s::table_list_entry::REFERENCES, Value::Varint(1))?;
    }
    let mut body = list.to_vec();
    let new_index = entries.len();
    body.extend(raw::encode(
        s::table_list::ENTRIES.number,
        Value::Bytes(&entry),
    )?);
    if body.len() > lc_wire::MAX_BYTES {
        return Err(lc_container::Error::Limit.into());
    }
    e.payloads.insert(ri, body);
    e.dirty_objects.insert(id);
    e.changes.push(FieldChange {
        object: id,
        path: vec![(s::table_list::ENTRIES.number, new_index)],
    });
    Ok(next)
}

fn release_string(g: &Graph<'_>, e: &mut Edits, store: &[u8], old: u32) -> Result<()> {
    let id =
        raw::reference(store, s::table_store::STRINGS)?.ok_or_else(|| refused("no-evidence"))?;
    let (ri, original) = record(g, id)?;
    let list = e.payloads.get(&ri).map_or(original, Vec::as_slice);
    for (i, b) in raw::list(list, s::table_list::ENTRIES)?.iter().enumerate() {
        if raw::uint(b, s::table_list_entry::KEY, u64::MAX)? != u64::from(old) {
            continue;
        }
        let refs = raw::uint(b, s::table_list_entry::REFERENCES, 0)?;
        if refs > 0 {
            let path = vec![
                (s::table_list::ENTRIES.number, i),
                (s::table_list_entry::REFERENCES.number, 0),
            ];
            let body = raw::replace(list, &path, Value::Varint(refs - 1))?;
            e.payloads.insert(ri, body);
            e.changes.push(FieldChange { object: id, path });
            e.dirty_objects.insert(id);
        }
        return Ok(());
    }
    Err(refused("no-evidence"))
}
