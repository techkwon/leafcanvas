//! Transactional legacy edits. Logical IDs refer to the original token index,
//! even when earlier operations insert or delete XML tokens.
use crate::{CreationPath, EditOp, EditPlan, Result, refused};
use lc_container::{ByteSource, Package, StoredEntry};
use lc_legacy::{
    TokenIndex,
    read::{DocumentKind, Legacy},
    splice::{Replacement, apply, escape},
    tags as t,
};
use lc_model::{DrawableKind, table::CellValue};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct Compiled {
    pub xml: Vec<u8>,
    pub appended: Vec<StoredEntry>,
    pub creations: Vec<CreationPath>,
    /// Logical original/created ID -> final token ID. Removed IDs are absent.
    pub ids: BTreeMap<u64, u64>,
}
enum FinalXml {
    Original(TokenIndex),
    Edited(Vec<u8>),
}
struct Staged {
    xml: FinalXml,
    appended: Vec<StoredEntry>,
    dirty: BTreeSet<u64>,
    creations: Vec<CreationPath>,
    offsets: BTreeMap<u64, usize>,
}
struct Prepared {
    replacements: Vec<Replacement>,
    added: Option<(usize, &'static str)>,
}
fn node(index: &TokenIndex, id: u64) -> Result<usize> {
    let n = id
        .checked_sub(1)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| refused("no-evidence"))?;
    if n >= index.elements.len() {
        return Err(refused("no-evidence"));
    }
    Ok(n)
}
fn child(index: &TokenIndex, n: usize, name: &str) -> Option<usize> {
    index.elements[n]
        .children
        .iter()
        .copied()
        .find(|i| index.elements[*i].name == name)
}
fn descendants(index: &TokenIndex, n: usize) -> impl Iterator<Item = usize> + '_ {
    let end = index.elements[n].range.end;
    (n + 1..index.elements.len()).take_while(move |i| index.elements[*i].range.start < end)
}
fn attribute(index: &TokenIndex, n: usize, name: &str, value: &str) -> Result<Replacement> {
    let a = index.elements[n]
        .attributes
        .iter()
        .find(|a| a.name == name)
        .ok_or_else(|| refused("no-evidence"))?;
    Ok(Replacement {
        range: a.value_range.clone(),
        bytes: escape(value)?.into_bytes(),
    })
}
fn number(index: &TokenIndex, n: usize, name: &str, value: f64) -> Result<Replacement> {
    if !value.is_finite() || value.abs() > 1e9 {
        return Err(refused("out-of-domain"));
    }
    attribute(index, n, name, &value.to_string())
}
fn target(legacy: &Legacy, id: u64) -> Result<usize> {
    let draw = legacy
        .document
        .drawables
        .get(&id)
        .ok_or_else(|| refused("no-evidence"))?;
    if draw.observation.parent.is_some() {
        return Err(refused("group-child"));
    }
    if draw.observation.locked {
        return Err(refused("locked"));
    }
    if legacy
        .document
        .unsupported
        .iter()
        .any(|u| u.object_id == id && u.reason == "parse-error")
    {
        return Err(refused("no-evidence"));
    }
    node(&legacy.index, id)
}
fn storage(legacy: &Legacy, id: u64) -> Result<(u64, usize)> {
    let owner = if legacy.document.text_owners.contains_key(&id) {
        id
    } else {
        let mut owners = legacy
            .document
            .text_owners
            .iter()
            .filter(|(_, s)| **s == id);
        let (&owner, _) = owners.next().ok_or_else(|| refused("no-evidence"))?;
        if owners.next().is_some() {
            return Err(refused("no-evidence"));
        }
        owner
    };
    target(legacy, owner)?;
    Ok((
        owner,
        node(&legacy.index, legacy.document.text_owners[&owner])?,
    ))
}
fn set_text(legacy: &Legacy, id: u64, text: &str, collapse: bool) -> Result<Vec<Replacement>> {
    let (_, s) = storage(legacy, id)?;
    let index = &legacy.index;
    let body = child(index, s, t::TEXT_BODY).ok_or_else(|| refused("no-evidence"))?;
    // Unknown inline fields, links and attachments must never be discarded.
    if descendants(index, body)
        .any(|i| ![t::PARAGRAPH, t::LINE_BREAK, t::TAB].contains(&index.elements[i].name.as_str()))
    {
        return Err(refused("locked-content"));
    }
    let body_bytes = &index.bytes[index.elements[body].content_range.clone()];
    if body_bytes.windows(4).any(|b| b == b"<!--") || body_bytes.windows(2).any(|b| b == b"<?") {
        return Err(refused("locked-content"));
    }
    let ps: Vec<_> = index.elements[body]
        .children
        .iter()
        .copied()
        .filter(|i| index.elements[*i].name == t::PARAGRAPH)
        .collect();
    let Some(&first) = ps.first() else {
        return Err(refused("no-evidence"));
    };
    let first_style = index.attr(first, t::ATTR_STYLE)?;
    if !collapse
        && ps
            .iter()
            .any(|p| index.attr(*p, t::ATTR_STYLE).ok().flatten() != first_style)
    {
        return Err(refused("mixed-run"));
    }
    // A paragraph may carry an ID referenced from outside this storage.
    let removed_ids: BTreeSet<_> = ps
        .iter()
        .skip(1)
        .filter_map(|p| index.attr(*p, t::ATTR_ID).ok().flatten())
        .collect();
    if incoming(index, &removed_ids, index.elements[body].range.clone())
        .next()
        .is_some()
    {
        return Err(refused("no-evidence"));
    }
    let p = &index.elements[first];
    // Each further line becomes a paragraph of its own with the first one's
    // style, as the file's own paragraphs are stored. Kept inside one
    // paragraph, the lines would lose their list numbering.
    let mut lines = text.split('\n').peekable();
    let mut escaped = escape(lines.next().unwrap_or_default())?;
    let mut rest = String::new();
    match &first_style {
        Some(style) => {
            // Every paragraph that another one follows ends with a break
            // element, as in the file's own text; without it the reference
            // app joins the paragraphs into one.
            let stop = format!("<{}/>", t::LINE_BREAK);
            if lines.peek().is_some() {
                escaped.push_str(&stop);
            }
            let style = escape(style)?;
            while let Some(line) = lines.next() {
                let line = escape(line)?;
                rest.push_str(&format!(
                    "<{0} {1}=\"{style}\">{line}{2}</{0}>",
                    p.name,
                    t::ATTR_STYLE,
                    if lines.peek().is_some() {
                        stop.as_str()
                    } else {
                        ""
                    }
                ));
            }
        }
        None => {
            for line in lines {
                rest.push_str("&#10;");
                rest.push_str(&escape(line)?);
            }
        }
    }
    let replacement = if index.bytes[p.open_range.clone()].ends_with(b"/>") {
        Replacement {
            range: p.open_range.end - 2..p.open_range.end,
            bytes: if first_style.is_some() {
                format!(">{escaped}</{}>{rest}", p.name).into_bytes()
            } else {
                format!(">{escaped}{rest}</{}>", p.name).into_bytes()
            },
        }
    } else if first_style.is_some() {
        Replacement {
            range: p.content_range.start..p.range.end,
            bytes: format!("{escaped}</{}>{rest}", p.name).into_bytes(),
        }
    } else {
        Replacement {
            range: p.content_range.clone(),
            bytes: format!("{escaped}{rest}").into_bytes(),
        }
    };
    let mut out = vec![replacement];
    for p in ps.iter().skip(1) {
        out.push(Replacement {
            range: index.elements[*p].range.clone(),
            bytes: vec![],
        });
    }
    // All replacement ranges are strictly inside the text body.
    let removed: BTreeSet<_> = descendants(index, body)
        .filter(|i| {
            out.iter()
                .any(|r| r.range.contains(&index.elements[*i].range.start))
        })
        .filter_map(|i| index.attr(i, t::ATTR_ID).ok().flatten())
        .collect();
    if !removed.is_empty()
        && (0..index.elements.len()).any(|i| {
            !out.iter()
                .any(|r| r.range.contains(&index.elements[i].range.start))
                && index
                    .attr(i, t::ATTR_IDREF)
                    .ok()
                    .flatten()
                    .is_some_and(|id| removed.contains(&id))
        })
    {
        return Err(refused("no-evidence"));
    }
    Ok(out)
}
fn incoming<'a>(
    index: &'a TokenIndex,
    ids: &'a BTreeSet<String>,
    excluded: std::ops::Range<usize>,
) -> impl Iterator<Item = usize> + 'a {
    let end = if ids.is_empty() {
        0
    } else {
        index.elements.len()
    };
    (0..end).filter(move |i| {
        !excluded.contains(&index.elements[*i].range.start)
            && index
                .attr(*i, t::ATTR_IDREF)
                .ok()
                .flatten()
                .is_some_and(|s| ids.contains(&s))
    })
}
fn geometry(
    legacy: &Legacy,
    id: u64,
    values: [f64; 2],
    resizing: bool,
) -> Result<Vec<Replacement>> {
    let n = target(legacy, id)?;
    let draw = &legacy.document.drawables[&id];
    let g = draw
        .observation
        .geometry
        .ok_or_else(|| refused("no-evidence"))?;
    if resizing
        && (!matches!(draw.kind, DrawableKind::Shape | DrawableKind::Image)
            || legacy.index.elements[n].children.iter().any(|i| {
                [t::CROP_GEOMETRY, t::MASK_SOURCE]
                    .contains(&legacy.index.elements[*i].name.as_str())
            }))
    {
        return Err(refused("no-evidence"));
    }
    let field = child(&legacy.index, n, t::GEOMETRY)
        .and_then(|g| {
            child(
                &legacy.index,
                g,
                if resizing { t::SIZE } else { t::POSITION },
            )
        })
        .ok_or_else(|| refused("no-evidence"))?;
    if resizing && values.iter().any(|v| *v <= 0.) {
        return Err(refused("out-of-domain"));
    }
    // A shape drawn from a sized outline keeps that size in a second place.
    if resizing
        && child(&legacy.index, n, t::PATH)
            .is_some_and(|p| child(&legacy.index, p, t::SCALAR_PATH).is_some())
    {
        return Err(refused("no-evidence"));
    }
    let value = if resizing {
        values
    } else {
        // Move from the stored corner: for a turned object it differs from the
        // model position, which is the corner of the upright outline.
        let stored = |name| {
            legacy
                .index
                .attr(field, name)
                .ok()
                .flatten()
                .and_then(|v| v.parse::<f64>().ok())
        };
        [
            stored(t::ATTR_X).unwrap_or(g.position[0]) + values[0],
            stored(t::ATTR_Y).unwrap_or(g.position[1]) + values[1],
        ]
    };
    let names = if resizing {
        [t::ATTR_W, t::ATTR_H]
    } else {
        [t::ATTR_X, t::ATTR_Y]
    };
    Ok(vec![
        number(&legacy.index, field, names[0], value[0])?,
        number(&legacy.index, field, names[1], value[1])?,
    ])
}
fn set_cell(
    legacy: &Legacy,
    id: u64,
    row: u32,
    col: u32,
    value: &serde_json::Value,
) -> Result<Vec<Replacement>> {
    let n = target(legacy, id)?;
    let text = value.as_str().ok_or_else(|| refused("no-evidence"))?;
    let table = legacy
        .document
        .tables
        .get(&id)
        .ok_or_else(|| refused("no-evidence"))?;
    if row >= table.rows || col >= table.columns {
        return Err(refused("out-of-domain"));
    }
    if !matches!(
        table.cells.get(&(row, col)).map(|c| &c.value),
        Some(CellValue::Text(_) | CellValue::Empty)
    ) {
        return Err(refused("no-evidence"));
    }
    let data = descendants(&legacy.index, n)
        .find(|i| legacy.index.elements[*i].name == t::DATASOURCE)
        .ok_or_else(|| refused("no-evidence"))?;
    let mut address = 0u32;
    for (j, &c) in legacy.index.elements[data].children.iter().enumerate() {
        let delta = legacy
            .index
            .attr(c, t::ATTR_CELL_DELTA)?
            .map(|s| s.parse::<u32>())
            .transpose()
            .map_err(|_| refused("no-evidence"))?
            .unwrap_or(u32::from(j > 0));
        address = address
            .checked_add(delta)
            .ok_or(lc_container::Error::Limit)?;
        if (address / 256, address % 256) == (row, col) {
            if legacy.index.elements[c].name == t::EMPTY_CELL {
                let index = &legacy.index;
                let original = &index.elements[c];
                if !original.children.is_empty()
                    || !index.bytes[original.content_range.clone()]
                        .iter()
                        .all(u8::is_ascii_whitespace)
                {
                    return Err(refused("no-evidence"));
                }
                let exemplar = index.elements[data]
                    .children
                    .iter()
                    .copied()
                    .find_map(|i| child(index, i, t::CELL_TEXT))
                    .ok_or_else(|| refused("no-evidence"))?;
                let leaf = &index.elements[exemplar];
                if !leaf.children.is_empty() {
                    return Err(refused("no-evidence"));
                }
                let bytes = if index.attr(exemplar, t::ATTR_ID)?.is_some() {
                    lc_legacy::ids::clone_element(index, exemplar, &mut 0)?
                } else {
                    index.bytes[leaf.range.clone()].to_vec()
                };
                let cloned = TokenIndex::parse(bytes)?;
                let patch = attribute(&cloned, cloned.root, t::ATTR_CELL_TEXT, text)?;
                let content = apply(&cloned.bytes, &[patch])?;
                // Preserve every original cell attribute and its address delta.
                let open = &index.bytes[original.open_range.clone()];
                let close = if open.ends_with(b"/>") { 2 } else { 1 };
                let mut bytes = format!("<{}", t::TEXT_CELL).into_bytes();
                bytes.extend_from_slice(&open[1 + t::EMPTY_CELL.len()..open.len() - close]);
                bytes.push(b'>');
                bytes.extend(content);
                bytes.extend(format!("</{}>", t::TEXT_CELL).as_bytes());
                return Ok(vec![Replacement {
                    range: original.range.clone(),
                    bytes,
                }]);
            }
            let leaf =
                child(&legacy.index, c, t::CELL_TEXT).ok_or_else(|| refused("no-evidence"))?;
            return Ok(vec![attribute(
                &legacy.index,
                leaf,
                t::ATTR_CELL_TEXT,
                text,
            )?]);
        }
    }
    Err(refused("no-evidence"))
}
fn reference_for(index: &TokenIndex, n: usize, sheet: usize) -> Result<Option<usize>> {
    let Some(id) = index.attr(n, t::ATTR_ID)? else {
        return Ok(None);
    };
    let matches: Vec<_> = descendants(index, sheet)
        .filter(|i| {
            index.attr(*i, t::ATTR_IDREF).ok().flatten().as_deref() == Some(&id)
                && index.elements[*i]
                    .parent
                    .is_some_and(|p| index.elements[p].name == t::Z_ORDER)
        })
        .collect();
    if matches.len() > 1 {
        return Err(refused("no-evidence"));
    }
    Ok(matches.first().copied())
}
fn sheet_of(index: &TokenIndex, n: usize) -> Option<usize> {
    let mut p = index.elements[n].parent;
    while let Some(i) = p {
        if index.elements[i].name == t::WORKSPACE {
            return Some(i);
        }
        p = index.elements[i].parent;
    }
    None
}
fn clone_for(
    legacy: &Legacy,
    sheet: u64,
    image: bool,
    serial: &mut u64,
    rect: [f64; 4],
    text: Option<&str>,
    asset: Option<(&str, [u32; 2], usize)>,
) -> Result<Prepared> {
    if rect.iter().any(|v| !v.is_finite() || v.abs() > 1e9) || rect[2] <= 0. || rect[3] <= 0. {
        return Err(refused("out-of-domain"));
    }
    let sn = node(&legacy.index, sheet)?;
    if !legacy.document.sheets.iter().any(|s| s.id == sheet) {
        return Err(refused("no-evidence"));
    }
    let index = &legacy.index;
    let mut selected = None;
    let mut choices: Vec<_> = legacy.document.drawables.values().collect();
    choices.sort_by_key(|d| sheet_of(index, d.id as usize - 1) != Some(sn));
    for d in choices {
        if d.observation.parent.is_some() {
            continue;
        }
        if image && d.kind != DrawableKind::Image
            || !image
                && (d.kind != DrawableKind::Shape
                    || !legacy.document.text_owners.contains_key(&d.id))
        {
            continue;
        }
        let n = node(index, d.id)?;
        // Cloning active links, cropping, or a shared externally referenced subtree is unsafe.
        if index.elements[n]
            .attributes
            .iter()
            .any(|a| a.name == t::ATTR_HREF)
            || index.elements[n].children.iter().any(|i| {
                [t::CROP_GEOMETRY, t::MASK_SOURCE].contains(&index.elements[*i].name.as_str())
            })
        {
            continue;
        }
        let trial = (|| -> Result<_> {
            geometry(legacy, d.id, [rect[2], rect[3]], true)?;
            if !image {
                set_text(legacy, d.id, text.unwrap_or_default(), true)?;
            }
            let p = index.elements[n]
                .parent
                .ok_or_else(|| refused("no-evidence"))?;
            if ![t::DRAWABLES, t::WORKSPACE].contains(&index.elements[p].name.as_str())
                || index.elements[p].content_range.is_empty()
            {
                return Err(refused("no-evidence"));
            }
            let source_sheet = sheet_of(index, n).ok_or_else(|| refused("no-evidence"))?;
            if child(index, sn, t::Z_ORDER).is_some()
                && reference_for(index, n, source_sheet)?.is_none()
            {
                return Err(refused("no-evidence"));
            }
            let destination = if source_sheet == sn {
                p
            } else {
                descendants(index, sn)
                    .find(|i| index.elements[*i].name == t::DRAWABLES)
                    .or_else(|| {
                        index.elements[sn].children.iter().find_map(|i| {
                            legacy
                                .document
                                .drawables
                                .contains_key(&(*i as u64 + 1))
                                .then_some(sn)
                        })
                    })
                    .ok_or_else(|| refused("no-evidence"))?
            };
            if index.elements[destination].content_range.is_empty() {
                return Err(refused("no-evidence"));
            }
            Ok((n, destination, source_sheet))
        })();
        if let Ok(pair) = trial {
            selected = Some(pair);
            break;
        }
    }
    let (n, parent, source_sheet) = selected.ok_or_else(|| refused("no-evidence"))?;
    let raw = lc_legacy::ids::clone_element(index, n, serial)?;
    let local = lc_legacy::read::from_index(TokenIndex::parse(raw)?)?;
    let root_id = local.index.root as u64 + 1;
    let mut replacements = geometry(
        &local,
        root_id,
        [
            rect[0]
                - local.document.drawables[&root_id]
                    .observation
                    .geometry
                    .ok_or_else(|| refused("no-evidence"))?
                    .position[0],
            rect[1]
                - local.document.drawables[&root_id]
                    .observation
                    .geometry
                    .ok_or_else(|| refused("no-evidence"))?
                    .position[1],
        ],
        false,
    )?;
    replacements.extend(geometry(&local, root_id, [rect[2], rect[3]], true)?);
    if let Some(text) = text {
        replacements.extend(set_text(&local, root_id, text, true)?);
    }
    if let Some((name, pixels, size)) = asset {
        let ds: Vec<_> = descendants(&local.index, local.index.root)
            .filter(|i| local.index.elements[*i].name == t::DATA)
            .collect();
        let [data] = ds.as_slice() else {
            return Err(refused("no-evidence"));
        };
        replacements.push(attribute(&local.index, *data, t::ATTR_FILE, name)?);
        if local.index.attr(*data, t::ATTR_RESOURCE_SIZE)?.is_some() {
            replacements.push(attribute(
                &local.index,
                *data,
                t::ATTR_RESOURCE_SIZE,
                &size.to_string(),
            )?);
        }
        if local.index.attr(*data, t::ATTR_DISPLAY_NAME)?.is_some() {
            replacements.push(attribute(
                &local.index,
                *data,
                t::ATTR_DISPLAY_NAME,
                name.rsplit('/')
                    .next()
                    .ok_or_else(|| refused("no-evidence"))?,
            )?);
        }
        for extent in descendants(&local.index, local.index.root)
            .filter(|i| local.index.elements[*i].name == t::EXTENT)
        {
            let rect =
                child(&local.index, extent, t::RECT).ok_or_else(|| refused("no-evidence"))?;
            for (name, value) in [
                (t::ATTR_X, 0.),
                (t::ATTR_Y, 0.),
                (t::ATTR_W, pixels[0] as f64),
                (t::ATTR_H, pixels[1] as f64),
            ] {
                replacements.push(number(&local.index, rect, name, value)?);
            }
        }
        let sizes: Vec<_> = descendants(&local.index, local.index.root)
            .filter(|i| local.index.elements[*i].name == t::UNFILTERED)
            .filter_map(|u| child(&local.index, u, t::SIZE))
            .collect();
        for s in sizes {
            replacements.push(number(&local.index, s, t::ATTR_W, pixels[0] as f64)?);
            replacements.push(number(&local.index, s, t::ATTR_H, pixels[1] as f64)?);
        }
    }
    replacements.sort_by_key(|r| r.range.start);
    let cloned = apply(&local.index.bytes, &replacements)?;
    let at = index.elements[parent].content_range.end;
    let mut out = vec![Replacement {
        range: at..at,
        bytes: cloned.clone(),
    }];
    if let Some(order) = child(index, sn, t::Z_ORDER)
        && let Some(reference) = reference_for(index, n, source_sheet)?
    {
        let old_id = index
            .attr(n, t::ATTR_ID)?
            .ok_or_else(|| refused("no-evidence"))?;
        let cloned_index = TokenIndex::parse(cloned)?;
        let new_id = cloned_index
            .attr(cloned_index.root, t::ATTR_ID)?
            .ok_or_else(|| refused("no-evidence"))?;
        if new_id == old_id {
            return Err(refused("no-evidence"));
        }
        let r = &index.elements[reference];
        let mut patch = attribute(index, reference, t::ATTR_IDREF, &new_id)?;
        patch.range = patch.range.start - r.range.start..patch.range.end - r.range.start;
        let bytes = apply(&index.bytes[r.range.clone()], &[patch])?;
        let pos = index.elements[order].content_range.end;
        if index.elements[order].open_range == index.elements[order].range {
            return Err(refused("no-evidence"));
        }
        out.push(Replacement {
            range: pos..pos,
            bytes,
        });
    }
    Ok(Prepared {
        replacements: out,
        added: Some((at, if image { "image" } else { "text" })),
    })
}
fn prepare(
    legacy: &Legacy,
    op: &EditOp,
    serial: &mut u64,
    asset: Option<(&str, [u32; 2], usize)>,
) -> Result<Prepared> {
    let index = &legacy.index;
    let mut added = None;
    let replacements = match op {
        EditOp::Move { id, dx, dy } => geometry(legacy, *id, [*dx, *dy], false)?,
        EditOp::Resize { id, w, h } => geometry(legacy, *id, [*w, *h], true)?,
        EditOp::SetText {
            id,
            text,
            collapse_runs,
        } => set_text(legacy, *id, text, *collapse_runs)?,
        EditOp::SetCell {
            table,
            row,
            col,
            value,
        } => set_cell(legacy, *table, *row, *col, value)?,
        EditOp::Delete { id } => {
            let n = target(legacy, *id)?;
            let range = index.elements[n].range.clone();
            let ids: BTreeSet<_> = (n..index.elements.len())
                .take_while(|i| index.elements[*i].range.start < range.end)
                .filter_map(|i| index.attr(i, t::ATTR_ID).ok().flatten())
                .collect();
            let mut out = vec![Replacement {
                range: range.clone(),
                bytes: vec![],
            }];
            for r in incoming(index, &ids, range) {
                if !index.elements[r]
                    .parent
                    .is_some_and(|p| index.elements[p].name == t::Z_ORDER)
                    || index.attr(r, t::ATTR_IDREF)? != index.attr(n, t::ATTR_ID)?
                {
                    return Err(refused("no-evidence"));
                }
                out.push(Replacement {
                    range: index.elements[r].range.clone(),
                    bytes: vec![],
                });
            }
            out
        }
        EditOp::AddTextBox {
            sheet,
            x,
            y,
            w,
            h,
            text,
        } => {
            let p = clone_for(
                legacy,
                *sheet,
                false,
                serial,
                [*x, *y, *w, *h],
                Some(text),
                None,
            )?;
            added = p.added;
            p.replacements
        }
        EditOp::AddImage {
            sheet, x, y, w, h, ..
        } => {
            let p = clone_for(legacy, *sheet, true, serial, [*x, *y, *w, *h], None, asset)?;
            added = p.added;
            p.replacements
        }
        _ => return Err(refused("no-evidence")),
    };
    Ok(Prepared {
        replacements,
        added,
    })
}
pub fn eligibility(legacy: &Legacy, op: &EditOp) -> Option<&'static str> {
    if legacy.kind != DocumentKind::Spreadsheet {
        return Some("kind-read-only");
    }
    let check = (|| -> Result<_> {
        let image = if let EditOp::AddImage { source, .. } = op {
            let bytes = source.bytes()?;
            let (w, h, _) = crate::structure::image_dimensions(&bytes)?;
            Some(([w, h], bytes.len()))
        } else {
            None
        };
        prepare(
            legacy,
            op,
            &mut 0,
            image.map(|(pixels, size)| ("Data/lc-eligibility.png", pixels, size)),
        )
    })();
    check.err().map(|e| e.code())
}

