#![allow(clippy::unwrap_used)]
use lc_fixtures::legacy::{Encoding, package_xml};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

#[test]
fn legacy_cli_edit_verify_and_refusal_are_content_free() {
    let temp = Temporary::new();
    let input = root().join("fixtures/synthetic/legacy-model.numbers");
    let source = lc_container::FileSource::open(&input).unwrap();
    let package = lc_container::Package::open(&source).unwrap();
    let legacy = lc_legacy::read::open(&source, &package).unwrap();
    let id = legacy.document.sheets[0].drawables[0];
    let ops = temp.0.join("ops.json");
    let saved = temp.0.join("saved.numbers");
    let marker = "PRIVATE_EDIT & < > \" 한글😀\n다음 줄";
    fs::write(
        &ops,
        serde_json::to_vec(
            &serde_json::json!([{"op":"SetText","id":id,"text":marker,"collapse_runs":true}]),
        )
        .unwrap(),
    )
    .unwrap();
    let result = run(
        "edit",
        &input,
        &[
            "-o",
            saved.to_str().unwrap(),
            "--ops",
            ops.to_str().unwrap(),
            "--json",
        ],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!String::from_utf8_lossy(&result.stdout).contains("PRIVATE_EDIT"));
    let report = json(run(
        "verify",
        &input,
        &[
            saved.to_str().unwrap(),
            "--expect",
            ops.to_str().unwrap(),
            "--json",
        ],
    ));
    assert_eq!(report["L1"], true);
    assert_eq!(report["L2"], true);
    assert_eq!(report["L3"], true);
    fs::write(
        &ops,
        serde_json::to_vec(&serde_json::json!([{"op":"SetText","id":u64::MAX,"text":marker}]))
            .unwrap(),
    )
    .unwrap();
    let result = run(
        "edit",
        &input,
        &[
            "-o",
            saved.to_str().unwrap(),
            "--ops",
            ops.to_str().unwrap(),
            "--json",
        ],
    );
    assert_eq!(result.status.code(), Some(5));
    assert!(!String::from_utf8_lossy(&result.stdout).contains("PRIVATE_EDIT"));
}

struct Temporary(PathBuf);
impl Temporary {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "lc-legacy-cli-{}-{stamp}-{serial}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn run(command: &str, input: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_leafcanvas"))
        .arg(command)
        .arg(input)
        .args(args)
        .env_remove("LEAFCANVAS_SAMPLES")
        .output()
        .unwrap()
}

fn json(output: Output) -> serde_json::Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn authored_legacy_info_and_text_match_goldens() {
    let input = root().join("fixtures/synthetic/legacy-model.numbers");
    let info_output = run("info", &input, &["--json", "--redact"]);
    let info_text = String::from_utf8_lossy(&info_output.stdout);
    for marker in ["한글", "English", "Data/", "preserve"] {
        assert!(!info_text.contains(marker));
    }
    let info = json(info_output);
    let expected: serde_json::Value =
        serde_json::from_str(include_str!("../../../fixtures/golden/legacy-info.json")).unwrap();
    assert_eq!(info, expected);
    assert_eq!(info["문서종류"], "Spreadsheet");
    assert_eq!(info["문서"]["시트수"], 2);
    assert_eq!(info["문서"]["표수"], 1);
    assert_eq!(info["문서"]["이미지수"], 1);
    assert_eq!(info["문서"]["그룹수"], 1);

    let actual = json(run("text", &input, &["--json"]));
    let expected: serde_json::Value =
        serde_json::from_str(include_str!("../../../fixtures/golden/legacy-text.json")).unwrap();
    assert_eq!(actual, expected);
    let rows = actual["글목록"].as_array().unwrap();
    assert!(rows.iter().any(|r| r["글"] == "한글 & English 😀"));
    assert!(rows.iter().any(|r| r["글"] == "그룹 안"));
    assert!(rows.iter().any(|r| r["글"] == "둘째 줄\nSecond"));
    assert!(
        rows.iter()
            .any(|r| { r["글"] == "가 < 나" && r["행번호"] == 1 && r["열번호"] == 1 })
    );
    for sheet in [1, 2] {
        let selected = json(run(
            "text",
            &input,
            &["--sheet", &sheet.to_string(), "--json"],
        ));
        let expected: Vec<_> = rows.iter().filter(|r| r["시트번호"] == sheet).collect();
        assert_eq!(selected["글목록"], serde_json::to_value(expected).unwrap());
    }
}

