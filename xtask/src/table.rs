//! Table metrics only: no cell values, strings, options or object names leave the runner.
use lc_model::{Document, DrawableKind, table::CellControl};

#[derive(Default)]
pub struct Counts {
    tables: usize,
    controls: [usize; 3],
    charts: usize,
    galleries: usize,
}
impl Counts {
    pub fn add(&mut self, other: Self) {
        self.tables += other.tables;
        for (total, count) in self.controls.iter_mut().zip(other.controls) {
            *total += count;
        }
        self.charts += other.charts;
        self.galleries += other.galleries;
    }
    pub fn verify(&self) -> Result<(), String> {
        if self.tables != 16
            || self.controls != [40, 8, 1]
            || self.charts != 1
            || self.galleries != 2
        {
            return Err(format!(
                "교육용 표 합계 불일치: 표={} 별점={} 체크박스={} 팝업={} 차트={} 갤러리={}",
                self.tables,
                self.controls[0],
                self.controls[1],
                self.controls[2],
                self.charts,
                self.galleries
            ));
        }
        Ok(())
    }
}

fn dimensions(row: &toml::Table) -> Result<Option<Vec<[u32; 2]>>, String> {
    let Some(value) = row.get("table_dimensions") else {
        return Ok(None);
    };
    let mut result = Vec::new();
    for value in value.as_array().ok_or("표 크기 기대값 오류")? {
        let pair = value.as_array().ok_or("표 크기 기대값 오류")?;
        if pair.len() != 2 {
            return Err("표 크기 기대값 오류".into());
        }
        let mut size = [0; 2];
        for (dest, value) in size.iter_mut().zip(pair) {
            *dest = value
                .as_integer()
                .and_then(|v| u32::try_from(v).ok())
                .filter(|v| *v > 0)
                .ok_or("표 크기 기대값 오류")?;
        }
        result.push(size);
    }
    result.sort_unstable();
    Ok(Some(result))
}

