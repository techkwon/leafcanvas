//! Parent-local affine transforms. Matrix order is the SVG [a,b,c,d,e,f] order.
use crate::geometry::Geometry;
use lc_container::{Error, Result};
pub type Matrix = [f64; 6];
pub const IDENTITY: Matrix = [1., 0., 0., 1., 0., 0.];
fn finite(m: Matrix) -> Result<Matrix> {
    if m.iter().all(|v| v.is_finite()) {
        Ok(m)
    } else {
        Err(Error::Corrupt("유한하지 않은 변환"))
    }
}
pub fn multiply(a: Matrix, b: Matrix) -> Result<Matrix> {
    finite([
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ])
}
pub fn apply(m: Matrix, p: [f64; 2]) -> Result<[f64; 2]> {
    let [x, y] = p;
    let q = [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]];
    if q.iter().all(|v| v.is_finite()) {
        Ok(q)
    } else {
        Err(Error::Corrupt("유한하지 않은 변환 좌표"))
    }
}
/// Rotate and flip around the local rectangle's centre, then translate.
pub fn local_matrix(g: &Geometry) -> Result<Matrix> {
    if g.size.iter().any(|v| *v < 0.) {
        return Err(Error::Corrupt("음수 변환 크기"));
    }
    let angle = g.rotation_degrees.to_radians();
    let (sin, cos) = angle.sin_cos();
    let sx = if g.flip_x { -1. } else { 1. };
    let sy = if g.flip_y { -1. } else { 1. };
    let (cx, cy) = (g.size[0] / 2., g.size[1] / 2.);
    finite([
        cos * sx,
        sin * sx,
        -sin * sy,
        cos * sy,
        g.position[0] + cx - cos * sx * cx + sin * sy * cy,
        g.position[1] + cy - sin * sx * cx - cos * sy * cy,
    ])
}
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    #[test]
    fn nested_rotation_flip_and_translation() {
        let g = Geometry {
            position: [-10., 20.],
            size: [100., 50.],
            rotation_degrees: 90.,
            flip_x: true,
            flip_y: false,
        };
        let m = local_matrix(&g).unwrap();
        let centre = apply(m, [50., 25.]).unwrap();
        assert!((centre[0] - 40.).abs() < 1e-9);
        assert!((centre[1] - 45.).abs() < 1e-9);
        let t = [1., 0., 0., 1., 20., 30.];
        assert_eq!(
            apply(multiply(t, t).unwrap(), [0., 0.]).unwrap(),
            [40., 60.]
        );
        assert!(apply(IDENTITY, [f64::INFINITY, 0.]).is_err());
    }
}
