#![allow(clippy::unwrap_used)]
use lc_container::{ByteSource, FileSource, Package};
use lc_wasm::Editor;
use serde_json::{Value, json};
fn path(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/synthetic")
        .join(name)
}
fn editor(name: &str) -> Editor {
    Editor::open(Box::new(FileSource::open(path(name)).unwrap()), name).unwrap()
}

fn authored_word_body(locked: bool) -> Vec<u8> {
    use lc_fixtures::{
        Item, archive, package,
        table::{b, reference},
    };
    let (mut root, mut flow, mut body) = (Vec::new(), Vec::new(), Vec::new());
    for (field, id) in [(3, 2), (4, 3), (20, 4)] {
        reference(field, id, &mut root);
    }
    reference(1, 3, &mut flow);
    b(3, "가".as_bytes(), &mut body);
    b(3, "😀".as_bytes(), &mut body);
    if locked {
        b(12, &[10, 1, 1], &mut body);
    }
    let mut raw = Vec::new();
    for (id, kind, payload) in [
        (1, 10000, root),
        (2, 10010, Vec::new()),
        (3, 2001, body),
        (4, 10015, flow),
    ] {
        raw.extend(archive(id, kind, &payload).unwrap());
    }
    let encoded = lc_container::iwa::encode_chunks(&raw).unwrap();
    package(&[Item::stored("Index/Document.iwa", &encoded)]).unwrap()
}

