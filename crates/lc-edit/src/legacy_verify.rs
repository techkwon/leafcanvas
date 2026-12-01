//! Independent legacy package preservation and semantic intent checks.
use crate::{EditOp, Result, legacy, verify::VerificationReport};
use lc_container::{ByteSource, EncodedEntry, Format, Package};
use lc_legacy::read::Legacy;
use lc_model::{geometry::Geometry, table::CellValue};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn verify(
    original: &dyn ByteSource,
    before: &Package,
    saved: &dyn ByteSource,
    after: &Package,
    ops: Option<&[EditOp]>,
    l0: bool,
) -> Result<VerificationReport> {
    let mut report = VerificationReport {
        l0,
        l1: false,
        l2: ops.map(|_| false),
        l3: ops.map(|_| false),
        changed_entries: 0,
    };
    if after.format() != Format::LegacyXml {
        return Ok(report);
    }
    let baseline = lc_legacy::read::open(original, before)?;
    let observed = lc_legacy::read::open(saved, after)?;
    let compiled = ops
        .map(|ops| {
            legacy::compile(
                lc_legacy::read::from_index(baseline.index.clone())?,
                ops,
                before,
            )
        })
        .transpose()?;
    let appended = compiled
        .as_ref()
        .map(|c| c.appended.as_slice())
        .unwrap_or_default();
    if before.entries.len() + appended.len() != after.entries.len() {
        return Ok(report);
    }
    let Some(xml_index) = before.entries.iter().position(|e| e.name == "index.xml") else {
        return Ok(report);
    };
    let mut replacements = BTreeMap::new();
    for (i, (a, b)) in before.entries.iter().zip(&after.entries).enumerate() {
        if a.raw_name != b.raw_name || a.method != b.method {
            return Ok(report);
        }
        let same = super::verify::ranges_equal(
            original,
            a.data_offset,
            a.compressed_size,
            saved,
            b.data_offset,
            b.compressed_size,
        )?;
        if !same {
            report.changed_entries += 1;
        }
        if i == xml_index {
            // open() has already validated decoded sizes, CRC and XML syntax.
            replacements.insert(
                i,
                EncodedEntry {
                    bytes: b.read(saved)?,
                    uncompressed_size: b.uncompressed_size,
                    crc32: b.crc32,
                },
            );
        } else if !same {
            return Ok(report);
        }
    }
    report.l1 = match before.encoded_append_plan(original, &replacements, appended) {
        Ok(plan) => super::verify::plan_matches(&plan, original, saved)?,
        Err(_) => false,
    };
    if let (Some(c), Some(ops)) = (compiled, ops) {
        // Replay creates a sequence of bounded splices from the original only.
        // Equality here proves every byte outside those ranges stayed intact.
        report.l2 = Some(c.xml == observed.index.bytes);
        report.l3 = Some(intent(&baseline, &observed, &c, ops, before.entries.len())?);
    }
    Ok(report)
}

