//! Local-only non-spreadsheet verification. Source content and child output stay private.
use crate::local::{Temporary, hash};
use lc_container::{ByteSource, FileSource, Format, Package, SavePlan};
use lc_edit::{
    EditOp,
    verify::{verify_layout_move, verify_layout_text},
};
use lc_model::{Document, DrawableKind, layout::VerifiedLayout};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Instant,
};
#[path = "other_coverage.rs"]
mod coverage;
#[path = "other_table.rs"]
mod table_coverage;
#[path = "other_wire.rs"]
mod wire_coverage;

fn collect(dir: &Path, bare_xml: bool, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if dir
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("l4") || name.eq_ignore_ascii_case("screens"))
    {
        return Ok(());
    }
    let bare_xml = bare_xml
        || dir.file_name().is_some_and(|name| {
            name.eq_ignore_ascii_case("web") || name.eq_ignore_ascii_case("other-kinds")
        });
    for entry in fs::read_dir(dir).map_err(|_| "다른 문서 폴더 읽기 실패")? {
        let entry = entry.map_err(|_| "다른 문서 항목 읽기 실패")?;
        let kind = entry.file_type().map_err(|_| "다른 문서 종류 확인 실패")?;
        if kind.is_dir() {
            collect(&entry.path(), bare_xml, out)?;
        } else if kind.is_file() && selected(&entry.path(), bare_xml) {
            out.push(entry.path());
        }
    }
    Ok(())
}

fn selected(path: &Path, bare_xml: bool) -> bool {
    path.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("pages") || extension.eq_ignore_ascii_case("key")
    }) || bare_xml
        && path.file_name().is_some_and(|name| {
            let name = name.to_string_lossy().to_ascii_lowercase();
            name.ends_with(".xml.gz") || name.ends_with(".apxl.gz")
        })
}

fn l0(source: &FileSource, sha: &str) -> Result<(), String> {
    let temp = Temporary::new()?;
    let saved = temp.dir.join("unchanged.bin");
    let mut output = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&saved)
        .map_err(|_| "다른 문서 L0 출력 생성 실패")?;
    SavePlan::unchanged(source.len().map_err(|_| "다른 문서 크기 오류")?)
        .write(source, &mut output)
        .map_err(|_| "다른 문서 L0 저장 실패")?;
    drop(output);
    if hash(&saved)? != sha {
        return Err("다른 문서 L0 SHA-256 불일치".into());
    }
    fs::remove_dir_all(&temp.dir).map_err(|_| "다른 문서 L0 임시 출력 삭제 실패")?;
    Ok(())
}

fn cli_status(cli: &Path, path: &Path) -> Result<i32, String> {
    let output = Command::new(cli)
        .arg("info")
        .arg(path)
        .arg("--redact")
        .stderr(Stdio::null())
        .output()
        .map_err(|_| "다른 문서 info 실행 실패")?;
    // Even redacted child output is not forwarded; only its numeric status leaves here.
    output
        .status
        .code()
        .ok_or_else(|| "다른 문서 info 비정상 종료".into())
}

fn refuse_edit(source: &FileSource, package: &Package, path: &Path) -> Result<(), String> {
    let operation = lc_edit::EditOp::Move {
        id: 0,
        dx: 1.,
        dy: 1.,
    };
    match lc_edit::plan_with_path(source, package, &[operation], path) {
        Err(error) if error.code() == "kind-read-only" => Ok(()),
        _ => Err("다른 문서 kind-read-only 거부 불일치".into()),
    }
}

#[derive(Clone, Copy)]
pub(crate) enum TrialKind {
    Text,
    Move,
    Resize,
    Placement,
}

impl TrialKind {
    fn label(self) -> &'static str {
        match self {
            Self::Text => "글",
            Self::Move => "이동",
            Self::Placement => "배치",
            Self::Resize => "크기변경",
        }
    }
}

