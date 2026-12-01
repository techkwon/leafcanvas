//! Bounded read-only table values. Original wire bytes stay owned by Graph.
use crate::{
    geometry::{bytes, number},
    graph::Graph,
    shape::Color,
    style::Style,
    text::{body, reference},
};
use lc_container::{Error, Result};
use lc_schema::{self as s, table_constants as c};
use lc_wire::Value;
use std::collections::{BTreeMap, BTreeSet};
const MAX_CELLS: u64 = 1_000_000;
#[derive(Debug, Clone, PartialEq)]
pub enum CellValue {
    Empty,
    Text(String),
    Number(f64),
    Bool(bool),
    Formula { stored: Box<CellValue> },
    Unsupported { kind: u8 },
}
impl CellValue {
    pub fn display(&self) -> String {
        match self {
            Self::Empty => String::new(),
            Self::Text(t) => t.clone(),
            Self::Number(n) => n.to_string(),
            Self::Bool(b) => if *b { "참" } else { "거짓" }.into(),
            Self::Unsupported { .. } => "지원하지 않는 셀".into(),
            Self::Formula { stored } => stored.display(),
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub enum CellControl {
    Checkbox {
        checked: bool,
    },
    Rating {
        value: u8,
    },
    Popup {
        option_count: u32,
        selected: Option<u32>,
    },
}
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub value: CellValue,
    pub control: Option<CellControl>,
    /// Fill of this cell's own style; the region default applies when absent.
    pub fill: Option<Color>,
    /// Text style of this cell's own style; the region default applies when absent.
    pub text: Option<Style>,
}
/// Default appearance of one table region.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CellLook {
    pub fill: Option<Color>,
    pub text: Option<Style>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Merge {
    pub row: u32,
    pub column: u32,
    pub rows: u32,
    pub columns: u32,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub id: u64,
    pub model_id: u64,
    pub rows: u32,
    pub columns: u32,
    pub row_heights: Vec<f64>,
    pub column_widths: Vec<f64>,
    pub cells: BTreeMap<(u32, u32), Cell>,
    pub merges: Vec<Merge>,
    pub name: Option<String>,
    pub name_shown: bool,
    pub header_rows: u32,
    pub header_columns: u32,
    /// Region defaults: body, header rows, header columns.
    pub looks: [CellLook; 3],
}
impl Table {
    pub fn cell(&self, row: u32, column: u32) -> Option<&Cell> {
        self.cells.get(&(row, column))
    }
    fn region(&self, row: u32, column: u32) -> &CellLook {
        if row < self.header_rows {
            &self.looks[1]
        } else if column < self.header_columns {
            &self.looks[2]
        } else {
            &self.looks[0]
        }
    }
    /// Fill of a cell after its own style and the region default.
    pub fn fill(&self, row: u32, column: u32) -> Option<Color> {
        self.cell(row, column)
            .and_then(|c| c.fill)
            .or(self.region(row, column).fill)
    }
    /// Text style of a cell after its own style and the region default.
    pub fn text_style(&self, row: u32, column: u32) -> Style {
        self.cell(row, column)
            .and_then(|c| c.text.clone())
            .or_else(|| self.region(row, column).text.clone())
            .unwrap_or_default()
    }
}
/// Lookup lists of one table that its cell records refer to by key.
#[derive(Clone, Copy)]
struct Lists<'a> {
    strings: &'a BTreeMap<u32, String>,
    rich: &'a BTreeMap<u32, String>,
    controls: &'a BTreeMap<u32, Control>,
    book: &'a StyleBook,
}
/// Styles that cells refer to by key (E-0019).
#[derive(Default)]
struct StyleBook {
    fills: BTreeMap<u32, Color>,
    texts: BTreeMap<u32, Style>,
}
/// Approximate advance of unwrapped text: wide scripts about one em, spaces
/// about a third and other characters about half.
pub fn advance(text: &str, size: f64) -> f64 {
    text.chars()
        .map(|c| {
            size * if c >= '\u{1100}' {
                1.
            } else if c == ' ' {
                0.3
            } else {
                0.5
            }
        })
        .sum()
}
/// Solid fill of a cell style, following its parents. Unknown shapes give none.
fn cell_fill(g: &Graph<'_>, id: u64) -> Option<Color> {
    let mut next = Some(id);
    for _ in 0..16 {
        let (tid, data) = body(g, next?).ok()?;
        if tid != s::table_cell_style::TYPE_ID {
            return None;
        }
        let fill = bytes(data, s::table_cell_style::PROPERTIES)
            .ok()?
            .and_then(|p| bytes(p, s::table_cell_properties::FILL).ok().flatten())
            .and_then(|f| bytes(f, s::table_cell_fill::COLOR).ok().flatten());
        if let Some(color) = fill {
            let rgba = [
                number(color, s::paint_color::RED, 0.).ok()?,
                number(color, s::paint_color::GREEN, 0.).ok()?,
                number(color, s::paint_color::BLUE, 0.).ok()?,
                number(color, s::paint_color::ALPHA, 1.).ok()?,
            ];
            if number(color, s::paint_color::MODEL, 1.).ok()? != 1.
                || rgba.iter().any(|v| !(0. ..=1.).contains(v))
            {
                return None;
            }
            return Some(Color(rgba));
        }
        next = bytes(data, s::text_character_style::BASE)
            .ok()?
            .and_then(|b| reference(b, s::text_style_base::PARENT).ok().flatten());
    }
    None
}
fn text_look(g: &Graph<'_>, id: u64) -> Option<Style> {
    let mut style = Style::default();
    crate::style::apply(g, id, &mut style).ok().map(|_| style)
}
fn uint(data: &[u8], spec: s::FieldSpec, default: u64) -> Result<u64> {
    let m = lc_wire::decode(data).map_err(|_| Error::Corrupt("표 와이어"))?;
    match spec
        .values(&m)
        .map_err(|_| Error::Corrupt("표 숫자"))?
        .as_slice()
    {
        [] => Ok(default),
        [Value::Varint(v)] => Ok(*v),
        _ => Err(Error::Corrupt("표 숫자 종류")),
    }
}
fn list(data: &[u8], spec: s::FieldSpec) -> Result<Vec<Vec<u8>>> {
    let m = lc_wire::decode(data).map_err(|_| Error::Corrupt("표 목록"))?;
    spec.values(&m)
        .map_err(|_| Error::Corrupt("표 목록"))?
        .into_iter()
        .map(|v| match v {
            Value::Bytes(b) => Ok(b.to_vec()),
            _ => Err(Error::Corrupt("표 목록 종류")),
        })
        .collect()
}
fn dimension(data: &[u8], spec: s::FieldSpec, default: f64) -> Result<f64> {
    let m = lc_wire::decode(data).map_err(|_| Error::Corrupt("표 크기"))?;
    let v = match spec
        .values(&m)
        .map_err(|_| Error::Corrupt("표 크기"))?
        .as_slice()
    {
        [] => default,
        [Value::Fixed64(v)] => f64::from_bits(*v),
        [Value::Fixed32(v)] => f32::from_bits(*v) as f64,
        _ => return Err(Error::Corrupt("표 크기 종류")),
    };
    if !v.is_finite() || v < 0. || v > 1_000_000. {
        return Err(Error::Corrupt("표 크기 범위"));
    }
    Ok(v)
}
fn object<'a>(g: &'a Graph<'_>, id: u64, tid: u64) -> Result<&'a [u8]> {
    let (t, b) = body(g, id)?;
    if t != tid {
        return Err(Error::Corrupt("표 참조 형식"));
    }
    Ok(b)
}
fn effective_default(data: &[u8], spec: s::FieldSpec, fallback: f64) -> Result<f64> {
    let n = dimension(data, spec, fallback)?;
    Ok(if n == 0. { fallback } else { n })
}
fn sizes(g: &Graph<'_>, id: Option<u64>, count: u32, default: f64) -> Result<Vec<f64>> {
    let mut out = vec![default; count as usize];
    if let Some(id) = id {
        let mut seen = BTreeSet::new();
        for entry in list(
            object(g, id, s::table_headers::TYPE_ID)?,
            s::table_headers::ENTRIES,
        )? {
            let i = uint(&entry, s::table_header::INDEX, u64::MAX)?;
            if i >= count as u64 || !seen.insert(i) {
                return Err(Error::Corrupt("표 크기 색인"));
            }
            let size = dimension(&entry, s::table_header::SIZE, default)?;
            out[i as usize] = if size == 0. && c::ZERO_SIZE_IS_DEFAULT == 1 {
                default
            } else {
                size
            };
        }
    }
    Ok(out)
}
pub fn read(g: &Graph<'_>, id: u64) -> Result<Table> {
    let raw = object(g, id, s::table_item::TYPE_ID)?;
    let model_id = reference(raw, s::table_outer::MODEL)?.ok_or(Error::Corrupt("표 모델 없음"))?;
    let model = object(g, model_id, s::table_model::TYPE_ID)?;
    let rows = u32::try_from(uint(model, s::table_model::ROWS, 0)?).map_err(|_| Error::Limit)?;
    let columns =
        u32::try_from(uint(model, s::table_model::COLUMNS, 0)?).map_err(|_| Error::Limit)?;
    if rows as u64 * columns as u64 > MAX_CELLS || rows > 100000 || columns > 100000 {
        return Err(Error::Limit);
    }
    let store = bytes(model, s::table_model::STORE)?.ok_or(Error::Corrupt("표 저장소 없음"))?;
    let rh = bytes(store, s::table_store::ROW_HEADERS)?
        .map(|b| reference(b, s::table_row_headers::REFERENCE))
        .transpose()?
        .flatten();
    let default_row_height = effective_default(
        model,
        s::table_model::DEFAULT_ROW_HEIGHT,
        c::DEFAULT_ROW_HEIGHT as f64,
    )?;
    let look = |cell: s::FieldSpec, text: s::FieldSpec| -> Result<CellLook> {
        Ok(CellLook {
            fill: reference(model, cell)?.and_then(|id| cell_fill(g, id)),
            text: reference(model, text)?.and_then(|id| text_look(g, id)),
        })
    };
    let mut table = Table {
        id,
        model_id,
        rows,
        columns,
        name: crate::style::string(model, s::table_model::NAME)
            .ok()
            .flatten()
            .filter(|n| !n.is_empty() && n.len() <= 4096)
            .map(str::to_owned),
        name_shown: uint(model, s::table_model::NAME_SHOWN, 0)? == 1,
        header_rows: u32::try_from(uint(model, s::table_model::HEADER_ROWS, 0)?)
            .unwrap_or(0)
            .min(rows),
        header_columns: u32::try_from(uint(model, s::table_model::HEADER_COLUMNS, 0)?)
            .unwrap_or(0)
            .min(columns),
        looks: [
            look(
                s::table_model::BODY_CELL_STYLE,
                s::table_model::BODY_TEXT_STYLE,
            )?,
            look(
                s::table_model::HEADER_ROW_CELL_STYLE,
                s::table_model::HEADER_ROW_TEXT_STYLE,
            )?,
            look(
                s::table_model::HEADER_COLUMN_CELL_STYLE,
                s::table_model::HEADER_COLUMN_TEXT_STYLE,
            )?,
        ],
        row_heights: sizes(g, rh, rows, default_row_height)?,
        column_widths: sizes(
            g,
            reference(store, s::table_store::COLUMN_HEADERS)?,
            columns,
            effective_default(
                model,
                s::table_model::DEFAULT_COLUMN_WIDTH,
                c::DEFAULT_COLUMN_WIDTH as f64,
            )?,
        )?,
        cells: BTreeMap::new(),
        merges: Vec::new(),
    };
    let mut text_bytes = 0usize;
    let strings = read_strings(
        g,
        reference(store, s::table_store::STRINGS)?,
        false,
        &mut text_bytes,
    )?;
    let rich = read_strings(
        g,
        reference(store, s::table_store::RICH_STRINGS)?,
        true,
        &mut text_bytes,
    )?;
    let controls = read_controls(
        g,
        reference(store, s::table_store::CONTROLS)?,
        &mut text_bytes,
    )?;
    let mut book = StyleBook::default();
    if let Some(list_id) = reference(store, s::table_store::STYLES)?
        && let Ok(data) = object(g, list_id, s::table_list::TYPE_ID)
    {
        for entry in list(data, s::table_list::ENTRIES)?
            .into_iter()
            .take(100_000)
        {
            let Ok(key) = u32::try_from(uint(&entry, s::table_list_entry::KEY, u64::MAX)?) else {
                continue;
            };
            let Some(target) = reference(&entry, s::table_list_entry::STYLE)? else {
                continue;
            };
            if let Some(fill) = cell_fill(g, target) {
                book.fills.insert(key, fill);
            } else if let Some(text) = text_look(g, target) {
                book.texts.insert(key, text);
            }
        }
    }
    let lists = Lists {
        strings: &strings,
        rich: &rich,
        controls: &controls,
        book: &book,
    };
    if let Some(tiles) = bytes(store, s::table_store::TILES)? {
        let tile_size = uint(tiles, s::table_tiles::TILE_SIZE, 256)?;
        if tile_size == 0 || tile_size > 100000 {
            return Err(Error::Limit);
        }
        let mut tile_seen = BTreeSet::new();
        for entry in list(tiles, s::table_tiles::ENTRIES)? {
            let ti = uint(&entry, s::table_tile_ref::INDEX, 0)?;
            if !tile_seen.insert(ti) {
                return Err(Error::Corrupt("중복 표 타일"));
            }
            let target = reference(&entry, s::table_tile_ref::REFERENCE)?
                .ok_or(Error::Corrupt("표 타일 참조"))?;
            for row in list(
                object(g, target, s::table_tile::TYPE_ID)?,
                s::table_tile::ROWS,
            )? {
                let ri = uint(&row, s::table_tile_row::INDEX, u64::MAX)?
                    .checked_add(ti.checked_mul(tile_size).ok_or(Error::Limit)?)
                    .ok_or(Error::Limit)?;
                if ri >= rows as u64 {
                    return Err(Error::Corrupt("표 행 범위"));
                }
                read_row(&row, ri as u32, &mut table, &lists, &mut text_bytes)?
            }
        }
    }
    let mut merge_cells = BTreeSet::new();
    if let Some(mid) = reference(store, s::table_store::MERGES)? {
        for range in list(
            object(g, mid, s::table_merges::TYPE_ID)?,
            s::table_merges::RANGES,
        )? {
            let origin =
                bytes(&range, s::table_merge::ORIGIN)?.ok_or(Error::Corrupt("병합 시작"))?;
            let size = bytes(&range, s::table_merge::SIZE)?.ok_or(Error::Corrupt("병합 크기"))?;
            let (row, column) = range_pair(origin)?;
            let (rows, columns) = range_pair(size)?;
            let merge = Merge {
                row,
                column,
                rows,
                columns,
            };
            if merge.rows == 0
                || merge.columns == 0
                || merge
                    .row
                    .checked_add(merge.rows)
                    .is_none_or(|n| n > table.rows)
                || merge
                    .column
                    .checked_add(merge.columns)
                    .is_none_or(|n| n > table.columns)
            {
                return Err(Error::Corrupt("병합 범위"));
            }
            for row in merge.row..merge.row + merge.rows {
                for col in merge.column..merge.column + merge.columns {
                    if !merge_cells.insert((row, col)) {
                        return Err(Error::Corrupt("병합 겹침"));
                    }
                }
            }
            table.merges.push(merge)
        }
    }
    // Rows without a stored height grow with their text. Estimate that height
    // from the cell text styles (E-0019); stored heights are kept as they are.
    for row in 0..rows {
        if (table.row_heights[row as usize] - default_row_height).abs() > 1e-6 {
            continue;
        }
        let mut need = default_row_height;
        for column in 0..columns {
            let Some(cell) = table.cell(row, column) else {
                continue;
            };
            let text = cell.value.display();
            if text.is_empty() || merge_cells.contains(&(row, column)) {
                continue;
            }
            // Without a known text style the stored default height stands.
            let Some(style) = cell
                .text
                .clone()
                .or_else(|| table.region(row, column).text.clone())
            else {
                continue;
            };
            let room = (table.column_widths[column as usize] - 8.).max(style.size.max(1.));
            let lines: f64 = text
                .split('\n')
                .map(|line| (advance(line, style.size) / room).ceil().max(1.))
                .sum();
            need = need.max(lines * style.size * 1.3 + 8.);
        }
        if need.is_finite() {
            table.row_heights[row as usize] = need;
        }
    }
    Ok(table)
}
fn range_pair(data: &[u8]) -> Result<(u32, u32)> {
    let m = lc_wire::decode(data).map_err(|_| Error::Corrupt("병합 좌표"))?;
    match s::table_range_pair::packed(&m)
        .map_err(|_| Error::Corrupt("병합 좌표 종류"))?
        .as_slice()
    {
        [Value::Fixed32(n)] => Ok((n & c::RANGE_MASK as u32, n >> c::RANGE_SHIFT)),
        _ => Err(Error::Corrupt("병합 좌표 누락")),
    }
}
fn read_strings(
    g: &Graph<'_>,
    id: Option<u64>,
    rich: bool,
    text_bytes: &mut usize,
) -> Result<BTreeMap<u32, String>> {
    let mut out = BTreeMap::new();
    if let Some(id) = id {
        for e in list(
            object(g, id, s::table_list::TYPE_ID)?,
            s::table_list::ENTRIES,
        )? {
            let key = u32::try_from(uint(&e, s::table_list_entry::KEY, u64::MAX)?)
                .map_err(|_| Error::Limit)?;
            let text = if rich {
                if let Some(r) = reference(&e, s::table_list_entry::RICH)? {
                    let b = object(g, r, s::table_rich::TYPE_ID)?;
                    let sid = reference(b, s::table_rich::STORAGE)?
                        .ok_or(Error::Corrupt("표 글 저장소"))?;
                    crate::text::read(g, sid)?.text
                } else {
                    String::new()
                }
            } else {
                std::str::from_utf8(
                    bytes(&e, s::table_list_entry::TEXT)?
                        .ok_or(Error::Corrupt("표 문자열 없음"))?,
                )
                .map_err(|_| Error::Corrupt("표 UTF-8"))?
                .to_owned()
            };
            reserve_text(text.len(), text_bytes)?;
            if out.insert(key, text).is_some() {
                return Err(Error::Corrupt("중복 표 문자열"));
            }
        }
    }
    Ok(out)
}
#[derive(Debug)]
struct Control {
    kind: u64,
    count: u32,
    options: Vec<CellValue>,
}
fn read_controls(
    g: &Graph<'_>,
    id: Option<u64>,
    text_bytes: &mut usize,
) -> Result<BTreeMap<u32, Control>> {
    let mut out = BTreeMap::new();
    if let Some(id) = id {
        for e in list(
            object(g, id, s::table_list::TYPE_ID)?,
            s::table_list::ENTRIES,
        )? {
            let key = u32::try_from(uint(&e, s::table_list_entry::KEY, u64::MAX)?)
                .map_err(|_| Error::Limit)?;
            let c =
                bytes(&e, s::table_list_entry::CONTROL)?.ok_or(Error::Corrupt("표 컨트롤 없음"))?;
            let kind = uint(c, s::table_control::KIND, 0)?;
            let mut options = Vec::new();
            if kind == c::POPUP_KIND {
                let pid = reference(c, s::table_control::POPUP)?
                    .ok_or(Error::Corrupt("팝업 목록 없음"))?;
                for item in list(
                    object(g, pid, s::table_popup::TYPE_ID)?,
                    s::table_popup::ITEMS,
                )? {
                    let tag = uint(&item, s::table_popup_item::KIND, u64::MAX)?;
                    let m =
                        lc_wire::decode(&item).map_err(|_| Error::Corrupt("팝업 선택지 와이어"))?;
                    let allowed = if tag == c::POPUP_BLANK_KIND {
                        vec![s::table_popup_item::KIND.number]
                    } else if tag == c::POPUP_TEXT_KIND {
                        vec![
                            s::table_popup_item::KIND.number,
                            s::table_popup_item::VALUE.number,
                        ]
                    } else {
                        return Err(Error::Unsupported("팝업 선택지 종류"));
                    };
                    if m.fields()
                        .iter()
                        .any(|field| !allowed.contains(&field.number()))
                    {
                        return Err(Error::Unsupported("팝업 선택지 내용"));
                    }
                    let option = if tag == c::POPUP_BLANK_KIND {
                        CellValue::Empty
                    } else {
                        let value = bytes(&item, s::table_popup_item::VALUE)?
                            .ok_or(Error::Corrupt("팝업 글 값 없음"))?;
                        CellValue::Text(
                            std::str::from_utf8(
                                bytes(value, s::table_popup_text::TEXT)?
                                    .ok_or(Error::Corrupt("팝업 글 없음"))?,
                            )
                            .map_err(|_| Error::Corrupt("팝업 UTF-8"))?
                            .to_owned(),
                        )
                    };
                    if let CellValue::Text(t) = &option {
                        reserve_text(t.len(), text_bytes)?
                    }
                    options.push(option);
                }
                if options.is_empty() {
                    return Err(Error::Corrupt("빈 팝업 목록"));
                }
            }
            let count = options.len() as u32;
            if out
                .insert(
                    key,
                    Control {
                        kind,
                        count,
                        options,
                    },
                )
                .is_some()
            {
                return Err(Error::Corrupt("중복 표 컨트롤"));
            }
        }
    }
    Ok(out)
}
fn le32(b: &[u8]) -> Result<u32> {
    Ok(u32::from_le_bytes(
        b.try_into().map_err(|_| Error::Corrupt("셀 길이"))?,
    ))
}
fn double(b: &[u8]) -> Result<f64> {
    let n = f64::from_le_bytes(b.try_into().map_err(|_| Error::Corrupt("셀 숫자 길이"))?);
    if !n.is_finite() {
        return Err(Error::Corrupt("셀 숫자 범위"));
    }
    Ok(n)
}
fn read_row(
    row: &[u8],
    ri: u32,
    table: &mut Table,
    lists: &Lists<'_>,
    text_bytes: &mut usize,
) -> Result<()> {
    let Some(data) = bytes(row, s::table_tile_row::DATA)? else {
        if uint(row, s::table_tile_row::COUNT, 0)? > 0
            || bytes(row, s::table_tile_row::LEGACY_DATA)?.is_some_and(|v| !v.is_empty())
        {
            return Err(Error::Unsupported("셀 저장 버전"));
        }
        return Ok(());
    };
    let offsets =
        bytes(row, s::table_tile_row::OFFSETS)?.ok_or(Error::Corrupt("셀 오프셋 없음"))?;
    if offsets.len() % c::OFFSET_BYTES as usize != 0
        || offsets.len() / c::OFFSET_BYTES as usize > 65536
    {
        return Err(Error::Corrupt("셀 오프셋 길이"));
    }
    let scale = match uint(row, s::table_tile_row::WIDE_OFFSETS, 0)? {
        0 => 1,
        1 => c::WIDE_OFFSET_SCALE as usize,
        _ => return Err(Error::Corrupt("셀 오프셋 배율")),
    };
    let mut starts = Vec::new();
    for (col, b) in offsets.as_chunks::<2>().0.iter().enumerate() {
        let off = u16::from_le_bytes([b[0], b[1]]);
        if off == c::MISSING_OFFSET as u16 {
            continue;
        }
        if col >= table.columns as usize {
            return Err(Error::Corrupt("셀 열 범위"));
        }
        let off = off as usize * scale;
        if off >= data.len() || starts.last().is_some_and(|(_, prev)| *prev >= off) {
            return Err(Error::Corrupt("셀 오프셋 범위"));
        }
        starts.push((col as u32, off));
    }
    if uint(row, s::table_tile_row::COUNT, starts.len() as u64)? != starts.len() as u64 {
        return Err(Error::Corrupt("셀 개수 불일치"));
    }
    for (i, (col, start)) in starts.iter().enumerate() {
        let end = starts.get(i + 1).map_or(data.len(), |(_, o)| *o);
        let cell = decode_cell(&data[*start..end], lists, text_bytes)?;
        if table.cells.insert((ri, *col), cell).is_some() {
            return Err(Error::Corrupt("중복 셀"));
        }
    }
    Ok(())
}
fn reserve_text(len: usize, total: &mut usize) -> Result<()> {
    *total = total.checked_add(len).ok_or(Error::Limit)?;
    if *total > 32 * 1024 * 1024 {
        return Err(Error::Limit);
    }
    Ok(())
}
fn clone_text(text: &str, total: &mut usize) -> Result<String> {
    reserve_text(text.len(), total)?;
    Ok(text.to_owned())
}
fn decode_cell(data: &[u8], lists: &Lists<'_>, text_bytes: &mut usize) -> Result<Cell> {
    let Lists {
        strings,
        rich,
        controls,
        book,
    } = *lists;
    if data.len() < c::HEADER_SIZE as usize || data[0] != c::CELL_VERSION as u8 {
        return Err(Error::Unsupported("셀 저장 버전"));
    }
    let flags = le32(&data[c::FLAGS_OFFSET as usize..c::HEADER_SIZE as usize])?;
    if flags as u64 & !c::KNOWN_FLAGS_MASK != 0 {
        return Err(Error::Unsupported("셀 플래그 배치"));
    }
    if (flags & 7).count_ones() > 1 {
        return Err(Error::Corrupt("중복 셀 숫자"));
    }
    let mut at = c::HEADER_SIZE as usize;
    let mut vals = BTreeMap::new();
    let mut numeric = None;
    for bit in 0..32 {
        if flags & (1u32 << bit) == 0 {
            continue;
        }
        let size = if bit == c::DECIMAL_BIT {
            16
        } else if bit <= c::DATE_BIT {
            8
        } else {
            c::INDEXED_SLOT_BYTES as usize
        };
        let end = at.checked_add(size).ok_or(Error::Limit)?;
        let b = data.get(at..end).ok_or(Error::Corrupt("셀 값 잘림"))?;
        if bit == c::DECIMAL_BIT {
            let lo =
                u64::from_le_bytes(b[..8].try_into().map_err(|_| Error::Corrupt("셀 십진수"))?);
            let hi =
                u64::from_le_bytes(b[8..].try_into().map_err(|_| Error::Corrupt("셀 십진수"))?);
            let exponent = ((hi >> c::DECIMAL_EXPONENT_SHIFT) & c::DECIMAL_EXPONENT_MASK) as i32
                - c::DECIMAL_BIAS as i32;
            let coefficient = (((hi & c::DECIMAL_COEFFICIENT_MASK) as u128) << 64) | lo as u128;
            if hi & c::DECIMAL_COMBINATION_MASK == c::DECIMAL_COMBINATION_MASK {
                return Err(Error::Unsupported("셀 십진수 인코딩"));
            }
            let sign = if hi >> c::DECIMAL_SIGN_SHIFT == 0 {
                ""
            } else {
                "-"
            };
            let n = format!("{sign}{coefficient}e{exponent}")
                .parse::<f64>()
                .map_err(|_| Error::Corrupt("셀 십진수"))?;
            if !n.is_finite() {
                return Err(Error::Corrupt("셀 십진수 범위"));
            }
            numeric = Some(n);
        } else if bit <= c::DATE_BIT {
            numeric = Some(double(b)?);
        } else {
            vals.insert(bit, le32(b)?);
        }
        at = end;
    }
    let mut value = match data[c::TYPE_OFFSET as usize] {
        k if k == c::EMPTY_KIND as u8 => CellValue::Empty,
        k if k == c::NUMBER_KIND as u8 => {
            CellValue::Number(numeric.ok_or(Error::Corrupt("셀 숫자 없음"))?)
        }
        k if k == c::TEXT_KIND as u8 => CellValue::Text(clone_text(
            strings
                .get(
                    vals.get(&c::STRING_BIT)
                        .ok_or(Error::Corrupt("셀 글 색인 없음"))?,
                )
                .ok_or(Error::Corrupt("셀 글 참조 없음"))?,
            text_bytes,
        )?),
        k if k == c::BOOL_KIND as u8 => match numeric {
            Some(0.) => CellValue::Bool(false),
            Some(1.) => CellValue::Bool(true),
            _ => return Err(Error::Corrupt("셀 불리언 범위")),
        },
        k if k == c::RICH_KIND as u8 => CellValue::Text(clone_text(
            rich.get(
                vals.get(&c::RICH_BIT)
                    .ok_or(Error::Corrupt("셀 서식 글 색인"))?,
            )
            .ok_or(Error::Corrupt("셀 서식 글 참조"))?,
            text_bytes,
        )?),
        kind => CellValue::Unsupported { kind },
    };
    if vals.contains_key(&c::FORMULA_BIT) {
        value = CellValue::Formula {
            stored: Box::new(value),
        }
    }
    let control = if let Some(key) = vals.get(&c::CONTROL_BIT) {
        let c = controls.get(key).ok_or(Error::Corrupt("셀 컨트롤 참조"))?;
        match c.kind {
            c::CHECKBOX_KIND => Some(CellControl::Checkbox {
                checked: match value {
                    CellValue::Bool(b) => b,
                    CellValue::Empty => false,
                    _ => return Err(Error::Corrupt("체크박스 값")),
                },
            }),
            c::RATING_KIND => {
                let n = numeric.unwrap_or(0.);
                if !(0. ..=5.).contains(&n) || n.fract() != 0. {
                    return Err(Error::Corrupt("별점 범위"));
                }
                Some(CellControl::Rating { value: n as u8 })
            }
            c::POPUP_KIND => Some(CellControl::Popup {
                option_count: c.count,
                selected: c.options.iter().position(|v| v == &value).map(|v| v as u32),
            }),
            _ => return Err(Error::Unsupported("셀 컨트롤 종류")),
        }
    } else {
        None
    };
    Ok(Cell {
        value,
        control,
        fill: vals
            .get(&c::CELL_STYLE_BIT)
            .and_then(|key| book.fills.get(key))
            .copied(),
        text: vals
            .get(&c::TEXT_STYLE_BIT)
            .and_then(|key| book.texts.get(key))
            .cloned(),
    })
}
