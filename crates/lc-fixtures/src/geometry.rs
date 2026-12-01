//! Authored paths, paints, nesting and ink membership; not copied from samples.
use crate::{Item, archive, package};
use lc_container::{Result, iwa};
use lc_schema as s;
fn b(n: u32, v: &[u8], o: &mut Vec<u8>) {
    iwa::put_varint((n as u64) * 8 + 2, o);
    iwa::put_varint(v.len() as u64, o);
    o.extend(v)
}
fn n(k: u32, v: u64, o: &mut Vec<u8>) {
    iwa::put_varint((k as u64) * 8, o);
    iwa::put_varint(v, o)
}
fn f(n: u32, v: f32, o: &mut Vec<u8>) {
    iwa::put_varint((n as u64) * 8 + 5, o);
    o.extend(v.to_le_bytes())
}
fn pair(x: f32, y: f32) -> Vec<u8> {
    let mut o = Vec::new();
    f(1, x, &mut o);
    f(2, y, &mut o);
    o
}
fn reference(k: u32, id: u64, o: &mut Vec<u8>) {
    let mut v = Vec::new();
    n(s::reference::ID.number, id, &mut v);
    b(k, &v, o)
}
fn base(x: f32, y: f32, angle: f32, parent: u64) -> Vec<u8> {
    let mut g = Vec::new();
    b(s::item_placement::POSITION.number, &pair(x, y), &mut g);
    b(s::item_placement::SIZE.number, &pair(120., 80.), &mut g);
    f(s::item_placement::ROTATION.number, angle, &mut g);
    let mut o = Vec::new();
    b(s::drawing_base::GEOMETRY.number, &g, &mut o);
    reference(s::drawing_ownership::PARENT.number, parent, &mut o);
    n(s::drawing_base::LOCKED.number, 1, &mut o);
    o
}
fn color() -> Vec<u8> {
    let mut o = Vec::new();
    n(s::paint_color::MODEL.number, 1, &mut o);
    f(s::paint_color::RED.number, 0.25, &mut o);
    f(s::paint_color::GREEN.number, 0.5, &mut o);
    f(s::paint_color::BLUE.number, 0.75, &mut o);
    f(s::paint_color::ALPHA.number, 0.8, &mut o);
    o
}
pub(crate) fn style() -> Vec<u8> {
    let mut fill = Vec::new();
    b(s::solid_fill::COLOR.number, &color(), &mut fill);
    let mut stroke = Vec::new();
    b(s::solid_stroke::COLOR.number, &color(), &mut stroke);
    f(s::solid_stroke::WIDTH.number, 2., &mut stroke);
    let mut props = Vec::new();
    b(s::shape_paint::FILL.number, &fill, &mut props);
    b(s::shape_paint::STROKE.number, &stroke, &mut props);
    let mut inner = Vec::new();
    b(s::shape_style_body::PROPERTIES.number, &props, &mut inner);
    let mut out = Vec::new();
    b(s::shape_style_outer::BODY.number, &inner, &mut out);
    out
}
fn path(which: u8) -> Vec<u8> {
    let mut p = Vec::new();
    match which {
        0 => {
            let mut curve = Vec::new();
            for (kind, ps) in [
                (1, vec![[0., 0.]]),
                (2, vec![[100., 0.]]),
                (3, vec![[100., 20.], [80., 50.]]),
                (4, vec![[60., 60.], [20., 60.], [0., 50.]]),
                (5, vec![]),
            ] {
                let mut el = Vec::new();
                n(s::curve_element::KIND.number, kind, &mut el);
                for pt in ps {
                    b(
                        s::curve_element::POINTS.number,
                        &pair(pt[0], pt[1]),
                        &mut el,
                    )
                }
                b(s::curve_path::ELEMENTS.number, &el, &mut curve);
            }
            let mut source = Vec::new();
            b(
                s::bezier_source::NATURAL_SIZE.number,
                &pair(100., 60.),
                &mut source,
            );
            b(s::bezier_source::PATH.number, &curve, &mut source);
            b(s::path_source::BEZIER.number, &source, &mut p);
        }
        1 => {
            let mut source = Vec::new();
            n(s::rounded_source::KIND.number, 0, &mut source);
            f(s::rounded_source::RADIUS.number, 10., &mut source);
            b(
                s::rounded_source::NATURAL_SIZE.number,
                &pair(100., 60.),
                &mut source,
            );
            b(s::path_source::ROUNDED.number, &source, &mut p);
        }
        2 => {
            let mut source = Vec::new();
            b(
                s::callout_source::NATURAL_SIZE.number,
                &pair(100., 60.),
                &mut source,
            );
            b(
                s::callout_source::TAIL_POSITION.number,
                &pair(50., 90.),
                &mut source,
            );
            f(s::callout_source::TAIL_SIZE.number, 12., &mut source);
            f(s::callout_source::CORNER_RADIUS.number, 8., &mut source);
            n(s::callout_source::CENTER_TAIL.number, 1, &mut source);
            b(s::path_source::CALLOUT.number, &source, &mut p);
        }
        _ => {
            let mut source = Vec::new();
            n(s::arrow_source::KIND.number, 1, &mut source);
            b(s::arrow_source::POINT.number, &pair(65., 0.34), &mut source);
            b(
                s::arrow_source::NATURAL_SIZE.number,
                &pair(100., 60.),
                &mut source,
            );
            b(s::path_source::ARROW.number, &source, &mut p);
        }
    }
    n(s::path_source::FLIP_X.number, (which == 1) as u64, &mut p);
    n(s::path_source::FLIP_Y.number, (which == 2) as u64, &mut p);
    p
}
fn shape(which: u8, parent: u64) -> Vec<u8> {
    let mut inner = Vec::new();
    b(
        s::styled_shape::BASE.number,
        &base(
            -40. + f32::from(which) * 160.,
            -30.,
            if which == 3 { 90. } else { 0. },
            parent,
        ),
        &mut inner,
    );
    reference(s::shape_detail::STYLE.number, 500, &mut inner);
    b(s::shape_detail::PATH.number, &path(which), &mut inner);
    let mut out = Vec::new();
    b(s::shape_outer::STYLED.number, &inner, &mut out);
    out
}
pub fn streams() -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    let mut root = Vec::new();
    reference(s::document_root::SHEETS.number, 10, &mut root);
    raw.extend(archive(1, s::document_root::TYPE_ID, &root)?);
    let mut sheet = Vec::new();
    for id in [100, 101, 200] {
        reference(s::sheet_root::DRAWABLES.number, id, &mut sheet)
    }
    raw.extend(archive(10, s::sheet_root::TYPE_ID, &sheet)?);
    for k in 0..4 {
        raw.extend(archive(
            100 + u64::from(k),
            s::shape_item::TYPE_ID,
            &shape(k, if k < 2 { 10 } else { 201 }),
        )?)
    }
    let mut outer = Vec::new();
    b(
        s::other_outer::BASE.number,
        &base(0., 100., 15., 10),
        &mut outer,
    );
    reference(s::group_item::CHILDREN.number, 201, &mut outer);
    raw.extend(archive(200, s::group_item::TYPE_ID, &outer)?);
    let mut group = Vec::new();
    b(
        s::other_outer::BASE.number,
        &base(30., 40., -15., 200),
        &mut group,
    );
    reference(s::group_item::CHILDREN.number, 103, &mut group);
    b(s::group_item::INK.number, &[], &mut group);
    raw.extend(archive(201, s::group_item::TYPE_ID, &group)?);
    raw.extend(archive(500, 2025, &style())?);
    Ok(raw)
}
pub fn build() -> Result<Vec<u8>> {
    let data = iwa::encode_chunks(&streams()?)?;
    package(&[Item::stored("Index/Document.iwa", &data)])
}
