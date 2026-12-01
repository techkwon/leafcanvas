#![allow(clippy::expect_used)]
// Minimal reader for this fixed field-table subset. Phase 3 owns general schema generation.
use std::{env, fs, path::PathBuf};
fn main() {
    let table = "../../spec/fields/container.toml";
    println!("cargo:rerun-if-changed={table}");
    println!("cargo:rerun-if-changed=../../docs/format/evidence/E-0001.md");
    let text = fs::read_to_string(table).expect("container field table");
    let mut generated = String::new();
    for field in text.split("[[field]]").skip(1) {
        let value = |key: &str| {
            field
                .lines()
                .filter_map(|l| l.split_once('='))
                .find(|(k, _)| k.trim() == key)
                .map(|(_, v)| v.trim())
                .expect("field key")
        };
        let name = value("name").trim_matches('"');
        assert!(name.chars().all(|c| c.is_ascii_uppercase() || c == '_'));
        let number: u64 = value("number").parse().expect("field number");
        assert!((1..=0x1fff_ffff).contains(&number));
        let evidence = value("evidence");
        assert!(matches!(evidence, "[\"E-0001\"]" | "[\"E-0002\"]"));
        let evidence_name = evidence.trim_matches(['[', ']', '"']);
        let evidence_path = format!("../../docs/format/evidence/{evidence_name}.md");
        println!("cargo:rerun-if-changed={evidence_path}");
        assert!(fs::metadata(evidence_path).is_ok());
        assert!(fs::metadata("../../docs/format/evidence/E-0001.md").is_ok());
        generated.push_str(&format!("const {name}: u64 = {number};\n"));
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    fs::write(out.join("framing_fields.rs"), generated).expect("write framing fields");
}
