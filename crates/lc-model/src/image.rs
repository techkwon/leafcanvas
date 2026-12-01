use crate::{mask::Mask, media::MediaRef};
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub gallery: Option<Gallery>,
    pub source: Option<MediaRef>,
    pub poster: Option<MediaRef>,
    pub mask: Option<Mask>,
    pub web_url: Option<String>,
    pub playable: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Gallery {
    /// Archive order; v1 displays the first image without changing the selection.
    pub images: Vec<MediaRef>,
}

use crate::{
    Document, DrawableKind, Unsupported,
    graph::Graph,
    media::{self, MediaCatalog, MediaKind},
};
use lc_container::{Error, Result};
use lc_schema as s;
fn observe(
    graph: &Graph<'_>,
    catalog: &MediaCatalog,
    id: u64,
    kind: DrawableKind,
) -> Result<Image> {
    let raw = crate::shape::body(graph, id)?;
    let movie = kind == DrawableKind::Media;
    let gallery = if movie {
        None
    } else {
        crate::geometry::bytes(raw, s::image_gallery::GALLERY)?
            .map(|b| read_gallery(graph, catalog, b))
            .transpose()?
    };
    let mut source = if let Some(gallery) = &gallery {
        gallery.images.first().cloned()
    } else {
        catalog.resolve(media::id(
            raw,
            if movie {
                s::media_source::DATA
            } else {
                s::image_source::DATA
            },
        )?)?
    };
    let preview = if gallery.is_some() {
        None
    } else {
        catalog.resolve(media::id(
            raw,
            if movie {
                s::media_source::POSTER
            } else {
                s::image_source::PREVIEW
            },
        )?)?
    };
    if gallery.is_none()
        && let Some(src) = &mut source
    {
        src.reduced = preview
            .as_ref()
            .filter(|p| p.entry != src.entry)
            .map(|p| p.entry);
    }
    let web = if movie {
        None
    } else {
        crate::geometry::bytes(raw, s::image_source::WEB)?
    };
    let (web_url, poster) = if let Some(b) = web {
        let url = media::text(b, s::web_source::URL)?.ok_or(Error::Corrupt("웹 주소 없음"))?;
        let poster = catalog
            .resolve(media::id(b, s::web_source::POSTER)?)?
            .or_else(|| source.clone());
        (Some(url), poster)
    } else {
        (None, if movie { preview } else { None })
    };
    if source.is_none() && poster.is_none() {
        return Err(Error::Corrupt("이미지 데이터 없음"));
    }
    let mask = if movie {
        None
    } else {
        media::id(raw, s::image_source::MASK)?
            .map(|id| crate::mask::observe(graph, id))
            .transpose()?
    };
    Ok(Image {
        gallery,
        source,
        poster,
        mask,
        web_url,
        playable: movie,
    })
}

fn read_gallery(graph: &Graph<'_>, catalog: &MediaCatalog, bytes: &[u8]) -> Result<Gallery> {
    let mut images = Vec::new();
    for reference in media::messages(bytes, s::gallery_list::ITEMS)? {
        if images.len() >= 4096 {
            return Err(Error::Limit);
        }
        let message = lc_wire::decode(&reference).map_err(|_| Error::Corrupt("갤러리 참조"))?;
        let values = s::reference::ID
            .values(&message)
            .map_err(|_| Error::Corrupt("갤러리 참조"))?;
        let [lc_wire::Value::Varint(id)] = values.as_slice() else {
            return Err(Error::Corrupt("갤러리 참조 ID"));
        };
        let part = graph
            .objects
            .get(id)
            .and_then(|o| o.records.first())
            .and_then(|i| graph.records.get(*i))
            .and_then(|r| r.parts.first())
            .ok_or(Error::Corrupt("갤러리 그림 기록 없음"))?;
        if part.type_id != s::gallery_picture::TYPE_ID {
            return Err(Error::Corrupt("갤러리 그림 기록 종류"));
        }
        let raw = crate::shape::body(graph, *id)?;
        let mut image = catalog
            .resolve(media::id(raw, s::gallery_picture::DATA)?)?
            .ok_or(Error::Corrupt("갤러리 이미지 없음"))?;
        image.reduced = catalog
            .resolve(media::id(raw, s::gallery_picture::PREVIEW)?)?
            .filter(|p| p.entry != image.entry)
            .map(|p| p.entry);
        images.push(image);
    }
    if images.is_empty() {
        return Err(Error::Corrupt("빈 갤러리"));
    }
    Ok(Gallery { images })
}
impl Document {
    /// Read local resources only. Source bytes and unknown fields stay untouched.
    pub fn resolve_media(
        &mut self,
        graph: &Graph<'_>,
        package: &lc_container::Package,
        source: &dyn lc_container::ByteSource,
    ) -> Result<()> {
        let catalog = MediaCatalog::load(graph, package, source)?;
        // A repeated resolution is idempotent; retain all unrelated unsupported entries.
        let ids: std::collections::BTreeSet<_> = self
            .drawables
            .values()
            .filter(|d| matches!(d.kind, DrawableKind::Image | DrawableKind::Media))
            .map(|d| d.id)
            .collect();
        self.unsupported.retain(|u| {
            !ids.contains(&u.object_id)
                || !matches!(
                    u.reason,
                    "not-in-v1"
                        | "decoder-needed"
                        | "playable-in-ui"
                        | "render-in-ui"
                        | "media-parse-error"
                )
        });
        self.images.clear();
        let mut membership = std::collections::BTreeMap::new();
        for sheet in &self.sheets {
            let mut todo = sheet.drawables.clone();
            let mut seen = std::collections::BTreeSet::new();
            while let Some(id) = todo.pop() {
                if !seen.insert(id) {
                    continue;
                }
                if seen.len() > 131072 {
                    return Err(Error::Limit);
                }
                membership.entry(id).or_insert(sheet.id);
                if let Some(d) = self.drawables.get(&id) {
                    todo.extend(&d.children);
                }
            }
        }
        for id in ids {
            let d = self
                .drawables
                .get(&id)
                .ok_or(Error::Corrupt("미디어 객체 없음"))?;
            let observed = observe(graph, &catalog, id, d.kind);
            let reason = match &observed {
                Err(_) => Some("media-parse-error"),
                Ok(image) if image.playable || image.web_url.is_some() => Some("playable-in-ui"),
                Ok(image) => match image.source.as_ref().map(|s| s.kind) {
                    Some(MediaKind::Png | MediaKind::Jpeg | MediaKind::Gif) => None,
                    Some(MediaKind::Pdf) => Some("render-in-ui"),
                    _ => Some("decoder-needed"),
                },
            };
            if let Some(reason) = reason {
                self.unsupported.push(Unsupported {
                    object_id: id,
                    sheet: membership.get(&id).copied(),
                    kind: d.kind,
                    reason,
                    bbox: d
                        .observation
                        .geometry
                        .map(|g| [g.position[0], g.position[1], g.size[0], g.size[1]]),
                });
            }
            if let Ok(image) = observed {
                self.images.insert(id, image);
            }
        }
        self.media = catalog;
        Ok(())
    }
}
