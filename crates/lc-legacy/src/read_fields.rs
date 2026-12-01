//! Observed legacy leaves; opaque syntax remains in TokenIndex.
use crate::{Error, Result, TokenIndex, tags as t};
use lc_model::{
    geometry::Geometry,
    shape::{Color, Gradient, Path, PathCommand, Shape, Stroke},
    style::Style,
    table::{Cell, CellValue, Table},
    text::{Editability, Paragraph, Run, TextStorage},
};
use std::collections::BTreeMap;

pub fn attr(index: &TokenIndex, node: usize, name: &str) -> Result<Option<String>> {
    index.attr(node, name)
}
pub fn number(index: &TokenIndex, node: usize, name: &str) -> Result<Option<f64>> {
    attr(index, node, name)?
        .map(|s| {
            s.parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or(Error::Corrupt("XML 숫자 범위"))
        })
        .transpose()
}
pub fn child(index: &TokenIndex, node: usize, name: &str) -> Option<usize> {
    index.elements[node]
        .children
        .iter()
        .copied()
        .find(|i| index.elements[*i].name == name)
}
pub fn descendants(index: &TokenIndex, node: usize) -> impl Iterator<Item = usize> + '_ {
    let end = index.elements[node].range.end;
    (node + 1..index.elements.len()).take_while(move |i| index.elements[*i].range.start < end)
}
fn extent(index: &TokenIndex, node: usize) -> Result<[f64; 2]> {
    let w = number(index, node, t::ATTR_W)?.ok_or(Error::Corrupt("XML 너비 누락"))?;
    let h = number(index, node, t::ATTR_H)?.ok_or(Error::Corrupt("XML 높이 누락"))?;
    if w < 0. || h < 0. {
        return Err(Error::Corrupt("XML 음수 크기"));
    }
    Ok([w, h])
}
pub fn geometry(index: &TokenIndex, node: usize) -> Result<Option<Geometry>> {
    let Some(g) = child(index, node, t::GEOMETRY) else {
        return Ok(None);
    };
    let Some(p) = child(index, g, t::POSITION) else {
        return Ok(None);
    };
    let Some(s) = child(index, g, t::SIZE) else {
        return Ok(None);
    };
    let size = extent(index, s)?;
    let mut position = [
        number(index, p, t::ATTR_X)?.unwrap_or(0.),
        number(index, p, t::ATTR_Y)?.unwrap_or(0.),
    ];
    // The stored angle turns counter-clockwise in degrees, and the stored
    // position is the corner of the turned outline's upright bounds.
    let angle = number(index, g, t::ATTR_ANGLE)?.unwrap_or(0.);
    if angle != 0. {
        let (sin, cos) = angle.to_radians().sin_cos();
        let bounds = [
            (size[0] * cos).abs() + (size[1] * sin).abs(),
            (size[0] * sin).abs() + (size[1] * cos).abs(),
        ];
        position = [
            position[0] + (bounds[0] - size[0]) / 2.,
            position[1] + (bounds[1] - size[1]) / 2.,
        ];
    }
    Ok(Some(Geometry {
        position,
        size,
        rotation_degrees: -angle,
        flip_x: false,
        flip_y: false,
    }))
}
fn color(index: &TokenIndex, node: usize) -> Result<Option<Color>> {
    let mut rgba = [0., 0., 0., 1.];
    for (i, n) in [t::ATTR_RED, t::ATTR_GREEN, t::ATTR_BLUE, t::ATTR_ALPHA]
        .into_iter()
        .enumerate()
    {
        if let Some(v) = number(index, node, n)? {
            rgba[i] = v;
        } else if i < 3 {
            return Ok(None);
        }
    }
    if rgba.iter().any(|v| !(0. ..=1.).contains(v)) {
        return Err(Error::Corrupt("XML 색 범위"));
    }
    Ok(Some(Color(rgba)))
}
pub struct Fields<'a> {
    pub index: &'a TokenIndex,
    ids: BTreeMap<String, usize>,
    /// Styles that other styles name as their parent.
    idents: BTreeMap<String, usize>,
}
impl<'a> Fields<'a> {
    pub fn new(index: &'a TokenIndex) -> Result<Self> {
        let (mut ids, mut idents) = (BTreeMap::new(), BTreeMap::new());
        for i in 0..index.elements.len() {
            if let Some(id) = attr(index, i, t::ATTR_ID)? {
                ids.entry(id).or_insert(i);
            }
            if let Some(name) = attr(index, i, t::ATTR_IDENT)? {
                idents.entry(name).or_insert(i);
            }
        }
        Ok(Self { index, ids, idents })
    }
    /// Finds a property on the style or on the nearest named parent that has it.
    /// A property stored as an empty element ends the search: it clears the
    /// parent's value instead of inheriting it.
    fn inherited(&self, mut style: usize, tag: &str) -> Result<Option<usize>> {
        for _ in 0..16 {
            if let Some(found) = self
                .properties(style)
                .and_then(|map| child(self.index, map, tag))
            {
                return Ok(Some(found));
            }
            let Some(parent) = attr(self.index, style, t::ATTR_PARENT_IDENT)?
                .and_then(|name| self.idents.get(&name).copied())
                .filter(|parent| *parent != style)
            else {
                break;
            };
            style = parent;
        }
        Ok(None)
    }
    /// A straight blend with at least two stops. The stored angle is in radians.
    fn gradient(&self, node: usize) -> Result<Option<Gradient>> {
        let index = self.index;
        if attr(index, node, t::ATTR_GRADIENT_TYPE)?.as_deref() != Some("linear") {
            return Ok(None);
        }
        let Some(list) = child(index, node, t::GRADIENT_STOPS) else {
            return Ok(None);
        };
        let mut stops = Vec::new();
        for stop in index.elements[list].children.iter().copied() {
            if index.elements[stop].name != t::GRADIENT_STOP {
                continue;
            }
            let (Some(at), Some(c)) = (
                number(index, stop, t::ATTR_GRADIENT_FRACTION)?,
                child(index, stop, t::COLOR)
                    .map(|c| color(index, c))
                    .transpose()?
                    .flatten(),
            ) else {
                return Ok(None);
            };
            if !(0. ..=1.).contains(&at) || stops.len() >= 64 {
                return Ok(None);
            }
            stops.push((at, c));
        }
        if stops.len() < 2 {
            return Ok(None);
        }
        let angle = number(index, node, t::ATTR_GRADIENT_ANGLE)?.unwrap_or(0.);
        Ok(Some(Gradient {
            angle_degrees: angle.to_degrees(),
            stops,
        }))
    }
    /// A stroke whose pattern is marked empty draws no line.
    fn empty_pattern(&self, stroke: usize) -> Result<bool> {
        match child(self.index, stroke, t::PATTERN) {
            Some(p) => Ok(attr(self.index, p, t::ATTR_PATTERN_TYPE)?.as_deref() == Some("empty")),
            None => Ok(false),
        }
    }
    fn inherited_number(&self, style: usize, tag: &str) -> Result<Option<f64>> {
        match self
            .inherited(style, tag)?
            .and_then(|p| child(self.index, p, t::NUMBER))
        {
            Some(n) => number(self.index, n, t::ATTR_NUMBER),
            None => Ok(None),
        }
    }
    fn properties(&self, node: usize) -> Option<usize> {
        child(self.index, node, t::PROPERTY_MAP)
    }
    fn referenced(&self, node: usize, name: &str) -> Result<Option<usize>> {
        let Some(reference) = child(self.index, node, name) else {
            return Ok(None);
        };
        Ok(attr(self.index, reference, t::ATTR_IDREF)?.and_then(|id| self.ids.get(&id).copied()))
    }
    pub fn shape(&self, node: usize) -> Result<Option<Shape>> {
        let index = self.index;
        let Some(path) = child(index, node, t::PATH) else {
            return Ok(None);
        };
        let mut natural_size = child(index, node, t::GEOMETRY)
            .and_then(|g| child(index, g, t::NATURAL_SIZE))
            .map(|s| extent(index, s))
            .transpose()?
            .or(geometry(index, node)?.map(|g| g.size))
            .unwrap_or([0., 0.]);
        let path = if let Some(scalar) = child(index, path, t::SCALAR_PATH) {
            // Only the rounded rectangle (kind 0, scalar = corner radius) is known.
            if attr(index, scalar, t::ATTR_SCALAR_KIND)?.as_deref() != Some("0") {
                return Ok(None);
            }
            let Some(radius) = number(index, scalar, t::ATTR_SCALAR)? else {
                return Ok(None);
            };
            if radius < 0. {
                return Err(Error::Corrupt("XML 모서리 반지름"));
            }
            if let Some(size) = child(index, scalar, t::SIZE) {
                natural_size = extent(index, size)?;
            }
            Path::RoundedRect { radius }
        } else {
            let Some(bezier) =
                child(index, path, t::BEZIER).or_else(|| child(index, path, t::CURVE))
            else {
                return Ok(None);
            };
            let curve = if index.elements[bezier].name == t::CURVE {
                Some(bezier)
            } else {
                child(index, bezier, t::CURVE)
            };
            let Some(curve) = curve else { return Ok(None) };
            let Some(path) = attr(index, curve, t::ATTR_CURVE)? else {
                return Ok(None);
            };
            Path::Bezier(parse_path(&path)?)
        };
        let (mut fill, mut stroke, mut gradient) = (None, None, None);
        if let Some(style) = child(index, node, t::STYLE)
            && let Some(style) = self.referenced(style, t::GRAPHIC_STYLE_REF)?
        {
            let filling = self.inherited(style, t::FILL)?;
            if let Some(f) = filling.and_then(|f| child(index, f, t::COLOR)) {
                fill = color(index, f)?;
            }
            if let Some(g) = filling.and_then(|f| child(index, f, t::ANGLE_GRADIENT)) {
                gradient = self.gradient(g)?;
            }
            if let Some(s) = self
                .inherited(style, t::STROKE)?
                .and_then(|s| child(index, s, t::STROKE))
                && !self.empty_pattern(s)?
                && let Some(c) = child(index, s, t::COLOR)
                    .map(|c| color(index, c))
                    .transpose()?
                    .flatten()
            {
                let width = number(index, s, t::ATTR_WIDTH)?.unwrap_or(1.);
                if width < 0. {
                    return Err(Error::Corrupt("XML 음수 선 두께"));
                }
                stroke = Some(Stroke { color: c, width });
            }
        }
        // Only the middle placement has been observed; anything else stays at the top.
        let layout = child(index, node, t::TEXT)
            .map(|text| attr(index, text, t::ATTR_LAYOUT_STYLE))
            .transpose()?
            .flatten()
            .and_then(|id| self.ids.get(&id).copied());
        let vertical = match layout {
            Some(layout) => {
                u8::from(self.inherited_number(layout, t::VERTICAL_ALIGNMENT)? == Some(1.))
            }
            None => 0,
        };
        Ok(Some(Shape {
            path,
            natural_size,
            fill,
            stroke,
            vertical,
            nowrap: attr(index, node, t::ATTR_AUTOSIZE_H)?.as_deref() == Some("true"),
            gradient,
        }))
    }
    fn text_style(&self, node: usize) -> Result<Style> {
        match attr(self.index, node, t::ATTR_STYLE)?.and_then(|id| self.ids.get(&id).copied()) {
            Some(source) => self.paragraph_style(source),
            None => Ok(Style::default()),
        }
    }
    /// The text look of one paragraph style, with its named parents applied.
    fn paragraph_style(&self, source: usize) -> Result<Style> {
        let mut style = Style::default();
        for tag in [t::FONT_SIZE, t::BOLD, t::ITALIC] {
            if let Some(v) = self.inherited_number(source, tag)? {
                if tag == t::FONT_SIZE {
                    if !(0. ..=10000.).contains(&v) {
                        return Err(Error::Corrupt("XML 글꼴 크기"));
                    }
                    style.size = v;
                } else if v == 0. || v == 1. {
                    if tag == t::BOLD {
                        style.bold = v == 1.;
                    } else {
                        style.italic = v == 1.;
                    }
                }
            }
        }
        // Centre is the only value seen to move the text; others keep the start edge.
        if self.inherited_number(source, t::ALIGNMENT)? == Some(2.) {
            style.alignment = lc_model::style::Alignment::Center;
        }
        if let Some(p) = self
            .inherited(source, t::FONT_NAME)?
            .and_then(|p| child(self.index, p, t::STRING))
        {
            style.font = attr(self.index, p, t::ATTR_STRING)?;
            if style.font.as_ref().is_some_and(|font| font.len() > 4096) {
                return Err(Error::Limit);
            }
        }
        if let Some(p) = self
            .inherited(source, t::FONT_COLOR)?
            .and_then(|p| child(self.index, p, t::COLOR))
            && let Some(c) = color(self.index, p)?
        {
            style.color = c;
        }
        Ok(style)
    }
    /// A style stored directly under a property, or the one its reference names.
    fn nested(&self, property: usize, direct: &str, reference: &str) -> Result<Option<usize>> {
        if let Some(found) = child(self.index, property, direct) {
            return Ok(Some(found));
        }
        match child(self.index, property, reference) {
            Some(r) => {
                Ok(attr(self.index, r, t::ATTR_IDREF)?.and_then(|id| self.ids.get(&id).copied()))
            }
            None => Ok(None),
        }
    }
    /// Text look of a table cell: its paragraph style and vertical placement.
    fn cell_look(&self, cell: usize) -> Result<Option<Style>> {
        let Some(style) =
            attr(self.index, cell, t::ATTR_CELL_STYLE)?.and_then(|id| self.ids.get(&id).copied())
        else {
            return Ok(None);
        };
        let Some(layout) = (match self.inherited(style, t::CELL_LAYOUT_PROPERTY)? {
            Some(p) => self.nested(p, t::LAYOUT_STYLE, t::LAYOUT_STYLE_REF)?,
            None => None,
        }) else {
            return Ok(None);
        };
        let mut look = match self.inherited(layout, t::LAYOUT_PARAGRAPH_PROPERTY)? {
            Some(p) => match self.nested(p, t::PARAGRAPH_STYLE, t::PARAGRAPH_STYLE_REF)? {
                Some(paragraph) => self.paragraph_style(paragraph)?,
                None => Style::default(),
            },
            None => Style::default(),
        };
        look.vertical = u8::from(self.inherited_number(layout, t::VERTICAL_ALIGNMENT)? == Some(1.));
        Ok(Some(look))
    }
    /// Reads a table and then the text look of each of its cells.
    pub fn table(&self, node: usize, id: u64) -> Result<Option<Table>> {
        let index = self.index;
        let Some(mut table) = table(index, node, id)? else {
            return Ok(None);
        };
        let data = child(index, node, t::TABLE_MODEL)
            .and_then(|m| child(index, m, t::GRID))
            .and_then(|g| child(index, g, t::DATASOURCE));
        if let Some(data) = data {
            let mut address = 0u32;
            for (n, &i) in index.elements[data].children.iter().enumerate() {
                let delta = integer(index, i, t::ATTR_CELL_DELTA)?.unwrap_or(u32::from(n > 0));
                address = address.checked_add(delta).ok_or(Error::Limit)?;
                if let Some(cell) = table.cells.get_mut(&(address / 256, address % 256)) {
                    // The look is decoration; an unreadable one leaves the default.
                    cell.text = self.cell_look(i).ok().flatten();
                }
            }
        }
        Ok(Some(table))
    }
    /// The label a numbered list style puts before a paragraph's text.
    fn label_format(&self, paragraph: usize) -> Result<Option<String>> {
        let index = self.index;
        let Some(style) =
            attr(index, paragraph, t::ATTR_STYLE)?.and_then(|id| self.ids.get(&id).copied())
        else {
            return Ok(None);
        };
        let Some(property) = self.inherited(style, t::LIST_STYLE_PROPERTY)? else {
            return Ok(None);
        };
        let list = match child(index, property, t::LIST_STYLE) {
            Some(list) => Some(list),
            None => match child(index, property, t::LIST_STYLE_REF) {
                Some(reference) => {
                    attr(index, reference, t::ATTR_IDREF)?.and_then(|id| self.ids.get(&id).copied())
                }
                None => None,
            },
        };
        let Some(list) = list else { return Ok(None) };
        let Some(first) = self
            .inherited(list, t::LIST_LABEL_TYPES)?
            .and_then(|types| child(index, types, t::VALUE_ARRAY))
            .and_then(|array| index.elements[array].children.first().copied())
        else {
            return Ok(None);
        };
        let info = if index.elements[first].name == t::LABEL_TYPEINFO_REF {
            attr(index, first, t::ATTR_IDREF)?.and_then(|id| self.ids.get(&id).copied())
        } else {
            Some(first)
        };
        let Some(label) = info
            .filter(|info| index.elements[*info].name == t::LABEL_TYPEINFO)
            .and_then(|info| child(index, info, t::TEXT_LABEL))
        else {
            return Ok(None);
        };
        if attr(index, label, t::ATTR_LABEL_TYPE)?.as_deref() != Some("decimal") {
            return Ok(None);
        }
        Ok(attr(index, label, t::ATTR_LABEL_FORMAT)?
            .filter(|format| format.len() <= 32 && format.contains("%L")))
    }
    /// One entry per paragraph of the storage, in the order `storage` reads them.
    pub fn list_labels(&self, node: usize) -> Result<Vec<Option<String>>> {
        let index = self.index;
        let mut labels = Vec::new();
        let mut number = 0u32;
        for p in descendants(index, node).filter(|i| index.elements[*i].name == t::PARAGRAPH) {
            if attr(index, p, t::ATTR_RESTART_LIST)?.as_deref() == Some("true") {
                number = 0;
            }
            let format = if content(index, p)?.is_empty() {
                None
            } else {
                self.label_format(p)?
            };
            labels.push(format.map(|format| {
                number = number.saturating_add(1);
                format.replace("%L", &number.to_string())
            }));
        }
        Ok(labels)
    }
    pub fn storage(&self, node: usize, id: u64) -> Result<TextStorage> {
        let index = self.index;
        let ps: Vec<_> = descendants(index, node)
            .filter(|i| index.elements[*i].name == t::PARAGRAPH)
            .collect();
        let paragraph_bytes = ps.iter().fold(0usize, |size, p| {
            size.saturating_add(index.elements[*p].content_range.len())
        });
        if paragraph_bytes > crate::tokens::MAX_XML_BYTES {
            return Err(Error::Limit);
        }
        let mut text = String::new();
        let mut paragraphs = Vec::new();
        let mut font_bytes = 0usize;
        if ps.is_empty() {
            text = content(index, node)?;
            let end = text.len();
            let style = Style::default();
            paragraphs.push(Paragraph {
                start: 0,
                end,
                style: style.clone(),
                runs: vec![Run {
                    start: 0,
                    end,
                    style,
                }],
            });
        } else {
            for (n, p) in ps.iter().enumerate() {
                let part = content(index, *p)?;
                if text.len().saturating_add(part.len()).saturating_add(1)
                    > crate::tokens::MAX_XML_BYTES
                {
                    return Err(Error::Limit);
                }
                if n > 0 {
                    text.push('\n');
                }
                let start = text.len();
                text.push_str(&part);
                let end = text.len();
                let style = self.text_style(*p)?;
                font_bytes = font_bytes.saturating_add(
                    style
                        .font
                        .as_ref()
                        .map_or(0, |font| font.len().saturating_mul(2)),
                );
                if font_bytes.saturating_add(text.len()) > crate::tokens::MAX_XML_BYTES {
                    return Err(Error::Limit);
                }
                paragraphs.push(Paragraph {
                    start,
                    end,
                    style: style.clone(),
                    runs: vec![Run { start, end, style }],
                });
            }
        }
        let editability = if child(index, node, t::TEXT_BODY).is_some_and(|body| {
            let bytes = &index.bytes[index.elements[body].content_range.clone()];
            !bytes.windows(4).any(|b| b == b"<!--")
                && !bytes.windows(2).any(|b| b == b"<?")
                && child(index, body, t::PARAGRAPH).is_some()
                && descendants(index, body).all(|i| {
                    [t::PARAGRAPH, t::LINE_BREAK, t::TAB].contains(&index.elements[i].name.as_str())
                })
        }) {
            if paragraphs
                .iter()
                .skip(1)
                .any(|p| p.style != paragraphs[0].style)
            {
                Editability::Collapsible
            } else {
                Editability::SingleRun
            }
        } else {
            Editability::LockedContent
        };
        Ok(TextStorage {
            id,
            utf16_len: text.encode_utf16().count(),
            text,
            paragraphs,
            attributes: Vec::new(),
            editability,
        })
    }
}
/// XML character content plus only observed explicit line/tab delimiters.
fn content(index: &TokenIndex, node: usize) -> Result<String> {
    let range = &index.elements[node].content_range;
    let start = index
        .text_nodes
        .partition_point(|t| t.range.start < range.start);
    let mut pieces = Vec::new();
    for text in index.text_nodes[start..]
        .iter()
        .take_while(|t| t.range.end <= range.end)
    {
        let bytes = &index.bytes[text.range.clone()];
        pieces.push((
            text.range.start,
            if text.cdata {
                std::str::from_utf8(bytes)
                    .map_err(|_| Error::Corrupt("XML 글 UTF-8"))?
                    .replace("\r\n", "\n")
                    .replace('\r', "\n")
            } else {
                crate::tokens::decode_text(bytes)?
            },
        ));
    }
    for i in descendants(index, node) {
        let e = &index.elements[i];
        if e.name == t::LINE_BREAK {
            // A break that closes its paragraph only ends that paragraph; the
            // paragraph boundary already separates it from the next one.
            let closes = e.parent.is_some_and(|p| {
                index.elements[p].name == t::PARAGRAPH
                    && index.elements[p].content_range.end == e.range.end
            });
            if !closes {
                pieces.push((e.range.start, "\n".into()));
            }
        } else if e.name == t::TAB {
            pieces.push((e.range.start, "\t".into()));
        }
    }
    pieces.sort_by_key(|p| p.0);
    Ok(pieces.into_iter().map(|p| p.1).collect())
}
fn integer(index: &TokenIndex, node: usize, name: &str) -> Result<Option<u32>> {
    attr(index, node, name)?
        .map(|s| {
            s.parse::<u32>()
                .map_err(|_| Error::Corrupt("XML 정수 범위"))
        })
        .transpose()
}
pub fn table(index: &TokenIndex, node: usize, id: u64) -> Result<Option<Table>> {
    let model = child(index, node, t::TABLE_MODEL);
    let Some(grid) = model.and_then(|m| child(index, m, t::GRID)) else {
        return Ok(None);
    };
    let rows = integer(index, grid, t::ATTR_ROWS)?.ok_or(Error::Corrupt("XML 행 수 누락"))?;
    let columns = integer(index, grid, t::ATTR_COLUMNS)?.ok_or(Error::Corrupt("XML 열 수 누락"))?;
    if rows as u64 * columns as u64 > 1_000_000 || rows > 1_000_000 || columns > 1_000_000 {
        return Err(Error::Limit);
    }
    let mut dimensions = Vec::new();
    for (parent, leaf, attribute, count) in [
        (t::ROWS, t::GRID_ROW, t::ATTR_HEIGHT, rows),
        (t::COLUMNS, t::GRID_COLUMN, t::ATTR_WIDTH, columns),
    ] {
        let mut out = Vec::new();
        if let Some(p) = child(index, grid, parent) {
            for &i in &index.elements[p].children {
                if index.elements[i].name == leaf {
                    let v =
                        number(index, i, attribute)?.ok_or(Error::Corrupt("XML 표 치수 누락"))?;
                    if !(0. ..=1_000_000.).contains(&v) {
                        return Err(Error::Corrupt("XML 표 치수 범위"));
                    }
                    out.push(v);
                }
            }
        }
        if out.len() != count as usize {
            return Err(Error::Corrupt("XML 표 치수 개수"));
        }
        dimensions.push(out);
    }
    let mut cells = BTreeMap::new();
    let mut address = 0u32;
    if let Some(data) = child(index, grid, t::DATASOURCE) {
        for (n, &i) in index.elements[data].children.iter().enumerate() {
            let delta = integer(index, i, t::ATTR_CELL_DELTA)?.unwrap_or(u32::from(n > 0));
            address = address.checked_add(delta).ok_or(Error::Limit)?;
            let (row, column) = (address / 256, address % 256);
            if row >= rows || column >= columns {
                return Err(Error::Corrupt("XML 셀 좌표 범위"));
            }
            let value = if index.elements[i].name == t::TEXT_CELL {
                if let Some(c) = child(index, i, t::CELL_TEXT) {
                    CellValue::Text(attr(index, c, t::ATTR_CELL_TEXT)?.unwrap_or_default())
                } else {
                    CellValue::Unsupported { kind: 0 }
                }
            } else if index.elements[i].name == t::EMPTY_CELL {
                CellValue::Empty
            } else {
                CellValue::Unsupported { kind: 0 }
            };
            if cells
                .insert(
                    (row, column),
                    Cell {
                        value,
                        control: None,
                        fill: None,
                        text: None,
                    },
                )
                .is_some()
            {
                return Err(Error::Corrupt("XML 중복 셀 좌표"));
            }
        }
    }
    Ok(Some(Table {
        id,
        model_id: grid as u64 + 1,
        rows,
        columns,
        row_heights: dimensions.remove(0),
        column_widths: dimensions.remove(0),
        cells,
        merges: Vec::new(),
        name: model
            .map(|m| attr(index, m, t::ATTR_TABLE_NAME))
            .transpose()?
            .flatten()
            .filter(|name| name.len() <= 4096),
        name_shown: match model {
            Some(m) => attr(index, m, t::ATTR_TABLE_NAME_VISIBLE)?.as_deref() == Some("true"),
            None => false,
        },
        header_rows: 0,
        header_columns: 0,
        looks: Default::default(),
    }))
}