fn mapped_op(op: &EditOp, ids: &BTreeMap<u64, usize>, index: &TokenIndex) -> Result<EditOp> {
    let mut out = op.clone();
    let id = match &mut out {
        EditOp::Move { id, .. }
        | EditOp::Resize { id, .. }
        | EditOp::Delete { id }
        | EditOp::SetText { id, .. }
        | EditOp::SetLocked { id, .. } => id,
        EditOp::SetCell { table, .. } | EditOp::SetCellControl { table, .. } => table,
        EditOp::AddTextBox { sheet, .. } | EditOp::AddImage { sheet, .. } => sheet,
    };
    let start = *ids.get(id).ok_or_else(|| refused("no-evidence"))?;
    *id = index
        .elements
        .binary_search_by_key(&start, |e| e.range.start)
        .map_err(|_| refused("no-evidence"))? as u64
        + 1;
    Ok(out)
}
fn stage(legacy: Legacy, ops: &[EditOp], package: &Package) -> Result<Staged> {
    if !ops.is_empty() && legacy.kind != DocumentKind::Spreadsheet {
        return Err(refused("kind-read-only"));
    }
    if ops.len() > 100_000 {
        return Err(lc_container::Error::Limit.into());
    }
    let mut ids: BTreeMap<_, _> = legacy
        .index
        .elements
        .iter()
        .enumerate()
        .map(|(i, e)| (i as u64 + 1, e.range.start))
        .collect();
    let mut next = legacy.index.elements.len() as u64;
    let mut current = legacy;
    let mut serial = 0;
    let mut appended = Vec::new();
    let mut dirty = BTreeSet::new();
    let mut creations = Vec::new();
    for (step, op) in ops.iter().enumerate() {
        let mapped = mapped_op(op, &ids, &current.index)?;
        let image = if let EditOp::AddImage { source, .. } = &mapped {
            let bytes = source.bytes()?;
            let dimensions = crate::structure::image_dimensions(&bytes)?;
            Some((bytes, dimensions))
        } else {
            None
        };
        let asset_name = if let Some((bytes, _)) = &image {
            let suffix = if lc_container::sniff(bytes) == "PNG" {
                "png"
            } else {
                "jpg"
            };
            let mut i = appended.len() + 1;
            loop {
                let name = format!("Data/lc-legacy-{i}.{suffix}");
                if package.find(&name).is_none()
                    && !appended.iter().any(|a: &StoredEntry| a.name == name)
                {
                    break name;
                }
                i += 1;
            }
        } else {
            String::new()
        };
        let mut p = prepare(
            &current,
            &mapped,
            &mut serial,
            image
                .as_ref()
                .map(|(b, px)| (asset_name.as_str(), [px.0, px.1], b.len())),
        )?;
        p.replacements.sort_by_key(|r| r.range.start);
        let xml = apply(&current.index.bytes, &p.replacements)?;
        // Translate every surviving original offset through this transaction.
        ids.retain(|_, start| {
            let old = *start;
            let mut delta = 0isize;
            for r in &p.replacements {
                if !r.range.is_empty() && r.range.contains(&old) {
                    return false;
                }
                if r.range.end <= old {
                    delta += r.bytes.len() as isize - r.range.len() as isize;
                }
            }
            *start = old.saturating_add_signed(delta);
            true
        });
        let key = match op {
            EditOp::AddTextBox { sheet, .. } | EditOp::AddImage { sheet, .. } => *sheet,
            EditOp::SetCell { table, .. } | EditOp::SetCellControl { table, .. } => *table,
            EditOp::Move { id, .. }
            | EditOp::Resize { id, .. }
            | EditOp::SetText { id, .. }
            | EditOp::Delete { id }
            | EditOp::SetLocked { id, .. } => *id,
        };
        dirty.insert(key);
        if let Some((at, kind)) = p.added {
            let delta: isize = p
                .replacements
                .iter()
                .filter(|r| r.range.start < at)
                .map(|r| r.bytes.len() as isize - r.range.len() as isize)
                .sum();
            next = next.checked_add(1).ok_or(lc_container::Error::Limit)?;
            ids.insert(next, at.saturating_add_signed(delta));
            creations.push(CreationPath {
                id: next,
                path: "clone",
                kind,
                exemplar: None,
                strategy: "legacy-clone",
            });
            dirty.insert(next);
        }
        if let Some((bytes, _)) = image {
            appended.push(StoredEntry {
                name: asset_name,
                bytes,
            });
        }
        // The last edit has no later operation to validate against. Let the
        // save or verification path parse these bytes and resolve the IDs.
        if step + 1 == ops.len() {
            return Ok(Staged {
                xml: FinalXml::Edited(xml),
                appended,
                dirty,
                creations,
                offsets: ids,
            });
        }
        current = lc_legacy::read::from_index(TokenIndex::parse(xml)?)?;
    }
    Ok(Staged {
        xml: FinalXml::Original(current.index),
        appended,
        dirty,
        creations,
        offsets: ids,
    })
}

