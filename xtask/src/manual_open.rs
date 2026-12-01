//! Operator-initiated launch of a required worksheet, with masked output.
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn is_upper_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'A'..=b'F').contains(&byte))
}

fn required_key(prefix: &str, expectations: &toml::Table) -> Result<(), String> {
    if !is_upper_hex(prefix, 12)
        || expectations
            .get(prefix)
            .and_then(toml::Value::as_table)
            .and_then(|row| row.get("required"))
            .and_then(toml::Value::as_bool)
            != Some(true)
    {
        return Err("필수 학습지 SHA-256 앞 12자리를 입력하세요.".into());
    }
    Ok(())
}

fn locate(root: &Path, prefix: &str) -> Result<(PathBuf, String), String> {
    let root = root
        .canonicalize()
        .map_err(|_| "승인된 학습지 폴더를 확인할 수 없습니다.")?;
    let mut paths = Vec::new();
    crate::local::paths(&root, &mut paths)?;
    paths.sort_unstable();
    let mut found: Option<(PathBuf, String)> = None;
    for path in paths {
        let path = path
            .canonicalize()
            .map_err(|_| "학습지 경로를 확인할 수 없습니다.")?;
        if !path.starts_with(&root) {
            return Err("승인된 폴더 밖으로 연결된 학습지 경로가 있습니다.".into());
        }
        let sha = crate::local::hash(&path)?;
        if !sha.starts_with(prefix) {
            continue;
        }
        if let Some((_, earlier)) = &found {
            if *earlier != sha {
                return Err("같은 SHA-256 앞 12자리를 가진 서로 다른 학습지가 있습니다.".into());
            }
        } else {
            found = Some((path, sha));
        }
    }
    found.ok_or_else(|| "승인된 폴더에서 해당 필수 학습지를 찾지 못했습니다.".into())
}

fn verified_app(path: &Path, expected_sha: &str) -> Result<PathBuf, String> {
    let executable = path
        .canonicalize()
        .map_err(|_| "점검할 leafcanvas 실행 파일을 확인할 수 없습니다.")?;
    if !executable
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("leafcanvas.exe"))
        || !executable.is_file()
        || !is_upper_hex(expected_sha, 64)
        || crate::local::hash(&executable)? != expected_sha
    {
        return Err("점검할 leafcanvas 실행 파일의 SHA-256이 일치하지 않습니다.".into());
    }
    Ok(executable)
}

fn app_command(executable: &Path, document: &Path) -> Command {
    let mut command = Command::new(executable);
    // Manual checks open private documents. Diagnostic WebView2 overrides
    // belong to the synthetic test processes, not this app instance.
    command
        .arg(document)
        .env_remove("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS")
        .env_remove("WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER")
        .env_remove("WEBVIEW2_WAIT_FOR_SCRIPT_DEBUGGER")
        .env_remove("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER")
        .env_remove("WEBVIEW2_USER_DATA_FOLDER")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

pub(crate) fn open(prefix: &str) -> Result<(), String> {
    let expectations: toml::Table = include_str!("../../tests/local/expected.toml")
        .parse()
        .map_err(|_| "필수 학습지 기대값을 읽을 수 없습니다.")?;
    required_key(prefix, &expectations)?;
    if !cfg!(windows) {
        return Err("필수 학습지 열기는 Windows에서 사용할 수 있습니다.".into());
    }
    let root = std::env::var_os("LEAFCANVAS_SAMPLES")
        .filter(|value| !value.is_empty())
        .ok_or("승인된 학습지 폴더를 지정하세요.")?;
    let app = std::env::var_os("LEAFCANVAS_DESKTOP_EXE")
        .filter(|value| !value.is_empty())
        .ok_or("점검할 leafcanvas 실행 파일을 지정하세요.")?;
    let expected_sha = std::env::var("LEAFCANVAS_DESKTOP_SHA256")
        .map_err(|_| "점검할 leafcanvas 실행 파일의 전체 SHA-256을 지정하세요.")?;
    let executable = verified_app(Path::new(&app), &expected_sha)?;
    let (document, sha) = locate(Path::new(&root), prefix)?;
    if crate::local::hash(&document)? != sha || crate::local::hash(&executable)? != expected_sha {
        return Err("점검 대상이 변경됐습니다. 설치본과 학습지를 다시 확인하세요.".into());
    }
    app_command(&executable, &document)
        .spawn()
        .map_err(|_| "leafcanvas를 실행할 수 없습니다.")?;
    println!("SHA={prefix} 실행 요청 완료. 문서가 표시되면 수동 점검을 진행하세요.");
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::fs;

    #[test]
    fn launch_passes_one_path_and_clears_webview_diagnostic_overrides() {
        let document = Path::new("synthetic worksheet.numbers");
        let command = app_command(Path::new("leafcanvas.exe"), document);
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            [document.as_os_str()]
        );
        for key in [
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            "WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER",
            "WEBVIEW2_WAIT_FOR_SCRIPT_DEBUGGER",
            "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
            "WEBVIEW2_USER_DATA_FOLDER",
        ] {
            assert!(
                command
                    .get_envs()
                    .any(|(name, value)| name == key && value.is_none())
            );
        }
    }

    #[test]
    fn only_registered_required_hashes_can_be_selected() {
        let expected: toml::Table = r#"
            ["AAAAAAAAAAAA"]
            required = true
            ["BBBBBBBBBBBB"]
            required = false
        "#
        .parse()
        .unwrap();
        assert!(required_key("AAAAAAAAAAAA", &expected).is_ok());
        for forbidden in [
            "BBBBBBBBBBBB",
            "CCCCCCCCCCCC",
            "aaaaaaaaaaaa",
            "AAAAAAAAAAAAA",
        ] {
            assert!(required_key(forbidden, &expected).is_err());
        }
    }

    #[test]
    fn locates_by_content_and_skips_excluded_folders() {
        let temp = crate::local::Temporary::new().unwrap();
        let original = temp.dir.join("a synthetic worksheet.numbers");
        fs::write(&original, b"synthetic worksheet").unwrap();
        fs::write(temp.dir.join("duplicate.numbers"), b"synthetic worksheet").unwrap();
        let excluded = temp.dir.join("L4");
        fs::create_dir(&excluded).unwrap();
        let excluded_file = excluded.join("ignored.numbers");
        fs::write(&excluded_file, b"another fixture").unwrap();
        let sha = crate::local::hash(&original).unwrap();
        let found = locate(&temp.dir, &sha[..12]).unwrap();
        assert_eq!(found, (original.canonicalize().unwrap(), sha));
        let omitted = crate::local::hash(&excluded_file).unwrap();
        assert!(locate(&temp.dir, &omitted[..12]).is_err());
    }

    #[test]
    fn requires_the_named_application_and_its_exact_digest() {
        let temp = crate::local::Temporary::new().unwrap();
        let exe = temp.dir.join("leafcanvas.exe");
        let other = temp.dir.join("other.exe");
        fs::write(&exe, b"synthetic application").unwrap();
        fs::write(&other, b"synthetic application").unwrap();
        let sha = crate::local::hash(&exe).unwrap();
        assert!(verified_app(&exe, &sha).is_ok());
        assert!(verified_app(&other, &sha).is_err());
        fs::write(&exe, b"changed application").unwrap();
        assert!(verified_app(&exe, &sha).is_err());
    }
}