enum Trial {
    Unsupported,
    NoCandidate,
    Refused(usize, BTreeMap<&'static str, usize>),
    Verified(usize),
}

fn replace_scalar(text: &str) -> Option<String> {
    for (start, scalar) in text.char_indices() {
        let end = start + scalar.len_utf8();
        let after = text[end..].chars().next();
        let replacement = match scalar {
            'A' => 'B',
            'B'..='Z' => 'A',
            'a' => 'b',
            'b'..='z' => 'a',
            'é' => 'æ',
            'æ' => 'é',
            '가' => '나',
            '각'..='힣' => '가',
            '😀' | '🙂'
                if text[..start]
                    .chars()
                    .next_back()
                    .is_none_or(char::is_whitespace)
                    && after.is_none_or(char::is_whitespace) =>
            {
                if scalar == '😀' {
                    '🙂'
                } else {
                    '😀'
                }
            }
            _ => continue,
        };
        // Avoid altering the leading scalar of a composed sequence.
        if after.is_some_and(|next| !next.is_ascii() && !matches!(next, '가'..='힣' | 'é' | 'æ'))
        {
            continue;
        }
        let mut result = text.to_owned();
        result.replace_range(start..end, &replacement.to_string());
        return Some(result);
    }
    None
}

fn verify_temporary_copy(
    source: &FileSource,
    package: &Package,
    path: &Path,
    operation: &[EditOp],
    save: &SavePlan,
    kind: TrialKind,
) -> Result<(), &'static str> {
    let temp = Temporary::new().map_err(|_| "실험 복사본 임시 폴더 생성 실패")?;
    let copy = temp.dir.join("copy.bin");
    let verification = (|| {
        let mut output = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&copy)
            .map_err(|_| "실험 복사본 생성 실패")?;
        save.write(source, &mut output)
            .map_err(|_| "실험 복사본 저장 실패")?;
        drop(output);
        let saved = FileSource::open(&copy).map_err(|_| "실험 복사본 재열기 실패")?;
        let saved_package = Package::open(&saved).map_err(|_| "실험 복사본 패키지 오류")?;
        let verify = match kind {
            TrialKind::Text => verify_layout_text,
            TrialKind::Move => verify_layout_move,
            TrialKind::Placement => lc_edit::verify::verify_layout_placement,
            TrialKind::Resize => lc_edit::verify::verify_layout_resize,
        };
        let report = verify(source, package, &saved, &saved_package, operation, path)
            .map_err(|_| "실험 복사본 검증 실패")?;
        if report.l0 || !report.l1 || report.l2 != Some(true) || report.l3 != Some(true) {
            return Err("실험 복사본 L0–L3 불일치");
        }
        Ok(())
    })();
    match fs::remove_file(&copy) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err("실험 복사본 삭제 실패"),
    }
    fs::remove_dir(&temp.dir).map_err(|_| "실험 임시 폴더 삭제 실패")?;
    verification
}

fn trial_text_operation(
    document: &Document,
    owners: &BTreeMap<u64, usize>,
    id: u64,
) -> Option<EditOp> {
    let storage = document.text_owners.get(&id)?;
    if owners.get(storage) != Some(&1) {
        return None;
    }
    let text = replace_scalar(&document.texts.get(storage)?.text)?;
    Some(EditOp::SetText {
        id,
        text,
        collapse_runs: false,
    })
}

fn trial_move_operation(document: &Document, id: u64) -> Option<EditOp> {
    let drawable = document.drawables.get(&id)?;
    if !matches!(
        drawable.kind,
        DrawableKind::Shape | DrawableKind::Image | DrawableKind::Table
    ) {
        return None;
    }
    let geometry = drawable.observation.geometry?;
    if !geometry
        .position
        .into_iter()
        .chain(geometry.size)
        .chain([geometry.rotation_degrees])
        .all(f64::is_finite)
    {
        return None;
    }
    let x = geometry.position[0];
    let moved = (x + 1.) as f32;
    if !moved.is_finite() || moved.to_bits() == (x as f32).to_bits() {
        return None;
    }
    Some(EditOp::Move { id, dx: 1., dy: 0. })
}

