//! Local references and inert UI hints; no URL is requested by the SVG.
use crate::{
    path,
    scene::{IDENTITY, finite, multiply, number, numbers},
};
use lc_container::{Error, Result};
use lc_model::{
    image::Image,
    media::{MediaKind, MediaRef},
};
use std::collections::BTreeSet;

pub(crate) struct RenderedMedia {
    pub xml: String,
    pub entries: BTreeSet<usize>,
}

fn escape(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c == '\t'
                || c == '\n'
                || c == '\r'
                || (c >= ' ' && c != '\u{fffe}' && c != '\u{ffff}') =>
            {
                out.push(c)
            }
            _ => out.push('\u{fffd}'),
        }
    }
    out
}

fn reference(xml: &mut String, entries: &mut BTreeSet<usize>, attr: &str, entry: usize) {
    entries.insert(entry);
    xml.push_str(&format!(" {attr}=\"lcmedia:{entry}\""));
}

fn picture(xml: &mut String, entries: &mut BTreeSet<usize>, media: &MediaRef, size: [f64; 2]) {
    xml.push_str("<image");
    reference(xml, entries, "href", media.entry);
    xml.push_str(&format!(
        " width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\"/>\n",
        number(size[0]),
        number(size[1])
    ));
}

#[cfg(test)]
fn render(id: u64, image: &Image, size: [f64; 2]) -> Result<RenderedMedia> {
    render_with_converted(id, image, size, &BTreeSet::new())
}

