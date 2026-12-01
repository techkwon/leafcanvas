//! Evaluable paths and minimal solid paint, backed by E-0005.
use crate::{
    geometry::{bytes, number, point, size},
    graph::Graph,
};
use lc_container::{Error, Result};
use lc_schema::{self as s, FieldSpec};
use lc_wire::Value;
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color(pub [f64; 4]);
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    pub color: Color,
    pub width: f64,
}
#[derive(Debug, Clone, PartialEq)]
pub enum PathCommand {
    Move([f64; 2]),
    Line([f64; 2]),
    Quad([f64; 2], [f64; 2]),
    Cubic([f64; 2], [f64; 2], [f64; 2]),
    Close,
}
#[derive(Debug, Clone, PartialEq)]
pub enum Path {
    Bezier(Vec<PathCommand>),
    RoundedRect {
        radius: f64,
    },
    Callout {
        tail_position: [f64; 2],
        tail_size: f64,
        corner_radius: f64,
        center_tail: bool,
    },
    Arrow {
        point: [f64; 2],
    },
}
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub path: Path,
    pub natural_size: [f64; 2],
    pub fill: Option<Color>,
    pub stroke: Option<Stroke>,
    /// Vertical placement of the text inside the shape: 0 top, 1 middle, 2 bottom.
    pub vertical: u8,
    /// The text runs on one line past the stored width instead of wrapping.
    pub nowrap: bool,
    /// A straight colour blend that fills the shape instead of `fill`.
    pub gradient: Option<Gradient>,
}
/// Colour stops along a straight line across the shape's bounds.
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    /// Direction of the blend, counter-clockwise from left-to-right.
    pub angle_degrees: f64,
    /// Position from 0 to 1 and colour of each stop, in order.
    pub stops: Vec<(f64, Color)>,
}
fn required(data: &[u8], f: FieldSpec) -> Result<&[u8]> {
    bytes(data, f)?.ok_or(Error::Corrupt("경로 필드 누락"))
}
fn list(data: &[u8], f: FieldSpec) -> Result<Vec<Vec<u8>>> {
    let m = lc_wire::decode(data).map_err(|_| Error::Corrupt("경로 와이어"))?;
    f.values(&m)
        .map_err(|_| Error::Corrupt("경로 필드"))?
        .into_iter()
        .map(|v| match v {
            Value::Bytes(b) => Ok(b.to_vec()),
            _ => Err(Error::Corrupt("경로 메시지")),
        })
        .collect()
}
pub(crate) fn flag(data: &[u8], f: FieldSpec) -> Result<bool> {
    match number(data, f, 0.)? {
        0. => Ok(false),
        1. => Ok(true),
        _ => Err(Error::Corrupt("뒤집기 값 범위")),
    }
}
fn nonnegative(n: f64) -> Result<f64> {
    if n < 0. {
        Err(Error::Corrupt("음수 경로 매개변수"))
    } else {
        Ok(n)
    }
}
fn natural(data: &[u8], f: FieldSpec) -> Result<[f64; 2]> {
    // Straight and point strokes legitimately have a zero natural axis.
    size(required(data, f)?)
}

