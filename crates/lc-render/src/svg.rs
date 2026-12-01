//! Per-sheet deterministic SVG; object wrappers retain source identity and order.
use crate::{
    path,
    scene::{Bounds, IDENTITY, Matrix, finite, multiply, number, numbers},
};
use lc_container::{Error, Result};
use lc_model::{Document, DocumentKind, Drawable, DrawableKind, Sheet, layout::VerifiedLayout};
use std::collections::{BTreeMap, BTreeSet};
pub struct RenderedSheet {
    pub xml: String,
    pub view_box: [f64; 4],
    pub object_ids: Vec<u64>,
    /// Referenced package entries, in numeric order, for local media transports.
    pub media_entries: Vec<usize>,
}
fn color(c: lc_model::shape::Color) -> Result<(String, String)> {
    finite(c.0)?;
    if c.0.iter().any(|v| !(0. ..=1.).contains(v)) {
        return Err(Error::Corrupt("색상 범위"));
    }
    Ok((
        format!(
            "rgb({} {} {})",
            number(c.0[0] * 255.),
            number(c.0[1] * 255.),
            number(c.0[2] * 255.)
        ),
        number(c.0[3]),
    ))
}
fn axis_scale(geometry: f64, natural: f64) -> Result<f64> {
    if natural == 0. {
        if geometry == 0. {
            Ok(1.)
        } else {
            Err(Error::Corrupt("영 기준 축의 크기 변경"))
        }
    } else {
        Ok(finite([geometry / natural])?[0])
    }
}
struct Scene<'a> {
    doc: &'a Document,
    converted: &'a BTreeSet<usize>,
    body: String,
    bounds: Bounds,
    seen: BTreeSet<u64>,
    active: BTreeSet<u64>,
    ids: Vec<u64>,
    media_entries: BTreeSet<usize>,
}
impl Scene<'_> {
    fn object(
        &mut self,
        id: u64,
        parent: Matrix,
        depth: usize,
        unresolved_order: bool,
    ) -> Result<()> {
        if depth > 64 || self.ids.len() > 131072 {
            return Err(Error::Limit);
        }
        if self.active.contains(&id) {
            if self.doc.estimated_view {
                self.body.push_str(&format!(
                    "<g data-lc-cycle=\"{id}\"><title>그룹 순환</title></g>\n"
                ));
                return Ok(());
            }
            return Err(Error::Corrupt("그룹 순환"));
        }
        if !self.seen.insert(id) {
            return Ok(());
        }
        let d = self
            .doc
            .drawables
            .get(&id)
            .ok_or(Error::Corrupt("그릴 객체 없음"))?;
        self.active.insert(id);
        self.ids.push(id);
        let geometry = d.observation.geometry;
        let order = if unresolved_order {
            "unresolved"
        } else {
            "listed"
        };
        let local = match geometry {
            Some(g) => lc_model::group::local_matrix(&g)?,
            None => IDENTITY,
        };
        let world = multiply(parent, local)?;
        self.body.push_str(&format!("<g data-lc-id=\"{id}\" data-lc-locked=\"{}\" data-lc-order=\"{order}\" transform=\"matrix({})\">\n",d.observation.locked,numbers(&local)));
        if let Some(g) = geometry {
            finite(g.size)?;
            if g.size.iter().any(|v| *v < 0.) {
                return Err(Error::Corrupt("음수 렌더링 크기"));
            }
            if let Some(shape) = &d.shape {
                let p = path::render(shape)?;
                let scale = [
                    axis_scale(g.size[0], shape.natural_size[0])?,
                    0.,
                    0.,
                    axis_scale(g.size[1], shape.natural_size[1])?,
                    0.,
                    0.,
                ];
                let (mut fill, fill_alpha) = match shape.fill {
                    Some(c) => color(c)?,
                    None => ("none".to_owned(), "1".to_owned()),
                };
                if let Some(blend) = &shape.gradient {
                    // The line runs through the centre of the bounds in the stored direction.
                    finite([blend.angle_degrees])?;
                    let (sin, cos) = blend.angle_degrees.to_radians().sin_cos();
                    self.body.push_str(&format!(
                        "<defs><linearGradient id=\"lc-blend-{id}\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\">",
                        number(0.5 - cos / 2.),
                        number(0.5 + sin / 2.),
                        number(0.5 + cos / 2.),
                        number(0.5 - sin / 2.)
                    ));
                    for (at, c) in &blend.stops {
                        finite([*at])?;
                        let (c, alpha) = color(*c)?;
                        self.body.push_str(&format!(
                            "<stop offset=\"{}\" stop-color=\"{c}\" stop-opacity=\"{alpha}\"/>",
                            number(*at)
                        ));
                    }
                    self.body.push_str("</linearGradient></defs>\n");
                    fill = format!("url(#lc-blend-{id})");
                }
                let (stroke, stroke_alpha, width) = match &shape.stroke {
                    Some(s) => {
                        finite([s.width])?;
                        if s.width < 0. {
                            return Err(Error::Corrupt("음수 선 굵기"));
                        }
                        let (c, a) = color(s.color)?;
                        (c, a, s.width)
                    }
                    None => ("none".to_owned(), "1".to_owned(), 0.),
                };
                self.body.push_str(&format!("<path transform=\"matrix({})\" d=\"{}\" fill=\"{fill}\" fill-opacity=\"{fill_alpha}\" stroke=\"{stroke}\" stroke-opacity=\"{stroke_alpha}\" stroke-width=\"{}\" stroke-linejoin=\"round\" stroke-linecap=\"round\"/>\n",numbers(&scale),p.data,number(width)));
                let b = p.bounds;
                let pad = width / 2.;
                self.bounds.rect(
                    multiply(world, scale)?,
                    [b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad],
                )?;
            } else if let Some(table) = self.doc.tables.get(&id) {
                let table = crate::table::render(table, g.size)?;
                self.body.push_str(&table.xml);
                self.bounds.rect(world, table.bounds)?;
            } else if let Some(image) = self.doc.images.get(&id) {
                let media = crate::media::render_with_converted(id, image, g.size, self.converted)?;
                self.body.push_str(&media.xml);
                self.media_entries.extend(media.entries);
                self.bounds.rect(world, [0., 0., g.size[0], g.size[1]])?;
            } else if d.kind != DrawableKind::Group
                && !self
                    .doc
                    .text_owners
                    .get(&id)
                    .is_some_and(|sid| self.doc.texts.contains_key(sid))
            {
                // Unresolved object kinds remain explicit placeholders.
                self.body.push_str(&format!("<rect width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"#777\" stroke-width=\"1\" stroke-dasharray=\"4 3\"/><title>{}</title>\n",number(g.size[0]),number(g.size[1]),d.kind.label()));
                self.bounds
                    .rect(world, [-0.5, -0.5, g.size[0] + 0.5, g.size[1] + 0.5])?;
            }
            if let Some(storage) = self
                .doc
                .text_owners
                .get(&id)
                .and_then(|sid| self.doc.texts.get(sid))
            {
                let (vertical, nowrap) = d
                    .shape
                    .as_ref()
                    .map_or((0, false), |shape| (shape.vertical, shape.nowrap));
                let labels = self.doc.list_labels.get(&storage.id).map(Vec::as_slice);
                self.body.push_str(&crate::text::render(
                    storage, g.size, vertical, nowrap, labels,
                )?);
            }
            if let Some(title) = self
                .doc
                .titles
                .get(&id)
                .and_then(|sid| self.doc.texts.get(sid))
            {
                // The title sits above its owner's outline, clear of the line
                // drawn around it, across the owner's width.
                let line = d
                    .shape
                    .as_ref()
                    .and_then(|shape| shape.stroke.as_ref())
                    .map_or(0., |stroke| stroke.width);
                let lift = crate::text::estimate(title)?[1] + line / 2. + 8.;
                self.body.push_str(&format!(
                    "<g data-lc-title=\"true\" transform=\"translate(0 {})\">{}</g>\n",
                    number(-lift),
                    crate::text::render(title, [g.size[0], 0.], 0, false, None)?
                ));
                self.bounds.rect(world, [0., -lift, g.size[0], lift])?;
            }
            // Include geometry even for empty or unsupported groups.
            self.bounds.rect(world, [0., 0., g.size[0], g.size[1]])?;
        }
        for child in &d.children {
            self.object(*child, world, depth + 1, false)?;
        }
        for child in &d.owned_strokes {
            if !d.children.contains(child) {
                self.object(*child, world, depth + 1, true)?;
            }
        }
        self.body.push_str("</g>\n");
        self.active.remove(&id);
        if self.body.len() > 64 * 1024 * 1024 {
            return Err(Error::Limit);
        }
        Ok(())
    }
}
pub fn render(document: &Document, sheet: &Sheet) -> Result<RenderedSheet> {
    render_with_converted_media(document, sheet, &BTreeSet::new())
}

/// Prepare read-only placeholder records for a verified primary list and
/// return the first reachable slide for each rendered object.
pub fn prepare_primary_presentation(document: &mut Document) -> Result<Option<BTreeMap<u64, u64>>> {
    let (DocumentKind::Presentation, Some(VerifiedLayout::Presentation(deck))) =
        (document.kind, &document.verified_layout)
    else {
        return Ok(None);
    };
    let mut pending: Vec<_> = deck
        .slides
        .iter()
        .rev()
        .flat_map(|slide| slide.drawables.iter().rev().map(move |&id| (id, slide.id)))
        .collect();
    let mut membership = BTreeMap::new();
    let mut remaining = 131_072usize
        .checked_sub(pending.len())
        .ok_or(Error::Limit)?;
    while let Some((id, slide)) = pending.pop() {
        if membership.contains_key(&id) {
            continue;
        }
        membership.insert(id, slide);
        if let Some(object) = document.drawables.get(&id) {
            let children = object.children.len() + object.owned_strokes.len();
            remaining = remaining.checked_sub(children).ok_or(Error::Limit)?;
            pending.extend(
                object
                    .children
                    .iter()
                    .chain(&object.owned_strokes)
                    .rev()
                    .map(|&child| (child, slide)),
            );
        } else {
            // Preserve the reference without inventing a source type or placement.
            document.drawables.insert(
                id,
                Drawable {
                    id,
                    type_id: 0,
                    kind: DrawableKind::Unknown,
                    children: Vec::new(),
                    editable: false,
                    observation: Default::default(),
                    shape: None,
                    owned_strokes: Vec::new(),
                },
            );
        }
    }
    Ok(Some(membership))
}

/// Render a verified primary slot, including a notice when object positions
/// are unavailable. The notice is separate from source geometry.
pub fn render_primary_with_converted_media(
    document: &Document,
    sheet: &Sheet,
    converted: &BTreeSet<usize>,
) -> Result<RenderedSheet> {
    let mut rendered = render_with_converted_media(document, sheet, converted)?;
    let unresolved = rendered
        .object_ids
        .iter()
        .filter(|id| {
            document.drawables.get(id).is_some_and(|object| {
                object.kind == DrawableKind::Unknown && object.observation.geometry.is_none()
            })
        })
        .count();
    if unresolved != 0 {
        let [x, y, width, height] = rendered.view_box;
        let width = width.max(520.);
        let top = y - 72.;
        let height = height + 72.;
        let start = rendered
            .xml
            .find("<svg ")
            .ok_or(Error::Corrupt("SVG 루트 없음"))?;
        let end = start
            + rendered.xml[start..]
                .find('>')
                .ok_or(Error::Corrupt("SVG 루트 없음"))?
            + 1;
        let header = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{x} {top} {width} {height}\" width=\"{width}pt\" height=\"{height}pt\">\n<g data-lc-unresolved-count=\"{unresolved}\"><rect x=\"{x}\" y=\"{top}\" width=\"{width}\" height=\"72\" fill=\"#fff4dc\"/><text x=\"{}\" y=\"{}\" font-family=\"sans-serif\" font-size=\"16\" fill=\"#54412b\">미해석 객체 {unresolved}개 · 위치와 크기 미확인</text><text x=\"{}\" y=\"{}\" font-family=\"sans-serif\" font-size=\"12\" fill=\"#54412b\">테마와 원본 화면의 일치는 확인 대기입니다.</text></g>\n",
            x + 12.,
            top + 28.,
            x + 12.,
            top + 51.,
        );
        rendered.xml.replace_range(start..end, &header);
        rendered.view_box = [x, top, width, height];
    }
    Ok(rendered)
}

