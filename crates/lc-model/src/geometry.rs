//! Finite parent-local geometry; wire bytes remain in Graph.
use lc_container::{Error, Result};
use lc_schema::{self as s, FieldSpec};
use lc_wire::Value;

pub(crate) fn bytes(data: &[u8], spec: FieldSpec) -> Result<Option<&[u8]>> {
    match field(data, spec)? {
        None => Ok(None),
        Some(Value::Bytes(b)) => Ok(Some(b)),
        _ => Err(Error::Corrupt("기하 메시지")),
    }
}
fn field(data: &[u8], spec: FieldSpec) -> Result<Option<Value<'_>>> {
    lc_wire::decode_single(data, spec.number, spec.wire).map_err(|error| match error {
        lc_wire::Error::Ambiguous | lc_wire::Error::TypeMismatch => Error::Corrupt("기하 필드"),
        _ => Error::Corrupt("기하 와이어"),
    })
}
pub(crate) fn number(data: &[u8], spec: FieldSpec, default: f64) -> Result<f64> {
    let n = match field(data, spec)? {
        None => default,
        Some(Value::Fixed32(n)) => f32::from_bits(n) as f64,
        Some(Value::Varint(n)) => n as f64,
        _ => return Err(Error::Corrupt("기하 숫자")),
    };
    if !n.is_finite() {
        return Err(Error::Corrupt("유한하지 않은 기하"));
    }
    Ok(n)
}
pub(crate) fn pair(data: &[u8], x: FieldSpec, y: FieldSpec) -> Result<[f64; 2]> {
    Ok([number(data, x, 0.)?, number(data, y, 0.)?])
}
pub(crate) fn point(data: &[u8]) -> Result<[f64; 2]> {
    pair(data, s::position_pair::X, s::position_pair::Y)
}
pub(crate) fn size(data: &[u8]) -> Result<[f64; 2]> {
    let p = pair(data, s::extent_pair::WIDTH, s::extent_pair::HEIGHT)?;
    if p.iter().any(|v| *v < 0.) {
        return Err(Error::Corrupt("음수 크기"));
    }
    Ok(p)
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    pub position: [f64; 2],
    pub size: [f64; 2],
    /// The observed archive stores degrees, including tiny roundoff near zero.
    pub rotation_degrees: f64,
    pub flip_x: bool,
    pub flip_y: bool,
}
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Observation {
    pub geometry: Option<Geometry>,
    pub locked: bool,
    pub freehand: bool,
    pub parent: Option<u64>,
}
/// Read only the first physical base, consistent with the existing document view.
/// Merged objects remain non-editable; patches are not guessed or applied here.
pub fn observe(
    graph: &crate::graph::Graph<'_>,
    id: u64,
    kind: crate::DrawableKind,
) -> Result<Observation> {
    let raw = graph
        .objects
        .get(&id)
        .and_then(|o| o.records.first())
        .and_then(|i| graph.records.get(*i))
        .and_then(|r| r.parts.first())
        .map(|p| p.payload)
        .ok_or(Error::Corrupt("기하 객체 없음"))?;
    let mut flips = [false; 2];
    let base = if kind == crate::DrawableKind::Shape {
        let Some(styled) = bytes(raw, s::shape_outer::STYLED)? else {
            return Ok(Observation {
                geometry: None,
                locked: false,
                freehand: false,
                parent: None,
            });
        };
        if let Some(path) = bytes(styled, s::shape_detail::PATH)? {
            flips = [
                crate::shape::flag(path, s::path_source::FLIP_X)?,
                crate::shape::flag(path, s::path_source::FLIP_Y)?,
            ];
        }
        bytes(styled, s::styled_shape::BASE)?
    } else {
        bytes(raw, s::other_outer::BASE)?
    };
    let freehand = if kind == crate::DrawableKind::Group {
        let m = lc_wire::decode(raw).map_err(|_| Error::Corrupt("그룹 와이어"))?;
        !s::group_item::INK
            .values(&m)
            .map_err(|_| Error::Corrupt("획 확장"))?
            .is_empty()
    } else {
        false
    };
    let Some(base) = base else {
        return Ok(Observation {
            geometry: None,
            locked: false,
            freehand,
            parent: None,
        });
    };
    let locked = number(base, s::drawing_base::LOCKED, 0.)?;
    if locked != 0. && locked != 1. {
        return Err(Error::Corrupt("잠금 값 범위"));
    }
    let geometry = read(base)?.map(|mut g| {
        g.flip_x = flips[0];
        g.flip_y = flips[1];
        g
    });
    Ok(Observation {
        geometry,
        locked: locked == 1.,
        freehand,
        parent: read_parent(base)?,
    })
}
fn read_parent(base: &[u8]) -> Result<Option<u64>> {
    let Some(parent) = bytes(base, s::drawing_ownership::PARENT)? else {
        return Ok(None);
    };
    let message = lc_wire::decode(parent).map_err(|_| Error::Corrupt("부모 참조 와이어"))?;
    let values = s::reference::id(&message).map_err(|_| Error::Corrupt("부모 참조"))?;
    match values.as_slice() {
        [Value::Varint(id)] => Ok(Some(*id)),
        _ => Err(Error::Corrupt("부모 ID")),
    }
}
fn read(base: &[u8]) -> Result<Option<Geometry>> {
    let Some(b) = bytes(base, s::drawing_base::GEOMETRY)? else {
        return Ok(None);
    };
    let p = bytes(b, s::item_placement::POSITION)?.ok_or(Error::Corrupt("좌표 누락"))?;
    let sz = bytes(b, s::item_placement::SIZE)?.ok_or(Error::Corrupt("크기 누락"))?;
    Ok(Some(Geometry {
        position: point(p)?,
        size: size(sz)?,
        rotation_degrees: number(b, s::item_placement::ROTATION, 0.)?,
        flip_x: false,
        flip_y: false,
    }))
}
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    fn field(n: u32, b: &[u8], out: &mut Vec<u8>) {
        lc_container::iwa::put_varint(((n as u64) << 3) | 2, out);
        lc_container::iwa::put_varint(b.len() as u64, out);
        out.extend(b);
    }
    fn f32field(n: u32, f: f32, out: &mut Vec<u8>) {
        lc_container::iwa::put_varint(((n as u64) << 3) | 5, out);
        out.extend(f.to_le_bytes());
    }
    fn base(x: f32, width: f32, angle: f32) -> Vec<u8> {
        let mut p = Vec::new();
        f32field(s::position_pair::X.number, x, &mut p);
        f32field(s::position_pair::Y.number, -533., &mut p);
        let mut z = Vec::new();
        f32field(s::extent_pair::WIDTH.number, width, &mut z);
        f32field(s::extent_pair::HEIGHT.number, 600., &mut z);
        let mut g = Vec::new();
        field(s::item_placement::POSITION.number, &p, &mut g);
        field(s::item_placement::SIZE.number, &z, &mut g);
        f32field(s::item_placement::ROTATION.number, 90., &mut g);
        // Replace the rotation bits without interpreting any source strings.
        let len = g.len();
        g[len - 4..].copy_from_slice(&angle.to_le_bytes());
        let mut b = Vec::new();
        field(s::drawing_base::GEOMETRY.number, &g, &mut b);
        b
    }
    #[test]
    fn nested_geometry_field_keeps_wire_checks_and_opaque_contents() {
        let spec = s::drawing_base::GEOMETRY;
        assert!(bytes(&[], spec).unwrap().is_none());
        let mut raw = Vec::new();
        field(spec.number, &[0xff], &mut raw);
        let nested = bytes(&raw, spec).unwrap().unwrap();
        assert_eq!(nested.len(), 1);
        assert_eq!(nested[0], 0xff);
        assert!(std::ptr::eq(nested.as_ptr(), raw[raw.len() - 1..].as_ptr()));

        field(spec.number, &[0], &mut raw);
        assert!(matches!(
            bytes(&raw, spec),
            Err(Error::Corrupt("기하 필드"))
        ));
        raw.push(0);
        assert!(matches!(
            bytes(&raw, spec),
            Err(Error::Corrupt("기하 와이어"))
        ));

        let mut wrong_wire = Vec::new();
        lc_container::iwa::put_varint(u64::from(spec.number) << 3, &mut wrong_wire);
        wrong_wire.push(0);
        assert!(matches!(
            bytes(&wrong_wire, spec),
            Err(Error::Corrupt("기하 필드"))
        ));
    }
    #[test]
    fn authored_geometry_preserves_negative_coordinates_and_degrees() {
        let b = base(-607., 3300., 90.);
        let g = read(&b).unwrap().unwrap();
        assert_eq!(g.position, [-607., -533.]);
        assert_eq!(g.size, [3300., 600.]);
        assert_eq!(g.rotation_degrees, 90.);
        for bad in [
            base(f32::NAN, 20., 0.),
            base(0., -1., 0.),
            base(0., 2., f32::INFINITY),
        ] {
            assert!(read(&bad).is_err())
        }
        assert!(read(&[10, 1, 255]).is_err());
        assert_eq!(read(&[]).unwrap(), None);
    }
    #[test]
    fn parent_reference_is_optional_and_validated() {
        assert_eq!(read_parent(&[]).unwrap(), None);
        let mut reference = Vec::new();
        lc_container::iwa::put_varint((s::reference::ID.number as u64) << 3, &mut reference);
        lc_container::iwa::put_varint(42, &mut reference);
        let mut b = Vec::new();
        field(s::drawing_ownership::PARENT.number, &reference, &mut b);
        assert_eq!(read_parent(&b).unwrap(), Some(42));
        field(s::drawing_ownership::PARENT.number, &reference, &mut b);
        assert!(read_parent(&b).is_err());
        let mut missing = Vec::new();
        field(s::drawing_ownership::PARENT.number, &[], &mut missing);
        assert!(read_parent(&missing).is_err());
    }
    #[test]
    fn numeric_geometry_arbitrary_bytes_never_panic() {
        let mut seed = 29u64;
        for length in 0..512 {
            let mut b = Vec::new();
            for _ in 0..length {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                b.push((seed >> 32) as u8)
            }
            let _ = read(&b);
        }
    }
}
