#![allow(clippy::unwrap_used)]
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let p = std::env::temp_dir().join(format!("lc-dump-{}-{stamp}", std::process::id()));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn fixture(&self) -> PathBuf {
        let raw = lc_fixtures::wire_archive(true, Some(0)).unwrap();
        let c = lc_container::iwa::encode_chunks(&raw).unwrap();
        let b = lc_fixtures::package(&[
            lc_fixtures::Item::stored("Index/Document.iwa", &c),
            lc_fixtures::Item::stored("Data/LC-WIRE-PRIVATE-MARKER", b"LC-WIRE-PRIVATE-MARKER"),
        ])
        .unwrap();
        let path = self.0.join("safe.numbers");
        fs::write(&path, b).unwrap();
        path
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn run(path: &std::path::Path, args: &[&str], root: Option<&std::path::Path>) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_leafcanvas"));
    c.env_remove("LEAFCANVAS_SAMPLES");
    if let Some(root) = root {
        c.env("LEAFCANVAS_SAMPLES", root);
    }
    c.arg("dump").arg(path).args(args).output().unwrap()
}
#[test]
fn redacted_dump_hides_marker_and_internal_names() {
    let t = Temp::new();
    let path = t.fixture();
    let out = run(&path, &[], None);
    assert!(out.status.success());
    for b in [&out.stdout, &out.stderr] {
        let s = String::from_utf8_lossy(b);
        assert!(!s.contains("LC-WIRE-PRIVATE-MARKER"));
        assert!(!s.contains("Data/"));
        assert!(!s.contains("Index/"));
    }
    let j: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(j["가림"], true);
    assert_eq!(j["객체수"], 1);
    assert_eq!(j["본문수"], 2);
    assert_eq!(j["아카이브"][0]["편집가능"], false);
    let fields = &j["아카이브"][0]["메시지"][0]["필드"];
    assert_eq!(fields[0]["값"], 1);
    assert_eq!(fields[1]["값"]["해시"].as_str().unwrap().len(), 8);
    let show = run(&path, &["--show-content"], None);
    assert!(show.status.success());
    assert!(String::from_utf8_lossy(&show.stdout).contains("LC-WIRE-PRIVATE-MARKER"));
    assert!(
        run(
            &path,
            &["--entry", "Index/Document.iwa", "--object", "42"],
            None
        )
        .status
        .success()
    );
    assert_eq!(
        run(&path, &["--object", "999"], None).status.code(),
        Some(4)
    );
    assert_eq!(run(&path, &["--object", "no"], None).status.code(), Some(2));
    assert_eq!(
        run(&path, &["--show-content", "--redact"], None)
            .status
            .code(),
        Some(2)
    );
}
#[test]
fn content_is_denied_under_configured_root_including_traversal() {
    let t = Temp::new();
    let path = t.fixture();
    for p in [path.clone(), t.0.join("child/../safe.numbers")] {
        fs::create_dir_all(t.0.join("child")).unwrap();
        let out = run(&p, &["--show-content"], Some(&t.0));
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("LC-WIRE-PRIVATE-MARKER"));
    }
    assert!(run(&path, &[], Some(&t.0)).status.success());
    assert_eq!(
        run(&path, &["--show-content"], Some(&t.0.join("missing")))
            .status
            .code(),
        Some(2)
    );
    // Sibling names with the same prefix must not be treated as descendants.
    let sibling = Temp::new();
    assert!(
        run(&sibling.fixture(), &["--show-content"], Some(&t.0))
            .status
            .success()
    );
}
#[test]
fn dump_errors_are_redacted_and_use_expected_codes() {
    let t = Temp::new();
    let path = t.0.join("bad.numbers");
    for (data, code) in [
        (vec![0xff], 4),
        (
            lc_fixtures::package(&[lc_fixtures::Item::stored(
                "index.xml",
                b"LC-WIRE-PRIVATE-MARKER",
            )])
            .unwrap(),
            4,
        ),
        (
            lc_fixtures::package(&[lc_fixtures::Item::stored(
                "Index/Document.iwa",
                &[0, 255, 255, 255],
            )])
            .unwrap(),
            4,
        ),
    ] {
        fs::write(&path, data).unwrap();
        let out = run(&path, &[], None);
        assert_eq!(out.status.code(), Some(code));
        assert!(out.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("LC-WIRE-PRIVATE-MARKER"));
    }
}

#[cfg(windows)]
#[test]
fn configured_root_comparison_ignores_windows_case() {
    let t = Temp::new();
    let path = t.fixture();
    let root = PathBuf::from(t.0.to_string_lossy().to_uppercase());
    assert_eq!(
        run(&path, &["--show-content"], Some(&root)).status.code(),
        Some(2)
    );
}

#[test]
fn numeric_path_selection_stays_redacted_and_rejects_bad_paths() {
    let t = Temp::new();
    let path = t.0.join("model.numbers");
    fs::write(&path, lc_fixtures::model::build().unwrap()).unwrap();
    let out = run(&path, &["--type", "3008", "--path", "2"], None);
    assert!(out.status.success());
    let j: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(j["아카이브"].as_array().unwrap().len(), 1);
    assert_eq!(j["아카이브"][0]["메시지"][0]["필드"][0]["값"], 101);
    assert_eq!(j["가림"], true);
    for args in [
        vec!["--path", "0"],
        vec!["--path", "1..2"],
        vec!["--type", "x"],
        vec!["--type", "3008", "--path", "12345"],
    ] {
        let out = run(&path, &args, None);
        assert!(!out.status.success());
        for b in [&out.stdout, &out.stderr] {
            let s = String::from_utf8_lossy(b);
            assert!(!s.contains("LC-MODEL-PRIVATE-MARKER"));
            assert!(!s.contains("Index/"));
        }
    }
}

#[test]
fn reference_discovery_combines_source_type_and_path_prefix() {
    let t = Temp::new();
    let path = t.0.join("text.numbers");
    fs::write(&path, lc_fixtures::text::build().unwrap()).unwrap();
    let found = |type_id, prefix| -> serde_json::Value {
        let out = run(
            &path,
            &["--references", "--type", type_id, "--path", prefix],
            None,
        );
        assert!(out.status.success());
        serde_json::from_slice(&out.stdout).unwrap()
    };
    assert_eq!(
        found("2001", "5.1"),
        serde_json::json!({"참조": [{
            "형식ID": 2001,
            "경로": [5, 1, 2, 1],
            "대상형식ID": 2022,
            "개수": 5,
        }]})
    );
    // Both selectors exist in the fixture but never on the same reference.
    assert_eq!(found("2011", "5.1"), serde_json::json!({"참조": []}));
}