fn run_trial(
    source: &FileSource,
    package: &Package,
    path: &Path,
    document: &Document,
    kind: TrialKind,
) -> Result<Trial, &'static str> {
    const MAX_ATTEMPTS: usize = 16;
    let candidates: Vec<u64> = match (&document.verified_layout, kind) {
        (Some(VerifiedLayout::WordBody(body)), TrialKind::Text) => vec![body.root],
        (Some(VerifiedLayout::Presentation(deck)), _) => {
            let mut membership = BTreeMap::new();
            for &id in deck.slides.iter().flat_map(|slide| &slide.drawables) {
                *membership.entry(id).or_insert(0) += 1;
            }
            membership
                .into_iter()
                .filter_map(|(id, count)| (count == 1).then_some(id))
                .collect()
        }
        _ => return Ok(Trial::Unsupported),
    };
    let mut owners = BTreeMap::new();
    if matches!(kind, TrialKind::Text) {
        for &storage in document.text_owners.values() {
            *owners.entry(storage).or_insert(0) += 1;
        }
    }
    let plan = match kind {
        TrialKind::Text => lc_edit::plan_layout_text,
        TrialKind::Move => lc_edit::plan_layout_move,
        TrialKind::Placement => lc_edit::plan_layout_placement,
        TrialKind::Resize => lc_edit::plan_layout_resize,
    };
    let mut attempts = 0;
    let mut reasons = BTreeMap::new();
    for id in candidates {
        let operation = match kind {
            TrialKind::Text => trial_text_operation(document, &owners, id),
            TrialKind::Move => trial_move_operation(document, id),
            TrialKind::Resize | TrialKind::Placement => document
                .drawables
                .get(&id)
                .filter(|drawable| drawable.kind == DrawableKind::Image)
                .and_then(|drawable| drawable.observation.geometry)
                .map(|geometry| EditOp::Resize {
                    id,
                    w: geometry.size[0] * 2.,
                    h: geometry.size[1] * 2.,
                }),
        };
        let Some(operation) = operation else {
            continue;
        };
        attempts += 1;
        let operation = if matches!(kind, TrialKind::Placement) {
            let Some(movement) = trial_move_operation(document, id) else {
                continue;
            };
            vec![movement, operation]
        } else {
            vec![operation]
        };
        match plan(source, package, &operation, path) {
            Ok(plan) => {
                verify_temporary_copy(source, package, path, &operation, &plan.save, kind)?;
                return Ok(Trial::Verified(attempts));
            }
            Err(
                error @ (lc_edit::Error::Refused { .. }
                | lc_edit::Error::Container(lc_container::Error::Unsupported(_))),
            ) => {
                *reasons.entry(error.code()).or_insert(0) += 1;
            }
            Err(_) => return Err("실험 복사 계획 실패"),
        }
        if attempts == MAX_ATTEMPTS {
            break;
        }
    }
    Ok(if attempts == 0 {
        Trial::NoCandidate
    } else {
        Trial::Refused(attempts, reasons)
    })
}

struct UnsupportedShape {
    variant: &'static str,
    outer_preview: Option<bool>,
    nested_index: Option<NestedShape>,
}

struct NestedShape {
    status: &'static str,
    matches: usize,
    entries: usize,
    iwa: usize,
    layout_counts: Option<[usize; 4]>,
}

fn package_shape(format: Format) -> &'static str {
    match format {
        Format::Iwa => "direct-iwa",
        Format::LegacyXml => "zip-xml",
        Format::LegacyBundle => "nested-zip",
        Format::Unknown => "unknown-zip",
    }
}

fn nested_shape(source: &dyn ByteSource, package: &Package, path: &Path) -> NestedShape {
    const MAX_NESTED_BYTES: u64 = 16 * 1024 * 1024;
    let entries = package.find_all("Index.zip");
    let mut result = NestedShape {
        status: "ambiguous-entry",
        matches: entries.len(),
        entries: 0,
        iwa: 0,
        layout_counts: None,
    };
    let [entry] = entries.as_slice() else {
        return result;
    };
    if entry.compressed_size > MAX_NESTED_BYTES || entry.uncompressed_size > MAX_NESTED_BYTES {
        result.status = "size-limit";
        return result;
    }
    let Ok(bytes) = lc_legacy::inflate::entry(source, entry) else {
        result.status = "entry-unreadable";
        return result;
    };
    // Inspect one nesting level in memory.
    let Ok(inner) = Package::open(&bytes) else {
        result.status = "package-unreadable";
        return result;
    };
    result.status = package_shape(inner.format());
    result.entries = inner.entries.len();
    result.iwa = inner.iwa_count();
    if inner.format() == Format::Iwa && package.iwa_count() == 0 {
        result.layout_counts = (|| {
            use lc_model::DocumentKind;
            let kind = DocumentKind::from_path(path);
            if !matches!(
                kind,
                DocumentKind::WordProcessing | DocumentKind::Presentation
            ) {
                return None;
            }
            let entries = lc_edit::read_entries(&inner, &bytes).ok()?;
            let graph = lc_edit::graph(&entries).ok()?;
            let doc = Document::from_graph_with_kind(&graph, kind).ok()?;
            let (body, slides, placements) = match (kind, doc.verified_layout.as_ref()?) {
                (DocumentKind::WordProcessing, VerifiedLayout::WordBody(body))
                    if doc.texts.contains_key(&body.storage) =>
                {
                    (1, 0, 0)
                }
                (DocumentKind::Presentation, VerifiedLayout::Presentation(deck)) => {
                    let placements = deck
                        .slides
                        .iter()
                        .flat_map(|slide| &slide.drawables)
                        .filter(|id| doc.drawables.contains_key(*id))
                        .count();
                    (0, deck.slides.len(), placements)
                }
                _ => return None,
            };
            let catalog = lc_model::media::MediaCatalog::load(&graph, package, source).ok()?;
            Some([body, slides, placements, catalog.resolved_entries])
        })();
    }
    result
}

