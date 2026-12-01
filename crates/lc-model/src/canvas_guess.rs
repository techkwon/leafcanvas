//! Bounded, read-only guesses. Singleton reference envelopes are candidates,
//! never evidence for a schema field or permission to edit an unknown document.
use crate::{Drawable, DrawableKind, Sheet, document::Preview, graph::Graph, media::MediaKind};
use lc_container::{ByteSource, Error, Package, Result};
use lc_wire::Value;
use std::collections::{BTreeMap, BTreeSet};

fn references(bytes: &[u8], graph: &Graph<'_>, budget: &mut usize) -> Result<Vec<u64>> {
    let mut ids = Vec::new();
    let mut seen = BTreeSet::new();
    fn walk(
        bytes: &[u8],
        depth: usize,
        graph: &Graph<'_>,
        budget: &mut usize,
        ids: &mut Vec<u64>,
        seen: &mut BTreeSet<u64>,
    ) -> Result<()> {
        if depth > 32 {
            return Ok(());
        }
        let Ok(message) = lc_wire::decode(bytes) else {
            return Ok(());
        };
        *budget = budget
            .checked_sub(message.fields().len())
            .ok_or(Error::Limit)?;
        if depth > 0 && message.fields().len() == 1 {
            let field = &message.fields()[0];
            if field.number() == lc_schema::reference::ID.number
                && let Ok(Value::Varint(id)) = field.value()
                && graph.objects.contains_key(&id)
            {
                if seen.insert(id) {
                    ids.push(id);
                }
                return Ok(());
            }
        }
        for field in message.fields() {
            if let Ok(Value::Bytes(bytes) | Value::Group(bytes)) = field.value() {
                walk(bytes, depth + 1, graph, budget, ids, seen)?;
            }
        }
        Ok(())
    }
    walk(bytes, 0, graph, budget, &mut ids, &mut seen)?;
    Ok(ids)
}

