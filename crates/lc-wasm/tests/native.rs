#![allow(clippy::unwrap_used)]
use lc_container::{FileSource, Package};
use lc_wasm::native::{NativeService, byte_range};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "lc-native-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/synthetic")
        .join(name)
}
fn opened_token(opened: &Value) -> String {
    opened["token"].as_str().unwrap().into()
}

#[test]
fn document_info_marks_saved_formula_results() {
    let service = NativeService::start().unwrap();
    let with_formula = service.open(fixture("tables.numbers")).unwrap();
    assert_eq!(with_formula["info"]["hasFormulaResults"], true);
    let without_formula = service.open(fixture("text.numbers")).unwrap();
    assert_eq!(without_formula["info"]["hasFormulaResults"], false);
}

#[test]
fn spreadsheet_save_requires_numbers_before_writing() {
    let temp = Scratch::new();
    let service = NativeService::start().unwrap();
    let opened = service.open(fixture("text.numbers")).unwrap();
    let token = opened_token(&opened);
    service
        .replay(
            token.clone(),
            r#"[{"op":"SetText","id":101,"text":"학습지 저장 검증"}]"#.into(),
        )
        .unwrap();

    let existing = temp.0.join("other.pages");
    std::fs::write(&existing, b"other document").unwrap();
    assert!(matches!(
        service.save(token.clone(), existing.clone()),
        Err(lc_container::Error::Unsupported(
            "학습지는 .numbers 파일로 저장해 주세요"
        ))
    ));
    assert_eq!(std::fs::read(&existing).unwrap(), b"other document");

    for path in [temp.0.join("wrong.txt"), temp.0.join("no-suffix")] {
        assert!(matches!(
            service.save_with(token.clone(), path.clone(), |_, _, _| {
                Err(lc_container::Error::Corrupt("잘못된 게시 요청"))
            }),
            Err(lc_container::Error::Unsupported(
                "학습지는 .numbers 파일로 저장해 주세요"
            ))
        ));
        assert!(!path.exists());
    }
    assert_eq!(std::fs::read_dir(&temp.0).unwrap().count(), 1);

    let output = temp.0.join("edited.NUMBERS");
    service.save(token, output.clone()).unwrap();
    let reopened = service.open(output).unwrap();
    let reopened_token = opened_token(&reopened);
    let sheet = service
        .query(reopened_token, "sheet_svg".into(), 0)
        .unwrap();
    assert!(sheet["svg"].as_str().unwrap().contains("학습지 저장 검증"));
}

