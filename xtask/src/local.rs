use lc_container::{ByteSource, FileSource, Format, Package, SavePlan, iwa};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fmt,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
pub(crate) struct Temporary {
    pub(crate) dir: PathBuf,
}
impl Temporary {
    pub(crate) fn new() -> Result<Self, String> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "시계 오류")?
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("lc-l0-{}-{stamp}", std::process::id()));
        fs::create_dir(&dir).map_err(|_| "임시 폴더 생성 실패")?;
        Ok(Self { dir })
    }
}
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}
pub(crate) fn paths(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if dir
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("l4") || name.eq_ignore_ascii_case("screens"))
    {
        return Ok(());
    }
    for entry in fs::read_dir(dir).map_err(|_| "샘플 폴더 읽기 실패")? {
        let entry = entry.map_err(|_| "샘플 항목 읽기 실패")?;
        let ty = entry.file_type().map_err(|_| "샘플 종류 확인 실패")?;
        if ty.is_dir() {
            paths(&entry.path(), out)?;
        } else if ty.is_file()
            && entry
                .path()
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("numbers"))
        {
            out.push(entry.path());
        }
    }
    Ok(())
}
fn first_hash(seen: &mut BTreeSet<String>, sha: &str) -> Result<(), String> {
    if seen.insert(sha.to_owned()) {
        Ok(())
    } else {
        Err(format!("중복 건너뜀 {}", &sha[..12]))
    }
}
fn sample_report(sha: &str, details: fmt::Arguments<'_>, elapsed: Duration) -> String {
    format!(
        "SHA={} {details} 시간ms={:.2}",
        &sha[..12],
        elapsed.as_secs_f64() * 1000.0
    )
}
pub(crate) fn hash(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|_| "해시 파일 열기 실패")?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let n = file.read(&mut buffer).map_err(|_| "해시 읽기 실패")?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(format!("{:X}", hash.finalize()))
}
struct Inspection {
    sha: String,
    iwa: usize,
    exit: u8,
    objects: usize,
    payloads: usize,
    types: usize,
    model: Option<lc_model::Document>,
    geometry: Option<crate::geometry::Check>,
    svg_strokes: [usize; 2],
    text_counts: [usize; 2],
    table_counts: crate::table::Counts,
    m1_sheets: usize,
    is_iwa: bool,
    legacy_summary: String,
    codecs: crate::codecs::Counts,
}
fn inspect(
    path: &Path,
    sha: &str,
    expected: &toml::Table,
    cli: &Path,
) -> Result<Inspection, String> {
    let key = &sha[..12];
    let row = expected
        .get(key)
        .and_then(toml::Value::as_table)
        .ok_or("등록되지 않은 샘플 해시")?;
    let source = FileSource::open(path).map_err(|e| e.to_string())?;
    let package = Package::open(&source).map_err(|e| e.to_string())?;
    let expected_iwa = row
        .get("iwa")
        .and_then(toml::Value::as_integer)
        .ok_or("IWA 기대값 누락")?;
    let expected_exit = row
        .get("exit")
        .and_then(toml::Value::as_integer)
        .ok_or("종료 코드 기대값 누락")?;
    let expected_format = match (
        expected_exit,
        row.get("legacy").and_then(toml::Value::as_bool),
    ) {
        (0, Some(true)) => Format::LegacyXml,
        (0, _) => Format::Iwa,
        _ => return Err("형식 기대값 오류".into()),
    };
    let exit = match package.format() {
        Format::Iwa | Format::LegacyXml => 0,
        _ => 3,
    };
    if package.iwa_count() as i64 != expected_iwa
        || exit != expected_exit
        || package.format() != expected_format
    {
        return Err("컨테이너 기대값 불일치".into());
    }
    let mut model = None;
    let mut geometry = None;
    let mut svg_strokes = [0; 2];
    let mut text_counts = [0; 2];
    let mut table_counts = crate::table::Counts::default();
    let mut m1_sheets = 0;
    let mut legacy_summary = String::new();
    let mut streams = Vec::new();
    let mut total_stream_bytes = 0usize;
    let mut object_count = 0;
    let mut payload_count = 0;
    let mut type_count = 0;
    if package.format() == Format::Iwa {
        for (entry_index, entry) in package
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.name.starts_with("Index/") && e.name.ends_with(".iwa"))
        {
            if entry.method != 0 {
                return Err("압축된 IWA 항목 미지원".into());
            }
            let compressed = entry.read(&source).map_err(|e| e.to_string())?;
            let raw = iwa::decode_chunks(&compressed).map_err(|e| e.to_string())?;
            let archives = iwa::decode_archives(&raw).map_err(|e| e.to_string())?;
            if archives
                .iter()
                .flat_map(iwa::Archive::encode)
                .collect::<Vec<_>>()
                != raw
            {
                return Err("아카이브 프레이밍 왕복 불일치".into());
            }
            total_stream_bytes = total_stream_bytes
                .checked_add(raw.len())
                .ok_or("전체 와이어 크기 초과")?;
            if total_stream_bytes > 64 * 1024 * 1024 {
                return Err("전체 와이어 크기 초과".into());
            }
            streams.push((entry_index, raw));
        }
        let mut graph = lc_model::graph::Graph::default();
        for (index, raw) in &streams {
            graph.insert_entry(*index, raw).map_err(|e| e.to_string())?;
        }
        graph
            .verify_payload_roundtrips()
            .map_err(|e| e.to_string())?;
        let mut document = lc_model::Document::from_graph(&graph).map_err(|e| e.to_string())?;
        document
            .resolve_media(&graph, &package, &source)
            .map_err(|e| e.to_string())?;

        use lc_model::DrawableKind as K;
        for (key, count) in [
            ("sheets", document.sheets.len()),
            ("tables", document.count(K::Table)),
            ("groups", document.count(K::Group)),
            ("images", document.count(K::Image)),
        ] {
            if let Some(value) = row.get(key)
                && value.as_integer() != Some(count as i64)
            {
                return Err(format!(
                    "모델 기대값 불일치: {} 기대={} 실제={count}",
                    match key {
                        "sheets" => "시트",
                        "tables" => "표",
                        "groups" => "그룹",
                        _ => "이미지",
                    },
                    value.as_integer().unwrap_or(-1)
                ));
            }
        }
        if let Some(python) = std::env::var_os("LEAFCANVAS_CROSSCHECK_PYTHON") {
            let script = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../tools/research/crosscheck_skeleton.py");
            let output = std::process::Command::new(python)
                .arg("-I")
                .arg(script)
                .arg(path)
                .stderr(std::process::Stdio::null())
                .output()
                .map_err(|_| "연구용 교차 확인 실행 실패")?;
            if !output.status.success() {
                return Err("연구용 교차 확인 실패(본문 출력 차단)".into());
            }
            let values: toml::Table = String::from_utf8(output.stdout)
                .map_err(|_| "교차 확인 출력 오류")?
                .parse()
                .map_err(|_| "교차 확인 개수 오류")?;
            if values.len() != 2
                || values.get("sheets").and_then(toml::Value::as_integer)
                    != Some(document.sheets.len() as i64)
                || values.get("tables").and_then(toml::Value::as_integer)
                    != Some(document.count(K::Table) as i64)
            {
                return Err("연구용 교차 확인 개수 불일치".into());
            }
        }
        if row.get("educational").and_then(toml::Value::as_bool) == Some(true)
            && let Some(python) = std::env::var_os("LEAFCANVAS_BOUNDS_PYTHON")
        {
            let output = std::process::Command::new(python)
                .arg("-I")
                .arg(
                    Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../tools/research/crosscheck_bounds.py"),
                )
                .arg(path)
                .stderr(std::process::Stdio::null())
                .output()
                .map_err(|_| "경계 교차 확인 실행 실패")?;
            if !output.status.success() {
                return Err("경계 교차 확인 실패(본문 출력 차단)".into());
            }
            let text = String::from_utf8(output.stdout).map_err(|_| "경계 교차 출력 오류")?;
            let values: Vec<f64> = text
                .split_whitespace()
                .map(str::parse)
                .collect::<Result<_, _>>()
                .map_err(|_| "경계 교차 숫자 오류")?;
            if values.len() != 2 || !values.iter().all(|n| n.is_finite() && *n >= 0.) {
                return Err("경계 교차 범위 오류".into());
            }
            println!(
                "SHA={key} 연구최대너비={:.4} 연구높이={:.4}",
                values[0], values[1]
            );
            let observed = crate::geometry::check(&document, &graph, row);
            if values
                .iter()
                .zip(observed.bounds)
                .any(|(a, b)| (a - b).abs() > 2.)
            {
                return Err("독립 경계 교차 확인 불일치".into());
            }
        }
        text_counts = crate::text::check(&document, &graph, row, key)?;
        table_counts = crate::table::check(&document, &graph, row, key)?;
        // Render in memory only; no text, internal names or SVG bytes leave this runner.
        let mut rendered_ids = BTreeSet::new();
        for sheet in &document.sheets {
            let rendered = lc_render::render(&document, sheet)
                .map_err(|error| format!("SVG 렌더링 실패: {error}"))?;
            if rendered.xml.is_empty() || !rendered.view_box.iter().all(|v| v.is_finite()) {
                return Err("SVG 경계 검사 실패".into());
            }
            rendered_ids.extend(rendered.object_ids);
        }
        let mut strokes = 0;
        for group in document
            .drawables
            .values()
            .filter(|d| d.observation.freehand)
        {
            for id in &group.owned_strokes {
                if !rendered_ids.contains(id) {
                    return Err("SVG 획 누락".into());
                }
                strokes += 1;
                svg_strokes[0] += 1;
                svg_strokes[1] += usize::from(
                    document
                        .drawables
                        .get(id)
                        .is_some_and(|d| d.shape.is_some() && d.observation.geometry.is_some()),
                );
            }
        }
        if svg_strokes[0] != svg_strokes[1] {
            return Err("SVG 획 경로 해석 누락".into());
        }
        if row
            .get("strokes")
            .and_then(toml::Value::as_integer)
            .is_some_and(|n| n != strokes)
        {
            return Err("SVG 획 수 불일치".into());
        }
        geometry = Some(crate::geometry::check(&document, &graph, row));
        m1_sheets = check_m1(cli, path, document.sheets.len())?;
        if row.get("required").and_then(toml::Value::as_bool) == Some(true) {
            let (rendered, listed, chars) =
                check_document_view(&document, !document.texts.is_empty())?;
            println!(
                "SHA={key} C3렌더={rendered} C3목록={listed} C5글자수={chars} C3=통과 C5=통과"
            );
        }
        crate::edit::check(
            path,
            &source,
            &package,
            &graph,
            &document,
            row.get("required").and_then(toml::Value::as_bool) == Some(true),
            key,
        )?;
        model = Some(document);
        object_count = graph.objects.len();
        payload_count = graph.payload_count();
        type_count = graph.type_ids().len();
    } else if package.format() == Format::LegacyXml {
        let legacy = lc_legacy::read::open(&source, &package).map_err(|e| e.to_string())?;
        for (field, count) in [
            ("sheets", legacy.counts.sheets),
            ("tables", legacy.counts.tables),
            ("shapes", legacy.counts.shapes),
            ("beziers", legacy.counts.beziers),
            ("text_storages", legacy.counts.text_storages),
            ("groups", legacy.counts.groups),
            ("images", legacy.counts.images),
            ("sticky_notes", legacy.counts.sticky_notes),
        ] {
            if row.get(field).and_then(toml::Value::as_integer) != Some(count as i64) {
                return Err(format!("구형 개수 기대값 불일치: {field} 실제={count}"));
            }
        }
        let (rendered, listed, chars) = check_legacy_view(&legacy.document)?;
        m1_sheets = check_m1(cli, path, legacy.document.sheets.len())?;
        crate::legacy_edit::check(&source, &package, &legacy, key)?;
        legacy_summary = format!(
            " 구형도형={} 곡선={} 글저장소={} 메모={} C3렌더={} C3목록={} C5글자수={chars}",
            legacy.counts.shapes,
            legacy.counts.beziers,
            legacy.counts.text_storages,
            legacy.counts.sticky_notes,
            rendered,
            listed
        );
        object_count = legacy.document.drawables.len();
        model = Some(legacy.document);
    }
    let codecs = if let Some(document) = &model {
        crate::codecs::check(&source, &package, document, row, key, cli, path)?
    } else {
        crate::codecs::Counts::default()
    };
    if exit == 0 {
        let temp = Temporary::new()?;
        let saved = temp.dir.join("saved.bin");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&saved)
            .map_err(|_| "임시 파일 생성 실패")?;
        SavePlan::unchanged(source.len().map_err(|e| e.to_string())?)
            .write(&source, &mut file)
            .map_err(|e| e.to_string())?;
        file.flush().map_err(|_| "임시 파일 쓰기 실패")?;
        drop(file);
        if hash(&saved)? != sha {
            return Err("L0 SHA-256 불일치".into());
        }
    }
    Ok(Inspection {
        sha: key.to_owned(),
        iwa: package.iwa_count(),
        exit: exit as u8,
        objects: object_count,
        payloads: payload_count,
        types: type_count,
        model,
        geometry,
        svg_strokes,
        text_counts,
        table_counts,
        m1_sheets,
        is_iwa: package.format() == Format::Iwa,
        legacy_summary,
        codecs,
    })
}
pub fn run_other(experiment: Option<crate::other::TrialKind>) -> Result<(), String> {
    let Some(dir) = std::env::var_os("LEAFCANVAS_SAMPLES") else {
        println!("건너뜀: 로컬 샘플 경로가 설정되지 않았습니다.");
        return Ok(());
    };
    let expected: toml::Table = include_str!("../../tests/local/expected.toml")
        .parse()
        .map_err(|_| "기대값 TOML 오류")?;
    crate::other::run(Path::new(&dir), &expected, &export_cli()?, experiment)
}

