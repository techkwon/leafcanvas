#![allow(clippy::unwrap_used)]
use lc_model::{
    Document,
    graph::Graph,
    shape::{Color, Path, Shape, Stroke},
};
fn document() -> Document {
    let raw = lc_fixtures::geometry::streams().unwrap();
    let mut g = Graph::default();
    g.insert_entry(0, &raw).unwrap();
    Document::from_graph(&g).unwrap()
}
#[test]
fn renderer_includes_ownership_only_strokes_and_reports_unknown_order() {
    let d = document();
    let svg = lc_render::render(&d, &d.sheets[0]).unwrap();
    assert_eq!(svg.object_ids, [100, 101, 200, 201, 103, 102]);
    assert!(
        svg.xml
            .contains("data-lc-id=\"102\" data-lc-locked=\"true\" data-lc-order=\"unresolved\"")
    );
    assert!(svg.view_box[0] < -40. && svg.view_box[1] < -30.);
    // The off-body callout tail and transformed paths must fit inside the canvas.
    assert!(svg.view_box[2] > 590. && svg.view_box[3] > 250.);
}
#[test]
fn invalid_public_models_and_group_cycles_return_errors() {
    let mut d = document();
    d.drawables.get_mut(&200).unwrap().children.push(200);
    assert!(lc_render::render(&d, &d.sheets[0]).is_err());
    let mut d = document();
    d.drawables
        .get_mut(&100)
        .unwrap()
        .observation
        .geometry
        .as_mut()
        .unwrap()
        .size[0] = f64::NAN;
    assert!(lc_render::render(&d, &d.sheets[0]).is_err());
    for bad in [f64::NAN, f64::INFINITY, -1.] {
        let mut d = document();
        d.drawables
            .get_mut(&100)
            .unwrap()
            .shape
            .as_mut()
            .unwrap()
            .stroke = Some(Stroke {
            color: Color([0., 0., 0., 1.]),
            width: bad,
        });
        assert!(lc_render::render(&d, &d.sheets[0]).is_err());
    }
}
#[test]
fn callout_tails_support_all_sides_and_center_flag() {
    for tip in [[-20., 15.], [120., 15.], [30., -20.], [30., 80.]] {
        let mut s = Shape {
            natural_size: [100., 60.],
            fill: None,
            stroke: None,
            path: Path::Callout {
                tail_position: tip,
                tail_size: 10.,
                corner_radius: 5.,
                center_tail: false,
            },
            vertical: 0,
            nowrap: false,
            gradient: None,
        };
        let p = lc_render::path::render(&s).unwrap();
        assert!(
            p.bounds[0] <= tip[0]
                && p.bounds[1] <= tip[1]
                && p.bounds[2] >= tip[0]
                && p.bounds[3] >= tip[1]
        );
        if let Path::Callout { center_tail, .. } = &mut s.path {
            *center_tail = true;
        }
        assert_ne!(p.data, lc_render::path::render(&s).unwrap().data);
    }
}
#[test]
fn tiny_or_empty_sheets_have_valid_nonzero_canvas() {
    let d = Document {
        kind: lc_model::DocumentKind::Spreadsheet,
        estimated_view: false,
        verified_layout: None,
        preview: None,
        tables: Default::default(),
        texts: Default::default(),
        text_owners: Default::default(),
        text_boxes: Default::default(),
        id: 1,
        sheets: vec![],
        drawables: Default::default(),
        images: Default::default(),
        media: Default::default(),
        unsupported: vec![],
        unknown_type_ids: Default::default(),
        sheet_backgrounds: Default::default(),
        titles: Default::default(),
        list_labels: Default::default(),
    };
    let sheet = lc_model::Sheet {
        id: 2,
        drawables: vec![],
        name: None,
    };
    assert_eq!(
        lc_render::render(&d, &sheet).unwrap().view_box,
        [0., 0., 1., 1.]
    );
}

#[test]
fn tiny_callout_saturation_does_not_panic() {
    let s = Shape {
        natural_size: [7.935483535754165e-20, 1.289623749403558e-21],
        fill: None,
        stroke: None,
        path: Path::Callout {
            tail_position: [0., 0.],
            tail_size: 7.048153835738369e-13,
            corner_radius: 5.356513779991116e-34,
            center_tail: false,
        },
        vertical: 0,
        nowrap: false,
        gradient: None,
    };
    assert!(lc_render::path::render(&s).is_ok());
}

#[test]
fn tiny_natural_path_survives_large_geometry_scale() {
    use lc_model::shape::PathCommand;
    let mut d = document();
    let object = d.drawables.get_mut(&100).unwrap();
    object.observation.geometry.as_mut().unwrap().size = [100., 100.];
    object.shape = Some(Shape {
        natural_size: [1e-8, 1e-8],
        fill: Some(Color([0., 0., 0., 1.])),
        stroke: None,
        path: Path::Bezier(vec![
            PathCommand::Move([0., 0.]),
            PathCommand::Line([1e-8, 0.]),
            PathCommand::Line([1e-8, 1e-8]),
            PathCommand::Close,
        ]),
        vertical: 0,
        nowrap: false,
        gradient: None,
    });
    let svg = lc_render::render(&d, &d.sheets[0]).unwrap();
    assert!(svg.xml.contains("L 0.00000001 0 L 0.00000001 0.00000001"));
    assert!(svg.xml.contains("matrix(10000000000 0 0 10000000000 0 0)"));
    assert!(svg.view_box[2] < 1000. && svg.view_box[3] < 1000.);
}

#[test]
fn zero_axis_straight_strokes_remain_visible_without_division_by_zero() {
    use lc_model::shape::PathCommand;
    for size in [[7., 0.], [0., 2.]] {
        let mut d = document();
        let object = d.drawables.get_mut(&100).unwrap();
        object.observation.geometry.as_mut().unwrap().size = size;
        object.shape = Some(Shape {
            natural_size: size,
            fill: None,
            stroke: Some(Stroke {
                color: Color([0., 0., 0., 1.]),
                width: 2.,
            }),
            path: Path::Bezier(vec![PathCommand::Move([0., 0.]), PathCommand::Line(size)]),
            vertical: 0,
            nowrap: false,
            gradient: None,
        });
        let svg = lc_render::render(&d, &d.sheets[0]).unwrap();
        assert!(svg.xml.contains("stroke-width=\"2\""));
        assert!(!svg.xml.contains("NaN") && !svg.xml.contains("inf"));
        object_zero_axis_rejects_expansion(&mut d, if size[0] == 0. { 0 } else { 1 });
    }
}
fn object_zero_axis_rejects_expansion(d: &mut Document, axis: usize) {
    d.drawables
        .get_mut(&100)
        .unwrap()
        .observation
        .geometry
        .as_mut()
        .unwrap()
        .size[axis] = 1.;
    assert!(lc_render::render(d, &d.sheets[0]).is_err());
}

#[test]
fn fractional_and_zero_axis_natural_bounds_are_not_inflated() {
    use lc_model::shape::PathCommand;
    for size in [[0.5, 0.5], [0.5, 0.]] {
        let s = Shape {
            natural_size: size,
            fill: None,
            stroke: None,
            path: Path::Bezier(vec![PathCommand::Move([0., 0.]), PathCommand::Line(size)]),
            vertical: 0,
            nowrap: false,
            gradient: None,
        };
        let p = lc_render::path::render(&s).unwrap();
        assert_eq!(p.bounds, [0., 0., size[0], size[1]]);
    }
}
