//! SVG paths in natural path coordinates. All inputs are finite checked.
use crate::scene::{Bounds, IDENTITY, finite, number};
use lc_container::{Error, Result};
use lc_model::shape::{Path, PathCommand, Shape};
pub struct RenderedPath {
    pub data: String,
    pub bounds: [f64; 4],
}
fn point(p: [f64; 2]) -> String {
    format!("{} {}", number(p[0]), number(p[1]))
}
pub fn render(shape: &Shape) -> Result<RenderedPath> {
    let [w, h] = finite(shape.natural_size)?;
    if w < 0. || h < 0. || ((w == 0. || h == 0.) && !matches!(shape.path, Path::Bezier(_))) {
        return Err(Error::Corrupt("경로 기준 크기"));
    }
    let mut bounds = Bounds::default();
    bounds.rect(IDENTITY, [0., 0., w, h])?;
    let mut data = String::new();
    match &shape.path {
        Path::Bezier(commands) => {
            if commands.len() > 131072 {
                return Err(Error::Limit);
            }
            for command in commands {
                match command {
                    PathCommand::Move(p) | PathCommand::Line(p) => {
                        bounds.point(*p)?;
                        data.push_str(if matches!(command, PathCommand::Move(_)) {
                            "M "
                        } else {
                            "L "
                        });
                        data.push_str(&point(*p));
                    }
                    PathCommand::Cubic(a, b, p) => {
                        for p in [a, b, p] {
                            bounds.point(*p)?;
                        }
                        data.push_str(&format!("C {} {} {}", point(*a), point(*b), point(*p)));
                    }
                    PathCommand::Quad(a, p) => {
                        bounds.point(*a)?;
                        bounds.point(*p)?;
                        data.push_str(&format!("Q {} {}", point(*a), point(*p)));
                    }
                    PathCommand::Close => data.push('Z'),
                }
                data.push(' ');
            }
        }
        Path::RoundedRect { radius } => {
            finite([*radius])?;
            let r = radius.max(0.).min(w / 2.).min(h / 2.);
            data = format!(
                "M {} 0 H {} Q {} 0 {} {} V {} Q {} {} {} {} H {} Q 0 {} 0 {} V {} Q 0 0 {} 0 Z",
                number(r),
                number(w - r),
                number(w),
                number(w),
                number(r),
                number(h - r),
                number(w),
                number(h),
                number(w - r),
                number(h),
                number(r),
                number(h),
                number(h - r),
                number(r),
                number(r)
            );
        }
        Path::Arrow { point: p } => {
            finite(*p)?;
            let x = p[0].clamp(0., w);
            let y = (1. - p[1].clamp(0., 1.)) * h / 2.;
            data = format!(
                "M 0 {} H {} V 0 L {} {} L {} {} V {} H 0 Z",
                number(y),
                number(x),
                number(w),
                number(h / 2.),
                number(x),
                number(h),
                number(h - y)
            );
        }
        Path::Callout {
            tail_position,
            tail_size,
            corner_radius,
            center_tail,
        } => {
            finite([
                tail_position[0],
                tail_position[1],
                *tail_size,
                *corner_radius,
            ])?;
            let r = corner_radius.max(0.).min(w / 2.).min(h / 2.);
            let tip = *tail_position;
            bounds.point(tip)?;
            let dx = tip[0] - w / 2.;
            let dy = tip[1] - h / 2.;
            // Select the edge facing the tip; the tail can extend in any direction.
            let side = if dx.abs() / w > dy.abs() / h {
                if dx < 0. { 3 } else { 1 }
            } else if dy < 0. {
                0
            } else {
                2
            };
            let extent = if side % 2 == 0 { w } else { h };
            let half = tail_size.max(0.).min(extent - 2. * r) / 2.;
            let axis = if *center_tail {
                extent / 2.
            } else if side % 2 == 0 {
                tip[0]
            } else {
                tip[1]
            };
            let low = r + half;
            let high = extent - r - half;
            // Saturation and roundoff can invert two otherwise finite limits.
            let c = if low >= high {
                extent / 2.
            } else {
                axis.clamp(low, high)
            };
            data = format!("M {} 0 ", number(r));
            if side == 0 {
                data.push_str(&format!(
                    "H {} L {} L {} 0 ",
                    number(c - half),
                    point(tip),
                    number(c + half)
                ));
            }
            data.push_str(&format!(
                "H {} Q {} 0 {} {} ",
                number(w - r),
                number(w),
                number(w),
                number(r)
            ));
            if side == 1 {
                data.push_str(&format!(
                    "V {} L {} L {} {} ",
                    number(c - half),
                    point(tip),
                    number(w),
                    number(c + half)
                ));
            }
            data.push_str(&format!(
                "V {} Q {} {} {} {} ",
                number(h - r),
                number(w),
                number(h),
                number(w - r),
                number(h)
            ));
            if side == 2 {
                data.push_str(&format!(
                    "H {} L {} L {} {} ",
                    number(c + half),
                    point(tip),
                    number(c - half),
                    number(h)
                ));
            }
            data.push_str(&format!(
                "H {} Q 0 {} 0 {} ",
                number(r),
                number(h),
                number(h - r)
            ));
            if side == 3 {
                data.push_str(&format!(
                    "V {} L {} L 0 {} ",
                    number(c + half),
                    point(tip),
                    number(c - half)
                ));
            }
            data.push_str(&format!("V {} Q 0 0 {} 0 Z", number(r), number(r)));
        }
    }
    if data.len() > 16 * 1024 * 1024 {
        return Err(Error::Limit);
    }
    Ok(RenderedPath {
        data: data.trim().to_owned(),
        bounds: bounds.extents().ok_or(Error::Corrupt("경로 경계 없음"))?,
    })
}