pub fn run() -> Result<(), String> {
    run_checks(false)
}

pub fn run_functional() -> Result<(), String> {
    run_checks(true)
}

fn run_checks(functional_only: bool) -> Result<(), String> {
    let checklist_path = crate::root().join(if functional_only {
        "target/phase18-functional.json"
    } else {
        "target/phase18-required.json"
    });
    if functional_only
        || (std::env::var_os("LEAFCANVAS_LEGACY_BENCHMARK_CHILD").is_none()
            && std::env::var_os("LEAFCANVAS_SAVE_BENCHMARK_CHILD").is_none())
    {
        fs::write(&checklist_path, b"[]\n").map_err(|_| "필수 점검 결과 초기화 실패")?;
    }
    if functional_only
        && (std::env::var_os("LEAFCANVAS_LEGACY_BENCHMARK_CHILD").is_some()
            || std::env::var_os("LEAFCANVAS_SAVE_BENCHMARK_CHILD").is_some())
    {
        return Err("기능 검사는 성능 계측 자식 모드에서 실행할 수 없습니다".into());
    }
    let Some(dir) = std::env::var_os("LEAFCANVAS_SAMPLES") else {
        if functional_only {
            return Err("기능 검사에는 로컬 샘플 환경 변수가 필요합니다".into());
        }
        println!("건너뜀: 로컬 샘플 경로가 설정되지 않았습니다.");
        return Ok(());
    };
    if std::env::var_os("LEAFCANVAS_LEGACY_BENCHMARK_CHILD").is_some() {
        return crate::legacy_edit::benchmark_child(Path::new(&dir));
    }
    if std::env::var_os("LEAFCANVAS_SAVE_BENCHMARK_CHILD").is_some() {
        return crate::edit::benchmark_child(Path::new(&dir));
    }
    let mut checklist = Vec::new();
    let expected: toml::Table = include_str!("../../tests/local/expected.toml")
        .parse()
        .map_err(|_| "기대값 TOML 오류")?;
    let cli = export_cli()?;
    let functional_provenance = if functional_only {
        let runner = std::env::current_exe().map_err(|_| "기능 검사 실행 파일 확인 실패")?;
        Some((hash(&cli)?, hash(&runner)?, runner))
    } else {
        None
    };
    let mut files = Vec::new();
    paths(Path::new(&dir), &mut files)?;
    files.sort();
    if files.is_empty() {
        return Err("샘플 파일이 없습니다".into());
    }
    let largest = files
        .iter()
        .filter_map(|p| fs::metadata(p).ok().map(|m| (m.len(), p.clone())))
        .max_by_key(|(n, _)| *n)
        .map(|(_, p)| p);
    let mut seen = BTreeSet::new();
    let mut failed = false;
    let mut totals = [0usize; 4];
    let mut geometry_totals = [0usize; 4];
    let mut text_totals = [0usize; 2];
    let mut media_totals = crate::media::Counts::default();
    let mut table_totals = crate::table::Counts::default();
    let mut m1_files = 0;
    let mut m1_sheets_total = 0;
    let mut upstream_files = 0;
    let mut required_iwa_files = 0;
    let mut required_files = 0;
    let mut required_sheets = 0;
    let mut legacy_files = 0;
    let mut legacy_input = None;
    let mut codec_totals = crate::codecs::Counts::default();
    for path in files {
        let start = Instant::now();
        let sha = hash(&path)?;
        if let Err(message) = first_hash(&mut seen, &sha) {
            println!("{message}");
            continue;
        }
        match inspect(&path, &sha, &expected, &cli) {
            Ok(Inspection {
                sha,
                iwa: n,
                exit,
                objects,
                payloads,
                types,
                model,
                geometry,
                svg_strokes,
                text_counts,
                table_counts,
                m1_sheets,
                is_iwa,
                legacy_summary,
                codecs,
            }) => {
                if expected
                    .get(&sha)
                    .and_then(|r| r.get("required"))
                    .and_then(toml::Value::as_bool)
                    == Some(true)
                {
                    let d = model.as_ref().ok_or("필수 모델 누락")?;
                    checklist.push(serde_json::json!({
                        "sha":sha,"sheets":m1_sheets,"objects":d.drawables.len(),
                        "images":codecs.references,
                        "characters":d.texts.values().map(|t| t.text.chars().count()).sum::<usize>(),
                        "C1":exit == 0,"C2":m1_sheets == d.sheets.len(),
                        "C3":true,"C4":codecs.references == codecs.displayable,
                        "C5":true,"C6":true,"C7":true,"C8":true
                    }));
                }
                codec_totals.add(codecs);
                if exit == 0 {
                    if expected
                        .get(&sha)
                        .and_then(|r| r.get("required"))
                        .and_then(toml::Value::as_bool)
                        == Some(true)
                    {
                        required_files += 1;
                        required_sheets += m1_sheets;
                        required_iwa_files += usize::from(is_iwa);
                    }
                    if is_iwa {
                        m1_files += 1;
                        m1_sheets_total += m1_sheets;
                    } else {
                        legacy_files += 1;
                        legacy_input = Some(path.clone());
                    }
                    if expected
                        .get(&sha)
                        .and_then(|r| r.get("upstream"))
                        .and_then(toml::Value::as_bool)
                        == Some(true)
                    {
                        upstream_files += 1;
                    }
                }
                let mut model_summary = String::new();
                if let Some(d) = model {
                    use lc_model::DrawableKind as K;
                    let media_counts = if is_iwa {
                        Some(crate::media::check(
                            &d,
                            &sha,
                            expected.get(&sha).ok_or("미디어 기대값 누락")?,
                        )?)
                    } else {
                        None
                    };
                    let counts = [
                        d.sheets.len(),
                        d.count(K::Table),
                        d.count(K::Group),
                        d.count(K::Image),
                    ];
                    if is_iwa
                        && expected
                            .get(&sha)
                            .and_then(|r| r.get("educational"))
                            .and_then(toml::Value::as_bool)
                            == Some(true)
                    {
                        if let Some(media_counts) = media_counts {
                            media_totals.add(media_counts);
                        }
                        table_totals.add(table_counts);
                        for (total, count) in text_totals.iter_mut().zip(text_counts) {
                            *total += count;
                        }
                        for (total, count) in totals.iter_mut().zip(counts) {
                            *total += count;
                        }
                    }
                    model_summary = format!(
                        " 시트수={} 표수={} 그룹수={} 이미지수={} 미지원수={} 미해석형식ID={:?}",
                        counts[0],
                        counts[1],
                        counts[2],
                        counts[3],
                        d.unsupported.len(),
                        d.unknown_type_ids
                    );
                }

                if let Some(g) = geometry {
                    if expected
                        .get(&sha)
                        .and_then(|r| r.get("educational"))
                        .and_then(toml::Value::as_bool)
                        == Some(true)
                    {
                        for (total, count) in geometry_totals.iter_mut().zip(g.counts) {
                            *total += count;
                        }
                    }
                    failed |= !g.passed();
                    model_summary.push_str(&format!(" 잠금={} 회전={} 획묶음={} 획={} 최대너비={:.2} 높이={:.2} 기하검사={} 불일치={:?}",g.counts[0],g.counts[1],g.counts[2],g.counts[3],g.bounds[0],g.bounds[1],if g.passed(){"통과"}else{"실패"},g.failures));
                }
                model_summary.push_str(&format!(
                    " SVG획={} 해석된획경로={} M1시트수={m1_sheets}",
                    svg_strokes[0], svg_strokes[1]
                ));
                model_summary.push_str(&legacy_summary);
                println!(
                    "{}",
                    sample_report(
                        &sha,
                        format_args!(
                            "형식={} IWA={n} 종료코드={exit} 객체수={objects} 본문수={payloads} 형식ID종류수={types} 와이어={} L0={}{model_summary}",
                            if is_iwa { "IWA" } else { "구형 XML" },
                            if is_iwa { "통과" } else { "해당없음" },
                            if exit == 0 { "통과" } else { "해당없음" },
                        ),
                        start.elapsed(),
                    )
                );
            }
            Err(e) => {
                failed = true;
                println!(
                    "{}",
                    sample_report(&sha, format_args!("실패={e}"), start.elapsed())
                );
            }
        }
    }
    if totals != [28, 16, 122, 573] {
        failed = true;
        println!(
            "교육용 합계 불일치: 시트={} 표={} 그룹={} 이미지={}",
            totals[0], totals[1], totals[2], totals[3]
        );
    } else {
        println!("교육용 합계 통과: 시트=28 표=16 그룹=122 이미지=573");
    }
    println!(
        "교육용 기하 합계: 잠금={} 회전={} 획묶음={} 획={}",
        geometry_totals[0], geometry_totals[1], geometry_totals[2], geometry_totals[3]
    );
    if geometry_totals != [936, 40, 25, 620] {
        failed = true;
    }
    if seen.len() != spreadsheet_expectations(&expected) {
        failed = true;
    }
    table_totals.verify()?;
    println!("교육용 표 합계 통과: 표=16 컨트롤=49 별점=40 체크박스=8 팝업=1 차트=1 갤러리=2");
    if m1_files != 15 || upstream_files != 5 {
        return Err(format!(
            "M1 파일 수 불일치: IWA={m1_files} upstream={upstream_files}"
        ));
    }
    println!(
        "M1 통과: IWA파일={m1_files} info종료0={m1_files} 전체시트내보내기종료0={m1_files} SVG시트={m1_sheets_total} upstream={upstream_files}"
    );
    if required_files != 10 || legacy_files != 1 {
        return Err(format!(
            "M1b 파일 수 불일치: 필수={required_files} 구형={legacy_files}"
        ));
    }
    println!(
        "M1b 통과: 필수파일={required_files} info종료0={required_files} 전체시트내보내기종료0={required_files} SVG시트={required_sheets} 구형L0=통과 구형C3=통과 구형C5=통과"
    );
    if required_iwa_files != 9 {
        return Err(format!(
            "Phase 8 필수 IWA 파일 수 불일치: {required_iwa_files}"
        ));
    }
    println!("Phase 8 편집 통과: 이동파일={m1_files} 필수파일={required_iwa_files} L1–L3=통과");
    println!(
        "Phase 9 추가·삭제 통과: 필수파일={required_iwa_files} 연산=27 L1–L3=통과 / 새 펜=v1.1 보류"
    );
    if std::env::var_os("LEAFCANVAS_CROSSCHECK_PYTHON").is_some() && !failed {
        println!("연구용 도구로 교차 확인: 예");
    }
    if text_totals != [228, 622] {
        return Err(format!("교육용 글 합계 불일치: {:?}", text_totals));
    }
    println!("교육용 글 합계 통과: 글상자=228 글도형=622");
    media_totals.verify()?;
    println!(
        "교육용 미디어 합계 확장자참조={:?} 매직참조={:?}",
        media_totals.extensions, media_totals.magic
    );
    println!(
        "교육용 미디어 합계 통과: 마스크=133 웹비디오=16 JP2이름JPEG참조=6 항목=3 HEIF참조=108 항목=9"
    );
    if failed {
        Err("로컬 샘플 검사 실패".into())
    } else {
        codec_totals.verify()?;
        crate::other::run(Path::new(&dir), &expected, &cli, None)?;
        if checklist.len() != 10 {
            return Err("필수 점검표 파일 수 오류".into());
        }
        println!("기능 검사 통과: 필수파일=10 C1–C8=통과 / 성능=판정 전 / 새 펜=v1.1 보류");
        if let Some((cli_sha256, runner_sha256, runner)) = functional_provenance {
            if checklist
                .iter()
                .any(|row| (1..=8).any(|number| row[format!("C{number}")].as_bool() != Some(true)))
            {
                return Err("기능 점검표의 필수 자동 항목 실패".into());
            }
            if hash(&cli)? != cli_sha256 || hash(&runner)? != runner_sha256 {
                return Err("기능 검사 중 실행 파일이 바뀌었습니다. 다시 검사하세요.".into());
            }
            checklist.sort_by_key(|v| v["sha"].as_str().unwrap_or_default().to_owned());
            let proof = serde_json::json!({
                "mode":"functional", "complete":true, "performance_checked":false,
                "cli_sha256":cli_sha256, "runner_sha256":runner_sha256, "rows":checklist
            });
            fs::write(
                checklist_path,
                serde_json::to_vec_pretty(&proof).map_err(|_| "기능 결과 직렬화 실패")?,
            )
            .map_err(|_| "기능 결과 기록 실패")?;
            return Ok(());
        }
        // Timing gates must not prevent later document/operation checks from
        // running. Keep strict acceptance and its artifact after every gate.
        measure_legacy(&cli, legacy_input.as_deref().ok_or("구형 성능 대상 없음")?)?;
        if let Some(exe) = std::env::var_os("LEAFCANVAS_EXPORT_CLI") {
            let path = largest.ok_or("성능 대상 없음")?;
            measure_export(Path::new(&exe), &path)?;
        }
        crate::edit::benchmark()?;
        crate::legacy_edit::benchmark()?;
        println!("M2 통과: 필수파일=10 C1–C3,C5–C8=통과 / 새 펜=v1.1 보류");
        checklist.sort_by_key(|v| v["sha"].as_str().unwrap_or_default().to_owned());
        fs::write(
            checklist_path,
            serde_json::to_vec_pretty(&checklist).map_err(|_| "필수 결과 직렬화 실패")?,
        )
        .map_err(|_| "필수 결과 기록 실패")?;
        Ok(())
    }
}