#[test]
fn disk_actor_current_and_legacy_save_verify_and_stale_requests() {
    let temp = Scratch::new();
    let service = NativeService::start().unwrap();
    let mut previous = None;
    for name in ["text.numbers", "legacy-model.numbers"] {
        let input = fixture(name);
        let opened = service.open(input.clone()).unwrap();
        let token = opened_token(&opened);
        if let Some(old) = previous {
            assert!(service.query(old, "info".into(), 0).is_err());
        }
        let objects = service.query(token.clone(), "objects".into(), 0).unwrap();
        let target = objects
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["permissions"]["SetText"].is_null() && o["text"].is_string())
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .parse::<u64>()
            .unwrap();
        let ops = json!([{"op":"SetText","id":target,"text":"네이티브 한글 😀\n검증"},{"op":"Move","id":target,"dx":11,"dy":-7}]);
        let result = service.replay(token.clone(), ops.to_string()).unwrap();
        assert_eq!(result["revision"], 1);
        let sheet = service.query(token.clone(), "sheet_svg".into(), 0).unwrap();
        assert!(sheet["svg"].as_str().unwrap().contains("네이티브"));
        assert!(
            service
                .replay(token.clone(), "[{\"op\":\"Delete\",\"id\":999999}]".into())
                .is_err()
        );
        assert_eq!(
            sheet,
            service.query(token.clone(), "sheet_svg".into(), 0).unwrap()
        );
        let output = temp.0.join(name);
        service.save(token.clone(), output.clone()).unwrap();
        let before = FileSource::open(input).unwrap();
        let after = FileSource::open(output).unwrap();
        let ops: Vec<lc_edit::EditOp> = serde_json::from_value(ops).unwrap();
        assert!(
            lc_edit::verify::verify(
                &before,
                &Package::open(&before).unwrap(),
                &after,
                &Package::open(&after).unwrap(),
                Some(&ops)
            )
            .unwrap()
            .passed()
        );
        // Closing an old document cannot affect the currently loaded one.
        service.close("0".into()).unwrap();
        assert!(service.query(token.clone(), "info".into(), 0).is_ok());
        previous = Some(token);
    }
    service.close(previous.unwrap()).unwrap();
    assert_eq!(std::fs::read_dir(&temp.0).unwrap().count(), 2);
}
#[test]
fn referenced_disk_media_supports_http_ranges_and_rejects_old_revisions() {
    let service = NativeService::start().unwrap();
    let opened = service.open(fixture("media.numbers")).unwrap();
    let token = opened_token(&opened);
    let objects = service.query(token.clone(), "objects".into(), 0).unwrap();
    let source = objects
        .as_array()
        .unwrap()
        .iter()
        .find_map(|o| (o["source"]["kind"] == "PNG").then_some(&o["source"]))
        .unwrap();
    let entry = source["entry"].as_u64().unwrap() as usize;
    let full = service.media(token.clone(), 0, entry, None, false).unwrap();
    assert_eq!(full.status, 200);
    assert_eq!(full.mime, "image/png");
    let response = service
        .media(token.clone(), 0, entry, Some("bytes=1-7".into()), false)
        .unwrap();
    assert_eq!(response.status, 206);
    assert_eq!(response.body, full.body[1..8]);
    assert_eq!(
        response.content_range,
        Some(format!("bytes 1-7/{}", full.body.len()))
    );
    let head = service.media(token.clone(), 0, entry, None, true).unwrap();
    assert!(head.body.is_empty());
    assert_eq!(head.length, full.body.len() as u64);
    assert_eq!(
        service
            .media(token.clone(), 0, entry, Some("bytes=999999-".into()), false)
            .unwrap()
            .status,
        416
    );
    assert!(
        service
            .media(token.clone(), 0, usize::MAX, None, false)
            .is_err()
    );
    service.replay(token.clone(), "[]".into()).unwrap();
    assert!(service.media(token.clone(), 0, entry, None, false).is_err());
    assert_eq!(
        service
            .media(token.clone(), 1, entry, None, false)
            .unwrap()
            .body,
        full.body
    );
    service.close(token.clone()).unwrap();
    assert!(service.media(token, 1, entry, None, false).is_err());
}
#[test]
fn byte_range_rejects_malformed_input_without_overflow() {
    for (range, expected) in [
        (None, Some((0, 10))),
        (Some("bytes=2-4"), Some((2, 5))),
        (Some("bytes=-3"), Some((7, 10))),
        (Some("bytes=3-"), Some((3, 10))),
        (Some("bytes=0-18446744073709551615"), Some((0, 10))),
    ] {
        assert_eq!(byte_range(range, 10), expected);
    }
    for range in [
        "bytes=",
        "bytes=0-1,3-4",
        "bytes=-0",
        "bytes=10-",
        "bytes=3-1",
        "bytes=+1-2",
        "bytes=0-99999999999999999999999999",
        "bytes= 1-3",
        "cats=1-2",
    ] {
        assert_eq!(byte_range(Some(range), 10), None);
    }
    assert_eq!(byte_range(None, 0), Some((0, 0)));
    assert_eq!(byte_range(Some("bytes=0-"), 0), None);
}
#[test]
fn native_protocol_converts_original_tiff_and_keeps_heif_placeholder() {
    use std::collections::BTreeMap;
    let temp = Scratch::new();
    let source = FileSource::open(fixture("media.numbers")).unwrap();
    let package = Package::open(&source).unwrap();
    let service = NativeService::start().unwrap();
    let opened = service.open(fixture("media.numbers")).unwrap();
    let token = opened_token(&opened);
    let objects = service.query(token.clone(), "objects".into(), 0).unwrap();
    let entry = objects
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["source"]["kind"] == "PNG")
        .unwrap()["source"]["entry"]
        .as_u64()
        .unwrap() as usize;
    service.close(token).unwrap();
    let mut tiff = b"II\x2a\0\x08\0\0\0".to_vec();
    tiff.extend(9u16.to_le_bytes());
    for (tag, kind, value) in [
        (256u16, 4u16, 2u32),
        (257, 4, 1),
        (258, 3, 8),
        (259, 3, 1),
        (262, 3, 1),
        (273, 4, 122),
        (277, 3, 1),
        (278, 4, 1),
        (279, 4, 2),
    ] {
        tiff.extend(tag.to_le_bytes());
        tiff.extend(kind.to_le_bytes());
        tiff.extend(1u32.to_le_bytes());
        tiff.extend(value.to_le_bytes());
    }
    tiff.extend(0u32.to_le_bytes());
    tiff.extend([40, 180]);
    let output = temp.0.join("codec.numbers");
    for (bytes, converted) in [
        (tiff, true),
        (b"\0\0\0\x18ftypheic\0\0\0\0".to_vec(), false),
    ] {
        let expected = if converted {
            Some(lc_codecs::convert(&bytes).unwrap().png)
        } else {
            None
        };
        let plan = package
            .replacement_plan(&source, &BTreeMap::from([(entry, bytes)]))
            .unwrap();
        plan.write_atomic(&source, &output).unwrap();
        let opened = service.open(output.clone()).unwrap();
        let token = opened_token(&opened);
        if let Some(expected) = expected {
            let result = service.media(token.clone(), 0, entry, None, false).unwrap();
            assert_eq!(result.mime, "image/png");
            assert_eq!(result.body, expected);
            assert_eq!(
                service
                    .media(token.clone(), 0, entry, Some("bytes=0-7".into()), false)
                    .unwrap()
                    .body,
                b"\x89PNG\r\n\x1a\n"
            );
        } else {
            assert!(service.media(token.clone(), 0, entry, None, false).is_err());
        }
        service.close(token).unwrap();
    }
}
#[test]
fn large_movie_reads_bounded_disk_ranges_and_head_without_whole_body() {
    use std::collections::BTreeMap;
    let temp = Scratch::new();
    let service = NativeService::start().unwrap();
    let opened = service.open(fixture("media.numbers")).unwrap();
    let token = opened_token(&opened);
    let objects = service.query(token.clone(), "objects".into(), 0).unwrap();
    let entry = objects
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["source"]["kind"] == "동영상")
        .unwrap()["source"]["entry"]
        .as_u64()
        .unwrap() as usize;
    service.close(token).unwrap();
    let source = FileSource::open(fixture("media.numbers")).unwrap();
    let package = Package::open(&source).unwrap();
    let mut movie = vec![0; 9 * 1024 * 1024];
    movie[..12].copy_from_slice(b"\0\0\0\x18ftypisom");
    movie[9 * 1024 * 1024 - 3..].copy_from_slice(&[5, 6, 7]);
    let plan = package
        .replacement_plan(&source, &BTreeMap::from([(entry, movie)]))
        .unwrap();
    let path = temp.0.join("large.numbers");
    plan.write_atomic(&source, &path).unwrap();
    let opened = service.open(path).unwrap();
    let token = opened_token(&opened);
    assert_eq!(
        service
            .media(token.clone(), 0, entry, None, false)
            .unwrap()
            .status,
        413
    );
    let head = service
        .media(token.clone(), 0, entry, Some("bytes=0-2".into()), true)
        .unwrap();
    assert_eq!(head.status, 200);
    assert_eq!(head.length, 9 * 1024 * 1024);
    assert!(head.body.is_empty());
    let range = service
        .media(token.clone(), 0, entry, Some("bytes=0-".into()), false)
        .unwrap();
    assert_eq!(range.status, 206);
    assert_eq!(range.body.len(), 8 * 1024 * 1024);
    let tail = service
        .media(token.clone(), 0, entry, Some("bytes=-3".into()), false)
        .unwrap();
    assert_eq!(tail.body, [5, 6, 7]);
    service.close(token).unwrap();
}

