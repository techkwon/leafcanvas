#![allow(clippy::unwrap_used)]
use std::{
    fs,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

fn primary_keynote(unknown: bool) -> Vec<u8> {
    use lc_fixtures::{Item, archive, package, table};
    let mut raw = lc_fixtures::other_kinds::streams().unwrap();
    let mut root = Vec::new();
    table::reference(2, 12, &mut root);
    let mut order = Vec::new();
    table::reference(2, 13, &mut order);
    let mut deck = Vec::new();
    table::b(3, &order, &mut deck);
    let mut list = Vec::new();
    for id in [40, 30] {
        table::reference(2, id, &mut list);
    }
    if unknown {
        table::reference(2, 60, &mut list);
    }
    let mut slide = Vec::new();
    table::reference(7, 102, &mut slide);
    let mut detached = Vec::new();
    table::reference(7, 104, &mut detached);
    for (id, kind, body) in [
        (11, 1, root),
        (12, 2, deck),
        (13, 4, list),
        (30, 5, slide),
        (40, 5, Vec::new()),
        (50, 5, detached),
    ] {
        raw.extend(archive(id, kind, &body).unwrap());
    }
    if unknown {
        let mut slide = Vec::new();
        table::reference(7, 777, &mut slide);
        raw.extend(archive(60, 5, &slide).unwrap());
        raw.extend(archive(777, 910_004, &[]).unwrap());
    }
    let chunks = lc_container::iwa::encode_chunks(&raw).unwrap();
    let png = lc_fixtures::media::png();
    package(&[
        Item::stored("Index/Document.iwa", &chunks),
        Item::stored("Data/authored.png", &png),
        Item::stored("QuickLook/Preview.png", &png),
    ])
    .unwrap()
}

fn invoke_export(
    input: &std::path::Path,
    output: &std::path::Path,
    sheet: &str,
    primary: bool,
) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_leafcanvas"));
    command
        .env_remove("LEAFCANVAS_SAMPLES")
        .arg("export")
        .arg(input)
        .args(["--sheet", sheet, "--format", "svg", "-o"])
        .arg(output);
    if primary {
        command.arg("--primary-slides");
    }
    command.output().unwrap()
}
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "lc-export-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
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
#[test]
fn export_preserves_existing_outputs_and_protects_sample_roots() {
    let t = Temp::new();
    let input = t.0.join("synthetic.numbers");
    fs::write(&input, lc_fixtures::model::build().unwrap()).unwrap();
    let invoke = |mode: &str, out: &std::path::Path, protected: bool| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_leafcanvas"));
        c.arg("export")
            .arg(&input)
            .args(["--sheet", "all", "--format", "svg", "--media", mode, "-o"])
            .arg(out);
        if protected {
            c.env("LEAFCANVAS_SAMPLES", &t.0);
        } else {
            c.env_remove("LEAFCANVAS_SAMPLES");
        }
        c.output().unwrap()
    };
    let out = t.0.join("out");
    assert!(invoke("none", &out, false).status.success());
    let first = fs::read(out.join("sheet-0001.svg")).unwrap();
    assert_eq!(invoke("none", &out, false).status.code(), Some(4));
    assert_eq!(fs::read(out.join("sheet-0001.svg")).unwrap(), first);
    for mode in ["link", "embed"] {
        assert_eq!(invoke(mode, &t.0.join(mode), true).status.code(), Some(2));
    }
    let bypass = t.0.join("missing/../protected");
    assert_eq!(invoke("none", &bypass, true).status.code(), Some(2));
    assert!(!t.0.join("protected").exists());
    assert!(!t.0.join("missing").exists());
    let svg = String::from_utf8(first).unwrap();
    assert!(!svg.contains("LC-MODEL-PRIVATE-MARKER"));
    assert_eq!(svg.matches("data-lc-id=\"101\"").count(), 1);
}

