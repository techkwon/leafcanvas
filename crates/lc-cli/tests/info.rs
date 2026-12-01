#![allow(clippy::unwrap_used)]
use std::{
    fs,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
#[test]
fn synthetic_info_exit_codes_and_redaction() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("lc-info-{}-{stamp}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            for e in fs::read_dir(&self.0).unwrap().flatten() {
                let _ = fs::remove_file(e.path());
            }
            let _ = fs::remove_dir(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    for fixture in lc_fixtures::generate().unwrap() {
        let path = dir.join(fixture.name);
        fs::write(&path, &fixture.bytes).unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_leafcanvas"))
            .arg("info")
            .arg(&path)
            .args(["--json", "--redact"])
            .output()
            .unwrap();
        let expected = if !fixture.valid || fixture.name == "legacy-xml.numbers" {
            4
        } else if fixture.name == "legacy-bundle.numbers" || fixture.name == "unknown.numbers" {
            3
        } else {
            0
        };
        assert_eq!(result.status.code(), Some(expected), "{}", fixture.name);
        let output = String::from_utf8(result.stdout).unwrap();
        let json: serde_json::Value = serde_json::from_str(output.trim()).unwrap();
        assert!(json.is_object());
        assert!(!output.contains("Data/"));
        assert!(!output.contains("한글"));
        if fixture.name == "basic.numbers" {
            assert_eq!(
                json,
                serde_json::json!({"형식":"IWA","항목수":3,"IWA수":1,"미디어":{"PNG":1,"PDF":1}})
            );
        }
    }
    let marker = b"PRIVATE-CONTENT-MARKER-NEVER-PRINT";
    let frame = lc_fixtures::archive(1, 999, marker).unwrap();
    let compressed = lc_container::iwa::encode_chunks(&frame).unwrap();
    let bytes = lc_fixtures::package(&[
        lc_fixtures::Item::stored("Index/Document.iwa", &compressed),
        lc_fixtures::Item::stored("Data/PRIVATE-CONTENT-MARKER-NEVER-PRINT", marker),
    ])
    .unwrap();
    let path = dir.join("marker.numbers");
    fs::write(&path, bytes).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_leafcanvas"))
        .arg("info")
        .arg(path)
        .args(["--json", "--redact"])
        .output()
        .unwrap();
    assert!(result.status.success());
    assert!(!String::from_utf8_lossy(&result.stdout).contains("PRIVATE-CONTENT-MARKER"));
    assert!(!String::from_utf8_lossy(&result.stderr).contains("PRIVATE-CONTENT-MARKER"));
}

#[test]
fn model_info_matches_golden() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new(env!("CARGO_BIN_EXE_leafcanvas"))
        .arg("info")
        .arg(root.join("fixtures/synthetic/model-skeleton.numbers"))
        .args(["--json", "--redact"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let actual: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let expected: serde_json::Value =
        serde_json::from_str(include_str!("../../../fixtures/golden/model-info.json")).unwrap();
    assert_eq!(actual, expected);
    assert!(!String::from_utf8_lossy(&output.stdout).contains("LC-MODEL-PRIVATE-MARKER"));
}
#[test]
fn reference_discovery_emits_only_counts_and_paths() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new(env!("CARGO_BIN_EXE_leafcanvas"))
        .arg("dump")
        .arg(root.join("fixtures/synthetic/model-skeleton.numbers"))
        .arg("--references")
        .output()
        .unwrap();
    assert!(output.status.success());
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    for row in value["참조"].as_array().unwrap() {
        assert_eq!(row.as_object().unwrap().len(), 4);
        assert!(row["경로"].is_array());
    }
    assert!(!String::from_utf8_lossy(&output.stdout).contains("PRIVATE-MARKER"));
    assert!(
        value["참조"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["형식ID"] == 1 && r["대상형식ID"] == 2 && r["개수"] == 2)
    );
}

#[test]
fn media_info_explains_kinds_without_leaking_resource_names_or_urls() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let result = Command::new(env!("CARGO_BIN_EXE_leafcanvas"))
        .arg("info")
        .arg(root.join("fixtures/synthetic/media.numbers"))
        .args(["--json", "--redact"])
        .output()
        .unwrap();
    assert!(result.status.success());
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(!text.contains(lc_fixtures::media::WEB_URL));
    assert!(!text.contains("Data/"));
    assert!(!text.contains("그림.png"));
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    let entries = value["문서"]["미지원"].as_array().unwrap();
    for (kind, reason) in [
        ("HEIF", "decoder-needed"),
        ("JP2", "decoder-needed"),
        ("TIFF", "decoder-needed"),
        ("PDF", "render-in-ui"),
        ("동영상", "playable-in-ui"),
    ] {
        assert!(
            entries
                .iter()
                .any(|u| u["종류"] == kind && u["이유"] == reason)
        );
    }
}