pub(crate) fn canvases(
    graph: &Graph<'_>,
    drawables: &BTreeMap<u64, Drawable>,
    root: Option<u64>,
) -> Result<Vec<Sheet>> {
    let mut sheets = Vec::new();
    let mut attached = BTreeSet::new();
    let mut budget = 1_000_000usize;
    let children: BTreeSet<_> = drawables
        .values()
        .flat_map(|d| d.children.iter().chain(&d.owned_strokes))
        .copied()
        .collect();
    let mut parents = Vec::new();
    let mut links = BTreeMap::new();
    for (index, record) in graph.records.iter().enumerate() {
        let Some(id) = record.identifier else {
            continue;
        };
        if graph.objects.get(&id).and_then(|o| o.records.first()) != Some(&index)
            || drawables.contains_key(&id)
        {
            continue;
        }
        let mut targets = Vec::new();
        for part in &record.parts {
            targets.extend(references(part.payload, graph, &mut budget)?);
        }
        links.insert(id, targets);
        parents.push(id);
    }
    // Prefer the root's reference order. Physical encounter order is the
    // deterministic fallback for detached parents and ambiguous root graphs.
    let mut ordered = Vec::new();
    let mut visited = BTreeSet::new();
    let incoming: BTreeSet<_> = links
        .values()
        .flat_map(|targets| targets.iter())
        .filter(|id| links.contains_key(id))
        .copied()
        .collect();
    let roots = root.map(|id| vec![id]).unwrap_or_else(|| {
        parents
            .iter()
            .filter(|id| !incoming.contains(id))
            .copied()
            .collect()
    });
    let mut stack: Vec<_> = roots.into_iter().rev().collect();
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        if visited.len() > 131072 {
            return Err(Error::Limit);
        }
        if let Some(targets) = links.get(&id) {
            ordered.push(id);
            stack.extend(
                targets
                    .iter()
                    .rev()
                    .filter(|id| links.contains_key(id))
                    .copied(),
            );
        }
    }
    ordered.extend(parents.into_iter().filter(|id| !visited.contains(id)));
    for id in ordered {
        let mut candidates = Vec::new();
        let mut local = BTreeSet::new();
        for &target in &links[&id] {
            if drawables.get(&target).is_some_and(|d| {
                matches!(
                    d.kind,
                    DrawableKind::Shape
                        | DrawableKind::Group
                        | DrawableKind::Image
                        | DrawableKind::Table
                )
            }) && local.insert(target)
            {
                attached.insert(target);
                candidates.push(target);
            }
        }
        // A child also listed directly must be rendered through its candidate
        // group, even when the direct reference appears first in the parent.
        let mut descendants = BTreeSet::new();
        for &group in &candidates {
            let Some(d) = drawables.get(&group) else {
                continue;
            };
            if d.kind != DrawableKind::Group {
                continue;
            }
            let mut stack = d
                .children
                .iter()
                .chain(&d.owned_strokes)
                .copied()
                .collect::<Vec<_>>();
            let mut seen = BTreeSet::new();
            while let Some(child) = stack.pop() {
                budget = budget.checked_sub(1).ok_or(Error::Limit)?;
                if child == group || !seen.insert(child) {
                    continue;
                }
                descendants.insert(child);
                if let Some(d) = drawables.get(&child) {
                    stack.extend(d.children.iter().chain(&d.owned_strokes).copied());
                }
            }
        }
        let fallback = candidates.first().copied();
        candidates.retain(|id| !descendants.contains(id));
        if candidates.is_empty()
            && let Some(id) = fallback
        {
            candidates.push(id);
        }
        if !candidates.is_empty() {
            sheets.push(Sheet {
                id,
                drawables: candidates,
                name: None,
            });
        }
    }
    // Detached shared objects stay visible, in physical order, without assigning
    // them to an unrelated unknown parent.
    for record in &graph.records {
        let Some(id) = record.identifier else {
            continue;
        };
        if drawables.contains_key(&id) && !children.contains(&id) && attached.insert(id) {
            sheets.push(Sheet {
                id,
                drawables: vec![id],
                name: None,
            });
        }
    }
    // Cyclic components have no parent-free root. Keep a representative canvas
    // so malformed groups are visible instead of disappearing from the view.
    let mut covered = BTreeSet::new();
    let mut stack = sheets
        .iter()
        .flat_map(|s| s.drawables.iter())
        .copied()
        .collect::<Vec<_>>();
    for record in &graph.records {
        while let Some(id) = stack.pop() {
            if !covered.insert(id) {
                continue;
            }
            if let Some(d) = drawables.get(&id) {
                stack.extend(d.children.iter().chain(&d.owned_strokes).copied());
            }
        }
        if let Some(id) = record.identifier
            && drawables.contains_key(&id)
            && !covered.contains(&id)
        {
            sheets.push(Sheet {
                id,
                drawables: vec![id],
                name: None,
            });
            stack.push(id);
        }
    }
    Ok(sheets)
}

pub(crate) fn preview(
    source: &dyn ByteSource,
    package: &Package,
    graph: &Graph<'_>,
) -> Result<Option<Preview>> {
    // An allowlist prevents arbitrary package assets from becoming a first view.
    for name in [
        "preview.jpg",
        "preview.png",
        "quicklook/preview.jpg",
        "quicklook/preview.png",
        "quicklook/thumbnail.jpg",
        "preview.jpeg",
    ] {
        let matches: Vec<_> = package
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.name.eq_ignore_ascii_case(name))
            .collect();
        let [(entry, item)] = matches.as_slice() else {
            continue;
        };
        if item.method != 0 || item.compressed_size > 16 * 1024 * 1024 {
            continue;
        }
        let mut bytes = [0; 64];
        let length = item.compressed_size.min(64) as usize;
        source.read_at(item.data_offset, &mut bytes[..length])?;
        let kind = MediaKind::sniff(&bytes[..length]);
        if !kind.inline_image() {
            continue;
        }
        let size = if kind == MediaKind::Png && length >= 24 {
            [
                u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]) as f64,
                u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]) as f64,
            ]
        } else {
            [1024., 768.]
        };
        if size.iter().any(|n| *n <= 0. || *n > 1_000_000.) {
            continue;
        }
        let mut sheet = u64::MAX;
        while graph.objects.contains_key(&sheet) {
            sheet = sheet.checked_sub(1).ok_or(Error::Limit)?;
        }
        return Ok(Some(Preview {
            entry: *entry,
            kind,
            size,
            sheet,
        }));
    }
    Ok(None)
}