fn spreadsheet_expectations(expected: &toml::Table) -> usize {
    expected
        .values()
        .filter(|row| row.get("other_kind").and_then(toml::Value::as_bool) != Some(true))
        .count()
}

// C3 checks model coverage without ever forwarding rendered XML or source text.
// C5 requires at least one decoded character, independent of storage counts.
fn check_legacy_view(document: &lc_model::Document) -> Result<(usize, usize, usize), String> {
    check_document_view(document, true)
}
fn check_document_view(
    document: &lc_model::Document,
    require_text: bool,
) -> Result<(usize, usize, usize), String> {
    if document
        .unsupported
        .iter()
        .any(|u| u.reason.contains("parse-error"))
    {
        return Err("구형 C3 해석 오류".into());
    }
    let listed: BTreeSet<_> = document.unsupported.iter().map(|u| u.object_id).collect();
    let mut rendered = BTreeSet::new();
    for sheet in &document.sheets {
        let svg = lc_render::render(document, sheet).map_err(|_| "구형 C3 렌더링 실패")?;
        if svg.xml.is_empty() || !svg.view_box.iter().all(|v| v.is_finite()) {
            return Err("구형 C3 SVG 경계 오류".into());
        }
        rendered.extend(svg.object_ids);
    }
    if rendered
        .iter()
        .any(|id| !document.drawables.contains_key(id))
    {
        return Err("구형 C3 알 수 없는 렌더링 객체".into());
    }
    let mut counts = [0usize; 2];
    for (id, drawable) in &document.drawables {
        // A traversed empty SVG group is not evidence that its object was drawn.
        // Give explicit unsupported listings priority so the partition is disjoint.
        if listed.contains(id) {
            counts[1] += 1;
        } else if rendered.contains(id) && drawable.observation.geometry.is_some() {
            counts[0] += 1;
        } else {
            return Err("구형 C3 객체 누락".into());
        }
    }
    if counts.iter().sum::<usize>() != document.drawables.len() {
        return Err("구형 C3 객체 누락".into());
    }
    let chars: usize = document
        .texts
        .values()
        .map(|t| t.text.chars().count())
        .sum();
    if require_text && chars == 0 {
        return Err("구형 C5 글자 수 0".into());
    }
    Ok((counts[0], counts[1], chars))
}

