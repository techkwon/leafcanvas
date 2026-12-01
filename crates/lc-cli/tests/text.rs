#![allow(clippy::unwrap_used)]
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "lc-text-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn run(path: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_leafcanvas"))
        .arg("text")
        .arg(path)
        .args(args)
        .env_remove("LEAFCANVAS_SAMPLES")
        .output()
        .unwrap()
}
#[test]
fn json_text_golden_plain_and_sheet_selection() {
    let path = root().join("fixtures/synthetic/text.numbers");
    let output = run(&path, &["--json"]);
    assert!(output.status.success());
    let actual: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let expected: serde_json::Value =
        serde_json::from_str(include_str!("../../../fixtures/golden/text.json")).unwrap();
    assert_eq!(actual, expected);
    for (n, count) in [(1, 4), (2, 1)] {
        let output = run(&path, &["--sheet", &n.to_string(), "--json"]);
        assert!(output.status.success());
        let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(json["글목록"].as_array().unwrap().len(), count);
        assert!(
            json["글목록"]
                .as_array()
                .unwrap()
                .iter()
                .all(|v| v["시트번호"] == n)
        );
    }
    let plain = run(&path, &[]);
    assert!(plain.status.success());
    let plain = String::from_utf8(plain.stdout).unwrap();
    assert!(plain.contains("한글 Latin 😀\n둘째 줄"));
    assert!(plain.contains("서식 합치기 가능"));
}
#[test]
fn text_protected_paths_and_aliases_never_emit_content() {
    let temp = Temp::new();
    let protected = temp.0.join("protected");
    fs::create_dir(&protected).unwrap();
    let file = protected.join("fixture.numbers");
    fs::write(&file, lc_fixtures::text::build().unwrap()).unwrap();
    for path in [
        file.clone(),
        protected
            .join("..")
            .join("protected")
            .join("fixture.numbers"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_leafcanvas"))
            .arg("text")
            .arg(path)
            .arg("--json")
            .env("LEAFCANVAS_SAMPLES", &protected)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&output.stderr).contains("한글"));
    }
    if root().join("samples").exists() {
        let result = run(&root().join("samples"), &["--json"]);
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
    }
}
#[test]
fn text_rejects_bad_arguments_legacy_and_corruption_without_content() {
    let path = root().join("fixtures/synthetic/text.numbers");
    for args in [
        vec!["--sheet", "0"],
        vec!["--sheet", "-1"],
        vec!["--sheet"],
        vec!["--sheet", "all"],
        vec!["--json", "--json"],
        vec!["--show-content"],
        vec!["--sheet", "1", "--sheet", "2"],
    ] {
        assert_eq!(run(&path, &args).status.code(), Some(2));
    }
    assert_eq!(run(&path, &["--sheet", "3"]).status.code(), Some(4));
    assert_eq!(
        run(&root().join("fixtures/synthetic/legacy-xml.numbers"), &[])
            .status
            .code(),
        Some(4)
    );
    let temp = Temp::new();
    let broken = temp.0.join("bad.numbers");
    fs::write(&broken, b"not a package").unwrap();
    let output = run(&broken, &["--json"]);
    assert_eq!(output.status.code(), Some(4));
    assert!(output.stdout.is_empty());
}

#[test]
fn table_text_is_extracted_with_one_based_cell_coordinates() {
    let temp = Temp::new();
    let path = temp.0.join("tables.numbers");
    fs::write(&path, lc_fixtures::table::build().unwrap()).unwrap();
    let output = run(&path, &["--json"]);
    assert!(output.status.success());
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let rows = value["글목록"].as_array().unwrap();
    assert!(
        rows.iter()
            .any(|r| r["행번호"] == 1 && r["열번호"] == 1 && r["글"] == "병합 셀")
    );
    assert!(
        rows.iter()
            .any(|r| r["행번호"] == 2 && r["열번호"] == 1 && r["글"] == "한글 😀")
    );
    assert!(
        rows.iter()
            .all(|r| r["객체ID"] == 101 && r["시트번호"] == 1)
    );
    let output = Command::new(env!("CARGO_BIN_EXE_leafcanvas"))
        .arg("text")
        .arg(&path)
        .arg("--json")
        .env("LEAFCANVAS_SAMPLES", &temp.0)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
}
