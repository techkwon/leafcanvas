//! Required-file C9 runner: only hashes/counts/status leave this process.
use std::{collections::BTreeSet, path::Path, process::Command};
pub fn run() -> Result<(), String> {
    let result_path = crate::root().join("target/phase18-pdf-required.json");
    // A skipped/failed run must never leave an earlier C9 success usable.
    std::fs::write(&result_path, b"{\"mode\":\"pdf\",\"complete\":false}\n")
        .map_err(|_| "PDF 결과 초기화 실패")?;
    let Some(dir) = std::env::var_os("LEAFCANVAS_SAMPLES") else {
        println!("건너뜀: 로컬 샘플 경로가 설정되지 않았습니다.");
        return Ok(());
    };
    let executable = std::env::var_os("LEAFCANVAS_DESKTOP_EXE")
        .ok_or("데스크톱 실행 파일 경로가 설정되지 않았습니다.")?;
    let executable = Path::new(&executable);
    let desktop_sha256 = crate::local::hash(executable)?;
    let expected: toml::Table = include_str!("../../tests/local/expected.toml")
        .parse()
        .map_err(|_| "기대값 오류")?;
    let mut paths = Vec::new();
    crate::local::paths(Path::new(&dir), &mut paths)?;
    let temp = crate::local::Temporary::new()?;
    let mut seen = BTreeSet::new();
    let mut count = 0;
    let mut results = Vec::new();
    for path in paths {
        let hash = crate::local::hash(&path)?;
        let key = &hash[..12];
        let Some(row) = expected.get(key).and_then(toml::Value::as_table) else {
            continue;
        };
        if row.get("required").and_then(toml::Value::as_bool) != Some(true)
            || !seen.insert(key.to_owned())
        {
            continue;
        }
        let sheets = row
            .get("sheets")
            .and_then(toml::Value::as_integer)
            .filter(|n| *n > 0)
            .ok_or("시트 기대값 누락")?;
        for mode in ["a4", "original"] {
            let output = temp.dir.join(format!("{key}-{mode}.pdf"));
            let status = Command::new("pwsh")
                .args(["-NoProfile", "-File"])
                .arg(crate::root().join("scripts/Export-DesktopPdf.ps1"))
                .arg("-Executable")
                .arg(executable)
                .arg("-InputPath")
                .arg(&path)
                .arg("-OutputPath")
                .arg(&output)
                .arg("-Mode")
                .arg(mode)
                .output()
                .map_err(|_| "PDF 실행 실패")?;
            // Child errors may contain sensitive paths. Never forward them.
            if !status.status.success() {
                println!("SHA={key} PDF=실패");
                let code = status
                    .status
                    .code()
                    .map_or_else(|| "미확인".to_owned(), |value| value.to_string());
                println!("방식={mode} PDF보조종료코드={code}");
                for stage in failure_stages(&status.stderr) {
                    println!("방식={mode} PDF실패단계={stage}");
                }
                return Err("창 없는 PDF 생성 실패: C9 호스트 수동 확인 필요".into());
            }
            let check = Command::new("node")
                .arg(crate::root().join("scripts/pdf-check.mjs"))
                .arg(&output)
                .arg(sheets.to_string())
                .output()
                .map_err(|_| "PDF 검사 실행 실패")?;
            if !valid_pdf_result(check.status.success(), &check.stdout, sheets) {
                return Err("PDF 쪽 수 불일치".into());
            }
            std::fs::remove_file(&output).map_err(|_| "PDF 임시 파일 정리 실패")?;
            println!(
                "SHA={key} 시트수={sheets} PDF쪽수={sheets} 방식={} C9=통과",
                if mode == "a4" { "A4" } else { "원래크기" }
            );
        }
        results.push(serde_json::json!({"sha":key,"sheets":sheets,
            "a4_pages":sheets,"original_pages":sheets,"C9":true}));
        count += 1;
    }
    if count != 10 {
        return Err("PDF 필수 파일 수 불일치".into());
    }
    std::fs::remove_dir_all(&temp.dir).map_err(|_| "PDF 임시 폴더 정리 실패")?;
    if crate::local::hash(executable)? != desktop_sha256 {
        return Err("PDF 검사 중 실행 파일이 바뀌었습니다. 다시 검사하세요.".into());
    }
    let proof = serde_json::json!({
        "mode":"pdf", "complete":true, "desktop_sha256":desktop_sha256, "rows":results
    });
    std::fs::write(
        result_path,
        serde_json::to_vec_pretty(&proof).map_err(|_| "PDF 결과 직렬화 실패")?,
    )
    .map_err(|_| "PDF 결과 기록 실패")?;
    println!("C9 필수파일수=10 통과");
    Ok(())
}