/// Caller-owned entry IDs whose local transport has been converted to PNG.
/// This only selects image rendering; no decoding or archive I/O occurs here.
pub fn render_with_converted_media(
    document: &Document,
    sheet: &Sheet,
    converted: &BTreeSet<usize>,
) -> Result<RenderedSheet> {
    if let Some(preview) = &document.preview
        && preview.sheet == sheet.id
    {
        finite(preview.size)?;
        if preview.size.iter().any(|n| *n <= 0. || *n > 1_000_000.) {
            return Err(Error::Corrupt("미리보기 크기"));
        }
        let [width, height] = preview.size;
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {} {}\" width=\"{}pt\" height=\"{}pt\">\n<metadata>추정 보기</metadata>\n<image data-lc-preview=\"true\" href=\"lcmedia:{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"xMidYMid meet\"/>\n</svg>\n",
            number(width),
            number(height),
            number(width),
            number(height),
            preview.entry,
            number(width),
            number(height)
        );
        return Ok(RenderedSheet {
            xml,
            view_box: [0., 0., width, height],
            object_ids: Vec::new(),
            media_entries: vec![preview.entry],
        });
    }
    let mut scene = Scene {
        doc: document,
        converted,
        body: String::new(),
        bounds: Bounds::default(),
        seen: BTreeSet::new(),
        active: BTreeSet::new(),
        ids: Vec::new(),
        media_entries: BTreeSet::new(),
    };
    for id in &sheet.drawables {
        scene.object(*id, IDENTITY, 0, false)?;
    }
    let view_box = scene.bounds.view_box()?;
    if let Some([r, g, b]) = document.sheet_backgrounds.get(&sheet.id) {
        // The sheet's own colour lies behind everything and takes no clicks.
        scene.body.insert_str(
            0,
            &format!(
                "<rect data-lc-background=\"true\" pointer-events=\"none\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"rgb({r},{g},{b})\"/>\n",
                number(view_box[0]),
                number(view_box[1]),
                number(view_box[2]),
                number(view_box[3])
            ),
        );
    }
    if document.estimated_view {
        scene.body.insert_str(0, "<metadata>추정 보기</metadata>\n");
    }
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{}\" width=\"{}pt\" height=\"{}pt\">\n{}</svg>\n",
        numbers(&view_box),
        number(view_box[2]),
        number(view_box[3]),
        scene.body
    );
    Ok(RenderedSheet {
        xml,
        view_box,
        object_ids: scene.ids,
        media_entries: scene.media_entries.into_iter().collect(),
    })
}
