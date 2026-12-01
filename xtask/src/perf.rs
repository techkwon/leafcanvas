//! Sample access remains inside the explicitly permitted local-samples runner.
use lc_container::{ByteSource, FileSource, Package, SavePlan};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub fn run(host: bool) -> Result<(), String> {
    let mut command = Command::new("pwsh");
    command
        .args(["-NoProfile", "-File"])
        .arg(crate::root().join("scripts/Measure-Perf.ps1"));
    if host {
        command.arg("-HostChecks");
    }
    if !command
        .status()
        .map_err(|_| "성능 실행기 시작 실패")?
        .success()
    {
        return Err("성능 예산 실패 또는 필수 측정 대기. 성능 보고서를 확인하세요.".into());
    }
    Ok(())
}

pub fn child(mode: &str, path: &Path) -> Result<(), String> {
    let expected = if mode == "legacy-edit" {
        "sample-10"
    } else {
        "sample-01"
    };
    if !crate::local::hash(path)?.starts_with(expected) {
        return Err("성능 입력 해시 불일치".into());
    }
    if mode == "legacy-edit" {
        let root = std::env::var_os("LEAFCANVAS_SAMPLES").ok_or("샘플 환경 변수 누락")?;
        return crate::legacy_edit::benchmark_child(Path::new(&root));
    }
    let source = FileSource::open(path).map_err(|_| "성능 입력 오류")?;
    let package = Package::open(&source).map_err(|_| "성능 패키지 오류")?;
    let temp = crate::local::Temporary::new()?;
    let output = temp.dir.join("performance.numbers");
    match mode {
        "save" => {
            SavePlan::unchanged(source.len().map_err(|_| "성능 크기 오류")?)
                .write_atomic(&source, &output)
                .map_err(|_| "무변경 저장 실패")?;
        }
        "move" => {
            let entries = lc_edit::read_entries(&package, &source).map_err(|_| "성능 항목 오류")?;
            let graph = lc_edit::graph(&entries).map_err(|_| "성능 그래프 오류")?;
            let doc = lc_model::Document::from_graph(&graph).map_err(|_| "성능 모델 오류")?;
            let op = crate::edit::first_move(&graph, &doc)?;
            drop(doc);
            drop(graph);
            drop(entries);
            lc_edit::plan(&source, &package, &[op])
                .map_err(|_| "이동 계획 실패")?
                .save
                .write_atomic(&source, &output)
                .map_err(|_| "이동 저장 실패")?;
        }
        _ => return Err("알 수 없는 성능 연산".into()),
    }
    if fs::metadata(&output).map_err(|_| "성능 출력 누락")?.len() < 90_000_000 {
        return Err("성능 출력 크기 불일치".into());
    }
    fs::remove_dir_all(&temp.dir).map_err(|_| "성능 임시 출력 삭제 실패")?;
    Ok(())
}