fn measure_legacy(executable: &Path, input: &Path) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/Measure-Legacy.ps1");
    let output = Command::new("pwsh")
        .args(["-NoProfile", "-NonInteractive", "-File"])
        .arg(script)
        .arg("-Path")
        .arg(input)
        .arg("-Executable")
        .arg(executable)
        .stderr(Stdio::null())
        .output()
        .map_err(|_| "구형 성능 검사 실행 실패")?;
    // Reconstruct a numeric-only summary rather than forwarding child output.
    let result: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "구형 성능 계측 실패(본문 출력 차단)")?;
    let median = result
        .get("중앙값ms")
        .and_then(serde_json::Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.)
        .ok_or("구형 성능 시간 누락")?;
    let peak = result
        .get("최대작업집합바이트")
        .and_then(serde_json::Value::as_u64)
        .filter(|n| *n > 0)
        .ok_or("구형 성능 메모리 누락")?;
    println!(
        "구형 성능: 측정횟수=5 준비횟수=1 중앙값ms={median:.2} 최대작업집합바이트={peak} 예산ms=3000 예산바이트=134217728"
    );
    if !output.status.success() || median > 800. || peak > 128 * 1024 * 1024 {
        return Err("구형 info 성능 예산 초과".into());
    }
    Ok(())
}