/// Bounded subset of SVG's path grammar, observed as XML numeric geometry.
pub fn parse_path(input: &str) -> Result<Vec<PathCommand>> {
    let b = input.as_bytes();
    let mut p = 0;
    let mut tokens = Vec::new();
    while p < b.len() {
        if tokens.len() >= 1_000_000 {
            return Err(Error::Limit);
        }
        if b[p].is_ascii_whitespace() || b[p] == b',' {
            p += 1;
            continue;
        }
        if b"MLCQZmlcqz".contains(&b[p]) {
            tokens.push(Ok(b[p]));
            p += 1;
            continue;
        }
        if b"HVSTA hvsta".contains(&b[p]) && b[p].is_ascii_alphabetic() {
            return Err(Error::Unsupported("XML 경로 명령"));
        }
        let start = p;
        if matches!(b[p], b'+' | b'-') {
            p += 1;
        }
        let mut digits = 0;
        while p < b.len() && b[p].is_ascii_digit() {
            p += 1;
            digits += 1;
        }
        if b.get(p) == Some(&b'.') {
            p += 1;
            while p < b.len() && b[p].is_ascii_digit() {
                p += 1;
                digits += 1;
            }
        }
        if digits == 0 {
            return Err(Error::Corrupt("XML 경로 숫자"));
        }
        if b.get(p).is_some_and(|c| matches!(c, b'e' | b'E')) {
            p += 1;
            if b.get(p).is_some_and(|c| matches!(c, b'+' | b'-')) {
                p += 1;
            }
            let exponent = p;
            while p < b.len() && b[p].is_ascii_digit() {
                p += 1;
            }
            if p == exponent {
                return Err(Error::Corrupt("XML 경로 지수"));
            }
        }
        let v = input[start..p]
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or(Error::Corrupt("XML 경로 숫자 범위"))?;
        tokens.push(Err(v));
        if tokens.len() > 1_000_000 {
            return Err(Error::Limit);
        }
    }
    let mut out = Vec::new();
    let mut i = 0;
    let mut cmd = 0u8;
    let mut position = [0., 0.];
    let mut origin = [0., 0.];
    while i < tokens.len() {
        if out.len() >= 131_072 {
            return Err(Error::Limit);
        }
        if let Ok(c) = tokens[i] {
            cmd = c;
            i += 1;
            if matches!(c, b'Z' | b'z') {
                if out.is_empty() {
                    return Err(Error::Corrupt("XML 경로 시작"));
                }
                out.push(PathCommand::Close);
                position = origin;
                continue;
            }
        }
        let count = match cmd.to_ascii_uppercase() {
            b'M' | b'L' => 2,
            b'Q' => 4,
            b'C' => 6,
            _ => return Err(Error::Unsupported("XML 경로 명령")),
        };
        // Every supported command has at most three coordinate pairs. Keep
        // those on the stack instead of allocating two vectors per segment.
        let mut values = [0.; 6];
        for value in &mut values[..count] {
            let Some(Err(v)) = tokens.get(i) else {
                return Err(Error::Corrupt("XML 경로 인수"));
            };
            *value = *v;
            i += 1;
        }
        let mut points = [[0.; 2]; 3];
        let ps = &mut points[..count / 2];
        for (point, value) in ps.iter_mut().zip(values[..count].as_chunks::<2>().0) {
            *point = [
                value[0]
                    + if cmd.is_ascii_lowercase() {
                        position[0]
                    } else {
                        0.
                    },
                value[1]
                    + if cmd.is_ascii_lowercase() {
                        position[1]
                    } else {
                        0.
                    },
            ];
        }
        if ps.iter().flatten().any(|v| !v.is_finite()) {
            return Err(Error::Corrupt("XML 경로 좌표 범위"));
        }
        let command = match cmd.to_ascii_uppercase() {
            b'M' => {
                origin = ps[0];
                PathCommand::Move(ps[0])
            }
            b'L' => PathCommand::Line(ps[0]),
            b'Q' => PathCommand::Quad(ps[0], ps[1]),
            _ => PathCommand::Cubic(ps[0], ps[1], ps[2]),
        };
        if out.is_empty() && !matches!(command, PathCommand::Move(_)) {
            return Err(Error::Corrupt("XML 경로 시작"));
        }
        position = *ps.last().ok_or(Error::Corrupt("XML 경로 점"))?;
        out.push(command);
        if cmd == b'M' {
            cmd = b'L';
        } else if cmd == b'm' {
            cmd = b'l';
        }
    }
    if out.is_empty() {
        return Err(Error::Corrupt("XML 빈 경로"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn path_coordinate_pairs_keep_relative_origins_and_implicit_lines() {
        let actual = parse_path("M1 2 3 4 l5 6 q1 2 3 4 c1 2 3 4 5 6 z m2 3 L20 30");
        assert_eq!(
            actual.ok(),
            Some(vec![
                PathCommand::Move([1., 2.]),
                PathCommand::Line([3., 4.]),
                PathCommand::Line([8., 10.]),
                PathCommand::Quad([9., 12.], [11., 14.]),
                PathCommand::Cubic([12., 16.], [14., 18.], [16., 20.]),
                PathCommand::Close,
                PathCommand::Move([3., 5.]),
                PathCommand::Line([20., 30.]),
            ])
        );
    }
    #[test]
    fn path_subsets_reject_malformed_without_panics() {
        assert!(parse_path("M-1.5 2e1 l3 -2 q1 2 3 4 c1 2 3 4 5 6 z").is_ok());
        for bad in [
            "",
            "Z",
            "L0 0",
            "0 0",
            "M0",
            "M0 1 C2",
            "MNaN 0",
            "M1e999 0",
            "M1e308 0 l1e308 0",
            "M1e 0",
            "M0 0z 3 4",
        ] {
            assert!(parse_path(bad).is_err(), "{bad}");
        }
        assert!(matches!(parse_path("M0 0 H2"), Err(Error::Unsupported(_))));
    }
    #[test]
    fn repeated_close_commands_stop_at_the_render_limit() {
        let accepted = format!("M0 0{}", "Z".repeat(131_071));
        assert_eq!(parse_path(&accepted).map(|p| p.len()).ok(), Some(131_072));
        let too_many = format!("{accepted}Z");
        assert!(matches!(parse_path(&too_many), Err(Error::Limit)));
    }
    #[test]
    fn nested_text_cannot_multiply_the_model_without_bounds() {
        let payload = "x".repeat(1024 * 1024);
        let storages = format!(
            "<r>{}{payload}{}</r>",
            "<sf:text-storage>".repeat(100),
            "</sf:text-storage>".repeat(100)
        );
        let index = TokenIndex::parse(storages.into_bytes());
        assert!(matches!(
            index.and_then(crate::read::from_index),
            Err(Error::Limit)
        ));
        let paragraphs = format!(
            "<sf:text-storage>{}{payload}{}</sf:text-storage>",
            "<sf:p>".repeat(40),
            "</sf:p>".repeat(40)
        );
        let result = TokenIndex::parse(paragraphs.into_bytes())
            .and_then(|index| Fields::new(&index)?.storage(index.root, 1));
        assert!(matches!(result, Err(Error::Limit)));
    }
    #[test]
    fn referenced_font_names_have_a_small_allocation_limit() {
        let xml = format!(
            r#"<r><sf:paragraphstyle sfa:ID="p"><sf:property-map><sf:fontName><sf:string sfa:string="{}"/></sf:fontName></sf:property-map></sf:paragraphstyle><sf:text-storage><sf:p sf:style="p">x</sf:p></sf:text-storage></r>"#,
            "x".repeat(4097)
        );
        let result = TokenIndex::parse(xml.into_bytes()).and_then(crate::read::from_index);
        assert!(matches!(result, Err(Error::Limit)));
        let xml = format!(
            r#"<r><sf:paragraphstyle sfa:ID="p"><sf:property-map><sf:fontName><sf:string sfa:string="{}"/></sf:fontName></sf:property-map></sf:paragraphstyle><sf:text-storage>{}</sf:text-storage></r>"#,
            "x".repeat(4096),
            "<sf:p sf:style=\"p\">x</sf:p>".repeat(4097)
        );
        let result = TokenIndex::parse(xml.into_bytes()).and_then(crate::read::from_index);
        assert!(matches!(result, Err(Error::Limit)));
    }
}