fn remap_ids(index: &TokenIndex, offsets: BTreeMap<u64, usize>) -> BTreeMap<u64, u64> {
    offsets
        .into_iter()
        .filter_map(|(id, start)| {
            index
                .elements
                .binary_search_by_key(&start, |e| e.range.start)
                .ok()
                .map(|n| (id, n as u64 + 1))
        })
        .collect()
}

fn finish_index(index: TokenIndex, offsets: BTreeMap<u64, usize>) -> (Vec<u8>, BTreeMap<u64, u64>) {
    let ids = remap_ids(&index, offsets);
    (index.bytes, ids)
}

pub(crate) fn compile(legacy: Legacy, ops: &[EditOp], package: &Package) -> Result<Compiled> {
    let staged = stage(legacy, ops, package)?;
    let index = match staged.xml {
        FinalXml::Original(index) => index,
        FinalXml::Edited(xml) => TokenIndex::parse(xml)?,
    };
    let (xml, ids) = finish_index(index, staged.offsets);
    Ok(Compiled {
        xml,
        appended: staged.appended,
        creations: staged.creations,
        ids,
    })
}
pub fn plan(source: &dyn ByteSource, package: &Package, ops: &[EditOp]) -> Result<EditPlan> {
    let legacy = lc_legacy::read::open(source, package)?;
    finish_plan(source, package, legacy, ops)
}
/// Reuse a reader snapshot after validating its XML against the current source.
/// UI/backend callers can select a target and save without parsing the model twice.
pub fn plan_opened(
    source: &dyn ByteSource,
    package: &Package,
    legacy: Legacy,
    ops: &[EditOp],
) -> Result<EditPlan> {
    if legacy.index.bytes != lc_legacy::inflate::xml_bytes(source, package)? {
        return Err(lc_container::Error::Corrupt("구형 읽기 상태와 원본 불일치").into());
    }
    finish_plan(source, package, legacy, ops)
}
fn finish_plan(
    source: &dyn ByteSource,
    package: &Package,
    legacy: Legacy,
    ops: &[EditOp],
) -> Result<EditPlan> {
    if !ops.is_empty() && legacy.kind != lc_legacy::read::DocumentKind::Spreadsheet {
        return Err(refused("kind-read-only"));
    }
    let Staged {
        xml,
        appended,
        dirty,
        creations,
        offsets,
    } = stage(legacy, ops, package)?;
    let (save, object_ids) = match xml {
        FinalXml::Original(index) => {
            let (xml, ids) = finish_index(index, offsets);
            (
                lc_legacy::write::save(source, package, &xml, &appended)?,
                ids,
            )
        }
        FinalXml::Edited(xml) => {
            lc_legacy::write::save_owned_with_index(source, package, xml, &appended, |index| {
                remap_ids(index, offsets)
            })?
        }
    };
    let dirty_entries = if ops.is_empty() {
        BTreeSet::new()
    } else {
        package
            .entries
            .iter()
            .position(|e| e.name == "index.xml")
            .into_iter()
            .collect()
    };
    Ok(EditPlan {
        object_ids,
        save,
        dirty_entries,
        dirty_objects: dirty,
        creation_paths: creations,
        changes: vec![],
    })
}
