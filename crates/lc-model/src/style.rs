//! Minimal inherited character/paragraph styling; originals remain in the graph.
use crate::{
    geometry::{bytes, number},
    graph::Graph,
    shape::Color,
};
use lc_container::{Error, Result};
use lc_schema as s;
use std::collections::BTreeSet;
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub font: Option<String>,
    pub size: f64,
    pub color: Color,
    pub bold: bool,
    pub italic: bool,
    pub alignment: Alignment,
    /// Vertical placement inside a table cell: 0 top, 1 middle, 2 bottom.
    pub vertical: u8,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Alignment {
    #[default]
    Left,
    Right,
    Center,
    Justify,
    Natural,
}
impl Alignment {
    pub fn css(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Center => "center",
            Self::Justify => "justify",
            Self::Natural => "start",
        }
    }
}
impl Default for Style {
    fn default() -> Self {
        Self {
            font: None,
            size: 12.,
            color: Color([0., 0., 0., 1.]),
            bold: false,
            italic: false,
            alignment: Alignment::Left,
            vertical: 0,
        }
    }
}
/// Longest accepted font name in bytes.
pub const MAX_FONT_NAME: usize = 4096;
pub(crate) fn string(data: &[u8], field: s::FieldSpec) -> Result<Option<&str>> {
    bytes(data, field)?
        .map(|b| std::str::from_utf8(b).map_err(|_| Error::Corrupt("글 UTF-8")))
        .transpose()
}
fn properties(data: &[u8], style: &mut Style) -> Result<()> {
    if let Some(font) = string(data, s::text_properties::FONT)? {
        // Same cap as the legacy reader; the name is copied into every run.
        if font.len() > MAX_FONT_NAME {
            return Err(Error::Limit);
        }
        style.font = Some(font.to_owned());
    }
    let size = number(data, s::text_properties::SIZE, style.size)?;
    if !(0. ..=10000.).contains(&size) {
        return Err(Error::Corrupt("글꼴 크기"));
    }
    style.size = size;
    for (field, target) in [
        (s::text_properties::BOLD, &mut style.bold),
        (s::text_properties::ITALIC, &mut style.italic),
    ] {
        *target = match number(data, field, f64::from(*target))? {
            0. => false,
            1. => true,
            _ => return Err(Error::Corrupt("글 서식 불리언")),
        };
    }
    if let Some(color) = bytes(data, s::text_properties::COLOR)? {
        let rgba = [
            number(color, s::paint_color::RED, 0.)?,
            number(color, s::paint_color::GREEN, 0.)?,
            number(color, s::paint_color::BLUE, 0.)?,
            number(color, s::paint_color::ALPHA, 1.)?,
        ];
        if number(color, s::paint_color::MODEL, 1.)? != 1.
            || rgba.iter().any(|v| !(0. ..=1.).contains(v))
        {
            return Err(Error::Unsupported("글 색상 모델"));
        }
        style.color = Color(rgba);
    }
    Ok(())
}
pub(crate) fn apply(graph: &Graph<'_>, id: u64, style: &mut Style) -> Result<()> {
    let mut chain = Vec::new();
    let mut seen = BTreeSet::new();
    let mut next = Some(id);
    while let Some(id) = next {
        if chain.len() >= 64 || !seen.insert(id) {
            return Err(Error::Corrupt("글 서식 순환"));
        }
        let (tid, body) = crate::text::body(graph, id)?;
        if ![
            s::text_character_style::TYPE_ID,
            s::text_paragraph_style::TYPE_ID,
        ]
        .contains(&tid)
        {
            return Err(Error::Corrupt("글 서식 형식"));
        }
        let base = bytes(body, s::text_character_style::BASE)?;
        next = base
            .map(|b| crate::text::reference(b, s::text_style_base::PARENT))
            .transpose()?
            .flatten();
        chain.push((tid, body));
    }
    for (tid, body) in chain.into_iter().rev() {
        if let Some(p) = bytes(body, s::text_character_style::PROPERTIES)? {
            properties(p, style)?;
        }
        if tid == s::text_paragraph_style::TYPE_ID
            && let Some(p) = bytes(body, s::text_paragraph_style::PROPERTIES)?
        {
            // A style without its own alignment keeps the inherited one.
            style.alignment = match number(p, s::text_paragraph_properties::ALIGNMENT, -1.)? {
                -1. => style.alignment,
                0. => Alignment::Left,
                1. => Alignment::Right,
                2. => Alignment::Center,
                3. => Alignment::Justify,
                4. => Alignment::Natural,
                _ => return Err(Error::Unsupported("문단 정렬")),
            };
        }
    }
    Ok(())
}

/// Static fallback only: untrusted document names never become CSS.
pub fn font_stack(name: Option<&str>) -> &'static str {
    s::fonts::fallback(name)
}