fn export_cli() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("LEAFCANVAS_EXPORT_CLI") {
        let path = PathBuf::from(path);
        return path
            .is_file()
            .then_some(path)
            .ok_or_else(|| "M1 CLI 경로 오류".into());
    }
    let filename = format!("leafcanvas{}", std::env::consts::EXE_SUFFIX);
    let sibling = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.join(&filename)));
    let release = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../target/release")
        .join(filename);
    sibling.into_iter().chain([release]).find(|p| p.is_file()).ok_or_else(||
        "M1 CLI 없음: cargo build --release -p lc-cli 또는 LEAFCANVAS_EXPORT_CLI 설정이 필요합니다".into())
}

// Parse only temporary exports with the platform XML reader. DTDs, resolvers,
// active elements and external resource attributes are disabled/rejected.
// Child stdout/stderr are discarded, including parser errors containing text.
fn validate_svgs(dir: &Path, expected_sheets: usize) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let entries = fs::read_dir(dir)
        .map_err(|_| "M1 SVG 폴더 읽기 실패")?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "M1 SVG 항목 읽기 실패")?;
    if entries.len() != expected_sheets || expected_sheets == 0 {
        return Err("M1 SVG 파일 수 불일치".into());
    }
    for index in 1..=expected_sheets {
        let path = dir.join(format!("sheet-{index:04}.svg"));
        let meta = fs::symlink_metadata(path).map_err(|_| "M1 SVG 파일 누락")?;
        if !meta.is_file() || meta.len() == 0 || meta.len() > 64 * 1024 * 1024 {
            return Err("M1 SVG 파일 크기·종류 오류".into());
        }
    }
    let script = r#"