pub(crate) fn failure_stages(stderr: &[u8]) -> impl Iterator<Item = &'static str> + '_ {
    stderr.split(|&byte| byte == b'\n').filter_map(|line| {
        match line.strip_suffix(b"\r").unwrap_or(line) {
            b"LC_PDF_START" => Some("앱 시작"),
            b"LC_PDF_WAIT" => Some("앱 종료 대기"),
            b"LC_PDF_TIMEOUT" => Some("내보내기 시간 초과"),
            b"LC_PDF_OPEN" => Some("문서 열기"),
            b"LC_PDF_PREPARE" => Some("인쇄 준비 또는 완료 확인"),
            b"LC_PDF_NATIVE_SETUP" => Some("기본 인쇄 작업 처리"),
            b"LC_PDF_NATIVE_CALL" => Some("브라우저 인쇄 호출"),
            b"LC_PDF_NATIVE_RESULT" => Some("브라우저 인쇄 결과 수신"),
            b"LC_PDF_DECODE" => Some("PDF 결과 해석"),
            b"LC_PDF_WRITE" => Some("PDF 파일 저장"),
            b"LC_PDF_CREATE" => Some("PDF 임시 파일 생성"),
            b"LC_PDF_WRITE_DATA" => Some("PDF 데이터 쓰기"),
            b"LC_PDF_SYNC" => Some("PDF 파일 동기화"),
            b"LC_PDF_PUBLISH" => Some("PDF 최종 파일 반영"),
            b"LC_PDF_WATCHDOG" => Some("앱 감시 시간 초과"),
            b"LC_PDF_INITIALIZE" => Some("앱 초기화"),
            b"LC_PDF_EXIT" => Some("앱 종료 코드 오류"),
            b"LC_PDF_OUTPUT" => Some("출력 파일 확인"),
            b"LC_PDF_PROFILE" => Some("임시 프로필 정리"),
            _ => None,
        }
    })
}

pub(crate) fn valid_pdf_result(success: bool, output: &[u8], sheets: i64) -> bool {
    success
        && sheets > 0
        && serde_json::from_slice::<serde_json::Value>(output)
            .is_ok_and(|value| value["pass"] == true && value["pages"].as_i64() == Some(sheets))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_exact_failure_markers_are_reported() {
        let stderr = b"arbitrary\n LC_PDF_WAIT\nLC_PDF_START \nLC_PDF_OUTPUT: detail\nLC_PDF_EXIT\r\nLC_PDF_PROFILE\n";
        assert_eq!(
            failure_stages(stderr).collect::<Vec<_>>(),
            ["앱 종료 코드 오류", "임시 프로필 정리"]
        );
    }

    #[test]
    fn reports_legacy_and_specific_pdf_file_failures_without_paths() {
        let stderr = b"LC_PDF_WRITE\r\nLC_PDF_CREATE\nLC_PDF_WRITE_DATA\nLC_PDF_SYNC: synthetic/path.pdf\n LC_PDF_PUBLISH\nLC_PDF_SYNC\nLC_PDF_PUBLISH\n";
        assert_eq!(
            failure_stages(stderr).collect::<Vec<_>>(),
            [
                "PDF 파일 저장",
                "PDF 임시 파일 생성",
                "PDF 데이터 쓰기",
                "PDF 파일 동기화",
                "PDF 최종 파일 반영",
            ]
        );
    }

    #[test]
    fn c9_requires_successful_generation_and_exact_positive_page_count() {
        let good = br#"{"pass":true,"pages":3}"#;
        assert!(valid_pdf_result(true, good, 3));
        assert!(!valid_pdf_result(false, good, 3));
        assert!(!valid_pdf_result(true, good, 2));
        for output in [
            b"{".as_slice(),
            br#"{"pages":3}"#,
            br#"{"pass":false,"pages":3}"#,
            br#"{"pass":true,"pages":"3"}"#,
            br#"{"pass":true,"pages":0}"#,
        ] {
            assert!(!valid_pdf_result(true, output, 3));
        }
        assert!(!valid_pdf_result(true, br#"{"pass":true,"pages":0}"#, 0));
    }
}
