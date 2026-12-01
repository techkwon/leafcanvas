use std::{path::Path, process::Command};

pub fn run() -> Result<(), String> {
    let Some(dir) = std::env::var_os("LEAFCANVAS_SAMPLES") else {
        println!("건너뜀: 로컬 샘플 경로가 설정되지 않았습니다.");
        return Ok(());
    };
    let executable = std::env::var_os("LEAFCANVAS_DESKTOP_EXE")
        .ok_or("데스크톱 실행 파일 경로가 설정되지 않았습니다.")?;
    let mut paths = Vec::new();
    crate::local::paths(Path::new(&dir), &mut paths)?;
    let mut selected = None;
    for path in paths {
        if crate::local::hash(&path)?.starts_with("sample-01") {
            selected = Some(path);
            break;
        }
    }
    let path = selected.ok_or("92MB 기준 샘플을 찾지 못했습니다.")?;
    let output = Command::new("pwsh")
        .args(["-NoProfile", "-File"])
        .arg(crate::root().join("scripts/Measure-Desktop.ps1"))
        .arg("-Executable")
        .arg(executable)
        .arg("-InputPath")
        .arg(path)
        .output()
        .map_err(|_| "데스크톱 측정 실행 실패")?;
    // Never forward unvalidated child output, including process errors.
    let value: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "데스크톱 측정 결과를 받지 못했습니다.")?;
    if let Some(code) = value["startup_exit_code"].as_i64() {
        println!("데스크톱 시작종료코드={code}");
        return Err("데스크톱 앱이 첫 시트 측정 전에 종료되었습니다.".into());
    }
    if !output.status.success() && value["median_ms"].is_null() {
        return Err("데스크톱 첫 시트 계측을 완료하지 못했습니다.".into());
    }
    let ms = value["median_ms"].as_f64().ok_or("측정 시간 누락")?;
    let peak = value["peak_bytes"].as_u64().ok_or("측정 메모리 누락")?;
    let count = value["iterations"].as_u64().ok_or("측정 횟수 누락")?;
    println!("데스크톱 중앙값ms={ms:.2} 최대작업집합바이트={peak} 측정횟수={count}");
    if !output.status.success() || count != 5 || ms > 1000.0 || peak > 96 * 1024 * 1024 {
        return Err("데스크톱 성능 수용 조건 미충족".into());
    }
    Ok(())
}
