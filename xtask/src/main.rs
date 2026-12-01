mod codecs;
mod desktop;
mod edit;
mod geometry;
#[cfg(test)]
mod hardening;
mod l4;
mod legacy_edit;
mod licenses;
mod local;
mod manual_open;
mod media;
mod other;
mod other_pair;
mod pdf;
mod perf;
mod table;
mod text;
use std::{fs, path::PathBuf, process::ExitCode};
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}
fn fixtures(check: bool) -> Result<(), String> {
    let dir = root().join("fixtures/synthetic");
    let generated = lc_fixtures::generate().map_err(|e| e.to_string())?;
    if check {
        let mut actual: Vec<_> = fs::read_dir(&dir)
            .map_err(|_| "합성 파일이 없습니다. fixtures를 먼저 실행하세요.")?
            .map(|e| e.map(|e| e.file_name()))
            .collect::<Result<_, _>>()
            .map_err(|_| "합성 폴더 읽기 실패")?;
        let mut expected: Vec<_> = generated
            .iter()
            .map(|f| std::ffi::OsString::from(f.name))
            .collect();
        actual.sort();
        expected.sort();
        if actual != expected {
            return Err("합성 파일 목록 불일치".into());
        }
    } else {
        fs::create_dir_all(&dir).map_err(|_| "합성 폴더 생성 실패")?;
    }
    for f in &generated {
        let path = dir.join(f.name);
        if check {
            if fs::read(path).map_err(|_| "합성 파일 읽기 실패")? != f.bytes {
                return Err("합성 파일 바이트 불일치".into());
            }
        } else {
            fs::write(path, &f.bytes).map_err(|_| "합성 파일 쓰기 실패")?;
        }
    }
    println!(
        "합성 파일 {}개 {}",
        generated.len(),
        if check {
            "검사 통과"
        } else {
            "생성 완료"
        }
    );
    Ok(())
}
fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let result = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["fixtures"] => fixtures(false),
        ["fixtures", "--check"] => fixtures(true),
        ["local-samples"] => local::run(),
        ["local-samples", "--perf"] => perf::local(&root(), None),
        ["local-samples", "--perf-cli", executable] => {
            perf::local(&root(), Some(std::path::Path::new(executable)))
        }
        [
            "local-samples",
            "--perf-cli",
            executable,
            "--checker-root",
            checker_root,
        ] => perf::local(
            std::path::Path::new(checker_root),
            Some(std::path::Path::new(executable)),
        ),
        ["local-samples", "--perf-host"] => perf::host(perf::HostMode::Full),
        ["local-samples", "--perf-host", "web"] => perf::host(perf::HostMode::Web),
        ["local-samples", "--perf-host", "pdf"] => perf::host(perf::HostMode::Pdf),
        ["local-samples", "--perf-pdf-compare", baseline, candidate] => perf::compare_pdf(
            std::path::Path::new(baseline),
            std::path::Path::new(candidate),
        ),
        ["local-samples", "--perf-pdf-media"] => perf::pdf_media(),
        ["local-samples", "--perf-child", mode, path] => {
            perf::child(mode, std::path::Path::new(path))
        }
        ["perf"] => perf::run(false),
        ["perf", "--host"] => perf::run(true),
        ["licenses"] => licenses::run(false),
        ["licenses", "--check"] => licenses::run(true),
        ["local-samples", "--functional"] => local::run_functional(),
        ["local-samples", "--open-required", hash] => manual_open::open(hash),
        ["local-samples", "--desktop"] => desktop::run(),
        ["local-samples", "--pdf"] => pdf::run(),
        ["local-samples", "--other-kinds"] => local::run_other(None),
        ["local-samples", "--other-kinds-text"] => local::run_other(Some(other::TrialKind::Text)),
        ["local-samples", "--other-kinds-placement"] => {
            local::run_other(Some(other::TrialKind::Placement))
        }
        ["local-samples", "--other-kinds-resize"] => {
            local::run_other(Some(other::TrialKind::Resize))
        }
        ["local-samples", "--other-kinds-move"] => local::run_other(Some(other::TrialKind::Move)),
        ["local-samples", "--compare-other-kind", before, after] => {
            other_pair::compare(std::path::Path::new(before), std::path::Path::new(after))
        }
        ["l4-kit", "--in", input, "--out", output] => {
            l4::run(std::path::Path::new(input), std::path::Path::new(output))
        }
        ["l4-kit", "--in", input] => l4::run(std::path::Path::new(input), &root().join("l4-kit")),
        _ => {
            eprintln!(
                "사용법: cargo run -p xtask -- fixtures [--check] | local-samples [--functional|--other-kinds|--other-kinds-text|--other-kinds-move|--other-kinds-resize|--other-kinds-placement|--compare-other-kind <수정 전> <수정 후>|--desktop|--pdf|--perf|--perf-cli <실행 파일> [--checker-root <검사 폴더>]|--perf-host [web|pdf]|--perf-pdf-media] | perf [--host] | licenses [--check] | l4-kit --in <폴더> [--out <폴더>]\nlocal-samples --functional은 필수 기능 결과를 target/phase18-functional.json에 따로 기록합니다.\nlocal-samples --perf-cli, --perf-host web과 pdf, --perf-pdf-media는 개별 진단 전용이며 공식 perf --host 결과를 대체하지 않습니다."
            );
            eprintln!(
                "local-samples --perf-pdf-compare <기준 실행 파일> <후보 실행 파일>은 target 아래의 두 Windows 빌드를 교차 계측합니다."
            );
            eprintln!(
                "local-samples --open-required <SHA-256 앞 12자리>는 지정한 Windows 실행 파일에서 필수 학습지를 엽니다. LEAFCANVAS_SAMPLES, LEAFCANVAS_DESKTOP_EXE, LEAFCANVAS_DESKTOP_SHA256이 필요합니다."
            );
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}
