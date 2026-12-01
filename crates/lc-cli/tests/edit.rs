#![allow(clippy::unwrap_used)]
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!(
            "lc-edit-cli-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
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
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/synthetic")
        .join(name)
}
fn command() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_leafcanvas"));
    c.env_remove("LEAFCANVAS_SAMPLES");
    c
}
fn edit(input: &Path, output: &Path, ops: &Path) -> Output {
    command()
        .arg("edit")
        .arg(input)
        .arg("-o")
        .arg(output)
        .arg("--ops")
        .arg(ops)
        .arg("--json")
        .output()
        .unwrap()
}
fn write_ops(temp: &Temp, ops: Value) -> PathBuf {
    let p = temp.0.join("ops.json");
    fs::write(&p, serde_json::to_vec(&ops).unwrap()).unwrap();
    p
}
fn assert_code(output: &Output, code: i32) {
    assert_eq!(
        output.status.code(),
        Some(code),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
#[test]
fn no_safe_exemplar_has_stable_exit_and_never_creates_or_overwrites_output() {
    let temp = Temp::new();
    // Table fixture has no text-box or image exemplar.
    let source = fixture("tables.numbers");
    let output = temp.0.join("refused.numbers");
    {
        let op = json!({"op":"AddTextBox","sheet":20,"x":0,"y":0,"w":100,"h":40,"text":"시험"});
        let ops = write_ops(&temp, json!([op]));
        let result = edit(&source, &output, &ops);
        assert_code(&result, 5);
        assert!(String::from_utf8_lossy(&result.stdout).contains("no-safe-exemplar"));
        assert!(!output.exists());
        fs::write(&output, b"retain existing destination").unwrap();
        assert_code(&edit(&source, &output, &ops), 5);
        assert_eq!(fs::read(&output).unwrap(), b"retain existing destination");
    }
}
#[test]
fn move_shortcut_and_text_ops_round_trip_with_redacted_verification() {
    let temp = Temp::new();
    let source = fixture("text.numbers");
    let original = fs::read(&source).unwrap();
    let moved = temp.0.join("move.numbers");
    let output = command()
        .arg("edit")
        .arg(&source)
        .arg("-o")
        .arg(&moved)
        .args(["--move", "101", "-12000", "23000", "--json"])
        .output()
        .unwrap();
    assert_code(&output, 0);
    assert_eq!(fs::read(&source).unwrap(), original);
    let ops = write_ops(
        &temp,
        json!([{"op":"Move","id":101,"dx":-12000.,"dy":23000.}]),
    );
    let output = command()
        .arg("verify")
        .arg(&source)
        .arg(&moved)
        .arg("--expect")
        .arg(&ops)
        .arg("--json")
        .output()
        .unwrap();
    assert_code(&output, 0);
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["L0"], false);
    for level in ["L1", "L2", "L3"] {
        assert_eq!(report[level], true);
    }
    for text in ["한국어 😀\n둘째 줄", ""] {
        let saved = temp.0.join("text.numbers");
        let ops = write_ops(&temp, json!([{"op":"SetText","id":101,"text":text}]));
        let output = edit(&source, &saved, &ops);
        assert_code(&output, 0);
        assert!(!String::from_utf8_lossy(&output.stdout).contains(text) || text.is_empty());
        let verified = command()
            .arg("verify")
            .arg(&source)
            .arg(&saved)
            .arg("--expect")
            .arg(&ops)
            .arg("--json")
            .output()
            .unwrap();
        assert_code(&verified, 0);
    }
}
#[test]
fn input_overwrite_requires_explicit_in_place_and_failure_keeps_outputs() {
    let temp = Temp::new();
    let input = temp.0.join("input.numbers");
    fs::copy(fixture("text.numbers"), &input).unwrap();
    let before = fs::read(&input).unwrap();
    let ops = write_ops(&temp, json!([{"op":"Move","id":101,"dx":1.,"dy":2.}]));
    let refused = edit(&input, &input, &ops);
    assert_code(&refused, 5);
    assert_eq!(fs::read(&input).unwrap(), before);
    let alias = temp.0.join(".").join("input.numbers");
    assert_code(&edit(&input, &alias, &ops), 5);
    let saved = command()
        .arg("edit")
        .arg(&input)
        .arg("--in-place")
        .arg("--ops")
        .arg(&ops)
        .arg("--json")
        .output()
        .unwrap();
    assert_code(&saved, 0);
    assert_ne!(fs::read(&input).unwrap(), before);
    let output = temp.0.join("keep.numbers");
    fs::write(&output, b"existing").unwrap();
    let ops = write_ops(
        &temp,
        json!([{"op":"SetText","id":103,"text":"PRIVATE_INPUT"}]),
    );
    assert_code(&edit(&input, &output, &ops), 5);
    assert_eq!(fs::read(output).unwrap(), b"existing");
}
#[test]
fn edit_output_cannot_replace_the_operation_file() {
    let temp = Temp::new();
    let input = temp.0.join("input.numbers");
    fs::copy(fixture("text.numbers"), &input).unwrap();
    let original = fs::read(&input).unwrap();
    let ops = write_ops(&temp, json!([{"op":"Move","id":101,"dx":1.,"dy":2.}]));
    let operations = fs::read(&ops).unwrap();
    let child = temp.0.join("child");
    fs::create_dir(&child).unwrap();
    let alias = child.join("..").join(ops.file_name().unwrap());

    for output in [&ops, &alias] {
        let denied = edit(&input, output, &ops);
        assert_code(&denied, 5);
        let report: Value = serde_json::from_slice(&denied.stdout).unwrap();
        assert_eq!(report["코드"], "ops-overwrite");
        assert_eq!(report["종료코드"], 5);
        assert_eq!(fs::read(&ops).unwrap(), operations);
        assert_eq!(fs::read(&input).unwrap(), original);
    }
}
#[test]
fn every_document_refusal_is_exit_five_and_never_prints_text() {
    let temp = Temp::new();
    let out = temp.0.join("refused.numbers");
    for (name, ops, code) in [
        (
            "geometry.numbers",
            json!([{"op":"Move","id":100,"dx":1.,"dy":2.}]),
            "locked",
        ),
        (
            "geometry.numbers",
            json!([{"op":"SetLocked","id":102,"locked":false}]),
            "group-child",
        ),
        (
            "text.numbers",
            json!([{"op":"SetText","id":102,"text":"PRIVATE_INPUT"}]),
            "mixed-run",
        ),
        (
            "text.numbers",
            json!([{"op":"SetText","id":103,"text":"PRIVATE_INPUT"}]),
            "locked-content",
        ),
        (
            "text.numbers",
            json!([{"op":"Move","id":99999,"dx":1.,"dy":2.}]),
            "no-evidence",
        ),
        (
            "text.numbers",
            json!([{"op":"Resize","id":101,"w":-1.,"h":20.}]),
            "out-of-domain",
        ),
        (
            "tables.numbers",
            json!([{"op":"SetCell","table":101,"row":1,"col":3,"value":"PRIVATE_INPUT"}]),
            "formula",
        ),
        (
            "tables.numbers",
            json!([{"op":"SetCellControl","table":101,"row":2,"col":1,"value":6}]),
            "out-of-domain",
        ),
    ] {
        let ops = write_ops(&temp, ops);
        let output = edit(&fixture(name), &out, &ops);
        assert_code(&output, 5);
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(value["코드"].is_string());
        if !code.is_empty() {
            assert!(value["코드"].as_str().unwrap().contains(code));
        }
        let printed = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!printed.contains("PRIVATE_INPUT"));
        assert!(!printed.contains("한글 Latin"));
        assert!(!out.exists());
    }
}
#[test]
fn malformed_ops_privacy_and_usage_are_redacted() {
    let temp = Temp::new();
    let source = fixture("text.numbers");
    let output = temp.0.join("output.numbers");
    let ops = temp.0.join("ops.json");
    fs::write(&ops, b"[{\"op\":\"PRIVATE_INPUT\"}]").unwrap();
    let invalid = edit(&source, &output, &ops);
    assert_code(&invalid, 2);
    assert!(!String::from_utf8_lossy(&invalid.stdout).contains("PRIVATE_INPUT"));
    let protected = temp.0.join("protected");
    fs::create_dir(&protected).unwrap();
    let input = protected.join("input.numbers");
    fs::copy(&source, &input).unwrap();
    let denied = command()
        .arg("edit")
        .arg(&input)
        .arg("-o")
        .arg(&output)
        .arg("--ops")
        .arg(&ops)
        .arg("--json")
        .env("LEAFCANVAS_SAMPLES", &protected)
        .output()
        .unwrap();
    assert_code(&denied, 5);
    assert!(!output.exists());
    let protected_output = protected.join("new.numbers");
    let denied = command()
        .arg("edit")
        .arg(&source)
        .arg("-o")
        .arg(&protected_output)
        .arg("--ops")
        .arg(&ops)
        .arg("--json")
        .env("LEAFCANVAS_SAMPLES", &protected)
        .output()
        .unwrap();
    assert_code(&denied, 5);
    assert!(!protected_output.exists());
    for args in [
        vec!["edit"],
        vec![
            "edit",
            "x",
            "--in-place",
            "-o",
            "y",
            "--move",
            "1",
            "0",
            "0",
        ],
        vec!["edit", "x", "-o", "y", "--move", "1", "NaN", "0"],
        vec!["verify", "x"],
        vec!["verify", "x", "y", "--expect"],
    ] {
        let invalid = command().args(args).arg("--json").output().unwrap();
        assert_code(&invalid, 2);
    }
}
#[test]
fn verify_detects_wrong_expectation_and_l0_requires_no_content() {
    let temp = Temp::new();
    let source = fixture("text.numbers");
    let saved = temp.0.join("saved.numbers");
    let ops = write_ops(
        &temp,
        json!([{"op":"SetText","id":101,"text":"PRIVATE_INPUT"}]),
    );
    assert_code(&edit(&source, &saved, &ops), 0);
    let wrong = write_ops(
        &temp,
        json!([{"op":"SetText","id":101,"text":"WRONG_PRIVATE_INPUT"}]),
    );
    let output = command()
        .arg("verify")
        .arg(&source)
        .arg(&saved)
        .arg("--expect")
        .arg(&wrong)
        .arg("--json")
        .output()
        .unwrap();
    assert_code(&output, 5);
    assert!(!String::from_utf8_lossy(&output.stdout).contains("PRIVATE_INPUT"));
    let output = command()
        .arg("verify")
        .arg(&source)
        .arg(&source)
        .arg("--json")
        .output()
        .unwrap();
    assert_code(&output, 0);
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["L0"], true);
}