fn unsupported_shape(
    source: &dyn ByteSource,
    package: Result<&Package, &lc_container::Error>,
    path: &Path,
) -> UnsupportedShape {
    match package {
        Ok(package) => {
            use lc_model::DocumentKind;
            let eligible = matches!(
                DocumentKind::from_path(path),
                DocumentKind::WordProcessing | DocumentKind::Presentation
            ) && package.iwa_count() == 0
                && package.format() != Format::Iwa;
            // A malformed candidate was checked but is unusable. Only the
            // outcome of the same validator used by the product leaves here.
            let outer_preview = eligible.then(|| {
                lc_edit::load_saved_preview(source, package, path)
                    .is_ok_and(|document| document.is_some())
            });
            UnsupportedShape {
                variant: package_shape(package.format()),
                outer_preview,
                nested_index: (package.format() == Format::LegacyBundle)
                    .then(|| nested_shape(source, package, path)),
            }
        }
        Err(error) => UnsupportedShape {
            variant: match error {
                lc_container::Error::Unsupported("독립 gzip XML 변형") => "bare-gzip",
                _ => "unrecognized",
            },
            outer_preview: None,
            nested_index: None,
        },
    }
}

#[derive(Default)]
struct Counts {
    iwa: usize,
    canvases: usize,
    objects: usize,
    text_storages: usize,
    characters: usize,
    images: usize,
    preview: usize,
    unsupported: usize,
    layout: Option<VerifiedLayout>,
    trial: Option<Trial>,
    text_coverage: Option<String>,
    table_coverage: Option<String>,
    wire_coverage: Option<String>,
    primary_svgs: Option<usize>,
    unsupported_shape: Option<UnsupportedShape>,
}

