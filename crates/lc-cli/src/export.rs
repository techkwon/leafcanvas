use lc_container::{Error, FileSource, Package, Result};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
const MAX_EXPORT_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Media {
    None,
    Link,
    Embed,
}
struct Options {
    input: PathBuf,
    output: PathBuf,
    sheet: Option<usize>,
    media: Media,
    primary_slides: bool,
    saved_preview: bool,
}
fn options(args: impl Iterator<Item = OsString>) -> std::result::Result<Options, u8> {
    let mut args = args;
    let input = args
        .next()
        .filter(|s| !s.to_string_lossy().starts_with('-'))
        .ok_or(2u8)?;
    let (mut output, mut sheet, mut format, mut media) = (None, None, false, None);
    let mut primary_slides = false;
    let mut saved_preview = false;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--primary-slides") if !primary_slides => primary_slides = true,
            Some("--saved-preview") if !saved_preview => saved_preview = true,
            Some("--sheet") if sheet.is_none() => {
                let value = args.next().ok_or(2u8)?;
                sheet = Some(if value == "all" {
                    None
                } else {
                    Some(
                        value
                            .to_str()
                            .and_then(|s| s.parse::<usize>().ok())
                            .filter(|n| *n > 0)
                            .ok_or(2u8)?
                            - 1,
                    )
                });
            }
            Some("--format") if !format => {
                if args.next().as_deref() != Some(std::ffi::OsStr::new("svg")) {
                    return Err(2);
                }
                format = true;
            }
            Some("--media") if media.is_none() => {
                media = Some(match args.next().as_deref().and_then(|s| s.to_str()) {
                    Some("none") => Media::None,
                    Some("link") => Media::Link,
                    Some("embed") => Media::Embed,
                    _ => return Err(2),
                });
            }
            Some("-o") if output.is_none() => output = Some(PathBuf::from(args.next().ok_or(2u8)?)),
            _ => return Err(2),
        }
    }
    if !format || (saved_preview && (primary_slides || media == Some(Media::None))) {
        return Err(2);
    }
    Ok(Options {
        input: input.into(),
        output: output.ok_or(2u8)?,
        sheet: sheet.ok_or(2u8)?,
        media: media.unwrap_or(if saved_preview {
            Media::Embed
        } else {
            Media::None
        }),
        primary_slides,
        saved_preview,
    })
}
// Resolve existing ancestors as well as junctions before creating any directory.
fn output_allowed(path: &Path) -> std::result::Result<(), u8> {
    let absolute = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir().map_err(|_| 4u8)?.join(path)
    };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            std::path::Component::CurDir => {}
            other => normalized.push(other.as_os_str()),
        }
    }
    let mut parent = normalized.as_path();
    while !parent.exists() {
        parent = parent.parent().ok_or(2u8)?;
    }
    super::dump::allow_content(parent)
}
fn export(opts: &Options) -> Result<usize> {
    let mut previous = (std::env::var_os("LEAFCANVAS_SVG_PHASES").as_deref()
        == Some(std::ffi::OsStr::new("1")))
    .then(std::time::Instant::now);
    let mut phase = |name: &str| {
        if let Some(previous) = &mut previous {
            let now = std::time::Instant::now();
            eprintln!("LC_SVG_PHASE {name} {}", (now - *previous).as_micros());
            *previous = now;
        }
    };
    let source = FileSource::open(&opts.input)?;
    let package = if opts.saved_preview {
        Package::open(&source)?
    } else {
        Package::open_with_media_probe(&source)?
    };
    phase("package");
    let mut document = if opts.saved_preview {
        lc_edit::load_saved_preview(&source, &package, &opts.input)?
            .ok_or(Error::Unsupported("사용 가능한 저장된 미리보기가 없습니다"))?
    } else {
        super::load_document(&source, &package, &opts.input)?
            .ok_or(Error::Unsupported("알 수 없는 형식"))?
    };
    if opts.primary_slides {
        if lc_render::svg::prepare_primary_presentation(&mut document)?.is_none() {
            return Err(Error::Unsupported(
                "확인된 발표 주 슬라이드 목록이 없습니다",
            ));
        }
        document.preview = None;
    }
    phase("model");
    let source_sheets = if opts.primary_slides {
        let Some(lc_model::layout::VerifiedLayout::Presentation(deck)) = &document.verified_layout
        else {
            return Err(Error::Unsupported(
                "확인된 발표 주 슬라이드 목록이 없습니다",
            ));
        };
        deck.slides.as_slice()
    } else {
        document.sheets.as_slice()
    };
    if opts.sheet.is_some_and(|n| n >= source_sheets.len()) {
        return Err(Error::Corrupt("시트 번호 범위"));
    }
    let mut sheets = Vec::new();
    let mut sheet_indices = Vec::new();
    let mut media_entries = BTreeSet::new();
    for (index, sheet) in source_sheets.iter().enumerate() {
        if opts.sheet.is_some_and(|n| n != index) {
            continue;
        }
        let mut svg = render_export(&document, sheet, &BTreeSet::new(), opts.primary_slides)?;
        if opts.saved_preview {
            let preview = document
                .preview
                .as_ref()
                .ok_or(Error::Corrupt("미리보기 항목 없음"))?;
            if svg.media_entries != [preview.entry] {
                return Err(Error::Corrupt("저장된 미리보기 그림 누락"));
            }
            svg.xml = svg.xml.replacen(
                "<metadata>추정 보기</metadata>",
                "<metadata>저장된 미리보기 · 읽기 전용</metadata>",
                1,
            );
        }
        media_entries.extend(svg.media_entries);
        sheet_indices.push(index);
        sheets.push((
            opts.output.join(format!("sheet-{:04}.svg", index + 1)),
            svg.xml,
        ));
    }
    phase("render");
    let mut media_files = Vec::new();
    if opts.media != Media::None {
        let media = prepare_media(&source, &package, &media_entries, opts.media)?;
        for ((_, xml), index) in sheets.iter_mut().zip(sheet_indices) {
            if !media.converted.is_empty() {
                *xml = render_export(
                    &document,
                    &source_sheets[index],
                    &media.converted,
                    opts.primary_slides,
                )?
                .xml;
            }
            *xml = replace_references(xml, &media.references)?;
        }
        for (name, bytes) in media.files {
            media_files.push((opts.output.join(name), bytes));
        }
    }
    if sheets.iter().any(|(path, _)| path.exists()) {
        return Err(Error::Corrupt("출력 파일이 이미 있습니다"));
    }
    if media_files.iter().any(|(path, _)| path.exists()) {
        return Err(Error::Corrupt("출력 미디어 파일이 이미 있습니다"));
    }
    let media_dir = opts.output.join("media");
    if !media_files.is_empty() && media_dir.exists() {
        // Existing links/junctions must not redirect media writes outside output.
        if !media_dir.is_dir()
            || !media_dir
                .canonicalize()?
                .starts_with(opts.output.canonicalize()?)
            || output_allowed(&media_dir).is_err()
        {
            return Err(Error::Corrupt("출력 미디어 폴더 경로"));
        }
    }
    let created_dir = !opts.output.exists();
    fs::create_dir_all(&opts.output)?;
    let needs_media_dir = !media_files.is_empty() && !media_dir.exists();
    let mut created_media_dir = false;
    let mut created = Vec::new();
    let result = (|| -> Result<()> {
        if needs_media_dir {
            fs::create_dir(&media_dir)?;
            created_media_dir = true;
        }
        for (path, bytes) in &media_files {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)?;
            created.push(path.clone());
            file.write_all(bytes)?;
        }
        for (path, xml) in &sheets {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)?;
            created.push(path.clone());
            file.write_all(xml.as_bytes())?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        for path in created {
            let _ = fs::remove_file(path);
        }
        if created_media_dir {
            let _ = fs::remove_dir(&media_dir);
        }
        if created_dir {
            let _ = fs::remove_dir(&opts.output);
        }
        return Err(error);
    }
    phase("write");
    Ok(sheets.len())
}