#[test]
fn wrapped_documents_open_edit_and_save_as_plain_documents_from_memory() {
    use lc_fixtures::wrapped::{Form, wrap};
    let temp = Scratch::new();
    let service = NativeService::start().unwrap();
    let plain = std::fs::read(fixture("text.numbers")).unwrap();
    let expected = service.open(fixture("text.numbers")).unwrap()["info"].clone();
    let mut number = 0;
    for form in [Form::File, Form::Bundle, Form::Folder] {
        for picked in ["받은 문서.zip", "이름만 바꿈.numbers"] {
            number += 1;
            let folder = temp.0.join(number.to_string());
            std::fs::create_dir(&folder).unwrap();
            let wrapper = wrap(&plain, form, "학습지.numbers", true).unwrap();
            let input = folder.join(picked);
            std::fs::write(&input, &wrapper).unwrap();
            let opened = service.open(input.clone()).unwrap();
            let token = opened_token(&opened);
            // The UI names and sizes the document, not the wrapper around it.
            let name = opened["name"].as_str().unwrap();
            assert!(name.ends_with(".numbers"), "{name}");
            assert_eq!(opened["info"], expected);
            let normalized = lc_container::Opened::new(Box::new(wrapper.clone()), false).unwrap();
            assert!(normalized.wrapped());
            assert_eq!(
                opened["size"].as_u64().unwrap(),
                lc_container::ByteSource::len(&normalized.source).unwrap()
            );
            // The wrapper is not held open: it can be replaced while editing.
            std::fs::write(&input, &wrapper).unwrap();

            let ops = json!([{"op":"SetText","id":101,"text":"감싼 문서 😀"},{"op":"Move","id":101,"dx":5,"dy":-3}]);
            service.replay(token.clone(), ops.to_string()).unwrap();
            let sheet = service.query(token.clone(), "sheet_svg".into(), 0).unwrap();
            assert!(sheet["svg"].as_str().unwrap().contains("감싼 문서"));
            // A spreadsheet is never written under the wrapper's ZIP name.
            if picked.ends_with(".zip") {
                assert!(service.save(token.clone(), input.clone()).is_err());
            }
            let output = folder.join("편집본.numbers");
            service.save(token.clone(), output.clone()).unwrap();
            assert_eq!(std::fs::read(&input).unwrap(), wrapper);
            let saved = lc_container::Opened::path(&output, false).unwrap();
            assert!(!saved.wrapped());
            let ops: Vec<lc_edit::EditOp> = serde_json::from_value(ops).unwrap();
            assert!(
                lc_edit::verify::verify(
                    &normalized.source,
                    &normalized.package,
                    &saved.source,
                    &saved.package,
                    Some(&ops)
                )
                .unwrap()
                .passed(),
                "{form:?} {picked}"
            );
            // Undo to an empty log restores the rebuilt original, byte for byte.
            service.replay(token.clone(), "[]".into()).unwrap();
            let restored = folder.join("그대로.numbers");
            service.save(token.clone(), restored.clone()).unwrap();
            let mut bytes = vec![0; opened["size"].as_u64().unwrap() as usize];
            lc_container::ByteSource::read_at(&normalized.source, 0, &mut bytes).unwrap();
            assert_eq!(std::fs::read(&restored).unwrap(), bytes);
            if form == Form::File {
                assert_eq!(bytes, plain);
            }
            // An explicit save over a wrapper that already has the document
            // name replaces it with the plain document.
            if picked.ends_with(".numbers") {
                service.save(token.clone(), input.clone()).unwrap();
                assert_eq!(std::fs::read(&input).unwrap(), bytes);
            }
            service.close(token).unwrap();
        }
    }
}