fn inspect(
    path: &Path,
    sha: &str,
    row: Option<&toml::Table>,
    cli: &Path,
    experiment: Option<TrialKind>,
) -> Result<(i32, Counts), String> {
    let source = FileSource::open(path).map_err(|_| "다른 문서 파일 열기 실패")?;
    // Byte-copy L0 is independent of support for the package or bare-gzip variant.
    l0(&source, sha)?;
    let exit = cli_status(cli, path)?;
    if let Some(expected) = row
        .and_then(|r| r.get("exit"))
        .and_then(toml::Value::as_integer)
        && i64::from(exit) != expected
    {
        return Err(format!("다른 문서 종료 코드 기대={expected} 실제={exit}"));
    }
    let mut counts = Counts::default();
    let mut trial = experiment.map(|_| Ok(Trial::Unsupported));
    let package = Package::open(&source);
    if let Ok(package) = &package {
        counts.iwa = package.iwa_count();
    }
    if let Some(expected) = row
        .and_then(|r| r.get("iwa"))
        .and_then(toml::Value::as_integer)
        && counts.iwa as i64 != expected
    {
        return Err(format!("다른 문서 IWA 기대={expected} 실제={}", counts.iwa));
    }
    match exit {
        3 => {
            if package.as_ref().is_ok_and(|p| p.format() == Format::Iwa) {
                return Err("직접 IWA 문서는 읽기 전용으로 열려야 합니다".into());
            }
            counts.unsupported_shape = Some(unsupported_shape(&source, package.as_ref(), path));
        }
        0 => {
            let package = package.map_err(|_| "열린 다른 문서 패키지 오류")?;
            let document = lc_model::document::load_with_path(&source, &package, path)
                .map_err(|_| "다른 문서 모델 읽기 실패")?
                .ok_or("다른 문서 모델 누락")?;
            if document.kind == lc_model::DocumentKind::Spreadsheet || !document.estimated_view {
                return Err("다른 문서 추정 보기 분류 오류".into());
            }
            if let Some(preview) = &document.preview
                && document
                    .sheets
                    .first()
                    .is_none_or(|sheet| sheet.id != preview.sheet)
            {
                return Err("다른 문서 미리보기 우선 순서 오류".into());
            }
            let expected_kind = row
                .and_then(|r| r.get("kind"))
                .and_then(toml::Value::as_str);
            if expected_kind.is_some_and(|expected| expected != format!("{:?}", document.kind)) {
                return Err("다른 문서 종류 기대값 불일치".into());
            }
            counts.canvases = document.sheets.len();
            counts.objects = document.drawables.len();
            counts.text_storages = document.texts.len();
            counts.characters = document
                .texts
                .values()
                .map(|text| text.text.chars().count())
                .sum();
            counts.images = document.count(lc_model::DrawableKind::Image);
            counts.preview = usize::from(document.preview.is_some());
            counts.unsupported = document.unsupported.len();
            // The renderer and CLI export both keep media and source text within this process/temp directory.
            let mut rendered_ids = BTreeSet::new();
            for sheet in &document.sheets {
                let rendered =
                    lc_render::render(&document, sheet).map_err(|_| "다른 문서 렌더링 실패")?;
                if rendered.xml.is_empty()
                    || !rendered.view_box.iter().all(|value| value.is_finite())
                {
                    return Err("다른 문서 렌더링 경계 오류".into());
                }
                rendered_ids.extend(rendered.object_ids);
            }
            let listed: BTreeSet<_> = document
                .unsupported
                .iter()
                .map(|item| item.object_id)
                .collect();
            if document
                .drawables
                .keys()
                .any(|id| !rendered_ids.contains(id) && !listed.contains(id))
            {
                return Err("다른 문서 렌더링·미지원 목록 객체 누락".into());
            }
            crate::local::check_m1(cli, path, document.sheets.len())?;
            refuse_edit(&source, &package, path)?;
            for (key, count) in [
                ("canvases", counts.canvases),
                ("objects", counts.objects),
                ("text_storages", counts.text_storages),
                ("characters", counts.characters),
                ("images", counts.images),
                ("preview", counts.preview),
                ("unsupported", counts.unsupported),
            ] {
                if let Some(expected) = row
                    .and_then(|r| r.get(key))
                    .and_then(toml::Value::as_integer)
                    && expected != count as i64
                {
                    return Err(format!("다른 문서 개수 기대={expected} 실제={count}"));
                }
            }
            if let Some(kind) = experiment {
                if matches!(kind, TrialKind::Text) {
                    counts.text_coverage = coverage::describe(&document);
                    counts.table_coverage = table_coverage::describe(&source, &package, &document);
                    counts.wire_coverage = wire_coverage::describe(&source, &package, &document);
                    if let Some(VerifiedLayout::Presentation(deck)) = &document.verified_layout
                        && !deck.slides.is_empty()
                    {
                        counts.primary_svgs = Some(crate::local::check_primary_m1(
                            cli,
                            path,
                            deck.slides.len(),
                        )?);
                    }
                }
                trial = Some(run_trial(&source, &package, path, &document, kind));
            }
            counts.layout = document.verified_layout;
        }
        _ => return Err(format!("다른 문서 비정상 종료코드={exit}")),
    }
    if hash(path)? != sha {
        return Err("다른 문서 원본 SHA-256 변경 감지".into());
    }
    counts.trial = trial.transpose()?;
    Ok((exit, counts))
}

