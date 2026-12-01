#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MediaKind {
    Png,
    Jpeg,
    Gif,
    Pdf,
    Tiff,
    Heif,
    Jp2,
    Movie,
    Audio,
    Unknown,
    Opaque,
}
impl MediaKind {
    pub fn inline_image(self) -> bool {
        matches!(self, Self::Png | Self::Jpeg | Self::Gif)
    }
    /// Generic family suffix; use `transport_type` when the original bytes exist.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Gif => "gif",
            Self::Pdf => "pdf",
            Self::Tiff => "tiff",
            Self::Heif => "heif",
            Self::Jp2 => "jp2",
            Self::Movie => "mp4",
            Self::Audio => "m4a",
            _ => "bin",
        }
    }
    /// Generic family MIME; use `transport_type` when the original bytes exist.
    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Pdf => "application/pdf",
            Self::Tiff => "image/tiff",
            Self::Heif => "image/heif",
            Self::Jp2 => "image/jp2",
            Self::Movie => "video/mp4",
            Self::Audio => "audio/mp4",
            _ => "application/octet-stream",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Gif => "GIF",
            Self::Pdf => "PDF",
            Self::Tiff => "TIFF",
            Self::Heif => "HEIF",
            Self::Jp2 => "JP2",
            Self::Movie => "동영상",
            Self::Audio => "오디오",
            Self::Opaque => "불투명 압축",
            Self::Unknown => "알 수 없음",
        }
    }
    pub fn sniff(b: &[u8]) -> Self {
        Self::from_signature(lc_container::sniff(b))
    }

    fn from_signature(signature: &str) -> Self {
        match signature {
            "PNG" => Self::Png,
            "JPEG" => Self::Jpeg,
            "GIF" => Self::Gif,
            "PDF" => Self::Pdf,
            "TIFF" => Self::Tiff,
            "HEIF" => Self::Heif,
            "JP2" => Self::Jp2,
            "동영상" => Self::Movie,
            "오디오" => Self::Audio,
            "불투명 압축" => Self::Opaque,
            _ => Self::Unknown,
        }
    }
}

