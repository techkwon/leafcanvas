#![allow(clippy::unwrap_used)]
#[path = "../generator.rs"]
mod generator;
use std::{
    fs,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "lc-schema-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(p.join("spec/fields")).unwrap();
        fs::create_dir_all(p.join("docs/format/evidence")).unwrap();
        let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        for f in [
            "package", "document", "drawable", "shape", "image", "text", "table",
        ] {
            fs::copy(
                repo.join(format!("spec/fields/{f}.toml")),
                p.join(format!("spec/fields/{f}.toml")),
            )
            .unwrap();
        }
        fs::copy(repo.join("spec/fonts.toml"), p.join("spec/fonts.toml")).unwrap();
        fs::copy(
            repo.join("docs/format/evidence/E-0003.md"),
            p.join("docs/format/evidence/E-0003.md"),
        )
        .unwrap();
        fs::copy(
            repo.join("docs/format/evidence/E-0004.md"),
            p.join("docs/format/evidence/E-0004.md"),
        )
        .unwrap();
        for id in [
            "E-0005", "E-0006", "E-0007", "E-0008", "E-0009", "E-0010", "E-0011", "E-0017",
            "E-0018", "E-0019", "E-0020",
        ] {
            fs::copy(
                repo.join(format!("docs/format/evidence/{id}.md")),
                p.join(format!("docs/format/evidence/{id}.md")),
            )
            .unwrap();
        }
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn missing_evidence_fails_actual_build() {
    let t = Temp::new();
    let table = t.0.join("spec/fields/document.toml");
    let source = fs::read_to_string(&table).unwrap();
    fs::write(
        table,
        source.replacen(r#"evidence = ["E-0003"]"#, "evidence = []", 1),
    )
    .unwrap();
    assert!(generator::generate(&t.0).unwrap_err().contains("근거 누락"));
    let dir = t.0.join("crates/lc-schema");
    fs::create_dir_all(dir.join("src")).unwrap();
    let original = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for file in ["build.rs", "generator.rs"] {
        fs::copy(original.join(file), dir.join(file)).unwrap();
    }
    fs::write(dir.join("src/lib.rs"), "").unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        r#"[package]
name="lc-schema-negative"
version="0.0.0"
edition="2024"
[workspace]
[build-dependencies]
toml="0.9"
"#,
    )
    .unwrap();
    let result = Command::new(env!("CARGO"))
        .args(["check", "--offline", "--manifest-path"])
        .arg(dir.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(original.join("../../target/schema-negative"))
        .env("CARGO_BUILD_JOBS", "4")
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("필드 근거 누락"),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
#[test]
fn invalid_tables_and_missing_records_are_rejected() {
    for (before, after) in [
        (r#"evidence = ["E-0003"]"#, r#"evidence = ["E-9999"]"#),
        ("number = 1", "number = 0"),
        (r#"wire = "varint""#, r#"wire = "len""#),
        (r#"name = "reference""#, r#"name = "../reference""#),
    ] {
        let t = Temp::new();
        let p = t.0.join("spec/fields/package.toml");
        let text = fs::read_to_string(&p).unwrap();
        assert!(text.contains(before));
        fs::write(p, text.replacen(before, after, 1)).unwrap();
        assert!(generator::generate(&t.0).is_err());
    }
}
#[test]
fn accessors_reject_wrong_wire_and_duplicate_singletons() {
    let m = lc_wire::decode(&[8, 1, 8, 2]).unwrap();
    assert!(lc_schema::reference::id(&m).is_err());
    let m = lc_wire::decode(&[10, 0]).unwrap();
    assert!(lc_schema::reference::id(&m).is_err());
    let m = lc_wire::decode(&[8, 7]).unwrap();
    assert_eq!(
        lc_schema::reference::id(&m).unwrap(),
        [lc_wire::Value::Varint(7)]
    );
}

#[test]
fn complete_tables_generate_and_image_evidence_is_required() {
    let t = Temp::new();
    let generated = generator::generate(&t.0).unwrap();
    assert!(generated.contains("pub mod image_source"));
    let p = t.0.join("spec/fields/image.toml");
    let source = fs::read_to_string(&p).unwrap();
    fs::write(
        p,
        source.replacen(r#"evidence = ["E-0006"]"#, "evidence = []", 1),
    )
    .unwrap();
    assert!(generator::generate(&t.0).unwrap_err().contains("근거 누락"));
}

#[test]
fn text_evidence_and_font_configuration_are_validated() {
    let t = Temp::new();
    assert!(
        generator::generate(&t.0)
            .unwrap()
            .contains("pub mod text_storage")
    );
    let p = t.0.join("spec/fields/text.toml");
    let original = fs::read_to_string(&p).unwrap();
    fs::write(
        &p,
        original.replacen(r#"evidence = ["E-0007"]"#, "evidence = []", 1),
    )
    .unwrap();
    assert!(generator::generate(&t.0).unwrap_err().contains("근거 누락"));
    fs::write(&p, original).unwrap();
    fs::write(
        t.0.join("spec/fonts.toml"),
        "default = ['bad;url(https://example.invalid)']\nfont=[]",
    )
    .unwrap();
    assert!(generator::generate(&t.0).is_err());
}

#[test]
fn table_constants_and_evidence_are_validated() {
    let t = Temp::new();
    let p = t.0.join("spec/fields/table.toml");
    assert!(
        generator::generate(&t.0)
            .unwrap()
            .contains("pub mod table_constants")
    );
    let original = fs::read_to_string(&p).unwrap();
    for (before, after) in [
        (r#"name = "cell_version""#, r#"name = "../invalid""#),
        ("value = 5", "value = -1"),
        (r#"evidence = ["E-0008"]"#, "evidence = []"),
    ] {
        fs::write(&p, original.replacen(before, after, 1)).unwrap();
        assert!(generator::generate(&t.0).is_err());
    }
}

#[test]
fn view_fields_require_evidence() {
    let t = Temp::new();
    let path = t.0.join("spec/fields/document.toml");
    let original = fs::read_to_string(&path).unwrap();
    let generated = generator::generate(&t.0).unwrap();
    assert!(generated.contains("pub mod view_word_flow"));
    assert!(generated.contains("pub mod view_slide_list"));
    fs::write(
        &path,
        original.replace("evidence = [\"E-0017\"]", "evidence = []"),
    )
    .unwrap();
    assert!(generator::generate(&t.0).unwrap_err().contains("근거 누락"));
}