pub fn check(
    doc: &Document,
    graph: &lc_model::graph::Graph<'_>,
    row: &toml::Table,
    sha: &str,
) -> Result<Counts, String> {
    let educational = row.get("educational").and_then(toml::Value::as_bool) == Some(true);
    let mut errors = std::collections::BTreeMap::new();
    for d in doc
        .drawables
        .values()
        .filter(|d| d.kind == DrawableKind::Table && !doc.tables.contains_key(&d.id))
    {
        if let Err(error) = lc_model::table::read(graph, d.id) {
            *errors.entry(error.to_string()).or_insert(0usize) += 1;
        }
    }
    if !errors.is_empty() {
        println!(
            "SHA={sha} 해석표={} 미해석표={} 표해석오류개수={errors:?}",
            doc.tables.len(),
            doc.count(DrawableKind::Table)
                .saturating_sub(doc.tables.len())
        );
    }
    let mut counts = Counts {
        tables: doc.tables.len(),
        charts: doc.count(DrawableKind::Chart),
        ..Default::default()
    };
    if educational && counts.tables != doc.count(DrawableKind::Table) {
        return Err("표 해석 누락".into());
    }
    for drawable in doc
        .drawables
        .values()
        .filter(|d| d.kind == DrawableKind::Table)
    {
        if !doc.tables.contains_key(&drawable.id)
            && !doc
                .unsupported
                .iter()
                .any(|u| u.object_id == drawable.id && !u.reason.is_empty())
        {
            return Err("표 미지원 사유 누락".into());
        }
    }
    let mut actual = Vec::new();
    let mut axes = Vec::new();
    let mut cells = 0;
    let mut merges = 0;
    for table in doc.tables.values() {
        actual.push([table.rows, table.columns]);
        axes.push([
            table.column_widths.iter().sum::<f64>(),
            table.row_heights.iter().sum::<f64>(),
        ]);
        if table.rows == 0
            || table.columns == 0
            || table.row_heights.len() != table.rows as usize
            || table.column_widths.len() != table.columns as usize
            || table
                .row_heights
                .iter()
                .chain(&table.column_widths)
                .any(|n| !n.is_finite() || *n < 0.)
        {
            return Err("표 행열 기하 오류".into());
        }
        cells += table.cells.len();
        merges += table.merges.len();
        for ((r, c), cell) in &table.cells {
            if *r >= table.rows || *c >= table.columns {
                return Err("표 셀 좌표 범위 오류".into());
            }
            if let Some(control) = &cell.control {
                match control {
                    CellControl::Rating { value } => {
                        if *value > 5 {
                            return Err("별점 값 범위 오류".into());
                        }
                        counts.controls[0] += 1;
                    }
                    CellControl::Checkbox { .. } => counts.controls[1] += 1,
                    CellControl::Popup {
                        option_count,
                        selected,
                    } => {
                        if *option_count == 0
                            || selected.is_some_and(|index| index >= *option_count)
                        {
                            return Err("팝업 값 범위 오류".into());
                        }
                        counts.controls[2] += 1;
                    }
                }
            }
        }
    }
    actual.sort_unstable();
    let expected_dimensions = dimensions(row)?;
    if educational && expected_dimensions.is_none() {
        return Err("교육용 표 크기 기대값 누락".into());
    }
    if expected_dimensions.is_some_and(|expected| expected != actual) {
        return Err(format!("표 행열 기대값 불일치: 실제={actual:?}"));
    }
    for (key, count) in [
        ("control_rating", counts.controls[0]),
        ("control_checkbox", counts.controls[1]),
        ("control_popup", counts.controls[2]),
        ("charts", counts.charts),
    ] {
        if educational && row.get(key).and_then(toml::Value::as_integer).is_none() {
            return Err("교육용 표 종류 기대값 누락".into());
        }
        if row
            .get(key)
            .is_some_and(|n| n.as_integer() != Some(count as i64))
        {
            return Err(format!("표 종류 개수 기대값 불일치: {key} 실제={count}"));
        }
    }
    if doc
        .drawables
        .values()
        .filter(|d| d.kind == DrawableKind::Chart)
        .any(|d| {
            !doc.unsupported
                .iter()
                .any(|u| u.object_id == d.id && u.reason == "not-in-v1")
        })
    {
        return Err("차트 미지원 표시 누락".into());
    }
    let mut gallery_images = 0;
    for image in doc.images.values() {
        if let Some(gallery) = &image.gallery {
            counts.galleries += 1;
            gallery_images += gallery.images.len();
            if gallery.images.is_empty()
                || image.source.as_ref().map(|v| v.entry) != gallery.images.first().map(|v| v.entry)
            {
                return Err("갤러리 첫 이미지 연결 오류".into());
            }
            if gallery.images.iter().any(|item| {
                !doc.media
                    .assets
                    .values()
                    .any(|asset| asset.entry == item.entry && asset.kind == item.kind)
                    || item.reduced.is_some_and(|entry| {
                        !doc.media.assets.values().any(|asset| asset.entry == entry)
                    })
            }) {
                return Err("갤러리 이미지 참조 해석 누락".into());
            }
        }
    }
    if educational
        && row
            .get("galleries")
            .and_then(toml::Value::as_integer)
            .is_none()
    {
        return Err("교육용 갤러리 기대값 누락".into());
    }
    if row
        .get("galleries")
        .is_some_and(|n| n.as_integer() != Some(counts.galleries as i64))
    {
        return Err("갤러리 개수 불일치".into());
    }
    println!(
        "SHA={sha} 표검사 표={} 행열={actual:?} 축크기pt={axes:?} 저장셀={cells} 병합={merges} 별점={} 체크박스={} 팝업={} 차트={} 갤러리={} 갤러리이미지={gallery_images}",
        counts.tables,
        counts.controls[0],
        counts.controls[1],
        counts.controls[2],
        counts.charts,
        counts.galleries
    );
    Ok(counts)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    #[test]
    fn dimensions_require_positive_pairs_and_compare_without_order() {
        let row = "table_dimensions = [[10, 2], [5, 3]]".parse().unwrap();
        assert_eq!(dimensions(&row).unwrap(), Some(vec![[5, 3], [10, 2]]));
        for input in [
            "[[0, 2]]",
            "[[-1, 2]]",
            "[[1]]",
            "[[1, 2, 3]]",
            "[[1, 'x']]",
        ] {
            let row = format!("table_dimensions = {input}").parse().unwrap();
            assert!(dimensions(&row).is_err());
        }
    }
}
