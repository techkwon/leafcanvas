use crate::{geometry::Geometry, shape::Shape};
#[derive(Debug, Clone, PartialEq)]
pub struct Mask {
    pub shape: Shape,
    pub geometry: Option<Geometry>,
}

/// Mask objects use their own local placement, plus the shared path source.
pub(crate) fn observe(graph: &crate::graph::Graph<'_>, id: u64) -> lc_container::Result<Mask> {
    let part = graph
        .objects
        .get(&id)
        .and_then(|o| o.records.first())
        .and_then(|i| graph.records.get(*i))
        .and_then(|r| r.parts.first())
        .ok_or(lc_container::Error::Corrupt("마스크 객체 없음"))?;
    if part.type_id != lc_schema::mask_source::TYPE_ID {
        return Err(lc_container::Error::Corrupt("마스크 대상 종류"));
    }
    let raw = part.payload;
    let src = crate::geometry::bytes(raw, lc_schema::mask_source::PATH)?
        .ok_or(lc_container::Error::Corrupt("마스크 경로 없음"))?;
    let (shape, flips) = crate::shape::from_source(src)?;
    let mut geometry = crate::geometry::observe(graph, id, crate::DrawableKind::Image)?.geometry;
    if let Some(g) = &mut geometry {
        g.flip_x = flips[0];
        g.flip_y = flips[1];
    }
    Ok(Mask { shape, geometry })
}
