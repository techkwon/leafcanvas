//! Affine bounds shared by traversal and SVG output.
use lc_container::{Error, Result};
pub use lc_model::group::{IDENTITY, Matrix, apply, multiply};
pub fn finite<const N: usize>(v: [f64; N]) -> Result<[f64; N]> {
    if v.iter().all(|v| v.is_finite()) {
        Ok(v)
    } else {
        Err(Error::Corrupt("렌더링 숫자 범위"))
    }
}
#[derive(Default, Debug)]
pub struct Bounds(Option<[f64; 4]>);
impl Bounds {
    pub fn point(&mut self, p: [f64; 2]) -> Result<()> {
        finite(p)?;
        self.0 = Some(match self.0 {
            None => [p[0], p[1], p[0], p[1]],
            Some(b) => [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ],
        });
        Ok(())
    }
    pub fn rect(&mut self, m: Matrix, b: [f64; 4]) -> Result<()> {
        for p in [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]] {
            self.point(apply(m, p)?)?;
        }
        Ok(())
    }
    pub fn extents(&self) -> Option<[f64; 4]> {
        self.0
    }
    pub fn view_box(&self) -> Result<[f64; 4]> {
        match self.0 {
            None => Ok([0., 0., 1., 1.]),
            Some(b) => finite([
                b[0],
                b[1],
                if b[2] > b[0] { b[2] - b[0] } else { 1. },
                if b[3] > b[1] { b[3] - b[1] } else { 1. },
            ]),
        }
    }
}
pub fn number(n: f64) -> String {
    // Keep small natural coordinates before a potentially large geometry scale.
    // Rust's shortest round-trip representation preserves every finite value.
    if n == 0. {
        "0".to_owned()
    } else {
        n.to_string()
    }
}

pub fn numbers(values: &[f64]) -> String {
    values
        .iter()
        .map(|n| number(*n))
        .collect::<Vec<_>>()
        .join(" ")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn affine_negative_bounds_do_not_clamp_to_origin() {
        let mut b = Bounds::default();
        assert!(b.rect(IDENTITY, [-40., -20., -10., 10.]).is_ok());
        assert_eq!(b.view_box().ok(), Some([-40., -20., 30., 30.]));
        assert!(b.point([f64::INFINITY, 0.]).is_err());
        assert!(multiply([f64::MAX; 6], [f64::MAX; 6]).is_err());
        assert_eq!(number(-0.), "0");
    }
}
