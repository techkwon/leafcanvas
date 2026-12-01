//! Counts-only media diagnostics; no source names, strings, or decoder errors escape.
use lc_container::{Error, Result};
use lc_model::{Document, DrawableKind, media::MediaKind};
use std::{collections::BTreeMap, ffi::OsString, path::PathBuf};

const MAX_MEDIA_BYTES: u64 = 64 * 1024 * 1024;
const STATUSES: [&str; 5] = [
    "direct",
    "converted",
    "decoder-missing",
    "invalid-data",
    "limit-exceeded",
];

type Counts = BTreeMap<&'static str, usize>;

fn references(document: &Document) -> Vec<usize> {
    let mut entries = Vec::new();
    for image in document.images.values() {
        if let Some(gallery) = &image.gallery {
            entries.extend(gallery.images.iter().map(|media| media.entry));
            if let Some(source) = &image.source
                && !gallery
                    .images
                    .iter()
                    .any(|media| media.entry == source.entry)
            {
                entries.push(source.entry);
            }
        } else if let Some(source) = &image.source {
            entries.push(source.entry);
        } else if image.poster.is_none() {
            // Preserve unresolved references in the denominator.
            entries.push(usize::MAX);
        }
        if let Some(poster) = &image.poster {
            entries.push(poster.entry);
        }
    }
    for drawable in document.drawables.values() {
        if matches!(drawable.kind, DrawableKind::Image | DrawableKind::Media)
            && !document.images.contains_key(&drawable.id)
        {
            // A media parse failure must not disappear from the denominator.
            entries.push(usize::MAX);
        }
    }
    if let Some(preview) = &document.preview {
        entries.push(preview.entry);
    }
    entries
}

fn report(path: &std::path::Path) -> Result<serde_json::Value> {
    let opened = lc_container::Opened::path(path, false)?;
    let path = &opened.document_path(path);
    let (source, package) = (opened.source, opened.package);
    let document = super::load_document(&source, &package, path)?
        .ok_or(Error::Unsupported("알 수 없는 형식"))?;
    let entries = references(&document);
    let mut kinds: BTreeMap<&str, Counts> = BTreeMap::new();
    let mut statuses: Counts = STATUSES.into_iter().map(|status| (status, 0)).collect();
    let mut checked = BTreeMap::new();
    let mut pdf = 0;
    #[cfg(feature = "codecs")]
    let mut cache = lc_codecs::Cache::default();
    for index in &entries {
        let (kind, status) = if let Some(result) = checked.get(index) {
            *result
        } else {
            let result = match package.entries.get(*index) {
                None => ("알 수 없음", "decoder-missing"),
                Some(entry) if entry.uncompressed_size > MAX_MEDIA_BYTES => {
                    ("알 수 없음", "limit-exceeded")
                }
                Some(entry) => match lc_legacy::inflate::entry(&source, entry) {
                    Err(Error::Limit) => ("알 수 없음", "limit-exceeded"),
                    Err(_) => ("알 수 없음", "invalid-data"),
                    Ok(bytes) => {
                        let kind = MediaKind::sniff(&bytes);
                        let status = match kind {
                            MediaKind::Png
                            | MediaKind::Jpeg
                            | MediaKind::Gif
                            | MediaKind::Pdf
                            | MediaKind::Movie
                            | MediaKind::Audio => "direct",
                            MediaKind::Tiff => {
                                #[cfg(feature = "codecs")]
                                {
                                    match cache.convert(&bytes) {
                                        Ok(_) => "converted",
                                        Err(error) => error.code(),
                                    }
                                }
                                #[cfg(not(feature = "codecs"))]
                                {
                                    "decoder-missing"
                                }
                            }
                            _ => "decoder-missing",
                        };
                        (kind.label(), status)
                    }
                },
            };
            checked.insert(*index, result);
            result
        };
        *kinds
            .entry(kind)
            .or_insert_with(|| STATUSES.into_iter().map(|s| (s, 0)).collect())
            .entry(status)
            .or_insert(0) += 1;
        *statuses.entry(status).or_insert(0) += 1;
        if kind == "PDF" && status == "direct" {
            pdf += 1;
        }
    }
    Ok(serde_json::json!({
        "종류": kinds,
        "상태": statuses,
        "이미지 참조": entries.len(),
        "표시 가능": statuses["direct"] + statuses["converted"],
        "PDF 앱 표시": pdf,
    }))
}

pub fn run(args: impl Iterator<Item = OsString>) -> u8 {
    let mut path = None;
    let mut json = false;
    for arg in args {
        if arg == "--json" && !json {
            json = true;
        } else if arg.to_string_lossy().starts_with('-') || path.is_some() {
            eprintln!("사용법: leafcanvas media-check <파일> [--json]");
            return 2;
        } else {
            path = Some(PathBuf::from(arg));
        }
    }
    let Some(path) = path else {
        eprintln!("사용법: leafcanvas media-check <파일> [--json]");
        return 2;
    };
    match report(&path) {
        Ok(report) => {
            if json {
                println!("{report}");
            } else {
                println!(
                    "이미지 참조: {}, 표시 가능: {}, PDF 앱 표시: {}",
                    report["이미지 참조"], report["표시 가능"], report["PDF 앱 표시"]
                );
                if let Some(kinds) = report["종류"].as_object() {
                    for (kind, counts) in kinds {
                        println!(
                            "종류 {kind}: 직접 표시 {}, 변환 {}, 디코더 없음 {}, 데이터 오류 {}, 제한 초과 {}",
                            counts["direct"],
                            counts["converted"],
                            counts["decoder-missing"],
                            counts["invalid-data"],
                            counts["limit-exceeded"]
                        );
                    }
                }
            }
            0
        }
        Err(error) => {
            eprintln!("미디어 점검 실패: 파일 형식 또는 데이터 오류");
            if matches!(error, Error::Unsupported(_)) {
                3
            } else {
                4
            }
        }
    }
}
