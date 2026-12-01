#![allow(clippy::unwrap_used)]
//! Documents delivered inside an ordinary ZIP, through the real binary.
use lc_fixtures::wrapped::{Form, Owned, items, wrap, zip};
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
            "lc-wrapped-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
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
fn fixture(name: &str) -> Vec<u8> {
    fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/synthetic")
            .join(name),
    )
    .unwrap()
}
fn run(args: &[&std::ffi::OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_leafcanvas"))
        .env_remove("LEAFCANVAS_SAMPLES")
        .args(args)
        .output()
        .unwrap()
}
fn info(path: &Path) -> (Option<i32>, Value) {
    let output = run(&["info".as_ref(), path.as_ref(), "--json".as_ref()]);
    (
        output.status.code(),
        serde_json::from_slice(&output.stdout).unwrap_or(Value::Null),
    )
}
const FORMS: [Form; 3] = [Form::File, Form::Bundle, Form::Folder];

#[test]
fn info_export_text_and_media_check_match_the_plain_document() {
    let temp = Temp::new();
    for (name, legacy) in [
        ("text.numbers", false),
        ("media.numbers", false),
        ("legacy-model.numbers", true),
        ("estimated.pages", false),
        ("estimated.key", false),
    ] {
        let plain = fixture(name);
        let plain_path = temp.0.join(name);
        fs::write(&plain_path, &plain).unwrap();
        let (code, expected) = info(&plain_path);
        assert_eq!(code, Some(0));
        assert!(expected.get("감싼 형태").is_none());
        let plain_text = run(&["text".as_ref(), plain_path.as_ref(), "--json".as_ref()]);
        let plain_media = run(&[
            "media-check".as_ref(),
            plain_path.as_ref(),
            "--json".as_ref(),
        ]);
        for (n, form) in FORMS.into_iter().enumerate() {
            if legacy && form == Form::Bundle {
                continue;
            }
            // The inner name carries the kind; the picked name does not.
            let inner = format!("안쪽 문서.{}", name.rsplit('.').next().unwrap());
            let path = temp.0.join(format!("{name}-{n}.zip"));
            fs::write(&path, wrap(&plain, form, &inner, true).unwrap()).unwrap();
            let (code, mut wrapped) = info(&path);
            assert_eq!(code, Some(0), "{name} {form:?}");
            assert_eq!(wrapped["감싼 형태"], "zip 안의 문서");
            wrapped.as_object_mut().unwrap().remove("감싼 형태");
            if form == Form::File {
                assert_eq!(wrapped, expected, "{name}");
            } else {
                // Entry order and numbers may differ after rebuilding.
                for key in ["형식", "IWA수", "문서종류", "추정 보기", "미디어"] {
                    assert_eq!(wrapped[key], expected[key], "{name} {form:?} {key}");
                }
                for key in ["시트수", "표수", "그룹수", "이미지수", "도형수", "시트"]
                {
                    assert_eq!(wrapped["문서"][key], expected["문서"][key], "{key}");
                }
            }
            // Redacted output never shows names from inside the wrapper.
            let plain_info = run(&["info".as_ref(), path.as_ref()]);
            for output in [&plain_info.stdout, &plain_info.stderr] {
                let output = String::from_utf8_lossy(output);
                assert!(!output.contains("안쪽") && !output.contains("__MACOSX"));
            }
            assert!(String::from_utf8_lossy(&plain_info.stdout).contains("감싼 형태"));

            let text = run(&["text".as_ref(), path.as_ref(), "--json".as_ref()]);
            assert_eq!(text.status.code(), plain_text.status.code());
            assert_eq!(text.stdout, plain_text.stdout, "{name} {form:?}");
            let media = run(&["media-check".as_ref(), path.as_ref(), "--json".as_ref()]);
            assert_eq!(media.status.code(), plain_media.status.code());
            assert_eq!(media.stdout, plain_media.stdout, "{name} {form:?}");

            let out = temp.0.join(format!("{name}-{n}-svg"));
            let plain_out = temp.0.join(format!("{name}-{n}-plain-svg"));
            for (input, folder) in [(&path, &out), (&plain_path, &plain_out)] {
                let exported = run(&[
                    "export".as_ref(),
                    input.as_ref(),
                    "--sheet".as_ref(),
                    "all".as_ref(),
                    "--format".as_ref(),
                    "svg".as_ref(),
                    "--media".as_ref(),
                    "none".as_ref(),
                    "-o".as_ref(),
                    folder.as_ref(),
                ]);
                assert_eq!(exported.status.code(), Some(0), "{name} {form:?}");
            }
            let mut sheets = 0;
            for entry in fs::read_dir(&plain_out).unwrap() {
                let entry = entry.unwrap();
                let wrapped = fs::read(out.join(entry.file_name())).unwrap();
                if form == Form::File {
                    assert_eq!(wrapped, fs::read(entry.path()).unwrap());
                }
                assert!(!wrapped.is_empty());
                sheets += 1;
            }
            assert!(sheets > 0);
            assert_eq!(fs::read_dir(&out).unwrap().count(), sheets);
        }
    }
}

#[test]
fn edit_writes_a_plain_document_and_verify_accepts_the_wrapper_as_original() {
    let temp = Temp::new();
    let ops_path = temp.0.join("ops.json");
    for (name, target) in [("text.numbers", 101u64), ("legacy-model.numbers", 0)] {
        let plain = fixture(name);
        for (n, form) in FORMS.into_iter().enumerate() {
            if target == 0 && form == Form::Bundle {
                continue;
            }
            for picked in ["zip", "numbers"] {
                let path = temp.0.join(format!("{name}-{n}.{picked}"));
                let wrapper = wrap(&plain, form, "문서.numbers", true).unwrap();
                fs::write(&path, &wrapper).unwrap();
                let saved = temp.0.join(format!("{name}-{n}-{picked}-saved.numbers"));
                let edited = if target == 0 {
                    // Legacy IDs come from the document; a no-op log is a plain copy.
                    fs::write(&ops_path, "[]").unwrap();
                    run(&[
                        "edit".as_ref(),
                        path.as_ref(),
                        "-o".as_ref(),
                        saved.as_ref(),
                        "--ops".as_ref(),
                        ops_path.as_ref(),
                        "--json".as_ref(),
                    ])
                } else {
                    fs::write(
                        &ops_path,
                        json!([{"op":"SetText","id":target,"text":"편집 예시","collapse_runs":true}])
                            .to_string(),
                    )
                    .unwrap();
                    run(&[
                        "edit".as_ref(),
                        path.as_ref(),
                        "-o".as_ref(),
                        saved.as_ref(),
                        "--set-text".as_ref(),
                        target.to_string().as_ref(),
                        "편집 예시".as_ref(),
                        "--collapse-runs".as_ref(),
                        "--json".as_ref(),
                    ])
                };
                assert_eq!(
                    edited.status.code(),
                    Some(0),
                    "{name} {form:?}: {}",
                    String::from_utf8_lossy(&edited.stdout)
                );
                assert_eq!(fs::read(&path).unwrap(), wrapper);
                // The save is a plain single-file document.
                let (code, report) = info(&saved);
                assert_eq!(code, Some(0));
                assert!(report.get("감싼 형태").is_none());
                let verified = run(&[
                    "verify".as_ref(),
                    path.as_ref(),
                    saved.as_ref(),
                    "--expect".as_ref(),
                    ops_path.as_ref(),
                    "--json".as_ref(),
                ]);
                let report: Value = serde_json::from_slice(&verified.stdout).unwrap();
                assert_eq!(verified.status.code(), Some(0), "{name} {form:?} {report}");
                if target != 0 {
                    assert_eq!(report["L0"], false);
                    for level in ["L1", "L2", "L3"] {
                        assert_eq!(report[level], true, "{report}");
                    }
                    let text = run(&["text".as_ref(), saved.as_ref()]);
                    assert!(String::from_utf8_lossy(&text.stdout).contains("편집 예시"));
                }
                // The wrapper itself is never rewritten.
                let in_place = run(&[
                    "edit".as_ref(),
                    path.as_ref(),
                    "--in-place".as_ref(),
                    "--ops".as_ref(),
                    ops_path.as_ref(),
                    "--json".as_ref(),
                ]);
                assert_eq!(in_place.status.code(), Some(5));
                assert!(String::from_utf8_lossy(&in_place.stdout).contains("wrapped-in-place"));
                assert_eq!(fs::read(&path).unwrap(), wrapper);
            }
        }
    }
}

#[test]
fn ambiguous_damaged_and_oversized_wrappers_exit_with_stable_codes() {
    let temp = Temp::new();
    let plain = fixture("text.numbers");
    let mut two = items(&plain, Form::File, "하나.numbers", true).unwrap();
    two.extend(items(&plain, Form::Folder, "둘.numbers", true).unwrap());
    let mut wrong_crc = Owned::new("doc.numbers", &plain, true);
    wrong_crc.crc ^= 1;
    let mut huge = Owned::new("doc.numbers", &plain, true);
    huge.size = u32::MAX - 1;
    let cut = Owned::new("doc.numbers", &plain[..plain.len() - 40], true);
    for (name, bytes, code, message) in [
        ("several.zip", zip(&two).unwrap(), 3, "여러 개"),
        ("crc.zip", zip(&[wrong_crc]).unwrap(), 4, "CRC"),
        ("huge.zip", zip(&[huge]).unwrap(), 4, "크기 제한"),
        ("cut.zip", zip(&[cut]).unwrap(), 4, "손상"),
    ] {
        let path = temp.0.join(name);
        fs::write(&path, bytes).unwrap();
        let (exit, report) = info(&path);
        assert_eq!(exit, Some(code), "{name}");
        let error = report["오류"].as_str().unwrap();
        assert!(error.contains(message), "{name}: {error}");
        assert!(!error.contains("doc.numbers") && !error.contains("하나"));
        let out = temp.0.join(format!("{name}-out"));
        for args in [
            vec!["text".as_ref(), path.as_os_str()],
            vec!["media-check".as_ref(), path.as_os_str()],
            vec![
                "export".as_ref(),
                path.as_os_str(),
                "--sheet".as_ref(),
                "all".as_ref(),
                "--format".as_ref(),
                "svg".as_ref(),
                "--media".as_ref(),
                "none".as_ref(),
                "-o".as_ref(),
                out.as_os_str(),
            ],
            vec![
                "edit".as_ref(),
                path.as_os_str(),
                "-o".as_ref(),
                out.as_os_str(),
                "--move".as_ref(),
                "101".as_ref(),
                "1".as_ref(),
                "1".as_ref(),
            ],
        ] {
            let output = run(&args);
            assert!(
                matches!(output.status.code(), Some(3 | 4)),
                "{name} {:?}",
                output.status
            );
        }
        assert!(!out.exists());
    }
    // An archive without a document keeps the existing diagnosis.
    let path = temp.0.join("other.zip");
    fs::write(
        &path,
        zip(&[Owned::new("읽어 주세요.txt", b"x", true)]).unwrap(),
    )
    .unwrap();
    let (exit, report) = info(&path);
    assert_eq!(exit, Some(3));
    assert_eq!(report["형식"], "알 수 없음");
    assert!(report.get("감싼 형태").is_none());
}