pub(crate) fn run(
    root: &Path,
    expected: &toml::Table,
    cli: &Path,
    experiment: Option<TrialKind>,
) -> Result<(), String> {
    let mut paths = Vec::new();
    collect(root, false, &mut paths)?;
    paths.sort();
    if paths.is_empty() {
        println!("건너뜀: 다른 문서 샘플이 없습니다.");
        return Ok(());
    }
    if !root.join("other-kinds").is_dir()
        && root
            .file_name()
            .is_none_or(|name| !name.eq_ignore_ascii_case("other-kinds"))
    {
        println!("건너뜀: 선택 다른 문서 폴더가 없습니다. 웹 샘플 검사는 계속합니다.");
    }
    let mut seen = BTreeSet::new();
    let mut counts = [0usize; 4];
    let mut trial_counts = [0usize; 4];
    let mut preview_checks = 0;
    let mut previews_recognized = 0;
    let mut failed = false;
    let mut failures = 0usize;
    for path in paths {
        let started = Instant::now();
        let sha = match hash(&path) {
            Ok(sha) => sha,
            Err(_) => {
                failed = true;
                failures += 1;
                println!("실패=해시읽기실패");
                continue;
            }
        };
        let prefix = &sha[..12];
        if !seen.insert(sha.clone()) {
            println!("SHA={prefix} 중복=건너뜀");
            continue;
        }
        let row = expected.get(prefix).and_then(toml::Value::as_table);
        match inspect(&path, &sha, row, cli, experiment) {
            Ok((exit, observation)) => {
                counts[0] += 1;
                counts[1] += usize::from(exit == 0);
                counts[2] += usize::from(exit == 3);
                counts[3] += observation.canvases;
                println!(
                    "SHA={prefix} IWA={} 종료코드={exit} 캔버스={} 객체={} 글저장소={} 글자수={} 이미지={} 미리보기={} 미지원={} 추정보기={} 편집거부={} L0=통과 변형={} 시간ms={:.2}",
                    observation.iwa,
                    observation.canvases,
                    observation.objects,
                    observation.text_storages,
                    observation.characters,
                    observation.images,
                    observation.preview,
                    observation.unsupported,
                    if exit == 0 { "통과" } else { "해당없음" },
                    if exit == 0 {
                        "kind-read-only"
                    } else {
                        "해당없음"
                    },
                    if exit == 3 { "미지원" } else { "직접IWA" },
                    started.elapsed().as_secs_f64() * 1000.0
                );
                if let Some(shape) = observation.unsupported_shape {
                    preview_checks += usize::from(shape.outer_preview.is_some());
                    previews_recognized += usize::from(shape.outer_preview == Some(true));
                    println!(
                        "SHA={prefix} 저장형식={} 겉미리보기검사={} 겉미리보기인식={}",
                        shape.variant,
                        usize::from(shape.outer_preview.is_some()),
                        usize::from(shape.outer_preview == Some(true)),
                    );
                    if let Some(inner) = shape.nested_index {
                        println!(
                            "SHA={prefix} 중첩인덱스={} 겉인덱스항목={} 속항목={} 속IWA={}",
                            inner.status, inner.matches, inner.entries, inner.iwa,
                        );
                        if let Some([body, slides, placements, media]) = inner.layout_counts {
                            println!(
                                "SHA={prefix} 속확인본문={body} 속주슬라이드={slides} 속주슬라이드직접배치={placements} 겉미디어연결항목={media}"
                            );
                        }
                    }
                }
                match observation.layout {
                    Some(VerifiedLayout::WordBody(_)) => {
                        println!("SHA={prefix} 확인본문연결=1")
                    }
                    Some(VerifiedLayout::Presentation(deck)) => {
                        println!("SHA={prefix} 확인주슬라이드참조={}", deck.slides.len())
                    }
                    None => {}
                }
                if let Some(coverage) = observation.text_coverage {
                    println!("SHA={prefix} {coverage}");
                }
                if let Some(coverage) = observation.wire_coverage {
                    println!("SHA={prefix} {coverage}");
                }
                if let Some(coverage) = observation.table_coverage {
                    println!("SHA={prefix} {coverage}");
                }
                if let Some(count) = observation.primary_svgs {
                    println!("SHA={prefix} 주슬라이드SVG={count}");
                }
                if let (Some(kind), Some(trial)) = (experiment, observation.trial) {
                    let label = kind.label();
                    let (category, status, attempts, reasons) = match trial {
                        Trial::Unsupported => (0, "미지원", 0, None),
                        Trial::NoCandidate => (1, "후보없음", 0, None),
                        Trial::Refused(attempts, reasons) => (2, "거부", attempts, Some(reasons)),
                        Trial::Verified(attempts) => (3, "L0다름·L1–L3통과", attempts, None),
                    };
                    trial_counts[category] += 1;
                    println!("SHA={prefix} 실험{label}={status} 시도={attempts}");
                    if let Some(reasons) = reasons {
                        for (reason, count) in reasons {
                            println!("SHA={prefix} 실험{label}거부={reason} 개수={count}");
                        }
                    }
                }
            }
            Err(error) => {
                failed = true;
                failures += 1;
                println!(
                    "SHA={prefix} 실패={error} 시간ms={:.2}",
                    started.elapsed().as_secs_f64() * 1000.0
                );
            }
        }
    }
    // Optional future samples do not change the fixed original spreadsheet expectations.
    let missing = expected
        .iter()
        .filter(|(sha, row)| {
            row.get("other_kind").and_then(toml::Value::as_bool) == Some(true)
                && !seen.iter().any(|full| full.starts_with(sha.as_str()))
        })
        .count();
    if missing != 0 {
        failed = true;
    }
    println!(
        "다른 문서 합계: 파일={} 읽기전용={} 미지원변형={} SVG캔버스={} L0={} 편집거부={} 실패={failures} 누락={missing}",
        counts[0], counts[1], counts[2], counts[3], counts[0], counts[1]
    );
    if counts[2] != 0 {
        println!("미지원 겉미리보기 합계: 검사={preview_checks} 인식={previews_recognized}");
    }
    if let Some(kind) = experiment {
        println!(
            "실험 {} 합계: 미지원={} 후보없음={} 거부={} L1–L3통과={}",
            kind.label(),
            trial_counts[0],
            trial_counts[1],
            trial_counts[2],
            trial_counts[3]
        );
    }
    if failed {
        Err("다른 문서 샘플 검사 실패".into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn wrapped_legacy_diagnostics_find_saved_preview_and_only_parse_nested_container() {
        use lc_fixtures::{Item, media::png, package};
        let preview = png();
        let xml = package(&[
            Item::stored("index.xml", b"unused"),
            Item::stored("QuickLook/Preview.png", &preview),
        ])
        .unwrap();
        let parsed = Package::open(&xml);
        let shape = unsupported_shape(&xml, parsed.as_ref(), Path::new("authored.pages"));
        assert_eq!(shape.variant, "zip-xml");
        assert_eq!(shape.outer_preview, Some(true));
        assert!(shape.nested_index.is_none());
        let shape = unsupported_shape(&xml, parsed.as_ref(), Path::new("authored.xml.gz"));
        assert_eq!(shape.outer_preview, None);

        let inner = package(&[Item::stored("Index/Document.iwa", b"unused")]).unwrap();
        let nested = package(&[Item::stored("Index.zip", &inner)]).unwrap();
        let parsed = Package::open(&nested);
        let shape = unsupported_shape(&nested, parsed.as_ref(), Path::new("authored.key"));
        assert_eq!(shape.variant, "nested-zip");
        assert_eq!(shape.outer_preview, Some(false));
        let inner = shape.nested_index.unwrap();
        assert_eq!(inner.status, "direct-iwa");
        assert_eq!([inner.matches, inner.entries, inner.iwa], [1, 1, 1]);
        assert_eq!(inner.layout_counts, None);
    }

    #[test]
    fn nested_word_counts_a_verified_inner_body_only_for_pages() {
        use lc_fixtures::{Item, archive, package, table::reference};
        use lc_schema as s;
        let mut root = Vec::new();
        reference(s::view_word_root::LAYOUT.number, 11, &mut root);
        reference(s::view_word_root::BODY.number, 13, &mut root);
        reference(s::view_word_root::FLOW.number, 12, &mut root);
        let mut flow = Vec::new();
        reference(s::view_word_flow::BODY.number, 13, &mut flow);
        let mut raw = Vec::new();
        for (id, kind, body) in [
            (10, s::view_word_root::TYPE_ID, root),
            (11, s::view_word_layout::TYPE_ID, vec![]),
            (12, s::view_word_flow::TYPE_ID, flow),
            (
                13,
                s::text_storage::TYPE_ID,
                lc_fixtures::text::storage("본문", &[], None),
            ),
            (601, s::text_paragraph_style::TYPE_ID, vec![]),
        ] {
            raw.extend(archive(id, kind, &body).unwrap());
        }
        let encoded = lc_container::iwa::encode_chunks(&raw).unwrap();
        let inner = package(&[Item::stored("Index/Document.iwa", &encoded)]).unwrap();
        let outer = package(&[Item::stored("Index.zip", &inner)]).unwrap();
        let parsed = Package::open(&outer).unwrap();
        assert_eq!(
            nested_shape(&outer, &parsed, Path::new("authored.pages")).layout_counts,
            Some([1, 0, 0, 0])
        );
        assert_eq!(
            nested_shape(&outer, &parsed, Path::new("authored.key")).layout_counts,
            None
        );
    }

    #[test]
    fn wrapped_legacy_diagnostics_count_header_only_png_as_checked_and_unusable() {
        use lc_fixtures::{Item, media::png, package};
        let preview = png();
        let xml = package(&[
            Item::stored("index.xml", b"unused"),
            Item::stored("QuickLook/Preview.png", &preview[..33]),
        ])
        .unwrap();
        let parsed = Package::open(&xml);
        let shape = unsupported_shape(&xml, parsed.as_ref(), Path::new("authored.pages"));
        assert_eq!(shape.variant, "zip-xml");
        assert_eq!(shape.outer_preview, Some(false));
    }

    #[test]
    fn wrapped_legacy_diagnostics_do_not_parse_ambiguous_indices_or_bare_gzip() {
        use lc_fixtures::{Item, package};
        let duplicate = package(&[
            Item::stored("Index.zip", b"unused"),
            Item::stored("Index.zip", b"unused"),
        ])
        .unwrap();
        let parsed = Package::open(&duplicate);
        let inner = unsupported_shape(&duplicate, parsed.as_ref(), Path::new("authored.key"))
            .nested_index
            .unwrap();
        assert_eq!(inner.status, "ambiguous-entry");
        assert_eq!([inner.matches, inner.entries, inner.iwa], [2, 0, 0]);

        let gzip = b"\x1f\x8b\x08unused".to_vec();
        let parsed = Package::open(&gzip);
        let shape = unsupported_shape(&gzip, parsed.as_ref(), Path::new("authored.xml.gz"));
        assert_eq!(shape.variant, "bare-gzip");
        assert_eq!(shape.outer_preview, None);
        assert!(shape.nested_index.is_none());
    }

    #[test]
    fn experimental_trial_changes_one_same_width_scalar_without_touching_control_or_composed_text()
    {
        for (original, expected) in [
            ("\u{1}A\r\n", "\u{1}B\r\n"),
            ("é", "æ"),
            ("가", "나"),
            ("\t😀\n", "\t🙂\n"),
            ("a\u{301} B", "a\u{301} A"),
        ] {
            let replacement = replace_scalar(original).unwrap();
            assert_eq!(replacement, expected);
            assert_eq!(replacement.len(), original.len());
            assert_eq!(
                replacement.encode_utf16().count(),
                original.encode_utf16().count()
            );
        }
        for original in ["\t\r\n\u{1}", "a\u{301}", "😀\u{fe0f}", "😀\u{200d}🙂"] {
            assert_eq!(replace_scalar(original), None);
        }
    }

    #[test]
    fn collection_includes_bare_xml_only_in_sample_scopes_and_skips_private_artifacts() {
        let temp = Temporary::new().unwrap();
        for dir in [
            "web/nested",
            "other-kinds",
            "screens",
            "web/l4",
            "unrelated",
        ] {
            fs::create_dir_all(temp.dir.join(dir)).unwrap();
        }
        for name in [
            "web/nested/a.pages",
            "web/b.KEY",
            "web/c.xml.gz",
            "other-kinds/d.apxl.gz",
            "screens/e.pages",
            "web/l4/f.key",
            "unrelated/g.xml.gz",
            "h.numbers",
            "web/i.png",
        ] {
            fs::write(temp.dir.join(name), b"authored").unwrap();
        }
        let mut found = Vec::new();
        collect(&temp.dir, false, &mut found).unwrap();
        assert_eq!(found.len(), 4);
    }
    #[test]
    fn l0_copies_even_unsupported_bare_gzip_without_parsing() {
        let temp = Temporary::new().unwrap();
        let path = temp.dir.join("authored.xml.gz");
        fs::write(&path, b"\x1f\x8bsynthetic unsupported body").unwrap();
        l0(&FileSource::open(&path).unwrap(), &hash(&path).unwrap()).unwrap();
    }
}
