//! Local-only codec acceptance checks. No media bytes, names or text leave here.
use lc_container::{ByteSource, Package};
use lc_model::{Document, media::MediaKind};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::{Command, Stdio},
};

#[derive(Default)]
pub struct Counts {
    pub required: usize,
    pub references: usize,
    pub displayable: usize,
    pub tiff: usize,
    pub heif_missing: usize,
}

impl Counts {
    pub fn add(&mut self, other: Self) {
        self.required += other.required;
        self.references += other.references;
        self.displayable += other.displayable;
        self.tiff += other.tiff;
        self.heif_missing += other.heif_missing;
    }

    pub fn verify(&self) -> Result<(), String> {
        if self.required != 10
            || self.references == 0
            || self.references != self.displayable
            || self.tiff != 1
            || self.heif_missing != 9
        {
            return Err("Phase13 이미지 수용 개수 불일치".into());
        }
        println!(
            "Phase13 통과: C4필수파일={} 이미지참조={} 표시가능={} 구형TIFF변환={} HEIF자리표시={} HEIF해독=0 JP2해독=0",
            self.required, self.references, self.displayable, self.tiff, self.heif_missing
        );
        Ok(())
    }
}

pub fn check(
    source: &dyn ByteSource,
    package: &Package,
    document: &Document,
    row: &toml::Table,
    sha: &str,
    cli: &Path,
    path: &Path,
) -> Result<Counts, String> {
    let required = row.get("required").and_then(toml::Value::as_bool) == Some(true);
    let legacy = row.get("legacy").and_then(toml::Value::as_bool) == Some(true);
    let publisher = sha == "sample-01";
    let mut counts = Counts {
        required: usize::from(required),
        ..Default::default()
    };
    let mut refs = Vec::new();
    if document.drawables.values().any(|drawable| {
        matches!(
            drawable.kind,
            lc_model::DrawableKind::Image | lc_model::DrawableKind::Media
        ) && !document.images.contains_key(&drawable.id)
    }) {
        return Err("Phase13 이미지 객체 해석 누락".into());
    }
    for image in document.images.values() {
        if let Some(gallery) = &image.gallery {
            refs.extend(gallery.images.iter().map(|r| r.entry));
            if let Some(source) = &image.source
                && !gallery.images.iter().any(|r| r.entry == source.entry)
            {
                refs.push(source.entry);
            }
        } else if let Some(source) = &image.source {
            refs.push(source.entry);
        } else if image.poster.is_none() && !image.playable {
            return Err("Phase13 이미지 참조 누락".into());
        }
        if let Some(poster) = &image.poster {
            refs.push(poster.entry);
        }
    }
    if let Some(preview) = &document.preview {
        refs.push(preview.entry);
    }
    let mut candidates: BTreeSet<_> = refs.iter().copied().collect();
    // Also exercise archived TIFF data and the publisher's nine distinct HEIF
    // entries, even when a resource is not represented by an image drawable.
    candidates.extend(
        package
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.name.starts_with("Data/") && !e.name.ends_with('/'))
            .map(|(index, _)| index),
    );
    let mut statuses = BTreeMap::new();
    let mut kinds = BTreeMap::new();
    let mut cache = lc_codecs::Cache::default();
    for index in candidates {
        let entry = package
            .entries
            .get(index)
            .ok_or("Phase13 미디어 항목 누락")?;
        // Stored prefixes suffice for all direct/missing codecs. TIFF alone is
        // loaded completely; legacy deflate is bounded and CRC checked.
        let bytes = if entry.method == 0 {
            let mut prefix = vec![0; entry.compressed_size.min(64) as usize];
            source
                .read_at(entry.data_offset, &mut prefix)
                .map_err(|_| "Phase13 미디어 읽기 실패")?;
            if MediaKind::sniff(&prefix) == MediaKind::Tiff {
                if entry.compressed_size > lc_codecs::MAX_BUFFER_BYTES as u64
                    || entry.uncompressed_size > lc_codecs::MAX_BUFFER_BYTES as u64
                {
                    return Err("Phase13 TIFF 크기 제한 초과".into());
                }
                lc_legacy::inflate::entry(source, entry).map_err(|_| "Phase13 TIFF 읽기 실패")?
            } else {
                prefix
            }
        } else {
            lc_legacy::inflate::entry(source, entry).map_err(|_| "Phase13 압축 미디어 읽기 실패")?
        };
        let kind = MediaKind::sniff(&bytes);
        kinds.insert(index, kind);
        let displayable = match kind {
            MediaKind::Png | MediaKind::Jpeg | MediaKind::Gif | MediaKind::Pdf => true,
            MediaKind::Tiff => {
                let converted = cache
                    .convert(&bytes)
                    .map_err(|_| "Phase13 TIFF 변환 실패")?;
                if converted.width == 0
                    || converted.height == 0
                    || !converted.png.starts_with(b"\x89PNG\r\n\x1a\n")
                    || converted.png.get(16..20) != Some(converted.width.to_be_bytes().as_slice())
                    || converted.png.get(20..24) != Some(converted.height.to_be_bytes().as_slice())
                {
                    return Err("Phase13 변환 PNG 크기 불일치".into());
                }
                if legacy {
                    counts.tiff += 1;
                }
                true
            }
            MediaKind::Heif | MediaKind::Jp2 => {
                if !matches!(
                    lc_codecs::convert(&bytes),
                    Err(lc_codecs::CodecError::DecoderMissing)
                ) {
                    return Err("Phase13 보류 코덱 정책 위반".into());
                }
                if publisher && kind == MediaKind::Heif {
                    counts.heif_missing += 1;
                }
                false
            }
            MediaKind::Movie | MediaKind::Audio => true,
            _ => false,
        };
        statuses.insert(index, displayable);
    }
    if required {
        counts.references = refs.len();
        counts.displayable = refs
            .iter()
            .filter(|entry| statuses.get(entry) == Some(&true))
            .count();
        if counts.references != counts.displayable {
            return Err("Phase13 C4 필수 이미지 표시 불가".into());
        }
    }
    if legacy && counts.tiff != 1 {
        return Err("Phase13 구형 TIFF 기대 개수 불일치".into());
    }
    if publisher && counts.heif_missing != 9 {
        return Err("Phase13 HEIF 기대 개수 불일치".into());
    }
    // Never forward child output. Accept only static counts in the JSON schema.
    let child = Command::new(cli)
        .arg("media-check")
        .arg(path)
        .arg("--json")
        .stderr(Stdio::null())
        .output()
        .map_err(|_| "Phase13 media-check 실행 실패")?;
    if !child.status.success() {
        return Err("Phase13 media-check 종료 실패".into());
    }
    let json: serde_json::Value =
        serde_json::from_slice(&child.stdout).map_err(|_| "Phase13 media-check 개수 해석 실패")?;
    let n = json
        .get("이미지 참조")
        .and_then(serde_json::Value::as_u64)
        .ok_or("Phase13 참조 집계 누락")?;
    let shown = json
        .get("표시 가능")
        .and_then(serde_json::Value::as_u64)
        .ok_or("Phase13 표시 집계 누락")?;
    if n != refs.len() as u64 || required && shown != n {
        return Err("Phase13 media-check 참조 집계 불일치".into());
    }
    let mut magic = BTreeMap::new();
    for kind in kinds.values() {
        *magic.entry(kind.label()).or_insert(0usize) += 1;
    }
    println!(
        "SHA={sha} Phase13매직항목={magic:?} 이미지참조={} C4표시가능={} TIFF변환={} HEIF자리표시={}",
        refs.len(),
        shown,
        counts.tiff,
        counts.heif_missing
    );
    Ok(counts)
}