pub fn local(checker_root: &Path, test_cli: Option<&Path>) -> Result<(), String> {
    let destination = checker_root.join(if test_cli.is_some() {
        "target/phase18-cli-candidate-perf.json"
    } else {
        "target/phase18-local-perf.json"
    });
    let svg_phases = (std::env::var_os("LEAFCANVAS_SVG_PHASES").as_deref()
        == Some(std::ffi::OsStr::new("1")))
    .then(|| {
        checker_root.join(if test_cli.is_some() {
            "target/phase18-cli-candidate-svg-phases.json"
        } else {
            "target/phase18-svg-phases.json"
        })
    });
    // Invalidate stale successes even when sample discovery fails.
    fs::write(&destination, b"[]\n").map_err(|_| "성능 결과 초기화 실패")?;
    if let Some(path) = &svg_phases {
        fs::write(path, b"[]\n").map_err(|_| "SVG 단계 계측 기록 초기화 실패")?;
    }
    let Some(dir) = std::env::var_os("LEAFCANVAS_SAMPLES") else {
        return Err("성능 검사에는 로컬 샘플 환경 변수가 필요합니다.".into());
    };
    let mut paths = Vec::new();
    crate::local::paths(Path::new(&dir), &mut paths)?;
    let mut publisher = None;
    let mut legacy = None;
    for path in paths {
        let sha = crate::local::hash(&path)?;
        if sha.starts_with("sample-01") {
            publisher = Some(path.clone());
        }
        if sha.starts_with("sample-10") {
            legacy = Some(path);
        }
    }
    let publisher = publisher.ok_or("92MB 성능 입력 누락")?;
    let legacy = legacy.ok_or("구형 성능 입력 누락")?;
    let release_cli = checker_root.join("target/release/leafcanvas.exe");
    let cli = test_cli.unwrap_or(&release_cli);
    let test_sha = test_cli.map(crate::local::hash).transpose()?;
    let runner = std::env::current_exe().map_err(|_| "성능 실행 파일 누락")?;
    let mut results = Vec::new();
    let mut failed = false;
    for (id, mode, input, time_limit, memory_limit) in [
        ("info", "info", &publisher, 3000., 40 * 1024 * 1024_u64),
        ("legacy-info", "info", &legacy, 3000., 128 * 1024 * 1024),
        ("svg", "export", &publisher, 3000., 0),
        ("save", "save", &publisher, 1500., 64 * 1024 * 1024),
        ("move", "move", &publisher, 2000., 0),
        ("legacy-edit", "legacy-edit", &legacy, 1500., 0),
    ] {
        let uses_cli = matches!(mode, "info" | "export");
        if test_cli.is_some() && !uses_cli {
            continue;
        }
        let output = Command::new("pwsh")
            .args(["-NoProfile", "-File"])
            .arg(checker_root.join("scripts/Measure-Operation.ps1"))
            .arg("-Executable")
            .arg(if uses_cli { cli } else { &runner })
            .arg("-InputPath")
            .arg(input)
            .arg("-Mode")
            .arg(mode)
            .output()
            .map_err(|_| "성능 계측 시작 실패")?;
        // Only numeric data is reserialized; child errors/paths are never forwarded.
        let parsed = serde_json::from_slice::<serde_json::Value>(&output.stdout).ok();
        if id == "svg"
            && let Some(path) = &svg_phases
        {
            let phases = parsed
                .as_ref()
                .and_then(|value| value["phases"].as_array())
                .filter(|rows| rows.len() == 6)
                .ok_or("SVG 단계 계측값 누락")?;
            let mut values = Vec::new();
            for (iteration, row) in phases.iter().enumerate() {
                let mut value = serde_json::json!({ "iteration": iteration });
                for name in [
                    "package",
                    "model",
                    "render",
                    "write",
                    "process_ms",
                    "launch_ms",
                ] {
                    value[name] = row[name]
                        .as_f64()
                        .filter(|v| v.is_finite() && *v >= 0.)
                        .ok_or("SVG 단계 계측값 형식")?
                        .into();
                }
                values.push(value);
            }
            fs::write(
                path,
                serde_json::to_vec_pretty(&values).map_err(|_| "SVG 단계 계측 직렬화 실패")?,
            )
            .map_err(|_| "SVG 단계 계측 기록 실패")?;
        }
        let ms = parsed
            .as_ref()
            .and_then(|v| v["median_ms"].as_f64())
            .filter(|v| v.is_finite() && *v > 0.);
        let peak = parsed
            .as_ref()
            .and_then(|v| v["peak_bytes"].as_u64())
            .filter(|v| *v > 0);
        let stage_median = |name: &str| {
            parsed
                .as_ref()
                .and_then(|v| v[name].as_f64())
                .filter(|&elapsed| ms.is_some_and(|total| (0.0..=total).contains(&elapsed)))
        };
        let count = parsed.as_ref().and_then(|v| v["iterations"].as_u64());
        let pass = output.status.success()
            && count == Some(5)
            && ms.is_some_and(|v| v <= time_limit)
            && peak.is_some_and(|v| memory_limit == 0 || v <= memory_limit);
        failed |= !pass;
        println!(
            "성능 항목={id} 중앙값ms={} 최대작업집합바이트={} 통과={pass}",
            ms.unwrap_or(0.),
            peak.unwrap_or(0)
        );
        results.push(
            serde_json::json!({"id":id,"median_ms":ms,"peak_bytes":peak,"iterations":count,
            "launch_median_ms":stage_median("launch_median_ms"),
            "after_launch_median_ms":stage_median("after_launch_median_ms"),
            "limit_ms":time_limit,"limit_bytes":memory_limit,"pass":pass}),
        );
    }
    let report = if let Some(sha) = test_sha {
        if crate::local::hash(cli)? != sha {
            return Err("계측 중 시험 CLI 실행 파일이 바뀌었습니다.".into());
        }
        serde_json::json!({"cli_sha256":sha,"rows":results})
    } else {
        serde_json::Value::Array(results)
    };
    fs::write(
        destination,
        serde_json::to_vec_pretty(&report).map_err(|_| "성능 결과 직렬화 실패")?,
    )
    .map_err(|_| "성능 결과 기록 실패")?;
    if failed {
        return Err("CLI 성능 측정 실패 또는 예산 초과".into());
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HostMode {
    Full,
    Web,
    Pdf,
}

fn host_input() -> Result<PathBuf, String> {
    let dir = std::env::var_os("LEAFCANVAS_SAMPLES").ok_or("샘플 환경 변수 누락")?;
    let mut paths = Vec::new();
    crate::local::paths(Path::new(&dir), &mut paths)?;
    for path in paths {
        if crate::local::hash(&path)?.starts_with("sample-01") {
            return Ok(path);
        }
    }
    Err("92MB 성능 입력 누락".into())
}

/// Describe only the aggregate media workload of the pinned PDF fixture.
pub fn pdf_media() -> Result<(), String> {
    use std::collections::{BTreeMap, BTreeSet};

    #[derive(Default)]
    struct Counts {
        placements: u64,
        entries: BTreeSet<usize>,
        encoded_bytes: u64,
        compressed_placements: u64,
        stored_over_two_mib: u64,
    }

    let input = host_input()?;
    let source = FileSource::open(&input).map_err(|_| "PDF 진단 입력 열기 실패")?;
    let package = Package::open_with_media_probe(&source).map_err(|_| "PDF 진단 묶음 열기 실패")?;
    let document = lc_model::document::load_with_path(&source, &package, &input)
        .map_err(|_| "PDF 진단 문서 해석 실패")?
        .filter(|doc| doc.kind == lc_model::DocumentKind::Spreadsheet && doc.sheets.len() == 13)
        .ok_or("PDF 진단 시트 범위 불일치")?;
    let mut counts = BTreeMap::<&str, Counts>::new();
    for sheet in &document.sheets {
        let rendered =
            lc_render::render(&document, sheet).map_err(|_| "PDF 진단 시트 확인 실패")?;
        for id in rendered.object_ids {
            let Some(image) = document.images.get(&id) else {
                continue;
            };
            let media =
                if image.playable || image.web_url.as_ref().is_some_and(|url| !url.is_empty()) {
                    &image.poster
                } else {
                    &image.source
                };
            let Some(media) = media else { continue };
            let entry = package
                .entries
                .get(media.entry)
                .ok_or("PDF 진단 미디어 항목 범위")?;
            let summary = counts.entry(media.kind.label()).or_default();
            summary.placements += 1;
            summary.entries.insert(media.entry);
            summary.encoded_bytes = summary
                .encoded_bytes
                .saturating_add(entry.uncompressed_size);
            summary.compressed_placements += u64::from(entry.method != 0);
            summary.stored_over_two_mib +=
                u64::from(entry.method == 0 && entry.uncompressed_size > 2 * 1024 * 1024);
        }
    }
    let media: Vec<_> = counts.into_iter().map(|(kind, sum)| {
        serde_json::json!({"kind":kind,"placements":sum.placements,"unique_entries":sum.entries.len(),
            "encoded_bytes":sum.encoded_bytes,"compressed_placements":sum.compressed_placements,
            "stored_over_two_mib":sum.stored_over_two_mib})
    }).collect();
    println!(
        "{}",
        serde_json::json!({"sha":"sample-01","sheets":document.sheets.len(),"media":media})
    );
    Ok(())
}

/// Diagnostic subsets write results separately from the official host report.
pub fn host(mode: HostMode) -> Result<(), String> {
    let destination = crate::root().join(match mode {
        HostMode::Full => "target/phase18-host-perf.json",
        HostMode::Web => "target/phase18-web-perf.json",
        HostMode::Pdf => "target/phase18-pdf-perf.json",
    });
    let initial: &[u8] = if mode == HostMode::Pdf {
        b"{\"complete\":false}\n"
    } else {
        b"[]\n"
    };
    fs::write(&destination, initial).map_err(|_| "호스트 결과 초기화 실패")?;
    let desktop = if mode == HostMode::Web {
        None
    } else {
        Some(PathBuf::from(
            std::env::var_os("LEAFCANVAS_DESKTOP_EXE").ok_or("앱 실행 파일 환경 변수 누락")?,
        ))
    };
    let input = host_input()?;
    if let (HostMode::Pdf, Some(executable)) = (mode, desktop.as_deref()) {
        let desktop_sha256 = crate::local::hash(executable)?;
        let result = measure_pdf(executable, &input);
        if crate::local::hash(executable)? != desktop_sha256 {
            return Err("PDF 계측 중 실행 파일이 바뀌었습니다.".into());
        }
        let complete = result.median_ms.is_some();
        let report = serde_json::json!({
            "complete": complete,
            "desktop_sha256": desktop_sha256,
            "median_ms": result.median_ms,
            "runs": result.runs,
            "failure": result.failure,
            "temporary_error": result.temporary_error,
        });
        fs::write(
            destination,
            serde_json::to_vec_pretty(&report).map_err(|_| "PDF 성능 직렬화 실패")?,
        )
        .map_err(|_| "PDF 성능 기록 실패")?;
        return if complete {
            Ok(())
        } else {
            Err("13쪽 PDF 성능 측정을 완료하지 못했습니다.".into())
        };
    }
    let mut rows = Vec::new();
    let mut failed = false;
    let modes: &[&str] = if mode == HostMode::Web {
        &["web"]
    } else {
        &["web", "startup", "desktop"]
    };
    for &mode in modes {
        let script = if mode == "desktop" {
            "Measure-Desktop.ps1"
        } else {
            "Measure-HostView.ps1"
        };
        let mut command = Command::new("pwsh");
        command
            .args(["-NoProfile", "-File"])
            .arg(crate::root().join("scripts").join(script))
            .arg("-InputPath")
            .arg(&input);
        if mode != "web"
            && let Some(executable) = &desktop
        {
            command.arg("-Executable").arg(executable);
        }
        if mode != "desktop" {
            command.arg("-Mode").arg(mode);
        }
        let output = command.output().map_err(|_| "호스트 계측 시작 실패")?;
        let value = serde_json::from_slice::<serde_json::Value>(&output.stdout).ok();
        let ms = value
            .as_ref()
            .and_then(|v| v["median_ms"].as_f64())
            .filter(|v| v.is_finite() && *v > 0.);
        let count = value.as_ref().and_then(|v| v["iterations"].as_u64());
        let valid = count == Some(5) && ms.is_some();
        failed |= !valid || !output.status.success();
        rows.push(serde_json::json!({"id":mode,"value":if valid {ms} else {None}}));
        if mode == "desktop" {
            let peak = value
                .as_ref()
                .and_then(|v| v["peak_bytes"].as_u64())
                .filter(|v| *v > 0);
            failed |= peak.is_none();
            rows.push(
                serde_json::json!({"id":"desktop-memory","value":if valid {peak} else {None}}),
            );
            let webview = value
                .as_ref()
                .and_then(|v| v["webview_peak_bytes"].as_u64())
                .filter(|v| *v > 0);
            rows.push(
                serde_json::json!({"id":"webview-memory","value":if valid {webview} else {None}}),
            );
            let launch_to_sheet = value
                .as_ref()
                .and_then(|v| v["launch_to_sheet_ms"].as_f64())
                .filter(|v| v.is_finite() && *v > 0.);
            rows.push(serde_json::json!({
                "id":"desktop-launch-to-sheet", "value":if valid {launch_to_sheet} else {None}
            }));
        }
    }
    let pdf = desktop
        .as_deref()
        .filter(|_| mode == HostMode::Full)
        .map(|executable| measure_pdf(executable, &input));
    write_host_results(&destination, rows, failed, pdf)
}

fn write_host_results(
    destination: &Path,
    mut rows: Vec<serde_json::Value>,
    failed: bool,
    pdf: Option<PdfMeasurement>,
) -> Result<(), String> {
    let mut pdf_temporary_error = false;
    if let Some(result) = pdf {
        // PDF timings are record-only. Preserve any successful host checks and
        // keep a temporary-directory error visible as a failed invocation.
        pdf_temporary_error = result.temporary_error.is_some();
        rows.push(serde_json::json!({
            "id": "pdf", "value": result.median_ms, "runs": result.runs,
            "failure": result.failure, "temporary_error": result.temporary_error
        }));
    }
    fs::write(
        destination,
        serde_json::to_vec_pretty(&rows).map_err(|_| "호스트 결과 직렬화 실패")?,
    )
    .map_err(|_| "호스트 결과 기록 실패")?;
    if pdf_temporary_error {
        return Err("PDF 성능 임시 폴더 처리 실패".into());
    }
    if failed {
        return Err("호스트 화면 성능 측정 실패".into());
    }
    Ok(())
}

#[derive(Default)]
struct PdfMeasurement {
    median_ms: Option<f64>,
    runs: Vec<serde_json::Value>,
    failure: Option<serde_json::Value>,
    temporary_error: Option<&'static str>,
}

const PERF_PDF_PAGES: i64 = 13;

/// Interleave two builds on the same masked document. Each build has one warmup
/// and three measured exports. This comparison is independent of perf --host.
pub fn compare_pdf(baseline: &Path, candidate: &Path) -> Result<(), String> {
    let target = crate::root()
        .join("target")
        .canonicalize()
        .map_err(|_| "PDF 비교용 빌드 폴더 확인 실패")?;
    let builds = [baseline, candidate];
    for build in builds {
        let resolved = build
            .canonicalize()
            .map_err(|_| "PDF 비교용 실행 파일 확인 실패")?;
        if !resolved.starts_with(&target)
            || !resolved.is_file()
            || !resolved
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
        {
            return Err(
                "PDF 비교에는 target 폴더 아래의 Windows 실행 파일을 사용해 주세요.".into(),
            );
        }
    }
    let hashes = [
        crate::local::hash(baseline)?,
        crate::local::hash(candidate)?,
    ];
    if hashes[0] == hashes[1] {
        return Err("비교하려면 서로 다른 실행 파일이 필요합니다.".into());
    }
    let input = host_input()?;
    let destination = crate::root().join("target/phase18-pdf-compare.json");
    fs::write(&destination, b"{\"complete\":false}\n").map_err(|_| "PDF 비교 결과 초기화 실패")?;
    let temp = crate::local::Temporary::new()?;
    let output = temp.dir.join("performance.pdf");
    let mut runs = Vec::new();
    let mut failure = None;
    'compare: for round in 0..4 {
        let first = round % 2;
        for index in [first, 1 - first] {
            let label = ["baseline", "candidate"][index];
            match measure_pdf_once(builds[index], &input, &output, std::time::Instant::now()) {
                Ok((ms, phases)) => {
                    println!("13쪽 PDF {label} 회차={round} 출력ms={ms:.2}");
                    runs.push(serde_json::json!({
                        "build":label,"round":round,"pages":PERF_PDF_PAGES,"export_ms":ms,
                        "app_ms":phases["app_ms"],"profile_cleanup_ms":phases["profile_cleanup_ms"],
                        "app_phases_us":phases["app_phases_us"]
                    }));
                }
                Err(record) => {
                    failure =
                        Some(serde_json::json!({"build":label,"round":round,"reason":record}));
                    break 'compare;
                }
            }
        }
    }
    fs::remove_dir_all(&temp.dir).map_err(|_| "PDF 비교 임시 폴더 삭제 실패")?;
    if crate::local::hash(baseline)? != hashes[0] || crate::local::hash(candidate)? != hashes[1] {
        return Err("PDF 비교 중 실행 파일이 바뀌었습니다.".into());
    }
    let complete = failure.is_none();
    let report = serde_json::json!({
        "complete":complete,"baseline_sha256":hashes[0],"candidate_sha256":hashes[1],
        "runs":runs,"failure":failure
    });
    fs::write(
        &destination,
        serde_json::to_vec_pretty(&report).map_err(|_| "PDF 비교 직렬화 실패")?,
    )
    .map_err(|_| "PDF 비교 결과 기록 실패")?;
    if !complete {
        return Err("13쪽 PDF 비교를 완료하지 못했습니다.".into());
    }
    Ok(())
}

fn measure_pdf(executable: &Path, input: &Path) -> PdfMeasurement {
    let Ok(temp) = crate::local::Temporary::new() else {
        return PdfMeasurement {
            temporary_error: Some("setup"),
            ..PdfMeasurement::default()
        };
    };
    measure_pdf_in(&temp.dir, |output, start| {
        measure_pdf_once(executable, input, output, start)
    })
}

fn measure_pdf_in(
    directory: &Path,
    mut export: impl FnMut(
        &Path,
        std::time::Instant,
    ) -> Result<(f64, serde_json::Value), serde_json::Value>,
) -> PdfMeasurement {
    let output = directory.join("performance.pdf");
    let mut times = Vec::new();
    let mut runs = Vec::new();
    let mut failure = None;
    for iteration in 0..6 {
        let start = std::time::Instant::now();
        match export(&output, start) {
            Ok((ms, phases)) => {
                println!("13쪽 PDF 회차={iteration} 출력ms={ms:.2}");
                let mut row = serde_json::json!({
                    "iteration": iteration, "export_ms": ms, "pages": PERF_PDF_PAGES,
                    "app_ms": phases["app_ms"], "profile_cleanup_ms": phases["profile_cleanup_ms"]
                });
                if let Some(marks) = phases.get("app_phases_us") {
                    row["app_phases_us"] = marks.clone();
                }
                runs.push(row);
                if iteration > 0 {
                    times.push(ms);
                }
            }
            Err(mut record) => {
                record["iteration"] = iteration.into();
                record["elapsed_ms"] = (start.elapsed().as_secs_f64() * 1000.).into();
                println!("13쪽 PDF 실패 {record}");
                failure = Some(record);
                break;
            }
        }
    }
    let temporary_error = fs::remove_dir_all(directory).err().map(|_| "cleanup");
    times.sort_by(f64::total_cmp);
    PdfMeasurement {
        median_ms: times
            .get(2)
            .copied()
            .filter(|_| times.len() == 5 && temporary_error.is_none()),
        runs,
        failure,
        temporary_error,
    }
}

fn measure_pdf_once(
    executable: &Path,
    input: &Path,
    output: &Path,
    start: std::time::Instant,
) -> Result<(f64, serde_json::Value), serde_json::Value> {
    use serde_json::json;
    let export = Command::new("pwsh")
        .args(["-NoProfile", "-File"])
        .arg(crate::root().join("scripts/Export-DesktopPdf.ps1"))
        .arg("-Executable")
        .arg(executable)
        .arg("-InputPath")
        .arg(input)
        .arg("-OutputPath")
        .arg(output)
        .output()
        .map_err(|_| json!({"stage":"export-launch"}))?;
    // Keep the existing timing boundary: the PDF validator runs after export timing.
    let ms = start.elapsed().as_secs_f64() * 1000.;
    if !export.status.success() {
        return Err(json!({
            "stage":"export", "exit_code":export.status.code(),
            "exporter_stages":crate::pdf::failure_stages(&export.stderr).collect::<Vec<_>>()
        }));
    }
    let phases: serde_json::Value = serde_json::from_slice(&export.stdout)
        .ok()
        .filter(|value: &serde_json::Value| {
            value["exported"].as_bool() == Some(true)
                && ["app_ms", "profile_cleanup_ms"].into_iter().all(|key| {
                    value[key]
                        .as_f64()
                        .is_some_and(|elapsed| (0.0..=ms).contains(&elapsed))
                })
        })
        .ok_or_else(|| json!({"stage":"export-timings"}))?;
    let check = Command::new("node")
        .arg(crate::root().join("scripts/pdf-check.mjs"))
        .arg(output)
        .arg(PERF_PDF_PAGES.to_string())
        .output()
        .map_err(|_| json!({"stage":"validator-launch"}))?;
    if !crate::pdf::valid_pdf_result(check.status.success(), &check.stdout, PERF_PDF_PAGES) {
        return Err(json!({"stage":"validate", "exit_code":check.status.code()}));
    }
    fs::remove_file(output).map_err(|_| json!({"stage":"output-cleanup"}))?;
    Ok((ms, phases))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pdf_cleanup_failure_preserves_host_rows_and_the_export_failure()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = crate::local::Temporary::new()?;
        let pdf_folder = temp.dir.join("pdf");
        fs::create_dir(&pdf_folder)?;
        let mut attempts = 0;
        let pdf = measure_pdf_in(&pdf_folder, |output, _| {
            attempts += 1;
            if attempts == 5 {
                assert_eq!(output.parent(), Some(pdf_folder.as_path()));
                fs::remove_dir(&pdf_folder).map_err(|_| json!({"stage":"test"}))?;
                return Err(json!({"stage":"export", "exit_code":1}));
            }
            Ok((500.0, json!({"app_ms":400.0, "profile_cleanup_ms":5.0})))
        });
        let rows = vec![
            json!({"id":"web","value":1200.0}),
            json!({"id":"startup","value":2000.0}),
            json!({"id":"desktop","value":215.0}),
            json!({"id":"desktop-memory","value":53_000_000}),
        ];
        let path = temp.dir.join("host.json");
        assert!(write_host_results(&path, rows.clone(), false, Some(pdf)).is_err());
        let report: Vec<serde_json::Value> = serde_json::from_slice(&fs::read(&path)?)?;
        assert_eq!(&report[..4], &rows);
        let pdf = &report[4];
        assert_eq!(pdf["value"], serde_json::Value::Null);
        assert_eq!(pdf["runs"].as_array().map(Vec::len), Some(4));
        assert_eq!(pdf["failure"]["stage"], "export");
        assert_eq!(pdf["failure"]["iteration"], 4);
        assert_eq!(pdf["temporary_error"], "cleanup");
        Ok(())
    }
}
