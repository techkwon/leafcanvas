#![allow(clippy::unwrap_used)]
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

struct Temporary(PathBuf);
impl Temporary {
    fn new() -> Self {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("lc-other-cli-{}-{stamp}", std::process::id()));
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
fn command(name: &str, path: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_leafcanvas"));
    command.arg(name).arg(path).env_remove("LEAFCANVAS_SAMPLES");
    command
}
fn success(output: Output) -> Output {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}
fn value(output: Output) -> serde_json::Value {
    serde_json::from_slice(&success(output).stdout).unwrap()
}

#[test]
fn estimated_packages_have_ordered_canvases_preview_goldens_and_l0() {
    let temp = Temporary::new();
    for (extension, kind) in [("pages", "WordProcessing"), ("key", "Presentation")] {
        let input = root().join(format!("fixtures/synthetic/estimated.{extension}"));
        let source = lc_container::FileSource::open(&input).unwrap();
        let package = lc_container::Package::open(&source).unwrap();
        let document = lc_model::document::load_with_path(&source, &package, &input)
            .unwrap()
            .unwrap();
        assert!(document.estimated_view);
        assert_eq!(document.sheets.len(), 3);
        assert_eq!(document.sheets[1].id, 20);
        assert_eq!(document.sheets[1].drawables, [200, 102]);
        assert_eq!(document.sheets[2].id, 10);
        assert_eq!(document.sheets[2].drawables, [103, 104]);
        assert_eq!(document.drawables[&200].children, [101]);
        assert!(document.drawables.values().all(|d| !d.editable));
        assert!(document.texts[&501].text.contains("추정 보기"));
        let info_output = success(
            command("info", &input)
                .args(["--json", "--redact"])
                .output()
                .unwrap(),
        );
        let info = serde_json::from_slice::<serde_json::Value>(&info_output.stdout).unwrap();
        assert_eq!(info["문서종류"], kind);
        assert_eq!(info["추정 보기"], true);
        assert!(info.get("본문 연결 확인").is_none());
        assert!(info.get("확인된 주 슬라이드 참조 수").is_none());
        assert_eq!(info["미리보기"]["종류"], "PNG");
        assert_eq!(info["미리보기"]["크기"], serde_json::json!([1., 1.]));
        for marker in [
            lc_fixtures::other_kinds::PRIVATE_MARKER,
            "authored.png",
            "QuickLook/",
            "자체 작성한",
        ] {
            assert!(!String::from_utf8_lossy(&info_output.stdout).contains(marker));
        }
        let human = success(command("info", &input).arg("--redact").output().unwrap());
        assert!(String::from_utf8_lossy(&human.stdout).contains("추정 보기"));

        let saved = temp.0.join(format!("unchanged.{extension}"));
        lc_container::SavePlan::unchanged(fs::metadata(&input).unwrap().len())
            .write_atomic(&source, &saved)
            .unwrap();
        assert_eq!(fs::read(&input).unwrap(), fs::read(&saved).unwrap());
        let report = value(
            command("verify", &input)
                .arg(&saved)
                .arg("--json")
                .output()
                .unwrap(),
        );
        assert_eq!(report["L0"], true);
        assert_eq!(report["L1"], true);
        assert_eq!(report["변경항목수"], 0);

        let output_dir = temp.0.join(extension);
        success(
            command("export", &input)
                .args(["--sheet", "all", "--format", "svg", "--media", "none", "-o"])
                .arg(&output_dir)
                .output()
                .unwrap(),
        );
        assert_eq!(fs::read_dir(&output_dir).unwrap().count(), 3);
        for sheet in 1..=3 {
            let actual =
                fs::read_to_string(output_dir.join(format!("sheet-{sheet:04}.svg"))).unwrap();
            let expected = fs::read_to_string(
                root().join(format!("fixtures/golden/estimated-{sheet:04}.svg")),
            )
            .unwrap();
            assert_eq!(actual, expected);
            let parsed = lc_legacy::TokenIndex::parse(actual.as_bytes().to_vec()).unwrap();
            assert_eq!(parsed.elements[parsed.root].name, "svg");
            assert!(actual.contains("<metadata>추정 보기</metadata>"));
            if sheet == 1 {
                assert!(actual.contains("data-lc-preview=\"true\""));
            }
            if sheet == 2 {
                assert_eq!(actual.matches("data-lc-id=\"101\"").count(), 1);
                assert!(
                    actual.find("data-lc-id=\"200\"").unwrap()
                        < actual.find("data-lc-id=\"102\"").unwrap()
                );
                assert!(actual.contains("자체 작성한 추정 보기 😀"));
            }
        }
        for mode in ["embed", "link"] {
            let media_out = temp.0.join(format!("{extension}-{mode}"));
            success(
                command("export", &input)
                    .args(["--sheet", "all", "--format", "svg", "--media", mode, "-o"])
                    .arg(&media_out)
                    .output()
                    .unwrap(),
            );
            let preview = fs::read_to_string(media_out.join("sheet-0001.svg")).unwrap();
            assert!(!preview.contains("lcmedia:"));
            assert!(preview.contains(if mode == "embed" {
                "href=\"data:image/png;base64,"
            } else {
                "href=\"media/entry-00000002.png\""
            }));
        }
    }
}

const ORIGINAL_TEXT: &str = "처음 글";
const REPLACEMENT_TEXT: &str = "수정 말";

fn authored_text_package(extension: &str, shared_storage: bool) -> Vec<u8> {
    use lc_fixtures::{
        Item, archive, package,
        table::{b, reference},
    };

    let mut storage = Vec::new();
    b(3, "처음".as_bytes(), &mut storage);
    b(
        8,
        &lc_fixtures::text::table(&[(0, Some(602)), (2, Some(603))]),
        &mut storage,
    );
    b(3, " 글".as_bytes(), &mut storage);
    let mut raw = Vec::new();
    let shapes_and_styles = lc_fixtures::text::streams().unwrap();
    let archives = lc_container::iwa::decode_archives(&shapes_and_styles).unwrap();
    for entry in &archives {
        if matches!(entry.identifier, Some(602 | 603)) {
            raw.extend(entry.encode());
        }
    }
    if extension == "pages" {
        let mut word_root = Vec::new();
        for (field, id) in [(3, 2), (4, 3), (20, 4)] {
            reference(field, id, &mut word_root);
        }
        let mut flow = Vec::new();
        reference(1, 3, &mut flow);
        for (id, kind, bytes) in [
            (1, 10000, word_root),
            (2, 10010, Vec::new()),
            (3, 2001, storage),
            (4, 10015, flow),
        ] {
            raw.extend(archive(id, kind, &bytes).unwrap());
        }
        if shared_storage {
            let mut extra_owner = Vec::new();
            reference(2, 3, &mut extra_owner);
            raw.extend(archive(102, 2011, &extra_owner).unwrap());
        }
    } else {
        assert_eq!(extension, "key");
        let mut presentation_root = Vec::new();
        reference(2, 12, &mut presentation_root);
        let mut order = Vec::new();
        reference(2, 13, &mut order);
        let mut deck = Vec::new();
        b(3, &order, &mut deck);
        let mut list = Vec::new();
        reference(2, 14, &mut list);
        reference(2, 15, &mut list);
        let mut slide = Vec::new();
        reference(7, 101, &mut slide);
        for (id, kind, bytes) in [
            (11, 1, presentation_root),
            (12, 2, deck),
            (13, 4, list),
            (14, 5, slide),
            (15, 5, Vec::new()),
            (501, 2001, storage),
        ] {
            raw.extend(archive(id, kind, &bytes).unwrap());
        }
        let shape = archives
            .iter()
            .find(|entry| entry.identifier == Some(101))
            .unwrap();
        raw.extend(shape.encode());
        if shared_storage {
            raw.extend(archive(102, shape.messages[0].type_id, shape.payloads[0]).unwrap());
        }
    }
    let chunks = lc_container::iwa::encode_chunks(&raw).unwrap();
    package(&[Item::stored("Index/Document.iwa", &chunks)]).unwrap()
}

fn load_text_package(path: &Path) -> lc_model::Document {
    let source = lc_container::FileSource::open(path).unwrap();
    let package = lc_container::Package::open(&source).unwrap();
    lc_model::document::load_with_path(&source, &package, path)
        .unwrap()
        .unwrap()
}

#[test]
fn info_distinguishes_supported_layout_links_from_estimated_canvases() {
    let temp = Temporary::new();
    for extension in ["pages", "key"] {
        let path = temp.0.join(format!("layout.{extension}"));
        fs::write(&path, authored_text_package(extension, false)).unwrap();
        let info = value(command("info", &path).arg("--json").output().unwrap());
        assert_eq!(info["추정 보기"], true);
        if extension == "pages" {
            assert_eq!(info["본문 연결 확인"], true);
        } else {
            assert_eq!(info["확인된 주 슬라이드 참조 수"], 2);
        }
    }
}

#[test]
fn experimental_text_saves_a_separate_copy_with_verified_text() {
    let temp = Temporary::new();
    for (extension, owner, storage) in [("pages", 1, 3), ("key", 101, 501)] {
        let input = temp.0.join(format!("original.{extension}"));
        let saved = temp.0.join(format!("copy.{extension}"));
        let original = authored_text_package(extension, false);
        fs::write(&input, &original).unwrap();
        let before = load_text_package(&input);
        assert!(before.verified_layout.is_some());
        assert_eq!(before.text_owners[&owner], storage);
        assert_eq!(before.texts[&storage].text, ORIGINAL_TEXT);
        assert_eq!(
            before.texts[&storage].editability,
            lc_model::text::Editability::Collapsible
        );
        let owner_arg = owner.to_string();
        let normal = command("edit", &input)
            .args(["--set-text", &owner_arg, REPLACEMENT_TEXT, "-o"])
            .arg(&saved)
            .arg("--json")
            .output()
            .unwrap();
        assert_eq!(normal.status.code(), Some(5));
        let refusal: serde_json::Value = serde_json::from_slice(&normal.stdout).unwrap();
        assert_eq!(refusal["코드"], "kind-read-only");
        assert!(!saved.exists());

        success(
            command("edit", &input)
                .args([
                    "--experimental-text",
                    "--set-text",
                    &owner_arg,
                    REPLACEMENT_TEXT,
                    "-o",
                ])
                .arg(&saved)
                .arg("--json")
                .output()
                .unwrap(),
        );
        assert_eq!(fs::read(&input).unwrap(), original);
        assert_ne!(fs::read(&saved).unwrap(), original);

        let ops = temp.0.join(format!("expected-{extension}.json"));
        fs::write(
            &ops,
            serde_json::json!([{"op":"SetText","id":owner,"text":REPLACEMENT_TEXT}]).to_string(),
        )
        .unwrap();
        let report = value(
            command("verify", &input)
                .arg(&saved)
                .args(["--experimental-text", "--expect"])
                .arg(&ops)
                .arg("--json")
                .output()
                .unwrap(),
        );
        assert_eq!(report["L0"], false);
        for level in ["L1", "L2", "L3"] {
            assert_eq!(report[level], true, "{extension} {level}");
        }
        assert_eq!(report["변경항목수"], 1);

        let reopened = load_text_package(&saved);
        assert!(reopened.estimated_view);
        assert_eq!(reopened.verified_layout, before.verified_layout);
        assert_eq!(reopened.texts[&storage].text, REPLACEMENT_TEXT);
        assert_eq!(
            reopened.texts[&storage].attributes,
            before.texts[&storage].attributes
        );
        assert_eq!(
            reopened.texts[&storage].paragraphs,
            before.texts[&storage].paragraphs
        );
    }
}

#[test]
fn pages_reference_tables_allow_only_one_verified_body_character() {
    use lc_fixtures::{Item, archive, package, table::b, table::reference, text::table};

    let path = Path::new("authored.pages");
    let make = |tables: &[(u32, Vec<u8>)], targets: &[(u64, u64)]| {
        let mut root = Vec::new();
        for (field, id) in [(3, 2), (4, 3), (20, 4)] {
            reference(field, id, &mut root);
        }
        let mut flow = Vec::new();
        reference(1, 3, &mut flow);
        let mut storage = Vec::new();
        b(3, "가나다".as_bytes(), &mut storage);
        for (field, value) in tables {
            b(*field, value, &mut storage);
        }
        let mut raw = Vec::new();
        for (id, kind, data) in [
            (1, 10000, root),
            (2, 10010, Vec::new()),
            (3, 2001, storage),
            (4, 10015, flow.clone()),
        ] {
            raw.extend(archive(id, kind, &data).unwrap());
        }
        for &(id, kind) in targets {
            let payload = if kind == 10015 {
                flow.as_slice()
            } else {
                &[8, 1]
            };
            raw.extend(archive(id, kind, payload).unwrap());
        }
        let chunks = lc_container::iwa::encode_chunks(&raw).unwrap();
        package(&[Item::stored("Index/Document.iwa", &chunks)]).unwrap()
    };
    let first = (12, table(&[(0, Some(18))]));
    let second = (17, table(&[(0, Some(19))]));
    let targets = [(18, 2024), (19, 10011)];
    let original = make(&[first.clone(), second.clone()], &targets);
    let package = lc_container::Package::open(&original).unwrap();
    let entries = lc_edit::read_entries(&package, &original).unwrap();
    let graph = lc_edit::graph(&entries).unwrap();
    let doc = lc_model::Document::from_graph(&graph).unwrap();
    assert_eq!(
        doc.texts[&3].editability,
        lc_model::text::Editability::LockedContent
    );
    assert!(lc_edit::layout_text_eligible(&graph, &doc, 1));

    let change = |text: &str| lc_edit::EditOp::SetText {
        id: 1,
        text: text.into(),
        collapse_runs: false,
    };
    let ops = [change("라나다")];
    let plan = lc_edit::plan_layout_text(&original, &package, &ops, path).unwrap();
    let mut saved = Vec::new();
    plan.save.write(&original, &mut saved).unwrap();
    let saved_package = lc_container::Package::open(&saved).unwrap();
    let levels = lc_edit::verify::verify_layout_text(
        &original,
        &package,
        &saved,
        &saved_package,
        &ops,
        path,
    )
    .unwrap();
    assert!(levels.l1 && levels.l2 == Some(true) && levels.l3 == Some(true));
    assert_eq!(levels.changed_entries, 1);

    for (ops, code) in [
        (vec![change("라마다")], "word-body-single-change"),
        (
            vec![change("라나다"), change("라마다")],
            "word-body-single-change",
        ),
        (vec![change("A나다")], "text-shape"),
        (vec![change("\u{fffc}나다")], "locked-content"),
    ] {
        assert_eq!(
            lc_edit::plan_layout_text(&original, &package, &ops, path)
                .unwrap_err()
                .code(),
            code
        );
    }

    for bytes in [
        make(std::slice::from_ref(&first), &targets),
        make(
            &[first.clone(), second.clone()],
            &[(18, 10011), (19, 10011)],
        ),
        make(
            &[first.clone(), second.clone()],
            &[(18, 2024), (18, 2024), (19, 10011)],
        ),
        make(
            &[first.clone(), second.clone()],
            &[(18, 2024), (19, 10011), (20, 10015)],
        ),
        make(&[(12, table(&[(1, Some(18))])), second.clone()], &targets),
        make(
            &[(12, table(&[(0, Some(18)), (1, Some(18))])), second.clone()],
            &targets,
        ),
        make(&[first.clone(), second.clone(), (31, vec![8, 1])], &targets),
        make(&[first, second, (9, table(&[(0, Some(18))]))], &targets),
    ] {
        let package = lc_container::Package::open(&bytes).unwrap();
        assert_eq!(
            lc_edit::plan_layout_text(&bytes, &package, &[change("라나다")], path)
                .unwrap_err()
                .code(),
            "locked-content"
        );
    }
}

#[test]
fn experimental_text_refuses_unsupported_operations_without_writing() {
    let temp = Temporary::new();
    for (extension, owner, storage) in [("pages", 1, 3), ("key", 101, 501)] {
        let input = temp.0.join(format!("original.{extension}"));
        let out = temp.0.join(format!("refused.{extension}"));
        let original = authored_text_package(extension, false);
        fs::write(&input, &original).unwrap();
        let owner_arg = owner.to_string();
        let storage_arg = storage.to_string();

        for args in [
            vec!["--set-text", &owner_arg, "길이가 다른 문구"],
            vec!["--set-text", &owner_arg, "abcd"],
            vec!["--set-text", &storage_arg, REPLACEMENT_TEXT],
            vec!["--set-text", "999", REPLACEMENT_TEXT],
            vec!["--move", &owner_arg, "1", "1"],
        ] {
            let result = command("edit", &input)
                .args(["--experimental-text", "--json"])
                .args(&args)
                .arg("-o")
                .arg(&out)
                .output()
                .unwrap();
            assert!(!result.status.success(), "{extension}: {args:?}");
            assert!(!out.exists());
            assert_eq!(fs::read(&input).unwrap(), original);
        }
        let structural = temp.0.join("delete.json");
        fs::write(
            &structural,
            serde_json::json!([{"op":"Delete","id":owner}]).to_string(),
        )
        .unwrap();
        let result = command("edit", &input)
            .args(["--experimental-text", "--json", "--ops"])
            .arg(&structural)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(!result.status.success(), "{extension}: structural edit");
        assert!(!out.exists());
        assert_eq!(fs::read(&input).unwrap(), original);

        let result = command("edit", &input)
            .args([
                "--experimental-text",
                "--in-place",
                "--set-text",
                &owner_arg,
                REPLACEMENT_TEXT,
                "--json",
            ])
            .output()
            .unwrap();
        assert!(!result.status.success(), "{extension}: in-place edit");
        assert_eq!(fs::read(&input).unwrap(), original);

        let shared = authored_text_package(extension, true);
        fs::write(&input, &shared).unwrap();
        let aliased = load_text_package(&input);
        assert!(aliased.verified_layout.is_some());
        assert_eq!(aliased.text_owners[&102], storage);
        let result = command("edit", &input)
            .args([
                "--experimental-text",
                "--set-text",
                &owner_arg,
                REPLACEMENT_TEXT,
                "-o",
            ])
            .arg(&out)
            .arg("--json")
            .output()
            .unwrap();
        assert!(!result.status.success(), "{extension}: shared storage");
        assert!(!out.exists());
        assert_eq!(fs::read(&input).unwrap(), shared);
    }
}

#[test]
fn experimental_move_saves_and_verifies_only_a_primary_keynote_object() {
    let temp = Temporary::new();
    let input = temp.0.join("original.key");
    let saved = temp.0.join("moved.key");
    let original = authored_text_package("key", true);
    fs::write(&input, &original).unwrap();
    let before = load_text_package(&input);
    let position = before.drawables[&101]
        .observation
        .geometry
        .unwrap()
        .position;
    let detached = command("edit", &input)
        .args(["--experimental-move", "--move", "102", "1", "2", "-o"])
        .arg(&saved)
        .output()
        .unwrap();
    assert!(!detached.status.success());
    assert!(!saved.exists());
    success(
        command("edit", &input)
            .args(["--experimental-move", "--move", "101", "1", "2", "-o"])
            .arg(&saved)
            .output()
            .unwrap(),
    );

    assert_eq!(fs::read(&input).unwrap(), original);
    let reopened = load_text_package(&saved);
    assert_eq!(reopened.verified_layout, before.verified_layout);
    assert_eq!(
        reopened.drawables[&101]
            .observation
            .geometry
            .unwrap()
            .position,
        [position[0] + 1., position[1] + 2.]
    );
    assert_eq!(
        reopened.drawables[&102].observation,
        before.drawables[&102].observation
    );
    assert_eq!(reopened.texts, before.texts);
    let expected = temp.0.join("move.json");
    fs::write(&expected, br#"[{"op":"Move","id":101,"dx":1,"dy":2}]"#).unwrap();
    let report = value(
        command("verify", &input)
            .arg(&saved)
            .args(["--experimental-move", "--expect"])
            .arg(&expected)
            .arg("--json")
            .output()
            .unwrap(),
    );
    assert_eq!(report["L0"], false);
    for level in ["L1", "L2", "L3"] {
        assert_eq!(report[level], true, "{level}");
    }
    fs::write(&expected, br#"[{"op":"Move","id":101,"dx":3,"dy":2}]"#).unwrap();
    let wrong = command("verify", &input)
        .arg(&saved)
        .args(["--experimental-move", "--expect"])
        .arg(&expected)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(wrong.status.code(), Some(5));
    let report: serde_json::Value = serde_json::from_slice(&wrong.stdout).unwrap();
    assert_eq!(report["L3"], false);
}

#[test]
fn other_kinds_refuse_edits_even_when_extension_or_root_looks_editable() {
    let temp = Temporary::new();
    let xml =
        b"<wp:document xmlns:wp=\"urn:authored\"><wp:body>PRIVATE_LEGACY</wp:body></wp:document>";
    let legacy_unknown =
        lc_fixtures::legacy::package_xml(xml, lc_fixtures::legacy::Encoding::Stored).unwrap();
    let text_stream = lc_fixtures::text::streams().unwrap();
    let archives = lc_container::iwa::decode_archives(&text_stream).unwrap();
    let mut false_root = lc_fixtures::archive(1, archives[0].messages[0].type_id, &[]).unwrap();
    for archive in archives.iter().skip(1) {
        false_root.extend(archive.encode());
    }
    let encoded = lc_container::iwa::encode_chunks(&false_root).unwrap();
    let false_spreadsheet =
        lc_fixtures::package(&[lc_fixtures::Item::stored("Index/Document.iwa", &encoded)]).unwrap();
    for (name, bytes) in [
        (
            "estimated.pages",
            lc_fixtures::other_kinds::build().unwrap(),
        ),
        ("estimated.key", lc_fixtures::other_kinds::build().unwrap()),
        (
            "unknown.numbers",
            lc_fixtures::other_kinds::build().unwrap(),
        ),
        ("known.PAGES", lc_fixtures::geometry::build().unwrap()),
        ("known.KEY", lc_fixtures::geometry::build().unwrap()),
        ("legacy.pages", lc_fixtures::legacy::build().unwrap()),
        ("legacy.key", legacy_unknown.clone()),
        ("legacy-unknown.numbers", legacy_unknown),
        ("empty-spreadsheet-root.numbers", false_spreadsheet),
    ] {
        let path = temp.0.join(name);
        let output_path = temp.0.join(format!("{name}.saved"));
        fs::write(&path, &bytes).unwrap();
        let output = command("edit", &path)
            .arg("-o")
            .arg(&output_path)
            .args(["--set-text", "102", "PRIVATE_EDIT_MARKER", "--json"])
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(5),
            "{name}: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        let info: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(info["코드"], "kind-read-only");
        assert!(!String::from_utf8_lossy(&output.stdout).contains("PRIVATE_"));
        assert!(!output_path.exists());
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

#[test]
fn protected_other_kind_paths_never_expose_content() {
    let temp = Temporary::new();
    let input = temp.0.join("authored.pages");
    fs::write(&input, lc_fixtures::other_kinds::build().unwrap()).unwrap();
    for name in ["info", "dump"] {
        let mut child = command(name, &input);
        if name == "info" {
            child.args(["--json", "--redact"]);
        }
        let output = success(child.env("LEAFCANVAS_SAMPLES", &temp.0).output().unwrap());
        for marker in [
            lc_fixtures::other_kinds::PRIVATE_MARKER,
            "자체 작성한",
            "authored.png",
            "QuickLook/",
        ] {
            assert!(!String::from_utf8_lossy(&output.stdout).contains(marker));
            assert!(!String::from_utf8_lossy(&output.stderr).contains(marker));
        }
    }
    for name in ["text", "dump"] {
        let mut child = command(name, &input);
        if name == "dump" {
            child.arg("--show-content");
        }
        let output = child.env("LEAFCANVAS_SAMPLES", &temp.0).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
    }
    for mode in ["embed", "link"] {
        let out = temp.0.join(mode);
        let output = command("export", &input)
            .args(["--sheet", "all", "--format", "svg", "--media", mode, "-o"])
            .arg(&out)
            .env("LEAFCANVAS_SAMPLES", &temp.0)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(!out.exists());
    }
}

#[test]
fn explicit_saved_preview_exports_only_the_outer_image() {
    use lc_fixtures::{Item, package};
    let temp = Temporary::new();
    let png = lc_fixtures::media::png();
    let nested = package(&[Item::stored("Index/Document.iwa", b"PRIVATE_INNER")]).unwrap();
    for (name, index, content) in [
        ("nested.key", "Index.zip", nested.as_slice()),
        ("legacy.pages", "index.xml", b"PRIVATE_XML".as_slice()),
        ("unknown.key", "unknown", b"PRIVATE_DATA"),
    ] {
        let input = temp.0.join(name);
        let source = package(&[
            Item::stored(index, content),
            Item::stored("QuickLook/Preview.png", &png),
        ])
        .unwrap();
        fs::write(&input, &source).unwrap();
        let out = temp.0.join(format!("{name}-out"));
        let args = ["--saved-preview", "--sheet", "1", "--format", "svg", "-o"];
        success(
            command("export", &input)
                .args(args)
                .arg(&out)
                .output()
                .unwrap(),
        );
        let svg = fs::read_to_string(out.join("sheet-0001.svg")).unwrap();
        assert!(svg.contains("저장된 미리보기 · 읽기 전용"));
        assert!(svg.contains("href=\"data:image/png;base64,iVBORw0KGgo"));
        assert!(!svg.contains("PRIVATE"));
        assert_eq!(fs::read_dir(&out).unwrap().count(), 1);
        assert!(
            !command("export", &input)
                .args(args)
                .arg(&out)
                .status()
                .unwrap()
                .success()
        );
        assert_eq!(fs::read(&input).unwrap(), source);
    }
}

#[test]
fn saved_preview_refusals_leave_no_artifacts() {
    use lc_fixtures::{Item, package};
    let temp = Temporary::new();
    let png = lc_fixtures::media::png();
    let valid = package(&[Item::stored("preview.png", &png)]).unwrap();
    let mut damaged = png.clone();
    // Spoofed image still has normal magic, dimensions, data and end markers.
    damaged[29] ^= 1;
    for (name, source, flags) in [
        (
            "absent.pages",
            package(&[Item::stored("unrelated.png", &png)]).unwrap(),
            vec![],
        ),
        (
            "truncated.key",
            package(&[Item::stored("preview.png", &png[..24])]).unwrap(),
            vec![],
        ),
        (
            "bad-crc.pages",
            package(&[Item::stored("preview.png", &damaged)]).unwrap(),
            vec![],
        ),
        (
            "duplicate.key",
            package(&[
                Item::stored("preview.png", &png),
                Item::stored("Preview.png", &png),
            ])
            .unwrap(),
            vec![],
        ),
        (
            "direct.pages",
            lc_fixtures::other_kinds::build().unwrap(),
            vec![],
        ),
        ("other.numbers", valid.clone(), vec![]),
        ("none.pages", valid.clone(), vec!["--media", "none"]),
        ("primary.key", valid.clone(), vec!["--primary-slides"]),
        ("protected.pages", valid, vec![]),
    ] {
        let input = temp.0.join(name);
        let out = temp.0.join(format!("{name}-out"));
        fs::write(&input, &source).unwrap();
        let mut cmd = command("export", &input);
        if name == "protected.pages" {
            cmd.env("LEAFCANVAS_SAMPLES", &temp.0);
        }
        let result = cmd
            .args(["--saved-preview", "--sheet", "all", "--format", "svg"])
            .args(flags)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(!result.status.success(), "{name}");
        assert!(!out.exists());
        assert_eq!(fs::read(input).unwrap(), source);
    }
}

#[test]
fn unsupported_package_variants_have_content_free_korean_errors() {
    let temp = Temporary::new();
    let xml = b"<wp:document xmlns:wp=\"urn:authored\">PRIVATE_VARIANT_MARKER</wp:document>";
    let gzip_package =
        lc_fixtures::legacy::package_xml(xml, lc_fixtures::legacy::Encoding::Gzip).unwrap();
    let package = lc_container::Package::open(&gzip_package).unwrap();
    let bare_gzip = package
        .find("index.xml")
        .unwrap()
        .read(&gzip_package)
        .unwrap();
    for (name, bytes, message) in [
        (
            "nested.key",
            lc_fixtures::package(&[lc_fixtures::Item::stored("Index.zip", &[])]).unwrap(),
            "Index.zip",
        ),
        (
            "legacy.pages",
            lc_fixtures::legacy::package_xml(xml, lc_fixtures::legacy::Encoding::Stored).unwrap(),
            "구형 XML 변형",
        ),
        ("bare.pages", bare_gzip, "gzip"),
    ] {
        let path = temp.0.join(name);
        fs::write(&path, bytes).unwrap();
        let output = command("info", &path)
            .args(["--json", "--redact"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(3), "{name}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(format!("{stdout}{stderr}").contains(message));
        assert!(!stdout.contains("PRIVATE_VARIANT"));
        assert!(!stderr.contains("PRIVATE_VARIANT"));
    }
}

#[test]
fn primary_image_resize_preserves_position_media_and_requires_unmasked_target() {
    use lc_fixtures::{Item, archive, package};
    let temp = Temporary::new();
    let input = temp.0.join("original.key");
    let output = temp.0.join("copy.key");
    let ops = temp.0.join("resize.json");
    fs::write(&ops, br#"[{"op":"Resize","id":101,"w":180,"h":120}]"#).unwrap();
    let presentation = authored_text_package("key", false);
    let package_index = lc_container::Package::open(&presentation).unwrap();
    let entries = lc_edit::read_entries(&package_index, &presentation).unwrap();
    let slide = lc_container::iwa::decode_archives(entries.values().next().unwrap()).unwrap();
    let media = lc_fixtures::media::streams().unwrap();
    let pictures = lc_container::iwa::decode_archives(&media).unwrap();
    for candidate in [100, 101] {
        let mut raw = Vec::new();
        for item in &slide {
            if item.identifier != Some(101) {
                raw.extend(item.encode());
            }
        }
        for item in &pictures {
            if item.identifier == Some(2) || candidate == 100 && item.identifier == Some(500) {
                raw.extend(item.encode());
            }
            if item.identifier == Some(candidate) {
                raw.extend(archive(101, item.messages[0].type_id, item.payloads[0]).unwrap());
            }
        }
        let chunks = lc_container::iwa::encode_chunks(&raw).unwrap();
        let assets = lc_fixtures::media::assets();
        let mut items = vec![Item::stored("Index/Document.iwa", &chunks)];
        items.extend(assets.iter().map(|(name, bytes)| Item::stored(name, bytes)));
        let original = package(&items).unwrap();
        fs::write(&input, &original).unwrap();
        let edit = command("edit", &input)
            .arg("--experimental-resize")
            .arg("--ops")
            .arg(&ops)
            .arg("-o")
            .arg(&output)
            .output()
            .unwrap();
        assert_eq!(fs::read(&input).unwrap(), original);
        if candidate == 100 {
            assert!(!edit.status.success());
            assert!(!output.exists());
            continue;
        }
        success(edit);
        let before = load_text_package(&input);
        let after = load_text_package(&output);
        let original_geometry = before.drawables[&101].observation.geometry.unwrap();
        let resized = after.drawables[&101].observation.geometry.unwrap();
        assert_eq!(original_geometry.position, resized.position);
        assert_eq!(resized.size, [180., 120.]);
        let result = value(
            command("verify", &input)
                .arg(&output)
                .arg("--experimental-resize")
                .arg("--expect")
                .arg(&ops)
                .arg("--json")
                .output()
                .unwrap(),
        );
        assert_eq!(result["L1"], true);
        assert_eq!(result["L2"], true);
        assert_eq!(result["L3"], true);
        let placed = temp.0.join("placed.key");
        let both = temp.0.join("placement.json");
        let movement = serde_json::json!({"op":"Move","id":101,"dx":1,"dy":2});
        let resize = serde_json::json!({"op":"Resize","id":101,"w":180,"h":120});
        for bad in [
            serde_json::json!([resize, movement]),
            serde_json::json!([movement,{"op":"Resize","id":102,"w":180,"h":120}]),
            serde_json::json!([{"op":"Move","id":101,"dx":0,"dy":0},resize]),
            serde_json::json!([movement,{"op":"Resize","id":101,"w":90,"h":60}]),
        ] {
            fs::write(&both, bad.to_string()).unwrap();
            assert!(
                !command("edit", &input)
                    .args(["--experimental-placement", "--ops"])
                    .arg(&both)
                    .arg("-o")
                    .arg(&placed)
                    .status()
                    .unwrap()
                    .success()
            );
            assert!(!placed.exists());
        }
        fs::write(&both, serde_json::json!([movement, resize]).to_string()).unwrap();
        let verify_pair = |target: &Path| {
            command("verify", &input)
                .arg(target)
                .args(["--experimental-placement", "--expect"])
                .arg(&both)
                .arg("--json")
                .output()
                .unwrap()
        };
        let partial = verify_pair(&output);
        assert_eq!(partial.status.code(), Some(5));
        let partial_report: serde_json::Value = serde_json::from_slice(&partial.stdout).unwrap();
        assert_ne!(partial_report["L3"], true);
        success(
            command("edit", &input)
                .args(["--experimental-placement", "--ops"])
                .arg(&both)
                .arg("-o")
                .arg(&placed)
                .output()
                .unwrap(),
        );
        let geometry = load_text_package(&placed).drawables[&101]
            .observation
            .geometry
            .unwrap();
        assert_eq!(geometry.size, resized.size);
        assert_eq!(
            geometry.position,
            [
                original_geometry.position[0] + 1.,
                original_geometry.position[1] + 2.
            ]
        );
        let report = value(verify_pair(&placed));
        let verified_bytes = fs::read(&placed).unwrap();
        assert!(
            !command("edit", &input)
                .args(["--experimental-placement", "--ops"])
                .arg(&both)
                .arg("-o")
                .arg(&placed)
                .output()
                .unwrap()
                .status
                .success()
        );
        assert_eq!(fs::read(&placed).unwrap(), verified_bytes);
        for level in ["L1", "L2", "L3"] {
            assert_eq!(report[level], true);
        }
        assert_eq!(fs::read(&input).unwrap(), original);
        let rejected = command("verify", &input)
            .arg(&output)
            .arg("--experimental-move")
            .arg("--expect")
            .arg(&ops)
            .output()
            .unwrap();
        assert!(!rejected.status.success());
    }
}