#[test]
fn duplicate_archive_refusal_legacy_and_corrupt_codes() {
    let temp = Temp::new();
    let mut raw = lc_fixtures::text::streams().unwrap();
    let mut graph = lc_model::graph::Graph::default();
    graph.insert_entry(0, &raw).unwrap();
    let record = graph
        .records
        .iter()
        .find(|r| r.identifier == Some(101))
        .unwrap();
    let duplicate =
        lc_fixtures::archive(101, record.parts[0].type_id, record.parts[0].payload).unwrap();
    drop(graph);
    raw.extend(duplicate);
    let data = lc_container::iwa::encode_chunks(&raw).unwrap();
    let input = temp.0.join("duplicate.numbers");
    fs::write(
        &input,
        lc_fixtures::package(&[lc_fixtures::Item::stored("Index/Document.iwa", &data)]).unwrap(),
    )
    .unwrap();
    let ops = write_ops(&temp, json!([{"op":"Move","id":101,"dx":1.,"dy":2.}]));
    let output = temp.0.join("saved.numbers");
    let refused = edit(&input, &output, &ops);
    assert_code(&refused, 5);
    let value: Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert_eq!(value["코드"], "merge-archive");
    assert_code(&edit(&fixture("legacy-xml.numbers"), &output, &ops), 4);
    assert_code(&edit(&fixture("corrupt-archive.numbers"), &output, &ops), 4);
    assert!(!output.exists());
}

#[test]
fn set_text_shortcut_collapses_runs_only_when_explicit() {
    let temp = Temp::new();
    let source = fixture("text.numbers");
    let output = temp.0.join("saved.numbers");
    let result = command()
        .arg("edit")
        .arg(&source)
        .arg("-o")
        .arg(&output)
        .args([
            "--set-text",
            "102",
            "한국어 😀\n둘째 줄",
            "--collapse-runs",
            "--json",
        ])
        .output()
        .unwrap();
    assert_code(&result, 0);
    let ops = write_ops(
        &temp,
        json!([{"op":"SetText","id":102,"text":"한국어 😀\n둘째 줄","collapse_runs":true}]),
    );
    let verified = command()
        .arg("verify")
        .arg(&source)
        .arg(&output)
        .arg("--expect")
        .arg(&ops)
        .arg("--json")
        .output()
        .unwrap();
    assert_code(&verified, 0);
}