#[test]
fn wrapped_media_is_served_from_the_rebuilt_document() {
    use lc_fixtures::wrapped::{Form, wrap};
    let temp = Scratch::new();
    let service = NativeService::start().unwrap();
    let picture = |path: PathBuf| {
        let opened = service.open(path).unwrap();
        let token = opened_token(&opened);
        let objects = service.query(token.clone(), "objects".into(), 0).unwrap();
        let entry = objects
            .as_array()
            .unwrap()
            .iter()
            .find_map(|o| (o["source"]["kind"] == "PNG").then_some(&o["source"]["entry"]))
            .unwrap()
            .as_u64()
            .unwrap() as usize;
        let full = service.media(token.clone(), 0, entry, None, false).unwrap();
        let part = service
            .media(token, 0, entry, Some("bytes=1-7".into()), false)
            .unwrap();
        assert_eq!(part.status, 206);
        assert_eq!(part.body, full.body[1..8]);
        (full.mime, full.body)
    };
    let expected = picture(fixture("media.numbers"));
    assert_eq!(expected.0, "image/png");
    let plain = std::fs::read(fixture("media.numbers")).unwrap();
    for (n, form) in [Form::File, Form::Bundle, Form::Folder]
        .into_iter()
        .enumerate()
    {
        let input = temp.0.join(format!("{n}.zip"));
        std::fs::write(&input, wrap(&plain, form, "그림.numbers", true).unwrap()).unwrap();
        assert_eq!(picture(input), expected, "{form:?}");
    }
    // Several documents in one archive, and a damaged one, are refused; the
    // previously opened document stays available.
    let opened = service.open(fixture("media.numbers")).unwrap();
    let mut two = lc_fixtures::wrapped::items(&plain, Form::File, "a.numbers", true).unwrap();
    two.extend(lc_fixtures::wrapped::items(&plain, Form::Folder, "b.numbers", true).unwrap());
    let several = temp.0.join("several.zip");
    std::fs::write(&several, lc_fixtures::wrapped::zip(&two).unwrap()).unwrap();
    let error = service.open(several).unwrap_err().to_string();
    assert!(error.contains("여러 개"), "{error}");
    let mut damaged = wrap(&plain, Form::File, "a.numbers", true).unwrap();
    damaged[60] ^= 0x40;
    let path = temp.0.join("damaged.zip");
    std::fs::write(&path, damaged).unwrap();
    assert!(service.open(path).is_err());
    assert!(
        service
            .query(opened_token(&opened), "info".into(), 0)
            .is_ok()
    );
}