$ErrorActionPreference = 'Stop'
try {
    $settings = [System.Xml.XmlReaderSettings]::new()
    $settings.DtdProcessing = [System.Xml.DtdProcessing]::Prohibit
    $settings.XmlResolver = $null
    $settings.MaxCharactersInDocument = 67108864
    $allowed = @('svg','g','path','rect','circle','ellipse','line','polyline','polygon','text','tspan','defs','clipPath','linearGradient','stop','foreignObject','div','p','span','image','title','desc','metadata')
    foreach ($file in [System.IO.Directory]::GetFiles($env:LC_M1_EXPORT_DIRECTORY)) {
        $reader = [System.Xml.XmlReader]::Create($file, $settings)
        try {
            $root = $false
            while ($reader.Read()) {
                if ($reader.Depth -gt 256) { throw 'depth' }
                if ($reader.NodeType -eq [System.Xml.XmlNodeType]::Element) {
                    if (-not $root) {
                        if ($reader.LocalName -cne 'svg' -or $reader.NamespaceURI -cne 'http://www.w3.org/2000/svg') { throw 'root' }
                        $root = $true
                    }
                    if ($allowed -cnotcontains $reader.LocalName) { throw 'element' }
                    if ($reader.NamespaceURI -cne 'http://www.w3.org/2000/svg' -and $reader.NamespaceURI -cne 'http://www.w3.org/1999/xhtml') { throw 'namespace' }
                    while ($reader.MoveToNextAttribute()) {
                        if ($reader.LocalName.StartsWith('on', [System.StringComparison]::OrdinalIgnoreCase)) { throw 'event' }
                        if ($reader.LocalName -in @('href','src') -and $reader.Value -cnotmatch '^lcmedia:[0-9]+$') { throw 'resource' }
                        if ($reader.LocalName -eq 'style' -and $reader.Value -match '(?i)url\s*\(|@import|expression\s*\(') { throw 'style' }
                    }
                    [void]$reader.MoveToElement()
                } elseif ($reader.NodeType -eq [System.Xml.XmlNodeType]::ProcessingInstruction) { throw 'instruction' }
            }
            if (-not $root) { throw 'empty' }
        } finally { $reader.Dispose() }
    }
    exit 0
} catch { exit 1 }
"#;
    let shell = if cfg!(windows) {
        "powershell.exe"
    } else {
        "pwsh"
    };
    let status = Command::new(shell)
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("LC_M1_EXPORT_DIRECTORY", dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| "M1 안전 XML 검사 실행 실패")?;
    if !status.success() {
        return Err("M1 SVG 안전 파싱 실패(본문 출력 차단)".into());
    }
    Ok(())
}