#[test]
fn primary_export_preserves_list_order_empty_slides_and_approximate_metadata() {
    let temp = Temp::new();
    let input = temp.0.join("authored.KEY");
    let bytes = primary_keynote(false);
    fs::write(&input, &bytes).unwrap();
    let output = temp.0.join("primary");
    let result = invoke_export(&input, &output, "all", true);
    assert!(result.status.success(), "{:?}", result.stderr);
    assert_eq!(fs::read_dir(&output).unwrap().count(), 2);
    let source = lc_container::FileSource::open(&input).unwrap();
    let package = lc_container::Package::open(&source).unwrap();
    let document = lc_model::document::load_with_path(&source, &package, &input)
        .unwrap()
        .unwrap();
    let deck = document
        .verified_layout
        .as_ref()
        .and_then(|layout| match layout {
            lc_model::layout::VerifiedLayout::Presentation(deck) => Some(deck),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        deck.slides.iter().map(|slide| slide.id).collect::<Vec<_>>(),
        [40, 30]
    );
    for (index, slide) in deck.slides.iter().enumerate() {
        let svg = fs::read_to_string(output.join(format!("sheet-{:04}.svg", index + 1))).unwrap();
        assert_eq!(svg, lc_render::render(&document, slide).unwrap().xml);
        assert!(svg.contains("<metadata>추정 보기</metadata>"));
        assert!(!svg.contains("data-lc-preview"));
        assert!(!svg.contains("data-lc-id=\"104\""));
    }
    let first = fs::read(output.join("sheet-0001.svg")).unwrap();
    assert_eq!(
        invoke_export(&input, &output, "all", true).status.code(),
        Some(4)
    );
    assert_eq!(fs::read(output.join("sheet-0001.svg")).unwrap(), first);
    let second = temp.0.join("only-second");
    assert!(invoke_export(&input, &second, "2", true).status.success());
    assert!(!second.join("sheet-0001.svg").exists());
    assert!(
        fs::read_to_string(second.join("sheet-0002.svg"))
            .unwrap()
            .contains("data-lc-id=\"102\"")
    );
    let invalid = temp.0.join("invalid");
    assert_eq!(
        invoke_export(&input, &invalid, "3", true).status.code(),
        Some(2)
    );
    assert!(!invalid.exists());
    let default = temp.0.join("default");
    assert!(invoke_export(&input, &default, "1", false).status.success());
    assert!(
        fs::read_to_string(default.join("sheet-0001.svg"))
            .unwrap()
            .contains("data-lc-preview")
    );
    assert_eq!(fs::read(input).unwrap(), bytes);
}

#[test]
fn primary_export_shows_unresolved_references_instead_of_blank_success() {
    let temp = Temp::new();
    let input = temp.0.join("unknown.key");
    let bytes = primary_keynote(true);
    fs::write(&input, &bytes).unwrap();
    let output = temp.0.join("unknown-primary");
    let result = invoke_export(&input, &output, "3", true);
    assert!(result.status.success(), "{:?}", result.stderr);
    let svg = fs::read_to_string(output.join("sheet-0003.svg")).unwrap();
    assert!(svg.contains("<metadata>추정 보기</metadata>"));
    assert!(svg.contains("data-lc-id=\"777\""));
    assert!(svg.contains("data-lc-unresolved-count=\"1\""));
    assert!(svg.contains("<text "));
    assert!(svg.contains("미해석 객체 1개 · 위치와 크기 미확인"));
    assert!(svg.contains("테마와 원본 화면의 일치는 확인 대기입니다."));
    assert_eq!(fs::read(input).unwrap(), bytes);
}

#[test]
fn primary_export_refuses_other_kinds_and_unverified_presentations_before_writing() {
    let temp = Temp::new();
    for (name, bytes) in [
        ("spreadsheet.numbers", lc_fixtures::model::build().unwrap()),
        ("fallback.key", lc_fixtures::other_kinds::build().unwrap()),
        ("wrong-kind.pages", primary_keynote(false)),
    ] {
        let input = temp.0.join(name);
        fs::write(&input, &bytes).unwrap();
        let output = temp.0.join(format!("{name}-output"));
        assert_eq!(
            invoke_export(&input, &output, "all", true).status.code(),
            Some(3)
        );
        assert!(!output.exists());
        assert_eq!(fs::read(input).unwrap(), bytes);
    }
}