fn render_export(
    document: &lc_model::Document,
    sheet: &lc_model::Sheet,
    converted: &BTreeSet<usize>,
    primary_slides: bool,
) -> Result<lc_render::RenderedSheet> {
    if !primary_slides {
        return lc_render::render_with_converted_media(document, sheet, converted);
    }
    let rendered = lc_render::svg::render_primary_with_converted_media(document, sheet, converted)?;
    if rendered.xml.len() > MAX_EXPORT_BYTES {
        return Err(Error::Limit);
    }
    Ok(rendered)
}

struct PreparedMedia {
    references: BTreeMap<usize, String>,
    files: Vec<(PathBuf, Vec<u8>)>,
    converted: BTreeSet<usize>,
}

fn prepare_media(
    source: &dyn lc_container::ByteSource,
    package: &Package,
    entries: &BTreeSet<usize>,
    mode: Media,
) -> Result<PreparedMedia> {
    let mut result = PreparedMedia {
        references: BTreeMap::new(),
        files: Vec::new(),
        converted: BTreeSet::new(),
    };
    let mut total = 0usize;
    #[cfg(feature = "codecs")]
    let mut cache = lc_codecs::Cache::default();
    for index in entries {
        let entry = package
            .entries
            .get(*index)
            .ok_or(Error::Corrupt("미디어 항목 없음"))?;
        if entry.uncompressed_size > (MAX_EXPORT_BYTES - total) as u64 {
            return Err(Error::Limit);
        }
        let bytes = lc_legacy::inflate::entry(source, entry)?;
        #[cfg(feature = "codecs")]
        let bytes = if lc_model::media::MediaKind::sniff(&bytes) == lc_model::media::MediaKind::Tiff
        {
            match cache.convert(&bytes) {
                Ok(converted) => {
                    result.converted.insert(*index);
                    converted.png.clone()
                }
                // Unsupported or invalid images remain explicit placeholders.
                Err(_) => bytes,
            }
        } else {
            bytes
        };
        total = total.checked_add(bytes.len()).ok_or(Error::Limit)?;
        if total > MAX_EXPORT_BYTES {
            return Err(Error::Limit);
        }
        let (mime, extension) = lc_model::media::transport_type(&bytes);
        let value = match mode {
            Media::None => continue,
            Media::Embed => format!("data:{mime};base64,{}", base64(&bytes)),
            Media::Link => {
                // Never use a package filename: traversal and special characters
                // cannot escape this deterministic, numeric media namespace.
                let name = format!("media/entry-{index:08}.{extension}");
                result.files.push((PathBuf::from(&name), bytes));
                name
            }
        };
        result.references.insert(*index, value);
    }
    Ok(result)
}