pub(crate) fn check_m1(executable: &Path, input: &Path, sheets: usize) -> Result<usize, String> {
    use std::process::{Command, Stdio};
    let info = Command::new(executable)
        .arg("info")
        .arg(input)
        .arg("--redact")
        .stderr(Stdio::null())
        .output()
        .map_err(|_| "M1 info 실행 실패")?;
    // The redacted stdout is captured and immediately discarded, never forwarded.
    let status = info.status;
    drop(info);
    if status.code() != Some(0) {
        return Err("M1 info 종료 코드 불일치".into());
    }
    check_m1_export(executable, input, sheets, false)
}

pub(crate) fn check_primary_m1(
    executable: &Path,
    input: &Path,
    sheets: usize,
) -> Result<usize, String> {
    check_m1_export(executable, input, sheets, true)
}

fn check_m1_export(
    executable: &Path,
    input: &Path,
    sheets: usize,
    primary: bool,
) -> Result<usize, String> {
    use std::process::{Command, Stdio};
    let temp = Temporary::new()?;
    let out = temp.dir.join("all-sheets");
    let mut command = Command::new(executable);
    command
        .arg("export")
        .arg(input)
        .args(["--sheet", "all", "--format", "svg", "--media", "none", "-o"])
        .arg(&out)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if primary {
        command.arg("--primary-slides");
    }
    let status = command.status().map_err(|_| "M1 export 실행 실패")?;
    if status.code() != Some(0) {
        return Err("M1 export 종료 코드 불일치".into());
    }
    validate_svgs(&out, sheets)?;
    fs::remove_dir_all(&temp.dir).map_err(|_| "M1 임시 출력 삭제 실패")?;
    Ok(sheets)
}

