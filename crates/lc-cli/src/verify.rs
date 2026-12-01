use super::edit::{error_exit, failure, read_ops};
use lc_container::{FileSource, Package};
use std::{ffi::OsString, path::PathBuf};

pub(super) fn run(args: impl Iterator<Item = OsString>) -> u8 {
    let args: Vec<_> = args.collect();
    let json = args.iter().any(|a| a == "--json");
    let usage = || {
        failure(
            json,
            2,
            "usage",
            "사용법: leafcanvas verify <원본> <저장본> [--expect <연산.json>] [--json]; 실험적 글 검증은 --experimental-text, 발표 이동 검증은 --experimental-move를 지정하며 둘 다 --expect가 필요합니다.",
        )
    };
    let mut paths = Vec::new();
    let mut expected = None;
    let mut experimental_text = false;
    let mut experimental_move = false;
    let mut experimental_resize = false;
    let mut placement = false;
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.to_str() {
            Some("--json") => {}
            Some("--experimental-text") if !experimental_text => experimental_text = true,
            Some("--experimental-placement") if !placement => placement = true,
            Some("--experimental-resize") if !experimental_resize => experimental_resize = true,
            Some("--experimental-move") if !experimental_move => experimental_move = true,
            Some("--expect") if expected.is_none() => {
                let Some(v) = iter.next() else {
                    return usage();
                };
                expected = Some(PathBuf::from(v));
            }
            _ if !arg.to_string_lossy().starts_with('-') && paths.len() < 2 => {
                paths.push(PathBuf::from(arg))
            }
            _ => return usage(),
        }
    }
    let experimental = experimental_text || experimental_move || experimental_resize || placement;
    if paths.len() != 2
        || experimental && expected.is_none()
        || placement && experimental_resize
        || (placement || experimental_resize) && (experimental_text || experimental_move)
        || experimental_text && experimental_move
    {
        return usage();
    }
    if experimental {
        let kind = lc_model::DocumentKind::from_path(&paths[0]);
        if kind == lc_model::DocumentKind::Unknown
            || lc_model::DocumentKind::from_path(&paths[1]) != kind
            || (experimental_move || experimental_resize || placement)
                && kind != lc_model::DocumentKind::Presentation
        {
            return failure(
                json,
                5,
                "experimental-kind-mismatch",
                if experimental_move {
                    "실험적 발표 이동 검증은 .key 원본과 .key 저장본이 필요합니다."
                } else if experimental_resize {
                    "실험적 발표 그림 크기 변경 검증은 .key 원본과 .key 저장본이 필요합니다."
                } else if placement {
                    "실험적 발표 그림 배치 검증은 .key 원본과 .key 저장본이 필요합니다."
                } else {
                    "실험적 글 검증은 .pages 또는 .key 원본과 같은 종류의 확장자를 가진 저장본이 필요합니다."
                },
            );
        }
        for path in &paths {
            match super::dump::allow_content(path) {
                Ok(()) => {}
                Err(4) => return failure(json, 4, "input-io", "검증할 파일을 열 수 없습니다."),
                Err(_) => {
                    return failure(
                        json,
                        5,
                        "privacy-protected",
                        if experimental_move {
                            "샘플의 실험적 발표 이동 검증은 로컬 검증 실행기에서만 허용합니다."
                        } else if experimental_resize {
                            "샘플의 실험적 발표 그림 크기 변경 검증은 로컬 검증 실행기에서만 허용합니다."
                        } else if placement {
                            "샘플의 실험적 발표 그림 배치 검증은 로컬 검증 실행기에서만 허용합니다."
                        } else {
                            "샘플의 실험적 글 검증은 로컬 검증 실행기에서만 허용합니다."
                        },
                    );
                }
            }
        }
    }
    let ops = match expected {
        Some(p) => match read_ops(&p) {
            Ok(v) => Some(v),
            Err(()) => {
                return failure(json, 2, "invalid-ops", "예상 연산 JSON을 읽을 수 없습니다.");
            }
        },
        None => None,
    };
    if experimental_move
        && ops.as_ref().is_none_or(|ops| {
            ops.is_empty()
                || !ops
                    .iter()
                    .all(|op| matches!(op, lc_edit::EditOp::Move { .. }))
        })
    {
        return failure(
            json,
            5,
            "experimental-move-only",
            "실험적 발표 이동 검증에는 이동 연산만 담긴 비어 있지 않은 예상 연산 JSON이 필요합니다.",
        );
    }
    let original = match FileSource::open(&paths[0]) {
        Ok(v) => v,
        Err(_) => return failure(json, 4, "input-io", "원본 파일을 열 수 없습니다."),
    };
    let saved = match FileSource::open(&paths[1]) {
        Ok(v) => v,
        Err(_) => return failure(json, 4, "input-io", "저장본 파일을 열 수 없습니다."),
    };
    // A wrapped original is compared as its rebuilt single-file document.
    let (original, original_package) = match lc_container::Opened::new(Box::new(original), false) {
        Ok(v) => {
            paths[0] = v.document_path(&paths[0]);
            (v.source, v.package)
        }
        Err(_) => return failure(json, 4, "invalid-package", "원본 문서를 읽을 수 없습니다."),
    };
    let saved_package = match Package::open(&saved) {
        Ok(v) => v,
        Err(_) => {
            return failure(
                json,
                4,
                "invalid-package",
                "저장본 문서를 읽을 수 없습니다.",
            );
        }
    };
    let verified = if experimental_text {
        let Some(ops) = ops.as_deref() else {
            return usage();
        };
        lc_edit::verify::verify_layout_text(
            &original,
            &original_package,
            &saved,
            &saved_package,
            ops,
            &paths[0],
        )
    } else if placement {
        let Some(ops) = ops.as_deref() else {
            return usage();
        };
        lc_edit::verify::verify_layout_placement(
            &original,
            &original_package,
            &saved,
            &saved_package,
            ops,
            &paths[0],
        )
    } else if experimental_resize {
        let Some(ops) = ops.as_deref() else {
            return usage();
        };
        lc_edit::verify::verify_layout_resize(
            &original,
            &original_package,
            &saved,
            &saved_package,
            ops,
            &paths[0],
        )
    } else if experimental_move {
        let Some(ops) = ops.as_deref() else {
            return usage();
        };
        lc_edit::verify::verify_layout_move(
            &original,
            &original_package,
            &saved,
            &saved_package,
            ops,
            &paths[0],
        )
    } else {
        lc_edit::verify::verify(
            &original,
            &original_package,
            &saved,
            &saved_package,
            ops.as_deref(),
        )
    };
    let report = match verified {
        Ok(v) => v,
        Err(e) => {
            return failure(
                json,
                error_exit(&e),
                e.code(),
                "저장 검증 중 문서를 해석할 수 없습니다.",
            );
        }
    };
    let exit = if report.passed() { 0 } else { 5 };
    if json {
        println!(
            "{}",
            serde_json::json!({"L0":report.l0,"L1":report.l1,"L2":report.l2,"L3":report.l3,"변경항목수":report.changed_entries,"종료코드":exit})
        );
    } else {
        let label = |v: Option<bool>| match v {
            Some(true) => "통과",
            Some(false) => "실패",
            None => "예상 연산 필요",
        };
        println!(
            "L0: {} / L1: {} / L2: {} / L3: {} / 변경 항목: {}",
            label(Some(report.l0)),
            label(Some(report.l1)),
            label(report.l2),
            label(report.l3),
            report.changed_entries
        );
    }
    exit
}