pub(crate) fn render_with_converted(
    id: u64,
    image: &Image,
    size: [f64; 2],
    converted: &BTreeSet<usize>,
) -> Result<RenderedMedia> {
    finite(size)?;
    let mut xml = String::new();
    let mut entries = BTreeSet::new();
    let source = image.source.as_ref();
    let status = if image.web_url.is_some() {
        "web-video"
    } else if image.playable {
        "playable-in-ui"
    } else if source.is_some_and(|m| converted.contains(&m.entry)) {
        "converted"
    } else {
        match source.map(|m| m.kind) {
            Some(MediaKind::Png | MediaKind::Jpeg | MediaKind::Gif) => "direct",
            Some(MediaKind::Pdf) => "render-in-ui",
            Some(MediaKind::Tiff | MediaKind::Heif | MediaKind::Jp2) => "decoder-needed",
            _ => "unresolved",
        }
    };
    xml.push_str(&format!("<g data-lc-status=\"{status}\""));
    if let Some(gallery) = &image.gallery {
        xml.push_str(&format!(
            " data-lc-gallery-count=\"{}\"",
            gallery.images.len()
        ));
    }
    if let Some(source) = source {
        xml.push_str(&format!(
            " data-lc-kind=\"{}\"",
            escape(source.kind.label())
        ));
        reference(&mut xml, &mut entries, "data-lc-media", source.entry);
        if let Some(preview) = source.reduced {
            reference(&mut xml, &mut entries, "data-lc-preview", preview);
        }
    }
    if let Some(url) = &image.web_url {
        xml.push_str(&format!(" data-lc-url=\"{}\"", escape(url)));
    }
    if let Some(poster) = &image.poster {
        reference(&mut xml, &mut entries, "data-lc-poster", poster.entry);
    }
    xml.push_str(">\n");
    if let Some(mask) = &image.mask {
        let rendered = path::render(&mask.shape)?;
        let mask_size = mask.geometry.map(|g| g.size).unwrap_or(size);
        finite(mask_size)?;
        let mut scale = IDENTITY;
        for (axis, index) in [(0, 0), (1, 3)] {
            if mask_size[axis] < 0. || mask.shape.natural_size[axis] < 0. {
                return Err(Error::Corrupt("음수 마스크 크기"));
            }
            scale[index] = if mask.shape.natural_size[axis] == 0. {
                if mask_size[axis] != 0. {
                    return Err(Error::Corrupt("영 기준 마스크 축"));
                }
                1.
            } else {
                mask_size[axis] / mask.shape.natural_size[axis]
            };
        }
        let local = match mask.geometry {
            Some(g) => lc_model::group::local_matrix(&g)?,
            None => IDENTITY,
        };
        let transform = multiply(local, scale)?;
        xml.push_str(&format!("<defs><clipPath id=\"lc-mask-{id}\" clipPathUnits=\"userSpaceOnUse\"><path transform=\"matrix({})\" d=\"{}\"/></clipPath></defs>\n<g clip-path=\"url(#lc-mask-{id})\">\n", numbers(&transform), rendered.data));
    }
    let shown = if image.web_url.is_some() || image.playable {
        image
            .poster
            .as_ref()
            .filter(|p| p.kind.inline_image() || converted.contains(&p.entry))
    } else {
        source.filter(|p| p.kind.inline_image() || converted.contains(&p.entry))
    };
    if let Some(shown) = shown {
        picture(&mut xml, &mut entries, shown, size);
    } else {
        xml.push_str(&format!("<rect width=\"{}\" height=\"{}\" fill=\"#eee\" stroke=\"#777\" stroke-dasharray=\"4 3\"/>\n",number(size[0]),number(size[1])));
    }
    if image.mask.is_some() {
        xml.push_str("</g>\n");
    }
    let label = match status {
        "web-video" => "웹 비디오",
        "playable-in-ui" => "앱에서 재생",
        "render-in-ui" => "PDF: 앱에서 표시",
        "decoder-needed" => "이미지 디코더 필요",
        "unresolved" => "미디어 참조 없음",
        _ => "",
    };
    if !label.is_empty() {
        xml.push_str(&format!(
            "<text x=\"2\" y=\"14\" font-family=\"sans-serif\" font-size=\"12\">{label}</text>\n"
        ));
    }
    if let Some(gallery) = &image.gallery {
        xml.push_str(&format!("<text x=\"2\" y=\"28\" font-family=\"sans-serif\" font-size=\"12\">갤러리: {}장</text>\n", gallery.images.len()));
    }
    xml.push_str("</g>\n");
    Ok(RenderedMedia { xml, entries })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use lc_model::{
        mask::Mask,
        shape::{Path, Shape},
    };

    fn image(kind: MediaKind) -> Image {
        Image {
            gallery: None,
            source: Some(MediaRef {
                entry: 7,
                kind,
                reduced: None,
            }),
            poster: None,
            mask: None,
            web_url: None,
            playable: false,
        }
    }

    #[test]
    fn direct_images_and_ui_placeholders_keep_distinct_statuses() {
        for kind in [MediaKind::Png, MediaKind::Jpeg, MediaKind::Gif] {
            let rendered = render(1, &image(kind), [30., 40.]).unwrap();
            assert!(rendered.xml.contains("<image href=\"lcmedia:7\""));
            assert!(rendered.xml.contains("data-lc-status=\"direct\""));
            assert_eq!(rendered.entries.into_iter().collect::<Vec<_>>(), [7]);
        }
        for (kind, status) in [
            (MediaKind::Pdf, "render-in-ui"),
            (MediaKind::Tiff, "decoder-needed"),
            (MediaKind::Heif, "decoder-needed"),
            (MediaKind::Jp2, "decoder-needed"),
        ] {
            let rendered = render(1, &image(kind), [30., 40.]).unwrap();
            assert!(!rendered.xml.contains("<image"));
            assert!(
                rendered
                    .xml
                    .contains(&format!("data-lc-status=\"{status}\""))
            );
            assert!(rendered.xml.contains("data-lc-media=\"lcmedia:7\""));
        }
    }

    #[test]
    fn masks_clip_images_and_reject_nonfinite_sizes() {
        let mut image = image(MediaKind::Png);
        image.mask = Some(Mask {
            shape: Shape {
                path: Path::RoundedRect { radius: 2. },
                natural_size: [10., 20.],
                fill: None,
                stroke: None,
                vertical: 0,
                nowrap: false,
                gradient: None,
            },
            geometry: None,
        });
        let rendered = render(19, &image, [20., 40.]).unwrap();
        assert!(rendered.xml.contains("clipPath id=\"lc-mask-19\""));
        assert!(rendered.xml.contains("matrix(2 0 0 2 0 0)"));
        assert!(rendered.xml.contains("clip-path=\"url(#lc-mask-19)\""));
        image.mask.as_mut().unwrap().shape.natural_size[0] = f64::NAN;
        assert!(render(19, &image, [20., 40.]).is_err());
    }

    #[test]
    fn web_urls_are_escaped_inert_metadata_with_poster_and_badge() {
        let mut image = image(MediaKind::Movie);
        image.playable = true;
        image.poster = Some(MediaRef {
            entry: 8,
            kind: MediaKind::Jpeg,
            reduced: None,
        });
        image.web_url = Some("https://example.invalid/?x=\"/><script>&y='".to_owned());
        let rendered = render(1, &image, [30., 40.]).unwrap();
        assert!(rendered.xml.contains(
            "data-lc-url=\"https://example.invalid/?x=&quot;/&gt;&lt;script&gt;&amp;y=&apos;\""
        ));
        assert!(!rendered.xml.contains("href=\"https:") && !rendered.xml.contains("<script>"));
        assert!(rendered.xml.contains("<image href=\"lcmedia:8\""));
        assert!(rendered.xml.contains("웹 비디오"));
        assert_eq!(rendered.entries.into_iter().collect::<Vec<_>>(), [7, 8]);
        image.web_url = None;
        assert!(
            render(1, &image, [30., 40.])
                .unwrap()
                .xml
                .contains("playable-in-ui")
        );
    }

    #[test]
    fn web_url_metadata_replaces_xml_invalid_characters_and_keeps_valid_scalars() {
        let mut image = image(MediaKind::Png);
        image.web_url = Some("https://example.invalid/\0\u{1}\u{b}\u{1f}\u{fffe}\u{ffff}\t\n\r한😀\u{1fffe}\u{10ffff}".to_owned());
        let rendered = render(1, &image, [30., 40.]).unwrap();
        assert!(rendered.xml.contains(
            "data-lc-url=\"https://example.invalid/������\t\n\r한😀\u{1fffe}\u{10ffff}\""
        ));
        for invalid in ['\0', '\u{1}', '\u{b}', '\u{1f}', '\u{fffe}', '\u{ffff}'] {
            assert!(!rendered.xml.contains(invalid));
        }
        assert!(!rendered.xml.contains("href=\"https:"));
    }
}