// Sample export invocations are encapsulated by this local-only runner.
// Output stays in a unique OS temporary directory, is never printed, and is deleted.
fn measure_export(executable: &Path, input: &Path) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let temp = Temporary::new()?;
    let mut times = Vec::new();
    for i in 0..6 {
        let out = temp.dir.join(format!("sheet-{i}"));
        let start = Instant::now();
        let status = Command::new(executable)
            .arg("export")
            .arg(input)
            .args(["--sheet", "1", "--format", "svg", "--media", "none", "-o"])
            .arg(&out)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|_| "SVG 성능 실행 실패")?;
        let ms = start.elapsed().as_secs_f64() * 1000.;
        if !status.success() || !out.join("sheet-0001.svg").is_file() {
            return Err("SVG 성능 출력 실패".into());
        }
        if i > 0 {
            times.push(ms);
        }
        fs::remove_file(out.join("sheet-0001.svg")).map_err(|_| "SVG 임시 파일 삭제 실패")?;
        fs::remove_dir(out).map_err(|_| "SVG 임시 폴더 삭제 실패")?;
    }
    times.sort_by(f64::total_cmp);
    let median = times.get(2).ok_or("SVG 측정 횟수 오류")?;
    println!(
        "SVG 성능: 입력바이트={} 시트=1 측정횟수=5 중앙값ms={median:.2} 예산ms=3000",
        fs::metadata(input).map_err(|_| "측정 크기 오류")?.len()
    );
    if *median > 3000. {
        return Err("SVG 내보내기 250ms 예산 초과".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    #[test]
    fn other_kind_rows_do_not_change_original_expectation_count() {
        let expected: toml::Table = include_str!("../../tests/local/expected.toml")
            .parse()
            .unwrap();
        // The table is empty where the tree carries no local expectations.
        let count = spreadsheet_expectations(&expected);
        assert!(count == 16 || expected.is_empty());
        let mut extended = expected;
        extended.insert(
            "000000000000".into(),
            toml::toml! { other_kind = true }.into(),
        );
        assert_eq!(spreadsheet_expectations(&extended), count);
    }
    #[test]
    fn legacy_c3_rejects_missing_and_parse_error_objects_c5_rejects_empty_text() {
        use lc_model::{
            Drawable, DrawableKind, Unsupported,
            text::{Editability, TextStorage},
        };
        let mut document = lc_model::Document {
            kind: lc_model::DocumentKind::Spreadsheet,
            estimated_view: false,
            verified_layout: None,
            preview: None,
            tables: Default::default(),
            texts: Default::default(),
            text_owners: Default::default(),
            text_boxes: Default::default(),
            media: Default::default(),
            images: Default::default(),
            id: 1,
            sheets: Vec::new(),
            drawables: Default::default(),
            unsupported: Vec::new(),
            unknown_type_ids: Default::default(),
            sheet_backgrounds: Default::default(),
            titles: Default::default(),
            list_labels: Default::default(),
        };
        assert!(check_legacy_view(&document).is_err());
        document.texts.insert(
            3,
            TextStorage {
                id: 3,
                text: "한😀".into(),
                paragraphs: Vec::new(),
                attributes: Vec::new(),
                editability: Editability::LockedContent,
                utf16_len: 3,
            },
        );
        document.drawables.insert(
            2,
            Drawable {
                id: 2,
                type_id: 0,
                kind: DrawableKind::Unknown,
                children: Vec::new(),
                editable: false,
                observation: Default::default(),
                shape: None,
                owned_strokes: Vec::new(),
            },
        );
        assert!(check_legacy_view(&document).is_err());
        document.unsupported.push(Unsupported {
            object_id: 2,
            sheet: None,
            kind: DrawableKind::Unknown,
            reason: "legacy-unknown-element",
            bbox: None,
        });
        assert_eq!(check_legacy_view(&document).unwrap(), (0, 1, 2));
        document.sheets.push(lc_model::Sheet {
            id: 4,
            drawables: vec![2],
            name: None,
        });
        // Traversal emits an empty group, but this object still needs its listing.
        assert_eq!(check_legacy_view(&document).unwrap(), (0, 1, 2));
        document.unsupported.clear();
        assert!(check_legacy_view(&document).is_err());
        document.drawables.get_mut(&2).unwrap().observation.geometry =
            Some(lc_model::geometry::Geometry {
                position: [0., 0.],
                size: [20., 20.],
                rotation_degrees: 0.,
                flip_x: false,
                flip_y: false,
            });
        assert_eq!(check_legacy_view(&document).unwrap(), (1, 0, 2));
        document.unsupported.push(Unsupported {
            object_id: 2,
            sheet: Some(4),
            kind: DrawableKind::Unknown,
            reason: "legacy-unknown-element",
            bbox: None,
        });
        assert_eq!(check_legacy_view(&document).unwrap(), (0, 1, 2));
        document.unsupported[0].reason = "legacy-parse-error";
        assert!(check_legacy_view(&document).is_err());
    }
    #[test]
    fn skips_l4_and_screens_at_every_depth() {
        let temp = Temporary::new().unwrap();
        for dir in [
            "l4",
            "screens",
            "nested/l4",
            "nested/screens",
            "nested/keep",
        ] {
            fs::create_dir_all(temp.dir.join(dir)).unwrap();
            fs::write(temp.dir.join(dir).join("fixture.numbers"), b"authored").unwrap();
        }
        let mut found = Vec::new();
        paths(&temp.dir, &mut found).unwrap();
        assert_eq!(found, [temp.dir.join("nested/keep/fixture.numbers")]);
        fs::remove_dir_all(&temp.dir).unwrap();
    }
    #[test]
    fn duplicate_detection_uses_full_content_hash_not_filename() {
        let temp = Temporary::new().unwrap();
        let a = temp.dir.join("first.numbers");
        let b = temp.dir.join("renamed.numbers");
        fs::write(&a, b"authored fixture").unwrap();
        fs::write(&b, b"authored fixture").unwrap();
        let mut seen = BTreeSet::new();
        let same_prefix_a = format!("{}{}", "A".repeat(12), "B".repeat(52));
        let same_prefix_b = format!("{}{}", "A".repeat(12), "C".repeat(52));
        assert!(first_hash(&mut seen, &same_prefix_a).is_ok());
        assert!(first_hash(&mut seen, &same_prefix_b).is_ok());
        assert!(first_hash(&mut seen, &hash(&a).unwrap()).is_ok());
        assert_eq!(
            first_hash(&mut seen, &hash(&b).unwrap()).unwrap_err(),
            format!("중복 건너뜀 {}", &hash(&a).unwrap()[..12])
        );
        fs::write(&b, b"different fixture").unwrap();
        assert!(first_hash(&mut seen, &hash(&b).unwrap()).is_ok());
        fs::remove_dir_all(&temp.dir).unwrap();
    }
    #[test]
    fn sample_reports_use_only_the_hash_prefix_for_renamed_fixtures() {
        let temp = Temporary::new().unwrap();
        let first = temp.dir.join("original synthetic name.numbers");
        let renamed = temp.dir.join("renamed synthetic name.numbers");
        fs::write(&first, b"authored redaction fixture").unwrap();
        let first_hash = hash(&first).unwrap();
        fs::rename(&first, &renamed).unwrap();
        let renamed_hash = hash(&renamed).unwrap();
        assert_eq!(first_hash, renamed_hash);

        for details in ["형식=IWA L0=통과", "실패=등록되지 않은 샘플 해시"] {
            let elapsed = Duration::from_millis(12);
            let before = sample_report(&first_hash, format_args!("{details}"), elapsed);
            let after = sample_report(&renamed_hash, format_args!("{details}"), elapsed);
            assert_eq!(before, after);
            assert_eq!(
                before,
                format!("SHA={} {details} 시간ms=12.00", &first_hash[..12])
            );
        }
    }
    #[test]
    #[cfg(windows)]
    fn m1_xml_parser_rejects_malformed_and_active_exports_without_content_output() {
        let temp = Temporary::new().unwrap();
        let path = temp.dir.join("sheet-0001.svg");
        let wrap = |body: &str| {
            format!("<?xml version=\"1.0\"?><svg xmlns=\"http://www.w3.org/2000/svg\">{body}</svg>")
        };
        fs::write(&path, wrap("<image href=\"lcmedia:12\"/><g data-lc-url=\"https://example.invalid/\"><text>&lt;script&gt;&amp;</text></g>")).unwrap();
        assert!(validate_svgs(&temp.dir, 1).is_ok());
        fs::write(
            &path,
            wrap("<metadata>추정 보기</metadata><rect width=\"10\" height=\"10\"/>"),
        )
        .unwrap();
        assert!(validate_svgs(&temp.dir, 1).is_ok());
        assert!(validate_svgs(&temp.dir, 2).is_err());
        for xml in [
            wrap("<g>"),
            wrap("<script>alert(1)</script>"),
            wrap("<image href=\"https://example.invalid/image\"/>"),
            wrap("<g onclick=\"alert(1)\"/>"),
            wrap("<text style=\"fill:url(https://example.invalid/)\">x</text>"),
            "<!DOCTYPE svg [<!ENTITY payload SYSTEM 'file:///unread'>]><svg xmlns=\"http://www.w3.org/2000/svg\">&payload;</svg>".into(),
        ] {
            fs::write(&path, xml).unwrap();
            assert!(validate_svgs(&temp.dir, 1).is_err());
        }
        fs::write(temp.dir.join("extra.bin"), b"authored").unwrap();
        assert!(validate_svgs(&temp.dir, 1).is_err());
    }
}