fn curve(data: &[u8]) -> Result<Vec<PathCommand>> {
    let mut out = Vec::new();
    for e in list(data, s::curve_path::ELEMENTS)? {
        let ps = list(&e, s::curve_element::POINTS)?
            .into_iter()
            .map(|b| point(&b))
            .collect::<Result<Vec<_>>>()?;
        let cmd = match (number(&e, s::curve_element::KIND, 0.)?, ps.as_slice()) {
            (1., [p]) => PathCommand::Move(*p),
            (2., [p]) => PathCommand::Line(*p),
            (3., [c, p]) => PathCommand::Quad(*c, *p),
            (4., [a, b, p]) => PathCommand::Cubic(*a, *b, *p),
            (5., []) => PathCommand::Close,
            _ => return Err(Error::Unsupported("지원하지 않는 경로 명령")),
        };
        if out.is_empty() && !matches!(cmd, PathCommand::Move(_)) {
            return Err(Error::Corrupt("경로 시작 명령"));
        }
        out.push(cmd);
    }
    if out.is_empty() {
        return Err(Error::Corrupt("빈 경로"));
    }
    Ok(out)
}
/// A stored curve keeps its own coordinate extent, and the natural size states
/// the extent it occupies. Map the bounds of its points onto the natural size
/// (E-0005, reference-app comparison). An axis without extent is left as stored.
fn fit(mut commands: Vec<PathCommand>, natural: [f64; 2]) -> Vec<PathCommand> {
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    let mut each = |visit: &mut dyn FnMut(&mut [f64; 2])| {
        for command in &mut commands {
            match command {
                PathCommand::Move(p) | PathCommand::Line(p) => visit(p),
                PathCommand::Quad(c, p) => {
                    visit(c);
                    visit(p);
                }
                PathCommand::Cubic(a, b, p) => {
                    visit(a);
                    visit(b);
                    visit(p);
                }
                PathCommand::Close => {}
            }
        }
    };
    each(&mut |p| {
        for axis in 0..2 {
            low[axis] = low[axis].min(p[axis]);
            high[axis] = high[axis].max(p[axis]);
        }
    });
    let mut origin = [0.; 2];
    let mut scale = [1.; 2];
    for axis in 0..2 {
        let extent = high[axis] - low[axis];
        if extent.is_finite() && extent > 0. && natural[axis] > 0. {
            origin[axis] = low[axis];
            scale[axis] = natural[axis] / extent;
        }
    }
    if origin == [0.; 2] && scale.iter().all(|s| (s - 1.).abs() < 1e-9) {
        return commands;
    }
    each(&mut |p| {
        for axis in 0..2 {
            p[axis] = (p[axis] - origin[axis]) * scale[axis];
        }
    });
    commands
}
fn color(data: &[u8]) -> Result<Color> {
    if number(data, s::paint_color::MODEL, 0.)? != 1. {
        return Err(Error::Unsupported("RGB 이외 색"));
    }
    let values = [
        number(data, s::paint_color::RED, 0.)?,
        number(data, s::paint_color::GREEN, 0.)?,
        number(data, s::paint_color::BLUE, 0.)?,
        number(data, s::paint_color::ALPHA, 1.)?,
    ];
    if values.iter().any(|v| !(0. ..=1.).contains(v)) {
        return Err(Error::Corrupt("색 성분 범위"));
    }
    Ok(Color(values))
}
fn solid_color(data: &[u8], spec: FieldSpec) -> Result<Option<Color>> {
    match bytes(data, spec)? {
        Some(value) => color(value).map(Some),
        None if data.is_empty() => Ok(None),
        None => Err(Error::Unsupported("단색 이외 표현")),
    }
}
fn paint(graph: &Graph<'_>, styled: &[u8]) -> Result<(Option<Color>, Option<Stroke>, u8)> {
    let Some(reference) = bytes(styled, s::shape_detail::STYLE)? else {
        return Ok((None, None, 0));
    };
    let m = lc_wire::decode(reference).map_err(|_| Error::Corrupt("스타일 참조"))?;
    let vs = s::reference::ID
        .values(&m)
        .map_err(|_| Error::Corrupt("스타일 ID"))?;
    let [Value::Varint(id)] = vs.as_slice() else {
        return Err(Error::Corrupt("스타일 ID"));
    };
    let raw = body(graph, *id)?;
    let vertical = match bytes(raw, s::shape_style_outer::LAYOUT)? {
        Some(layout) => match number(layout, s::shape_text_layout::VERTICAL, 0.)? {
            1. => 1,
            2. => 2,
            _ => 0,
        },
        None => 0,
    };
    let Some(style) = bytes(raw, s::shape_style_outer::BODY)? else {
        return Err(Error::Unsupported("참조 스타일 봉투 누락"));
    };
    let Some(props) = bytes(style, s::shape_style_body::PROPERTIES)? else {
        return Err(Error::Unsupported("상속 스타일"));
    };
    let fill = bytes(props, s::shape_paint::FILL)?
        .map(|b| solid_color(b, s::solid_fill::COLOR))
        .transpose()?
        .flatten();
    let stroke = if let Some(b) = bytes(props, s::shape_paint::STROKE)? {
        // Pattern kind 2 is an explicit "no line" that still stores a colour and width.
        let hidden = match bytes(b, s::solid_stroke::PATTERN)? {
            Some(pattern) => number(pattern, s::stroke_pattern::KIND, 1.)? == 2.,
            None => false,
        };
        if hidden {
            None
        } else if let Some(c) = solid_color(b, s::solid_stroke::COLOR)? {
            Some(Stroke {
                color: c,
                width: nonnegative(number(b, s::solid_stroke::WIDTH, 1.)?)?,
            })
        } else {
            None
        }
    } else {
        None
    };
    Ok((fill, stroke, vertical))
}
/// Background colour of a sheet as 8-bit RGB, when its style stores a plain one.
/// Anything unreadable simply means "no background".
pub(crate) fn sheet_background(graph: &Graph<'_>, sheet: &[u8]) -> Option<[u8; 3]> {
    let reference = bytes(sheet, s::sheet_look::STYLE).ok()??;
    let m = lc_wire::decode(reference).ok()?;
    let vs = s::reference::ID.values(&m).ok()?;
    let [Value::Varint(id)] = vs.as_slice() else {
        return None;
    };
    let part = graph
        .objects
        .get(id)
        .and_then(|o| o.records.first())
        .and_then(|i| graph.records.get(*i))
        .and_then(|r| r.parts.first())?;
    if part.type_id != s::sheet_style::TYPE_ID {
        return None;
    }
    let props = bytes(part.payload, s::sheet_style::PROPERTIES).ok()??;
    let fill = bytes(props, s::sheet_style_properties::FILL).ok()??;
    let colour = solid_color(fill, s::solid_fill::COLOR).ok()??;
    if colour.0.iter().any(|v| !(0. ..=1.).contains(v)) {
        return None;
    }
    // White is the paper itself.
    Some([0, 1, 2].map(|i| (colour.0[i] * 255.).round() as u8)).filter(|rgb| *rgb != [255; 3])
}
/// Titles attached above drawables: owner drawable to text storage.
/// Only the observed placement is taken; unreadable ones are skipped.
pub(crate) fn titles(graph: &Graph<'_>) -> std::collections::BTreeMap<u64, u64> {
    fn target(reference: &[u8]) -> Option<u64> {
        let m = lc_wire::decode(reference).ok()?;
        match s::reference::ID.values(&m).ok()?.as_slice() {
            [Value::Varint(id)] => Some(*id),
            _ => None,
        }
    }
    let mut found = std::collections::BTreeMap::new();
    for record in &graph.records {
        let Some(part) = record.parts.first() else {
            continue;
        };
        if part.type_id != s::attached_text::TYPE_ID || found.len() >= 131_072 {
            continue;
        }
        let pair = (|| {
            if number(part.payload, s::attached_text::PLACEMENT, 0.).ok()? != 2. {
                return None;
            }
            let body = bytes(part.payload, s::attached_text::BODY).ok()??;
            let storage = target(bytes(body, s::attached_body::STORAGE).ok()??)?;
            let shape = bytes(body, s::attached_body::SHAPE).ok()??;
            let base = bytes(shape, s::attached_shape::BASE).ok()??;
            let owner = target(bytes(base, s::attached_base::OWNER).ok()??)?;
            Some((owner, storage))
        })();
        if let Some((owner, storage)) = pair {
            found.entry(owner).or_insert(storage);
        }
    }
    found
}
pub(crate) fn body<'a>(graph: &'a Graph<'_>, id: u64) -> Result<&'a [u8]> {
    graph
        .objects
        .get(&id)
        .and_then(|o| o.records.first())
        .and_then(|i| graph.records.get(*i))
        .and_then(|r| r.parts.first())
        .map(|p| p.payload)
        .ok_or(Error::Corrupt("도형 참조 없음"))
}
/// Shape path flips are returned separately because their placement belongs to Geometry.
pub fn observe(graph: &Graph<'_>, id: u64) -> Result<(Option<Shape>, [bool; 2])> {
    let raw = body(graph, id)?;
    let Some(styled) = bytes(raw, s::shape_outer::STYLED)? else {
        return Ok((None, [false; 2]));
    };
    let Some(src) = bytes(styled, s::shape_detail::PATH)? else {
        return Ok((None, [false; 2]));
    };
    let (mut shape, flips) = from_source(src)?;
    let (fill, stroke, vertical) = paint(graph, styled)?;
    shape.fill = fill;
    shape.stroke = stroke;
    shape.vertical = vertical;
    Ok((Some(shape), flips))
}
/// Shared evidenced path envelope, used by image masks without a style lookup.
pub(crate) fn from_source(src: &[u8]) -> Result<(Shape, [bool; 2])> {
    let flips = [
        flag(src, s::path_source::FLIP_X)?,
        flag(src, s::path_source::FLIP_Y)?,
    ];
    let kinds = [
        s::path_source::ARROW,
        s::path_source::ROUNDED,
        s::path_source::BEZIER,
        s::path_source::CALLOUT,
    ];
    let entries = kinds
        .into_iter()
        .map(|f| bytes(src, f))
        .collect::<Result<Vec<_>>>()?;
    if entries.iter().flatten().count() != 1 {
        return Err(Error::Unsupported("경로 종류 없음 또는 중복"));
    }
    let (path, natural_size) = if let Some(b) = entries[0] {
        if number(b, s::arrow_source::KIND, 0.)? != 1. {
            return Err(Error::Unsupported("화살표 종류"));
        }
        (
            Path::Arrow {
                point: point(required(b, s::arrow_source::POINT)?)?,
            },
            natural(b, s::arrow_source::NATURAL_SIZE)?,
        )
    } else if let Some(b) = entries[1] {
        if number(b, s::rounded_source::KIND, 0.)? != 0. {
            return Err(Error::Unsupported("스칼라 경로 종류"));
        }
        (
            Path::RoundedRect {
                radius: nonnegative(number(b, s::rounded_source::RADIUS, 0.)?)?,
            },
            natural(b, s::rounded_source::NATURAL_SIZE)?,
        )
    } else if let Some(b) = entries[2] {
        let natural_size = natural(b, s::bezier_source::NATURAL_SIZE)?;
        (
            Path::Bezier(fit(
                curve(required(b, s::bezier_source::PATH)?)?,
                natural_size,
            )),
            natural_size,
        )
    } else if let Some(b) = entries[3] {
        (
            Path::Callout {
                tail_position: point(required(b, s::callout_source::TAIL_POSITION)?)?,
                tail_size: nonnegative(number(b, s::callout_source::TAIL_SIZE, 0.)?)?,
                corner_radius: nonnegative(number(b, s::callout_source::CORNER_RADIUS, 0.)?)?,
                center_tail: flag(b, s::callout_source::CENTER_TAIL)?,
            },
            natural(b, s::callout_source::NATURAL_SIZE)?,
        )
    } else {
        return Err(Error::Unsupported("경로 종류"));
    };
    Ok((
        Shape {
            path,
            natural_size,
            fill: None,
            stroke: None,
            vertical: 0,
            nowrap: false,
            gradient: None,
        },
        flips,
    ))
}
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    fn field(n: u32, data: &[u8], out: &mut Vec<u8>) {
        lc_container::iwa::put_varint((n as u64) * 8 + 2, out);
        lc_container::iwa::put_varint(data.len() as u64, out);
        out.extend(data)
    }
    #[test]
    fn authored_four_paths_keep_natural_sizes_flips_ink_membership_and_z_order() {
        let raw = lc_fixtures::geometry::streams().unwrap();
        let mut graph = Graph::default();
        graph.insert_entry(0, &raw).unwrap();
        let doc = crate::Document::from_graph(&graph).unwrap();
        assert_eq!(doc.sheets[0].drawables, vec![100, 101, 200]);
        assert_eq!(doc.drawables[&201].children, vec![103]);
        assert_eq!(doc.drawables[&201].owned_strokes, vec![102, 103]);
        assert!(
            doc.unsupported
                .iter()
                .any(|u| u.object_id == 102 && u.reason == "unknown-z-order")
        );
        for id in 100..104 {
            let d = &doc.drawables[&id];
            let shape = d.shape.as_ref().unwrap();
            assert_eq!(shape.natural_size, [100., 60.]);
            assert_eq!(d.observation.geometry.unwrap().size, [120., 80.]);
            assert_eq!(shape.stroke.unwrap().width, 2.);
            assert!((shape.fill.unwrap().0[3] - 0.8).abs() < 1e-6);
        }
        assert!(matches!(
            doc.drawables[&100].shape.as_ref().unwrap().path,
            Path::Bezier(_)
        ));
        assert!(matches!(
            doc.drawables[&101].shape.as_ref().unwrap().path,
            Path::RoundedRect { radius: 10. }
        ));
        assert!(doc.drawables[&101].observation.geometry.unwrap().flip_x);
        assert!(doc.drawables[&102].observation.geometry.unwrap().flip_y);
        graph.verify_payload_roundtrips().unwrap();
    }
    #[test]
    fn invalid_curve_arity_and_numeric_values_are_rejected() {
        let mut elem = vec![8, 4];
        field(s::curve_element::POINTS.number, &[], &mut elem);
        let mut path = Vec::new();
        field(s::curve_path::ELEMENTS.number, &elem, &mut path);
        assert!(curve(&path).is_err());
        let mut c = vec![8, 1];
        lc_container::iwa::put_varint((s::paint_color::RED.number as u64) * 8 + 5, &mut c);
        c.extend(f32::NAN.to_le_bytes());
        assert!(color(&c).is_err());
        assert!(nonnegative(-1.).is_err());
        assert!(flag(&[8, 2], s::path_source::FLIP_X).is_err());
    }
    #[test]
    fn unknown_paint_is_reported_and_empty_explicit_paint_is_allowed() {
        assert_eq!(solid_color(&[], s::solid_fill::COLOR).unwrap(), None);
        let unknown = [0x9a, 0x06, 0];
        assert!(matches!(
            solid_color(&unknown, s::solid_fill::COLOR),
            Err(Error::Unsupported(_))
        ));
        assert!(matches!(
            solid_color(&unknown, s::solid_stroke::COLOR),
            Err(Error::Unsupported(_))
        ));
    }
    #[test]
    fn arbitrary_shape_bytes_never_panic() {
        let mut seed = 75u64;
        for len in 0..512 {
            let mut data = Vec::new();
            for _ in 0..len {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                data.push((seed >> 32) as u8)
            }
            let _ = curve(&data);
            let _ = color(&data);
        }
    }
}