#[test]
fn authored_legacy_svg_sheets_match_goldens() {
    let input = root().join("fixtures/synthetic/legacy-model.numbers");
    let temp = Temporary::new();
    let output_dir = temp.0.join("svg");
    let output = run(
        "export",
        &input,
        &[
            "--sheet",
            "all",
            "--format",
            "svg",
            "--media",
            "none",
            "-o",
            output_dir.to_str().unwrap(),
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read_dir(&output_dir).unwrap().count(), 2);
    for sheet in [1, 2] {
        let actual = fs::read_to_string(output_dir.join(format!("sheet-{sheet:04}.svg"))).unwrap();
        let expected =
            fs::read_to_string(root().join(format!("fixtures/golden/legacy-{sheet:04}.svg")))
                .unwrap();
        assert_eq!(actual, expected);
        let parsed = lc_legacy::TokenIndex::parse(actual.as_bytes().to_vec()).unwrap();
        assert_eq!(parsed.elements[parsed.root].name, "svg");
        assert!(actual.contains("data-lc-id=\""));
        if sheet == 1 {
            // Runs are split where the script changes, so compare the text without markup.
            let mut plain = String::new();
            let mut inside = false;
            for c in actual.chars() {
                match c {
                    '<' => inside = true,
                    '>' => inside = false,
                    c if !inside => plain.push(c),
                    _ => {}
                }
            }
            assert!(plain.contains("한글 &amp; English 😀"));
            assert!(plain.contains("그룹 안"));
            assert!(plain.contains("가 &lt; 나"));
            assert!(actual.contains("d=\"M 0 0 C 20 0 70 40 100 40\""));
            assert!(actual.contains("stroke-width=\"2\""));
            assert!(actual.contains("transform=\"matrix(1 0 0 1 -25 10)\""));
            assert!(actual.contains("transform=\"matrix(1 0 0 1 240 100)\""));
            assert!(actual.contains("data-lc-status=\"direct\""));
            assert!(actual.contains("href=\"lcmedia:1\""));
        } else {
            assert!(actual.contains("Second"));
            assert!(!actual.contains("English"));
        }
    }
    let embed_dir = temp.0.join("embed");
    let output = run(
        "export",
        &input,
        &[
            "--sheet",
            "1",
            "--format",
            "svg",
            "--media",
            "embed",
            "-o",
            embed_dir.to_str().unwrap(),
        ],
    );
    assert!(output.status.success());
    let embedded = fs::read_to_string(embed_dir.join("sheet-0001.svg")).unwrap();
    assert!(embedded.contains("href=\"data:image/png;base64,"));
    assert!(!embedded.contains("lcmedia:"));
    assert_eq!(fs::read_dir(&embed_dir).unwrap().count(), 1);
}

#[test]
fn legacy_dump_is_always_redacted_including_under_a_protected_root() {
    let temp = Temporary::new();
    let path = temp.0.join("authored.numbers");
    let marker = "LC-LEGACY-PRIVATE-MARKER";
    let xml = format!(
        r#"<ls:document xmlns:ls="urn:fixture" title="{marker}" position="-1, 2"><ls:workspace>{marker}</ls:workspace></ls:document>"#
    );
    for encoding in [Encoding::Stored, Encoding::Deflate, Encoding::Gzip] {
        fs::write(&path, package_xml(xml.as_bytes(), encoding).unwrap()).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_leafcanvas"))
            .arg("dump")
            .arg(&path)
            .env("LEAFCANVAS_SAMPLES", &temp.0)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(value["요소"].is_array());
        assert!(!String::from_utf8_lossy(&output.stdout).contains(marker));
        assert!(!String::from_utf8_lossy(&output.stderr).contains(marker));
        for command in ["dump", "text"] {
            let mut child = Command::new(env!("CARGO_BIN_EXE_leafcanvas"));
            child.arg(command).arg(&path);
            if command == "dump" {
                child.arg("--show-content");
            }
            let denied = child.env("LEAFCANVAS_SAMPLES", &temp.0).output().unwrap();
            assert_eq!(denied.status.code(), Some(2));
            assert!(denied.stdout.is_empty());
        }
    }
}

#[test]
fn malformed_xml_and_truncated_deflate_fail_without_content_or_panic() {
    let temp = Temporary::new();
    let path = temp.0.join("corrupt.numbers");
    for xml in [
        b"<r><n></r>".as_slice(),
        b"<r a='secret' a='second'/>",
        b"<r>&UNKNOWN_SECRET;</r>",
    ] {
        fs::write(&path, package_xml(xml, Encoding::Deflate).unwrap()).unwrap();
        for command in ["info", "dump", "text"] {
            let output = Command::new(env!("CARGO_BIN_EXE_leafcanvas"))
                .arg(command)
                .arg(&path)
                .env_remove("LEAFCANVAS_SAMPLES")
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(4));
            assert!(!String::from_utf8_lossy(&output.stderr).contains("secret"));
            assert!(!String::from_utf8_lossy(&output.stderr).contains("UNKNOWN_SECRET"));
        }
    }
    // A complete ZIP carrying an incomplete deflate stream: container parsing
    // must not hide the error as an unsupported legacy document.
    fs::write(
        &path,
        lc_fixtures::package(&[lc_fixtures::Item {
            name: "index.xml",
            bytes: &[0x03],
            method: 8,
            size: 4,
            crc: 0,
        }])
        .unwrap(),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_leafcanvas"))
        .arg("info")
        .arg(&path)
        .arg("--redact")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(4));
}