// Replace only renderer-owned media attributes, never document strings or URLs.
fn replace_references(xml: &str, references: &BTreeMap<usize, String>) -> Result<String> {
    let mut out = String::new();
    let mut rest = xml;
    while let Some(start) = rest.find("=\"lcmedia:") {
        let owned_attribute = [
            " href",
            " data-lc-media",
            " data-lc-preview",
            " data-lc-poster",
        ]
        .iter()
        .any(|name| rest[..start].ends_with(name));
        out.push_str(&rest[..start]);
        rest = &rest[start + "=\"lcmedia:".len()..];
        if !owned_attribute {
            out.push_str("=\"lcmedia:");
            continue;
        }
        let end = rest.find('"').ok_or(Error::Corrupt("미디어 주소 형식"))?;
        let index = rest[..end]
            .parse::<usize>()
            .map_err(|_| Error::Corrupt("미디어 주소 번호"))?;
        let value = references
            .get(&index)
            .ok_or(Error::Corrupt("미디어 주소 대상"))?;
        out.push_str("=\"");
        out.push_str(value);
        rest = &rest[end..];
        if out.len() > MAX_EXPORT_BYTES {
            return Err(Error::Limit);
        }
    }
    out.push_str(rest);
    if out.len() > MAX_EXPORT_BYTES {
        return Err(Error::Limit);
    }
    Ok(out)
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let a = chunk[0];
        let b = chunk.get(1).copied().unwrap_or(0);
        let c = chunk.get(2).copied().unwrap_or(0);
        out.push(ABC[(a >> 2) as usize] as char);
        out.push(ABC[(((a & 3) << 4) | (b >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            ABC[(((b & 15) << 2) | (c >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ABC[(c & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}
pub fn run(args: impl Iterator<Item = OsString>) -> u8 {
    let opts = match options(args) {
        Ok(o) => o,
        Err(code) => {
            eprintln!(
                "사용법: leafcanvas export <파일> --sheet 번호|all --format svg [--media none|link|embed] [--primary-slides|--saved-preview] -o <폴더>"
            );
            return code;
        }
    };
    if output_allowed(&opts.output).is_err()
        || (opts.media != Media::None && super::dump::allow_content(&opts.input).is_err())
    {
        eprintln!("보호된 경로에는 내보낼 수 없습니다.");
        return 2;
    }
    match export(&opts) {
        Ok(count) => {
            if opts.saved_preview {
                println!("저장된 미리보기 SVG 1개를 내보냈습니다.");
            } else {
                println!("SVG 내보내기 완료: 시트 {count}개");
            }
            0
        }
        Err(error) => {
            let code = match error {
                Error::Unsupported(_) => 3,
                Error::Corrupt("시트 번호 범위") => 2,
                _ => 4,
            };
            eprintln!("{error}");
            code
        }
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir()
                .join(format!("lc-media-export-{}-{stamp}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn synthetic_media_exports_work_in_all_modes_without_overwriting() {
        let temp = Temp::new();
        let input = temp.0.join("authored.numbers");
        let bytes = lc_fixtures::media::build().unwrap();
        fs::write(&input, &bytes).unwrap();
        let package = Package::open(&bytes).unwrap();
        for mode in [Media::None, Media::Link, Media::Embed] {
            let output = temp.0.join(format!("{mode:?}"));
            let opts = Options {
                input: input.clone(),
                output: output.clone(),
                sheet: None,
                media: mode,
                primary_slides: false,
                saved_preview: false,
            };
            assert_eq!(export(&opts).unwrap(), 1);
            let path = output.join("sheet-0001.svg");
            let xml = fs::read_to_string(&path).unwrap();
            match mode {
                Media::None => {
                    assert!(xml.contains("href=\"lcmedia:"));
                    assert!(!output.join("media").exists());
                }
                Media::Embed => {
                    assert!(xml.contains("href=\"data:image/png;base64,"));
                    assert!(xml.contains("data:image/jpeg;base64,"));
                    assert!(xml.contains("data:video/quicktime;base64,"));
                    assert!(!xml.contains("lcmedia:"));
                    assert!(!output.join("media").exists());
                }
                Media::Link => {
                    assert!(!xml.contains("lcmedia:"));
                    let mut has_jpeg = false;
                    let mut has_quicktime = false;
                    for file in fs::read_dir(output.join("media")).unwrap() {
                        let file = file.unwrap();
                        let name = file.file_name().into_string().unwrap();
                        let (index, extension) = name
                            .strip_prefix("entry-")
                            .unwrap()
                            .split_once('.')
                            .unwrap();
                        let index: usize = index.parse().unwrap();
                        let expected = package.entries[index].read(&bytes).unwrap();
                        assert_eq!(fs::read(file.path()).unwrap(), expected);
                        assert_eq!(extension, lc_model::media::transport_type(&expected).1);
                        has_jpeg |= extension == "jpg";
                        has_quicktime |= extension == "mov";
                        assert!(xml.contains(&format!("media/{name}")));
                    }
                    assert!(has_jpeg);
                    assert!(has_quicktime);
                }
            }
            assert!(export(&opts).is_err());
            assert_eq!(fs::read_to_string(path).unwrap(), xml);
        }
    }
    #[test]
    fn base64_encodes_all_remainders_and_binary_bytes() {
        for (input, output) in [
            (b"".as_slice(), ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (&[0xff, 0, 0x80], "/wCA"),
        ] {
            assert_eq!(base64(input), output);
        }
    }
    #[test]
    fn media_exports_use_magic_numeric_names_and_exact_reference_attributes() {
        let jpeg = b"\xff\xd8\xff\x00\x03";
        let bytes = lc_fixtures::package(&[
            lc_fixtures::Item::stored("Data/../../unsafe name.jp2", jpeg),
            lc_fixtures::Item::stored("Data/unreferenced.png", b"unused"),
        ])
        .unwrap();
        let package = Package::open(&bytes).unwrap();
        let entries = BTreeSet::from([0]);
        let linked = prepare_media(&bytes, &package, &entries, Media::Link).unwrap();
        assert_eq!(
            linked.files,
            [(PathBuf::from("media/entry-00000000.jpg"), jpeg.to_vec())]
        );
        let xml = "<g data-lc-url=\"lcmedia:0\"><image href=\"lcmedia:0\"/><g data-lc-media=\"lcmedia:0\" data-lc-preview=\"lcmedia:0\"/></g>lcmedia:0";
        let replaced = replace_references(xml, &linked.references).unwrap();
        assert!(replaced.contains("data-lc-url=\"lcmedia:0\""));
        assert!(replaced.ends_with("</g>lcmedia:0"));
        assert_eq!(replaced.matches("media/entry-00000000.jpg").count(), 3);
        let embedded = prepare_media(&bytes, &package, &entries, Media::Embed).unwrap();
        assert!(embedded.files.is_empty());
        assert_eq!(embedded.references[&0], "data:image/jpeg;base64,/9j/AAM=");
        assert!(replace_references("<image href=\"lcmedia:1\"/>", &embedded.references).is_err());
    }

    #[test]
    fn transport_preserves_audio_and_movie_containers_without_transcoding() {
        for (bytes, mime, extension) in [
            (b"ID3\x04\0\0authored".as_slice(), "audio/mpeg", "mp3"),
            (b"fLaCauthored", "audio/flac", "flac"),
            (b"OggSauthored", "application/ogg", "ogg"),
            (b"RIFF\x10\0\0\0WAVEauthored", "audio/wav", "wav"),
            (b"\0\0\0\x14ftypqt  \0\0\0\0qt  ", "video/quicktime", "mov"),
            (b"\0\0\0\x14ftypM4A \0\0\0\0M4A ", "audio/mp4", "m4a"),
            (b"\0\0\0\x14ftypisom\0\0\0\0isom", "video/mp4", "mp4"),
            (b"\0\0\0\x14ftypmp42\0\0\0\0mp42", "video/mp4", "mp4"),
            (
                b"\0\0\0\x14ftypzzzz\0\0\0\0mp42",
                "application/octet-stream",
                "bin",
            ),
            (b"\0\0\0\x08ftyp", "application/octet-stream", "bin"),
        ] {
            assert_eq!(lc_model::media::transport_type(bytes), (mime, extension));
            let source =
                lc_fixtures::package(&[lc_fixtures::Item::stored("Data/wrong.png", bytes)])
                    .unwrap();
            let package = Package::open(&source).unwrap();
            let entries = BTreeSet::from([0]);
            let linked = prepare_media(&source, &package, &entries, Media::Link).unwrap();
            assert_eq!(
                linked.files,
                [(
                    PathBuf::from(format!("media/entry-00000000.{extension}")),
                    bytes.to_vec()
                )]
            );
            let embedded = prepare_media(&source, &package, &entries, Media::Embed).unwrap();
            assert_eq!(
                embedded.references[&0],
                format!("data:{mime};base64,{}", base64(bytes))
            );
        }
    }
    #[test]
    fn invalid_selectors_and_modes_are_usage_errors() {
        for tail in [
            "--sheet 0 --format svg -o x",
            "--sheet -1 --format svg -o x",
            "--sheet 1 --format png -o x",
            "--sheet all --format svg --media invalid -o x",
            "--sheet all --format svg --sheet 1 -o x",
            "--format svg -o x",
            "--sheet all -o x",
        ] {
            assert!(
                options(
                    std::iter::once(OsString::from("fixture"))
                        .chain(tail.split_whitespace().map(OsString::from))
                )
                .is_err()
            );
        }
        for mode in ["none", "link", "embed"] {
            assert!(
                options(
                    format!("fixture --sheet 1 --format svg --media {mode} -o out")
                        .split_whitespace()
                        .map(OsString::from)
                )
                .is_ok()
            );
        }
    }
}
