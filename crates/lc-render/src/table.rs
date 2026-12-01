//! Small static tables. Formulas expose only their already stored result.
use crate::{
    scene::{finite, number},
    text::escape,
};
use lc_container::{Error, Result};
use lc_model::{
    style::{Style, font_stack},
    table::{CellControl, CellValue, Table},
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_CELLS: u64 = 1_000_000;

fn offsets(sizes: &[f64], count: u32) -> Result<Vec<f64>> {
    if sizes.len() != count as usize {
        return Err(Error::Corrupt("표 행·열 크기 개수"));
    }
    let mut out = vec![0.];
    let mut sum = 0.;
    for &size in sizes {
        finite([size])?;
        if size < 0. {
            return Err(Error::Corrupt("음수 표 셀 크기"));
        }
        sum += size;
        finite([sum])?;
        out.push(sum);
    }
    Ok(out)
}

fn value(cell_value: &CellValue, depth: usize) -> Result<(String, &'static str)> {
    if depth > 64 {
        return Err(Error::Limit);
    }
    Ok(match cell_value {
        CellValue::Empty => (String::new(), "empty"),
        CellValue::Text(text) => {
            if text.len() > 16 * 1024 * 1024 {
                return Err(Error::Limit);
            }
            (escape(text), "text")
        }
        CellValue::Number(n) => (number(finite([*n])?[0]), "number"),
        CellValue::Bool(b) => ((if *b { "참" } else { "거짓" }).to_owned(), "bool"),
        CellValue::Unsupported { .. } => ("지원하지 않는 셀".to_owned(), "unsupported"),
        CellValue::Formula { stored } => (value(stored, depth + 1)?.0, "formula-result"),
    })
}

fn rgba(color: [f64; 4]) -> String {
    format!(
        "rgba({},{},{},{})",
        number(color[0] * 255.),
        number(color[1] * 255.),
        number(color[2] * 255.),
        number(color[3])
    )
}

fn content(text: &str, width: f64, height: f64, style: &Style) -> String {
    let size = if style.size.is_finite() && (1. ..=1000.).contains(&style.size) {
        style.size
    } else {
        12.
    };
    format!(
        "<foreignObject width=\"{}\" height=\"{}\"><div xmlns=\"http://www.w3.org/1999/xhtml\" lang=\"ko\" style=\"box-sizing:border-box;width:100%;height:100%;padding:4px;overflow:hidden;white-space:pre-wrap;overflow-wrap:anywhere;line-height:1.2;{}font-family:{};font-size:{}px;font-weight:{};font-style:{};text-align:{};color:{}\">{text}</div></foreignObject>",
        number(width),
        number(height),
        match style.vertical {
            1 => "display:flex;flex-direction:column;justify-content:center;",
            2 => "display:flex;flex-direction:column;justify-content:flex-end;",
            _ => "",
        },
        escape(font_stack(style.font.as_deref())),
        number(size),
        if style.bold { "bold" } else { "normal" },
        if style.italic { "italic" } else { "normal" },
        style.alignment.css(),
        rgba(style.color.0)
    )
}

fn control(control: &CellControl, text: &str, width: f64, height: f64) -> Result<String> {
    Ok(match control {
        CellControl::Checkbox { checked } => {
            let side = width.min(height).min(16.);
            let x = (width - side) / 2.;
            let y = (height - side) / 2.;
            let mut xml = format!(
                "<g data-lc-control=\"checkbox\" data-lc-checked=\"{checked}\" data-lc-domain=\"bool\"><title>체크박스: {}</title><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"2\" fill=\"white\" stroke=\"#555\"/>",
                if *checked { "선택" } else { "해제" },
                number(x),
                number(y),
                number(side),
                number(side)
            );
            if *checked {
                xml.push_str(&format!("<path d=\"M {} {} L {} {} L {} {}\" fill=\"none\" stroke=\"#2464a5\" stroke-width=\"2\"/>",number(x+side*0.2),number(y+side*0.5),number(x+side*0.42),number(y+side*0.75),number(x+side*0.82),number(y+side*0.23)));
            }
            xml.push_str("</g>");
            xml
        }
        CellControl::Rating { value } => {
            if *value > 5 {
                return Err(Error::Corrupt("별점 범위"));
            }
            let side = (width / 5.).min(height).min(16.);
            let x = (width - side * 5.) / 2.;
            let y = (height - side) / 2.;
            let mut xml = format!(
                "<g data-lc-control=\"rating\" data-lc-value=\"{value}\" data-lc-min=\"0\" data-lc-max=\"5\"><title>별점: 5점 중 {value}점</title>"
            );
            for i in 0..5 {
                xml.push_str(&format!("<path transform=\"translate({} {}) scale({})\" d=\"M 5 0 L 6.5 3.3 L 10 3.8 L 7.4 6.2 L 8 10 L 5 8.1 L 2 10 L 2.6 6.2 L 0 3.8 L 3.5 3.3 Z\" fill=\"{}\" stroke=\"#806b32\" stroke-width=\"0.5\"/>",number(x + f64::from(i)*side),number(y),number(side/10.),if i < u32::from(*value) { "#e6b422" } else { "white" }));
            }
            xml.push_str("</g>");
            xml
        }
        CellControl::Popup {
            option_count,
            selected,
        } => {
            if selected.is_some_and(|index| index >= *option_count) {
                return Err(Error::Corrupt("팝업 선택 범위"));
            }
            let selection = selected.map(|index| index.to_string()).unwrap_or_default();
            let label = if text.is_empty() {
                selected
                    .map(|index| format!("선택 {}", u64::from(index) + 1))
                    .unwrap_or_default()
            } else {
                text.to_owned()
            };
            let side = width.min(height).min(10.);
            let x = (width - side - 3.).max(0.);
            let y = (height - side / 2.) / 2.;
            format!(
                "<g data-lc-control=\"popup\" data-lc-option-count=\"{option_count}\" data-lc-selected=\"{selection}\"><title>팝업: 선택지 {option_count}개</title>{}<path d=\"M {} {} l {} 0 l {} {} Z\" fill=\"#555\"/></g>",
                content(
                    &label,
                    (width - side - 6.).max(0.),
                    height,
                    &Style::default()
                ),
                number(x),
                number(y),
                number(side),
                number(-side / 2.),
                number(side / 2.)
            )
        }
    })
}

pub(crate) struct RenderedTable {
    pub xml: String,
    pub bounds: [f64; 4],
}

pub(crate) fn render(table: &Table, size: [f64; 2]) -> Result<RenderedTable> {
    finite(size)?;
    if size.iter().any(|n| *n < 0.)
        || u64::from(table.rows) > MAX_CELLS
        || u64::from(table.columns) > MAX_CELLS
        || u64::from(table.rows) * u64::from(table.columns) > MAX_CELLS
    {
        return Err(Error::Limit);
    }
    let x = offsets(&table.column_widths, table.columns)?;
    let y = offsets(&table.row_heights, table.rows)?;
    // The grid keeps its own row and column sizes. The drawable size does not
    // describe the grid (E-0019), so nothing is stretched to it.
    let natural = [x[table.columns as usize], y[table.rows as usize]];
    // A shown table name occupies a band above the grid.
    let name = table.name.as_deref().filter(|_| table.name_shown);
    let band = if name.is_some() { 38. } else { 0. };
    let mut covered = BTreeSet::new();
    let mut spans = BTreeMap::new();
    for merge in &table.merges {
        let end_row = merge.row.checked_add(merge.rows).ok_or(Error::Limit)?;
        let end_column = merge
            .column
            .checked_add(merge.columns)
            .ok_or(Error::Limit)?;
        if merge.rows == 0
            || merge.columns == 0
            || end_row > table.rows
            || end_column > table.columns
        {
            return Err(Error::Corrupt("병합 셀 범위"));
        }
        for row in merge.row..end_row {
            for column in merge.column..end_column {
                if !covered.insert((row, column)) {
                    return Err(Error::Corrupt("겹친 병합 셀"));
                }
            }
        }
        spans.insert((merge.row, merge.column), (merge.rows, merge.columns));
    }
    for (&(row, column), cell) in &table.cells {
        if row >= table.rows || column >= table.columns {
            return Err(Error::Corrupt("표 셀 범위"));
        }
        // Covered cells are not drawn, but malformed stored values still fail.
        value(&cell.value, 0)?;
        if let Some(c) = &cell.control {
            control(c, "", 0., 0.)?;
        }
    }
    let mut xml = String::new();
    if let Some(name) = name {
        let style = Style {
            size: 16.,
            alignment: lc_model::style::Alignment::Center,
            ..Style::default()
        };
        xml.push_str(&format!(
            "<g data-lc-table-name=\"true\">{}</g>\n",
            content(&escape(name), natural[0], band, &style)
                .replace("padding:4px", "padding:9px 4px")
        ));
    }
    xml.push_str(&format!(
        "<g data-lc-table=\"{}\" data-lc-rows=\"{}\" data-lc-columns=\"{}\" transform=\"translate(0 {})\">\n",
        table.id,
        table.rows,
        table.columns,
        number(band)
    ));
    for row in 0..table.rows {
        for column in 0..table.columns {
            let span = spans.get(&(row, column)).copied();
            if covered.contains(&(row, column)) && span.is_none() {
                continue;
            }
            let (rows, columns) = span.unwrap_or((1, 1));
            let width = x[(column + columns) as usize] - x[column as usize];
            let height = y[(row + rows) as usize] - y[row as usize];
            let cell = table.cells.get(&(row, column));
            let (text, kind) = match cell {
                Some(cell) => value(&cell.value, 0)?,
                None => (String::new(), "empty"),
            };
            xml.push_str(&format!("<g data-lc-row=\"{row}\" data-lc-column=\"{column}\" data-lc-rowspan=\"{rows}\" data-lc-colspan=\"{columns}\" data-lc-value-kind=\"{kind}\" transform=\"translate({} {})\"><rect width=\"{}\" height=\"{}\" fill=\"{}\" stroke=\"#aaa\" stroke-width=\"1\"/>",number(x[column as usize]),number(y[row as usize]),number(width),number(height),table.fill(row, column).map_or_else(|| "white".to_owned(), |c| rgba(c.0))));
            if let Some(c) = cell.and_then(|cell| cell.control.as_ref()) {
                xml.push_str(&control(c, &text, width, height)?);
            } else if !text.is_empty() {
                xml.push_str(&content(
                    &text,
                    width,
                    height,
                    &table.text_style(row, column),
                ));
            }
            xml.push_str("</g>\n");
            if xml.len() > 64 * 1024 * 1024 {
                return Err(Error::Limit);
            }
        }
    }
    xml.push_str("</g>\n");
    Ok(RenderedTable {
        xml,
        bounds: [-0.5, -0.5, natural[0] + 0.5, band + natural[1] + 0.5],
    })
}