fn intent(
    before: &Legacy,
    after: &Legacy,
    c: &legacy::Compiled,
    ops: &[EditOp],
    entry_count: usize,
) -> Result<bool> {
    let a = &before.document;
    let b = &after.document;
    let mut deleted = BTreeSet::new();
    let mut moved = BTreeMap::<u64, Geometry>::new();
    let mut texts = BTreeMap::new();
    let mut cells = BTreeMap::new();
    let mut created = Vec::new();
    let mut creations = c.creations.iter();
    let mut media_index = 0;
    for op in ops {
        match op {
            EditOp::Delete { id } => {
                deleted.insert(*id);
                if let Some(draw) = a.drawables.get(id) {
                    let mut queue = draw.children.clone();
                    while let Some(child) = queue.pop() {
                        deleted.insert(child);
                        if let Some(d) = a.drawables.get(&child) {
                            queue.extend(&d.children);
                        }
                    }
                }
            }
            EditOp::Move { id, dx, dy } => {
                let base = moved
                    .get(id)
                    .copied()
                    .or_else(|| a.drawables.get(id).and_then(|d| d.observation.geometry));
                let Some(mut g) = base else {
                    return Ok(false);
                };
                g.position[0] += dx;
                g.position[1] += dy;
                moved.insert(*id, g);
            }
            EditOp::Resize { id, w, h } => {
                let base = moved
                    .get(id)
                    .copied()
                    .or_else(|| a.drawables.get(id).and_then(|d| d.observation.geometry));
                let Some(mut g) = base else {
                    return Ok(false);
                };
                g.size = [*w, *h];
                moved.insert(*id, g);
            }
            EditOp::SetText { id, text, .. } => {
                let s = a.text_owners.get(id).copied().unwrap_or(*id);
                texts.insert(s, text.as_str());
            }
            EditOp::SetCell {
                table,
                row,
                col,
                value,
            } => {
                cells.insert(
                    (*table, *row, *col),
                    CellValue::Text(value.as_str().unwrap_or_default().into()),
                );
            }
            EditOp::AddTextBox {
                sheet,
                x,
                y,
                w,
                h,
                text,
            } => {
                let Some(new) = creations.next() else {
                    return Ok(false);
                };
                moved.insert(
                    new.id,
                    Geometry {
                        position: [*x, *y],
                        size: [*w, *h],
                        rotation_degrees: 0.,
                        flip_x: false,
                        flip_y: false,
                    },
                );
                created.push((new.id, *sheet, [*x, *y, *w, *h], Some(text.as_str()), None));
            }
            EditOp::AddImage {
                sheet,
                x,
                y,
                w,
                h,
                source,
            } => {
                let Some(new) = creations.next() else {
                    return Ok(false);
                };
                let bytes = source.bytes()?;
                let (wpx, hpx, _) = crate::structure::image_dimensions(&bytes)?;
                moved.insert(
                    new.id,
                    Geometry {
                        position: [*x, *y],
                        size: [*w, *h],
                        rotation_degrees: 0.,
                        flip_x: false,
                        flip_y: false,
                    },
                );
                created.push((
                    new.id,
                    *sheet,
                    [*x, *y, *w, *h],
                    None,
                    Some((entry_count + media_index, wpx, hpx)),
                ));
                media_index += 1;
            }
            _ => return Ok(false),
        }
    }
    let remaining = created
        .iter()
        .filter(|(id, ..)| !deleted.contains(id))
        .count();
    if b.drawables.len()
        != a.drawables.len()
            - deleted
                .iter()
                .filter(|id| a.drawables.contains_key(id))
                .count()
            + remaining
        || b.sheets.len() != a.sheets.len()
    {
        return Ok(false);
    }
    let translated = |id: &u64| c.ids.get(id).copied();
    for (id, d) in &a.drawables {
        if deleted.contains(id) {
            if translated(id).is_some() {
                return Ok(false);
            }
            continue;
        }
        let Some(other) = translated(id).and_then(|n| b.drawables.get(&n)) else {
            return Ok(false);
        };
        let mut obs = d.observation;
        if let Some(g) = moved.get(id) {
            obs.geometry = Some(*g);
        }
        obs.parent = obs.parent.and_then(|id| translated(&id));
        let children: Vec<_> = d.children.iter().filter_map(translated).collect();
        if d.kind != other.kind
            || obs != other.observation
            || d.shape != other.shape
            || children != other.children
        {
            return Ok(false);
        }
    }
    for (id, s) in &a.texts {
        let removed = a
            .text_owners
            .iter()
            .any(|(owner, storage)| storage == id && deleted.contains(owner));
        if removed {
            continue;
        }
        let Some(other) = translated(id).and_then(|id| b.texts.get(&id)) else {
            return Ok(false);
        };
        if let Some(text) = texts.get(id) {
            if other.text != *text || other.utf16_len != text.encode_utf16().count() {
                return Ok(false);
            }
            if s.paragraphs.first().map(|p| &p.style) != other.paragraphs.first().map(|p| &p.style)
            {
                return Ok(false);
            }
        } else {
            let mut wanted = s.clone();
            wanted.id = other.id;
            if wanted != *other {
                return Ok(false);
            }
        }
    }
    for (id, t) in &a.tables {
        if deleted.contains(id) {
            continue;
        }
        let Some(other) = translated(id).and_then(|id| b.tables.get(&id)) else {
            return Ok(false);
        };
        let mut wanted = t.clone();
        wanted.id = other.id;
        wanted.model_id = other.model_id;
        for ((table, row, col), value) in &cells {
            if table == id {
                let Some(cell) = wanted.cells.get_mut(&(*row, *col)) else {
                    return Ok(false);
                };
                cell.value = value.clone();
            }
        }
        if wanted != *other {
            return Ok(false);
        }
    }
    for (id, image) in &a.images {
        if deleted.contains(id) {
            continue;
        }
        if translated(id).and_then(|id| b.images.get(&id)) != Some(image) {
            return Ok(false);
        }
    }
    for (old, new) in a.sheets.iter().zip(&b.sheets) {
        if translated(&old.id) != Some(new.id) {
            return Ok(false);
        }
        let mut expected: Vec<_> = old
            .drawables
            .iter()
            .filter(|id| !deleted.contains(id))
            .filter_map(translated)
            .collect();
        for (id, sheet, ..) in &created {
            if *sheet == old.id && !deleted.contains(id) {
                if let Some(new) = translated(id) {
                    expected.push(new);
                } else {
                    return Ok(false);
                }
            }
        }
        // Insertions use their exemplar's layer, whose document order can be
        // before another layer; original relative order must still be intact.
        let originals: Vec<_> = new
            .drawables
            .iter()
            .filter(|id| {
                expected.iter().any(|e| e == *id)
                    && !created.iter().any(|(c, ..)| translated(c) == Some(**id))
            })
            .copied()
            .collect();
        let wanted_originals: Vec<_> = old
            .drawables
            .iter()
            .filter(|id| !deleted.contains(id))
            .filter_map(translated)
            .collect();
        if originals != wanted_originals
            || expected.len() != new.drawables.len()
            || expected.iter().any(|id| !new.drawables.contains(id))
        {
            return Ok(false);
        }
    }
    for (id, _, rect, text, image) in created {
        if deleted.contains(&id) {
            continue;
        }
        let Some(new) = translated(&id) else {
            return Ok(false);
        };
        let Some(draw) = b.drawables.get(&new) else {
            return Ok(false);
        };
        let Some(g) = draw.observation.geometry else {
            return Ok(false);
        };
        let wanted = moved.get(&id).copied().unwrap_or(Geometry {
            position: [rect[0], rect[1]],
            size: [rect[2], rect[3]],
            rotation_degrees: 0.,
            flip_x: false,
            flip_y: false,
        });
        if g != wanted {
            return Ok(false);
        }
        if let Some(text) = texts.get(&id).copied().or(text)
            && b.text_owners
                .get(&new)
                .and_then(|id| b.texts.get(id))
                .map(|s| s.text.as_str())
                != Some(text)
        {
            return Ok(false);
        }
        if let Some((entry, w, h)) = image {
            let Some(source) = b.images.get(&new).and_then(|i| i.source.as_ref()) else {
                return Ok(false);
            };
            if source.entry != entry {
                return Ok(false);
            }
            let root = usize::try_from(new - 1).map_err(|_| crate::refused("no-evidence"))?;
            let end = after.index.elements[root].range.end;
            let size = (root + 1..after.index.elements.len())
                .take_while(|i| after.index.elements[*i].range.start < end)
                .find(|i| after.index.elements[*i].name == lc_legacy::tags::UNFILTERED)
                .and_then(|i| {
                    after.index.elements[i]
                        .children
                        .iter()
                        .find(|i| after.index.elements[**i].name == lc_legacy::tags::SIZE)
                })
                .copied();
            let Some(size) = size else {
                return Ok(false);
            };
            for (name, value) in [(lc_legacy::tags::ATTR_W, w), (lc_legacy::tags::ATTR_H, h)] {
                if after
                    .index
                    .attr(size, name)?
                    .and_then(|s| s.parse::<u32>().ok())
                    != Some(value)
                {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}