#[test]
fn verified_body_uses_same_width_text_and_new_pages_copies_only() {
    let bytes = authored_word_body(false);
    let mut e = Editor::open(Box::new(bytes.clone()), "authored.pages").unwrap();
    assert_eq!(e.info()["layoutTextTargets"], json!(["1"]));
    assert!(e.layout_text("1").is_err());
    e.enable_layout_text().unwrap();
    assert!(e.enable_keynote_move().is_err());
    assert_eq!(e.layout_text("1").unwrap(), "가😀");
    let op = |text: &str| json!([{"op":"SetText","id":1,"text":text}]).to_string();
    e.replay(&op("나🐬")).unwrap();
    assert!(e.replay(&op("🐬나")).is_err());
    assert!(e.replay(r#"[{"op":"Move","id":1,"dx":1,"dy":0}]"#).is_err());
    assert_eq!(e.layout_text("1").unwrap(), "나🐬");
    let temp = std::env::temp_dir().join(format!("lc-layout-text-{}", std::process::id()));
    std::fs::create_dir(&temp).unwrap();
    let copy = temp.join("copy.pages");
    assert!(e.save_atomic(&temp.join("wrong.key")).is_err());
    e.save_atomic(&copy).unwrap();
    assert!(e.save_atomic(&copy).is_err());
    let mut reopened =
        Editor::open(Box::new(FileSource::open(&copy).unwrap()), "copy.pages").unwrap();
    reopened.enable_layout_text().unwrap();
    assert_eq!(reopened.layout_text("1").unwrap(), "나🐬");
    let source = temp.join("native.pages");
    let output = temp.join("native-copy.pages");
    std::fs::write(&source, &bytes).unwrap();
    let service = lc_wasm::native::NativeService::start().unwrap();
    let opened = service.open(source.clone()).unwrap();
    let token = opened["token"].as_str().unwrap().to_owned();
    service.enable_layout_text(token.clone()).unwrap();
    service.replay(token.clone(), op("나🐬")).unwrap();
    let (sent, received) = std::sync::mpsc::sync_channel(1);
    let result = service.save_with(
        token.clone(),
        output.clone(),
        move |temporary, path, mode| {
            std::fs::hard_link(temporary, path)?;
            sent.send(mode).unwrap();
            Ok(())
        },
    );
    result.unwrap();
    assert_eq!(
        received.try_recv().unwrap(),
        lc_wasm::native::SaveMode::NewCopy
    );
    assert!(output.is_file());
    assert_eq!(std::fs::read(&source).unwrap(), bytes);
    service.close(token).unwrap();
    std::fs::remove_file(source).unwrap();
    std::fs::remove_file(output).unwrap();
    std::fs::remove_file(copy).unwrap();
    std::fs::remove_dir(temp).unwrap();
    e.replay("[]").unwrap();
    assert_eq!(e.layout_text("1").unwrap(), "가😀");
    let mut locked = Editor::open(Box::new(authored_word_body(true)), "locked.pages").unwrap();
    assert!(locked.enable_layout_text().is_err());
}
#[test]
fn outer_saved_preview_exposes_one_resource_and_refuses_copy_and_edit() {
    use lc_fixtures::{Item, package};
    let image = lc_fixtures::media::png();
    for (name, entry, format) in [
        ("authored.key", "Index.zip", "구형 묶음"),
        ("authored.pages", "index.xml", "구형 XML"),
        ("authored.PAGES", "unrelated", "알 수 없음"),
    ] {
        let bytes = package(&[
            Item::stored(entry, b"PRIVATE"),
            Item::stored("QuickLook/Preview.png", &image),
            Item::stored("Data/unrelated.png", &image),
        ])
        .unwrap();
        let viewer = lc_wasm::Viewer::open(Box::new(bytes.clone()), name).unwrap();
        assert_eq!(viewer.info()["format"], format);
        assert_eq!(viewer.info()["savedPreviewOnly"], true);
        assert_eq!(viewer.media(1).unwrap(), image);
        assert!(viewer.media(0).is_err() && viewer.media(2).is_err());
        let mut e = Editor::open(Box::new(bytes), name).unwrap();
        let info = e.info();
        assert_eq!(info["readOnly"], true);
        assert_eq!(info["keynoteMoveAvailable"], false);
        assert_eq!(info["sheets"].as_array().unwrap().len(), 1);
        let objects = e.objects(0).unwrap();
        assert_eq!(objects.as_array().unwrap().len(), 1);
        assert_eq!(objects[0]["source"]["entry"], 1);
        let printed = e.print_page(0).unwrap();
        assert_eq!(printed["sheet"], e.sheet_svg(0).unwrap());
        assert_eq!(
            printed["pictures"],
            json!([{"id":"preview", "size":objects[0]["size"], "media":objects[0]["source"]}])
        );
        assert!(
            e.sheet_svg(0).unwrap()["svg"]
                .as_str()
                .unwrap()
                .contains("href=\"lcmedia:1\"")
        );
        assert!(e.objects(1).is_err());
        assert!(e.enable_keynote_move().is_err());
        assert!(e.replay("[]").is_err());
        let out =
            std::env::temp_dir().join(format!("lc-preview-readonly-{}-{name}", std::process::id()));
        assert!(e.save_atomic(&out).is_err());
        assert!(!out.exists());
    }
}

#[test]
fn unusable_outer_preview_does_not_open_an_empty_view() {
    use lc_fixtures::{Item, package};
    let png = lc_fixtures::media::png();
    let mut broken = png.clone();
    broken[29] ^= 1;
    for bytes in [
        package(&[Item::stored("Index.zip", b"unused")]).unwrap(),
        package(&[Item::stored("preview.png", &broken)]).unwrap(),
        package(&[
            Item::stored("preview.png", &png),
            Item::stored("PREVIEW.PNG", &png),
        ])
        .unwrap(),
    ] {
        assert!(Editor::open(Box::new(bytes), "authored.key").is_err());
    }
}
fn id(object: &Value) -> u64 {
    object["id"].as_str().unwrap().parse().unwrap()
}
fn verify(editor: &Editor, name: &str, ops: &Value) {
    let source = FileSource::open(path(name)).unwrap();
    let mut saved = Vec::new();
    editor.save_plan().write(&source, &mut saved).unwrap();
    let ops: Vec<lc_edit::EditOp> = serde_json::from_value(ops.clone()).unwrap();
    assert!(
        lc_edit::verify::verify(
            &source,
            &Package::open(&source).unwrap(),
            &saved,
            &Package::open(&saved).unwrap(),
            Some(&ops)
        )
        .unwrap()
        .passed()
    );
}
#[test]
fn current_edit_replay_save_undo_redo_and_failure_are_transactional() {
    let name = "text.numbers";
    let mut e = editor(name);
    let ops = json!([{"op":"Move","id":101,"dx":-12000,"dy":15000},{"op":"Resize","id":101,"w":400,"h":200},{"op":"SetText","id":101,"text":"한글 😀\n둘째 줄"},{"op":"AddTextBox","sheet":20,"x":1,"y":2,"w":100,"h":40,"text":"새 글"},{"op":"Delete","id":104}]);
    e.replay(&ops.to_string()).unwrap();
    verify(&e, name, &ops);
    let edited = e.sheet_svg(0).unwrap();
    assert!(
        e.replay(r#"[{"op":"Move","id":999999,"dx":1,"dy":1}]"#)
            .is_err()
    );
    assert_eq!(edited, e.sheet_svg(0).unwrap());
    e.replay("[]").unwrap();
    let source = FileSource::open(path(name)).unwrap();
    let mut unchanged = Vec::new();
    e.save_plan().write(&source, &mut unchanged).unwrap();
    let mut before = vec![0; source.len().unwrap() as usize];
    source.read_at(0, &mut before).unwrap();
    assert_eq!(unchanged, before);
    e.replay(&ops.to_string()).unwrap();
    assert_eq!(edited, e.sheet_svg(0).unwrap());
}
#[test]
fn legacy_logical_ids_survive_insertions_deletions_and_text_length_changes() {
    let name = "legacy-model.numbers";
    let mut e = editor(name);
    let objects = e.objects(0).unwrap();
    let list = objects.as_array().unwrap();
    let text = list
        .iter()
        .find(|o| o["text"].is_string() && o["permissions"]["SetText"].is_null())
        .unwrap();
    let target = id(text);
    let sheet = e.info()["sheets"][0]["id"]
        .as_str()
        .unwrap()
        .parse::<u64>()
        .unwrap();
    let mut ops = json!([{"op":"SetText","id":target,"text":"한글 😀\n문단 추가\n길어진 글"},{"op":"AddTextBox","sheet":sheet,"x":-15,"y":20,"w":200,"h":80,"text":"새 답안"}]);
    let result = e.replay(&ops.to_string()).unwrap();
    let created = result["creationPaths"][0]["id"]
        .as_str()
        .unwrap()
        .parse::<u64>()
        .unwrap();
    assert!(
        e.objects(0)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .any(|o| id(o) == created)
    );
    ops.as_array_mut().unwrap().extend([
        json!({"op":"Move","id":target,"dx":15,"dy":20}),
        json!({"op":"Resize","id":target,"w":240,"h":120}),
        json!({"op":"SetText","id":created,"text":"고친 새 글 😀"}),
        json!({"op":"Delete","id":created}),
    ]);
    e.replay(&ops.to_string()).unwrap();
    verify(&e, name, &ops);
    assert!(
        e.objects(0)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .any(|o| id(o) == target)
    );
    assert!(
        !e.sheet_svg(0).unwrap()["svg"]
            .as_str()
            .unwrap()
            .contains("lc-stable-")
    );
}
#[test]
fn table_controls_image_ranges_and_read_only_refusals() {
    let mut e = editor("tables.numbers");
    let ops = json!([{"op":"SetCell","table":101,"row":0,"col":0,"value":"표 답안 😀"},{"op":"SetCellControl","table":101,"row":1,"col":0,"value":true}]);
    // Authored fixture's control coordinates are selected by the reader below.
    let objects = e.objects(0).unwrap();
    let table = &objects.as_array().unwrap()[0];
    let cell = table["cells"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["control"]["kind"] == "checkbox")
        .unwrap();
    let mut ops = ops;
    ops[1]["row"] = cell["row"].clone();
    ops[1]["col"] = cell["col"].clone();
    e.replay(&ops.to_string()).unwrap();
    verify(&e, "tables.numbers", &ops);
    let mut e = editor("media.numbers");
    let original_media = e.objects(0).unwrap();
    let ops = json!([{"op":"AddImage","sheet":10,"x":1,"y":2,"w":30,"h":20,"source":lc_fixtures::media::png()}]);
    e.replay(&ops.to_string()).unwrap();
    verify(&e, "media.numbers", &ops);
    let media = e.objects(0).unwrap();
    let media = media.as_array().unwrap();
    assert!(media.iter().any(|o| o["source"]["compressed"] == false));
    assert!(media.iter().any(|o| o["source"]["compressed"] == true));
    for before in original_media.as_array().unwrap() {
        let after = media.iter().find(|o| o["id"] == before["id"]).unwrap();
        for key in ["source", "poster"] {
            if !before[key].is_null() {
                assert_eq!(before[key]["start"], after[key]["start"]);
                assert_eq!(before[key]["end"], after[key]["end"]);
                assert_eq!(after[key]["compressed"], false);
            }
        }
    }
    let mut e = editor("estimated.pages");
    assert_eq!(
        e.replay(r#"[{"op":"Move","id":101,"dx":1,"dy":1}]"#)
            .unwrap_err()
            .code(),
        "kind-read-only"
    );
    let mut e = editor("tables.numbers");
    assert_eq!(
        e.replay(r#"[{"op":"AddTextBox","sheet":20,"x":0,"y":0,"w":1,"h":1,"text":""}]"#)
            .unwrap_err()
            .code(),
        "no-safe-exemplar"
    );
}

#[test]
fn print_page_matches_canvas_images_and_uses_edited_ranges() {
    fn check(editor: &Editor) {
        let page = editor.print_page(0).unwrap();
        assert_eq!(page["sheet"], editor.sheet_svg(0).unwrap());
        let objects = editor.objects(0).unwrap();
        let expected: Vec<_> = objects
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|object| {
                let use_poster = object["playable"] == true
                    || object["webUrl"].as_str().is_some_and(|url| !url.is_empty());
                let media = &object[if use_poster { "poster" } else { "source" }];
                (!media.is_null())
                    .then(|| json!({"id":object["id"], "size":object["size"], "media":media}))
            })
            .collect();
        assert!(!expected.is_empty());
        assert_eq!(page["pictures"], json!(expected));
        assert!(editor.print_page(999).is_err());
    }

    let mut e = editor("media.numbers");
    check(&e);
    let ops = json!([{"op":"AddImage","sheet":10,"x":1,"y":2,"w":30,"h":20,"source":lc_fixtures::media::png()}]);
    e.replay(&ops.to_string()).unwrap();
    check(&e);
}

fn keynote_fixture(empty: bool) -> Vec<u8> {
    use lc_container::iwa;
    use lc_fixtures::{Item, archive, package, table};
    let authored = lc_fixtures::other_kinds::streams().unwrap();
    let mut raw = Vec::new();
    for archive in iwa::decode_archives(&authored).unwrap() {
        if matches!(
            archive.identifier,
            Some(2 | 102 | 103 | 104 | 500 | 501 | 601)
        ) {
            raw.extend(archive.encode());
        }
    }
    // E-0017 root/deck/list/slide codes, using only independently authored data.
    let mut root = Vec::new();
    table::reference(2, 12, &mut root);
    let mut order = Vec::new();
    table::reference(2, 13, &mut order);
    let mut deck = Vec::new();
    table::b(3, &order, &mut deck);
    let mut list = Vec::new();
    if !empty {
        table::reference(2, 20, &mut list);
        table::reference(2, 10, &mut list);
    }
    let mut text_slide = Vec::new();
    table::reference(7, 102, &mut text_slide);
    let mut image_slide = Vec::new();
    table::reference(7, 103, &mut image_slide);
    table::reference(7, 104, &mut image_slide);
    for (id, kind, body) in [
        (11, 1, root),
        (12, 2, deck),
        (13, 4, list),
        (20, 5, text_slide),
        (10, 5, image_slide),
    ] {
        raw.extend(archive(id, kind, &body).unwrap());
    }
    let raw = iwa::encode_chunks(&raw).unwrap();
    let png = lc_fixtures::media::png();
    package(&[
        Item::stored("Index/Document.iwa", &raw),
        Item::stored("Data/authored.png", &png),
    ])
    .unwrap()
}

fn saved_bytes(editor: &Editor, original: &dyn ByteSource) -> Vec<u8> {
    let mut bytes = Vec::new();
    editor.save_plan().write(original, &mut bytes).unwrap();
    bytes
}

#[test]
fn keynote_move_requires_original_key_and_a_nonempty_verified_deck() {
    for (bytes, filename) in [
        (keynote_fixture(true), "empty.key"),
        (keynote_fixture(false), "renamed.numbers"),
        (keynote_fixture(false), "renamed.pages"),
        (lc_fixtures::other_kinds::build().unwrap(), "fallback.key"),
        (lc_fixtures::text::build().unwrap(), "text.numbers"),
    ] {
        let mut editor = Editor::open(Box::new(bytes), filename).unwrap();
        let before = editor.info();
        assert_eq!(before["keynoteMoveAvailable"], false);
        assert_eq!(before["keynoteMoveEnabled"], false);
        assert!(editor.enable_keynote_move().is_err());
        assert_eq!(editor.info(), before);
    }
    let mut editor = Editor::open(Box::new(keynote_fixture(false)), "authored.KEY").unwrap();
    assert_eq!(editor.info()["keynoteMoveAvailable"], true);
    assert_eq!(editor.info()["keynoteMoveEnabled"], false);
    assert_eq!(editor.info()["readOnly"], true);
    let enabled = editor.enable_keynote_move().unwrap();
    assert_eq!(enabled["keynoteMoveEnabled"], true);
    assert_eq!(enabled["readOnly"], false);
}

#[test]
fn keynote_trial_replay_rollback_undo_and_reopen_preserve_explicit_opt_in() {
    let original = keynote_fixture(false);
    let mut editor = Editor::open(Box::new(original.clone()), "authored.key").unwrap();
    let ops = json!([{"op":"Move","id":102,"dx":27,"dy":16}]);
    assert_eq!(
        editor.replay(&ops.to_string()).unwrap_err().code(),
        "kind-read-only"
    );
    let initial = editor.sheet_svg(0).unwrap();
    editor.enable_keynote_move().unwrap();
    let objects = editor.objects(0).unwrap();
    let text = objects
        .as_array()
        .unwrap()
        .iter()
        .find(|object| object["id"] == "102")
        .unwrap();
    assert!(text["permissions"]["Move"].is_null());
    for name in ["Resize", "Delete", "SetLocked", "SetText"] {
        assert_eq!(text["permissions"][name], "kind-read-only");
    }
    assert!(text.get("text").is_none());
    assert!(text.get("cells").is_none());
    editor.replay(&ops.to_string()).unwrap();
    let edited_view = editor.sheet_svg(0).unwrap();
    let edited_objects = editor.objects(0).unwrap();
    let changed = saved_bytes(&editor, &original);
    assert_ne!(changed, original);
    let parsed: Vec<lc_edit::EditOp> = serde_json::from_value(ops.clone()).unwrap();
    let report = lc_edit::verify::verify_layout_move(
        &original,
        &Package::open(&original).unwrap(),
        &changed,
        &Package::open(&changed).unwrap(),
        &parsed,
        std::path::Path::new("authored.key"),
    )
    .unwrap();
    assert!(report.l1 && report.l2 == Some(true) && report.l3 == Some(true));
    for invalid in [
        json!([{"op":"Move","id":102,"dx":5,"dy":5},{"op":"Move","id":999999,"dx":1,"dy":1}]),
        json!([{"op":"SetText","id":102,"text":"거부할 글"}]),
        json!([{"op":"Delete","id":102}]),
    ] {
        assert!(editor.replay(&invalid.to_string()).is_err());
        assert_eq!(saved_bytes(&editor, &original), changed);
        assert_eq!(editor.sheet_svg(0).unwrap(), edited_view);
        assert_eq!(editor.objects(0).unwrap(), edited_objects);
        assert_eq!(editor.info()["keynoteMoveEnabled"], true);
    }
    editor.replay("[]").unwrap();
    assert_eq!(saved_bytes(&editor, &original), original);
    assert_eq!(editor.sheet_svg(0).unwrap(), initial);
    assert_eq!(editor.info()["keynoteMoveEnabled"], true);
    editor.replay(&ops.to_string()).unwrap();
    assert_eq!(saved_bytes(&editor, &original), changed);
    let reopened = Editor::open(Box::new(changed), "copy.key").unwrap();
    assert_eq!(reopened.info()["keynoteMoveAvailable"], true);
    assert_eq!(reopened.info()["keynoteMoveEnabled"], false);
    assert_eq!(reopened.info()["readOnly"], true);
}

#[test]
fn keynote_trial_native_save_is_key_only_and_never_replaces_an_existing_path() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .join(format!("keynote-editor-{}-{stamp}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    let input = directory.join("input.key");
    let existing = directory.join("existing.key");
    let fresh = directory.join("new.KEY");
    let wrong = directory.join("wrong.numbers");
    let original = keynote_fixture(false);
    std::fs::write(&input, &original).unwrap();
    std::fs::write(&existing, b"keep authored sentinel").unwrap();
    let mut editor =
        Editor::open(Box::new(FileSource::open(&input).unwrap()), "input.key").unwrap();
    editor.enable_keynote_move().unwrap();
    editor
        .replay(r#"[{"op":"Move","id":102,"dx":3,"dy":4}]"#)
        .unwrap();
    assert!(editor.save_atomic(&wrong).is_err());
    assert!(!wrong.exists());
    assert!(editor.save_atomic(&input).is_err());
    assert_eq!(std::fs::read(&input).unwrap(), original);
    assert!(editor.save_atomic(&existing).is_err());
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep authored sentinel");
    editor.save_atomic(&fresh).unwrap();
    let saved = std::fs::read(&fresh).unwrap();
    assert_ne!(saved, original);
    assert!(editor.save_atomic(&fresh).is_err());
    assert_eq!(std::fs::read(&fresh).unwrap(), saved);
    drop(editor);
    for file in [&input, &existing, &fresh] {
        std::fs::remove_file(file).unwrap();
    }
    std::fs::remove_dir(&directory).unwrap();
}

#[test]
fn resize_trial_pins_target_and_verifies_absolute_history_before_replacing_state() {
    let original = keynote_fixture(false);
    let mut editor = Editor::open(Box::new(original.clone()), "deck.key").unwrap();
    assert_eq!(editor.info()["keynoteResizeTargets"], json!(["103"]));
    assert!(editor.enable_keynote_resize("0103").is_err());
    let info = editor.enable_keynote_resize("103").unwrap();
    assert_eq!(info["keynoteResizeTarget"], "103");
    assert!(editor.enable_keynote_move().is_err());
    assert!(editor.enable_layout_text().is_err());
    let size = |editor: &Editor| {
        let objects = editor.objects(1).unwrap();
        let image = objects
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["id"] == "103")
            .unwrap();
        [
            image["size"][0].as_f64().unwrap(),
            image["size"][1].as_f64().unwrap(),
        ]
    };
    let old = size(&editor);
    let resize = |factor: f64| json!({"op":"Resize","id":103,"w":old[0]*factor,"h":old[1]*factor});
    let history = json!([resize(2.), resize(1.5)]).to_string();
    editor.replay(&history).unwrap();
    assert_eq!(size(&editor), old.map(|n| n * 1.5));
    let saved = saved_bytes(&editor, &original);
    let pair = format!("{},{},", resize(2.), resize(1.5));
    let oversized_history = format!("[{}{}]", pair.repeat(lc_edit::MAX_EDIT_OPS / 2), resize(2.));
    assert!(editor.replay(&oversized_history).is_err());
    assert_eq!(saved_bytes(&editor, &original), saved);
    for invalid in [
        json!({"op":"Move","id":103,"dx":1,"dy":0}),
        json!({"op":"Resize","id":104,"w":1,"h":1}),
        json!({"op":"Resize","id":103,"w":0,"h":0}),
    ] {
        assert!(
            editor
                .replay(&json!([invalid, resize(2.)]).to_string())
                .is_err()
        );
        assert_eq!(saved_bytes(&editor, &original), saved);
    }
    editor
        .replay(&json!([resize(2.), resize(1.)]).to_string())
        .unwrap();
    assert_eq!(saved_bytes(&editor, &original), original);
    editor.replay("[]").unwrap();
    editor.replay(&history).unwrap();
    assert_eq!(saved_bytes(&editor, &original), saved);
    let reopened = Editor::open(Box::new(saved), "copy.key").unwrap();
    assert!(reopened.info()["keynoteResizeTarget"].is_null());
    assert_eq!(size(&reopened), old.map(|n| n * 1.5));
}

#[test]
fn placement_trial_proves_mixed_history_and_preserves_prior_state_on_refusal() {
    let bytes = keynote_fixture(false);
    let mut editor = Editor::open(Box::new(bytes.clone()), "authored.key").unwrap();
    assert_eq!(editor.info()["keynotePlacementTargets"], json!(["103"]));
    assert!(editor.enable_keynote_placement("0103").is_err());
    editor.enable_keynote_placement("103").unwrap();
    assert!(editor.enable_keynote_resize("103").is_err());
    assert!(editor.enable_keynote_move().is_err());
    assert!(editor.enable_layout_text().is_err());
    let image = |e: &Editor| {
        e.objects(1)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["id"] == "103")
            .unwrap()
            .clone()
    };
    let initial = image(&editor);
    let w = initial["size"][0].as_f64().unwrap();
    let h = initial["size"][1].as_f64().unwrap();
    let mv = |dx: f64| json!({"op":"Move","id":103,"dx":dx,"dy":0});
    let rs = |s: f64| json!({"op":"Resize","id":103,"w":w*s,"h":h*s});
    let log = json!([rs(2.), mv(3.), rs(1.5), mv(4.)]).to_string();
    editor.replay(&log).unwrap();
    let placed = image(&editor);
    assert_eq!(
        placed["position"][0],
        initial["position"][0].as_f64().unwrap() + 7.
    );
    assert_eq!(placed["size"], json!([w * 1.5, h * 1.5]));
    let saved = saved_bytes(&editor, &bytes);
    for bad in [
        json!([mv(0.)]),
        json!([rs(1.)]),
        json!([{"op":"Move","id":102,"dx":1,"dy":1},rs(2.)]),
        json!([{"op":"Delete","id":103}]),
    ] {
        assert!(editor.replay(&bad.to_string()).is_err());
        assert_eq!(saved_bytes(&editor, &bytes), saved);
    }
    for single in [mv(3.), rs(2.)] {
        editor.replay(&json!([single]).to_string()).unwrap();
    }
    editor
        .replay(&json!([rs(2.), mv(3.), mv(-3.), rs(1.)]).to_string())
        .unwrap();
    assert_eq!(saved_bytes(&editor, &bytes), bytes);
    editor.replay("[]").unwrap();
    editor.replay(&log).unwrap();
    assert_eq!(saved_bytes(&editor, &bytes), saved);
    let reopened = Editor::open(Box::new(saved), "copy.key").unwrap();
    assert!(reopened.info()["keynotePlacementTarget"].is_null());
    assert_eq!(image(&reopened)["position"], placed["position"]);
    assert_eq!(image(&reopened)["size"], placed["size"]);
}
