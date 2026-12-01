//! Numeric-only Phase 4 placement metrics, separate from stroked SVG bounds.
use lc_model::{Document, DrawableKind, geometry::observe, graph::Graph};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Default)]
pub struct Check {
    pub counts: [usize; 4],
    pub bounds: [f64; 2],
    pub failures: Vec<String>,
}
impl Check {
    pub fn passed(&self) -> bool {
        self.failures.is_empty()
    }
}
pub fn check(doc: &Document, graph: &Graph<'_>, row: &toml::Table) -> Check {
    let mut check = Check::default();
    let mut placements = BTreeMap::new();
    let mut ink_groups = BTreeSet::new();
    let mut shape_parents = Vec::new();
    for d in doc
        .drawables
        .values()
        .filter(|d| d.kind != DrawableKind::Unknown)
    {
        match observe(graph, d.id, d.kind) {
            Ok(o) => {
                check.counts[0] += usize::from(o.locked);
                check.counts[1] +=
                    usize::from(o.geometry.is_some_and(|g| g.rotation_degrees.abs() > 1e-6));
                if o.freehand {
                    check.counts[2] += 1;
                    ink_groups.insert(d.id);
                    if d.children.iter().any(|id| {
                        doc.drawables
                            .get(id)
                            .is_none_or(|d| d.kind != DrawableKind::Shape)
                    }) {
                        check.failures.push("획 자식 종류 불일치".into());
                    }
                }
                if d.kind == DrawableKind::Shape {
                    shape_parents.push(o.parent);
                }
                if let Some(g) = o.geometry {
                    placements.insert(d.id, g);
                }
            }
            Err(_) => check
                .failures
                .push(format!("기하 해석 오류 객체ID={}", d.id)),
        }
    }
    check.counts[3] = count_strokes(&ink_groups, &shape_parents);
    // Compare top-level placement extents with the independent widest-sheet metric.
    // This is a preflight only, not a claim of transformed/stroked SVG bounds.
    for sheet in &doc.sheets {
        let mut bounds: Option<[f64; 4]> = None;
        for id in &sheet.drawables {
            if let Some(g) = placements.get(id) {
                let b = [
                    g.position[0],
                    g.position[1],
                    g.position[0] + g.size[0],
                    g.position[1] + g.size[1],
                ];
                if !b.iter().all(|v| v.is_finite()) {
                    check.failures.push("경계 범위 초과".into());
                    continue;
                }
                bounds = Some(match bounds {
                    None => b,
                    Some(a) => [
                        a[0].min(b[0]),
                        a[1].min(b[1]),
                        a[2].max(b[2]),
                        a[3].max(b[3]),
                    ],
                });
            }
        }
        if let Some(b) = bounds {
            let size = [b[2] - b[0], b[3] - b[1]];
            select_widest(&mut check.bounds, size);
        }
    }
    for ((key, label), count) in [
        ("locked", "잠금"),
        ("rotated", "회전"),
        ("freehand_groups", "획묶음"),
        ("strokes", "획"),
    ]
    .into_iter()
    .zip(check.counts)
    {
        if let Some(expected) = row.get(key).and_then(toml::Value::as_integer)
            && expected != count as i64
        {
            check
                .failures
                .push(format!("{label} 기대={expected} 실제={count}"));
        }
    }
    for ((key, label), actual) in [
        ("widest_sheet_placement_width_pt", "최대너비"),
        ("widest_sheet_placement_height_pt", "높이"),
    ]
    .into_iter()
    .zip(check.bounds)
    {
        if let Some(expected) = row.get(key).and_then(toml::Value::as_integer)
            && (expected as f64 - actual).abs() > 2.
        {
            check
                .failures
                .push(format!("{label} 기대={expected} 실제={actual:.2} 허용차=2"));
        }
    }
    check
}

fn select_widest(widest: &mut [f64; 2], candidate: [f64; 2]) {
    if candidate[0] > widest[0] {
        *widest = candidate;
    }
}

// Ownership is independent of the group's ordered child list. Do not append
// detached shapes to that list or invent a z-order merely to count them.
fn count_strokes(groups: &BTreeSet<u64>, parents: &[Option<u64>]) -> usize {
    parents
        .iter()
        .filter(|parent| parent.is_some_and(|id| groups.contains(&id)))
        .count()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn widest_sheet_is_selected_by_width_and_keeps_its_own_height() {
        let mut widest = [0., 0.];
        select_widest(&mut widest, [3954., 3245.]);
        select_widest(&mut widest, [4986., 2274.]);
        assert_eq!(widest, [4986., 2274.]);
        select_widest(&mut widest, [3954., 3245.]);
        assert_eq!(widest, [4986., 2274.]);
    }
    #[test]
    fn strokes_follow_shape_ownership_without_counting_group_containers() {
        let groups = BTreeSet::from([10, 20]);
        assert_eq!(
            count_strokes(&groups, &[Some(10), Some(10), Some(20), Some(30), None]),
            3
        );
        assert_eq!(count_strokes(&groups, &[]), 0);
        assert_eq!(count_strokes(&BTreeSet::new(), &[Some(10)]), 0);
    }
}