/// MIME and filename suffix for unchanged bytes, retaining the media container.
/// The semantic family alone cannot distinguish QuickTime, MP4 and audio codecs.
pub fn transport_type(bytes: &[u8]) -> (&'static str, &'static str) {
    match MediaKind::sniff(bytes) {
        MediaKind::Movie => match bytes.get(8..12) {
            Some(b"qt  ") => ("video/quicktime", "mov"),
            Some(b"isom" | b"iso2" | b"mp41" | b"mp42" | b"avc1" | b"M4V ") => ("video/mp4", "mp4"),
            _ => ("application/octet-stream", "bin"),
        },
        MediaKind::Audio => {
            if bytes.starts_with(b"ID3") {
                ("audio/mpeg", "mp3")
            } else if bytes.starts_with(b"fLaC") {
                ("audio/flac", "flac")
            } else if bytes.starts_with(b"OggS") {
                // The stream may carry audio, video, or both.
                ("application/ogg", "ogg")
            } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") {
                ("audio/wav", "wav")
            } else if bytes.get(4..8) == Some(b"ftyp") && bytes.get(8..12) == Some(b"M4A ") {
                ("audio/mp4", "m4a")
            } else {
                ("application/octet-stream", "bin")
            }
        }
        kind => (kind.mime(), kind.extension()),
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct MediaRef {
    pub entry: usize,
    pub kind: MediaKind,
    pub reduced: Option<usize>,
}

use lc_container::{ByteSource, Error, Package, Result};
use lc_schema as s;
use lc_wire::Value;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Debug, Default)]
pub struct MediaCatalog {
    pub assets: BTreeMap<u64, MediaRef>,
    pub extensions: BTreeMap<u64, &'static str>,
    pub data_entries: usize,
    pub resolved_entries: usize,
}
pub(crate) fn messages(data: &[u8], f: s::FieldSpec) -> Result<Vec<Vec<u8>>> {
    let m = lc_wire::decode(data).map_err(|_| Error::Corrupt("미디어 와이어"))?;
    f.values(&m)
        .map_err(|_| Error::Corrupt("미디어 필드"))?
        .into_iter()
        .map(|v| match v {
            Value::Bytes(b) => Ok(b.to_vec()),
            _ => Err(Error::Corrupt("미디어 메시지")),
        })
        .collect()
}
pub(crate) fn id(data: &[u8], f: s::FieldSpec) -> Result<Option<u64>> {
    let Some(b) = crate::geometry::bytes(data, f)? else {
        return Ok(None);
    };
    let m = lc_wire::decode(b).map_err(|_| Error::Corrupt("데이터 참조 와이어"))?;
    let values = s::reference::ID
        .values(&m)
        .map_err(|_| Error::Corrupt("데이터 참조"))?;
    match values.as_slice() {
        [Value::Varint(n)] => Ok(Some(*n)),
        _ => Err(Error::Corrupt("데이터 ID")),
    }
}
pub(crate) fn text(data: &[u8], f: s::FieldSpec) -> Result<Option<String>> {
    crate::geometry::bytes(data, f)?
        .map(|b| {
            std::str::from_utf8(b)
                .map(str::to_owned)
                .map_err(|_| Error::Corrupt("미디어 문자열 부호화"))
        })
        .transpose()
}
fn extension(name: &str) -> &'static str {
    match name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "png",
        "jpg" => "jpg",
        "jpeg" => "jpeg",
        "gif" => "gif",
        "heif" | "heic" => "heif",
        "pdf" => "pdf",
        "jp2" => "jp2",
        "tif" | "tiff" => "tiff",
        _ => "기타",
    }
}
impl MediaCatalog {
    pub fn load(g: &crate::graph::Graph<'_>, p: &Package, source: &dyn ByteSource) -> Result<Self> {
        let mut catalog = Self {
            data_entries: p
                .entries
                .iter()
                .filter(|e| e.name.starts_with("Data/") && !e.name.ends_with('/'))
                .count(),
            ..Default::default()
        };
        let mut ids = BTreeSet::new();
        let mut resolved = BTreeSet::new();
        for record in &g.records {
            for part in &record.parts {
                if part.type_id != s::package_index::TYPE_ID {
                    continue;
                }
                for b in messages(part.payload, s::asset_catalog::ASSETS)? {
                    let m = lc_wire::decode(&b).map_err(|_| Error::Corrupt("자원 와이어"))?;
                    let vs = s::asset_record::ID
                        .values(&m)
                        .map_err(|_| Error::Corrupt("자원 ID"))?;
                    let [Value::Varint(id)] = vs.as_slice() else {
                        return Err(Error::Corrupt("자원 ID 누락"));
                    };
                    if !ids.insert(*id) {
                        return Err(Error::Corrupt("중복 데이터 ID"));
                    }
                    let Some(file) = text(&b, s::asset_record::FILE)? else {
                        continue;
                    };
                    let mut matches = p.find_indexed(&format!("Data/{file}"));
                    let Some((index, _)) = matches.next() else {
                        continue;
                    };
                    if matches.next().is_some() {
                        return Err(Error::Corrupt("정규화된 미디어 이름 중복"));
                    }
                    let kind = MediaKind::from_signature(p.media_label(source, index)?);
                    catalog.assets.insert(
                        *id,
                        MediaRef {
                            entry: index,
                            kind,
                            reduced: None,
                        },
                    );
                    catalog.extensions.insert(*id, extension(&file));
                    resolved.insert(index);
                }
            }
        }
        catalog.resolved_entries = resolved.len();
        Ok(catalog)
    }
    pub(crate) fn resolve(&self, id: Option<u64>) -> Result<Option<MediaRef>> {
        id.map(|id| {
            self.assets
                .get(&id)
                .cloned()
                .ok_or(Error::Corrupt("미디어 데이터 참조 없음"))
        })
        .transpose()
    }
}
