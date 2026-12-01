use lc_container::{FileSource, Format, Package};
use lc_edit::EditOp;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

pub(super) fn failure(json: bool, exit: u8, code: &str, message: &str) -> u8 {
    if json {
        println!(
            "{}",
            serde_json::json!({"오류":message,"코드":code,"종료코드":exit})
        );
    } else {
        eprintln!("{message} ({code})");
    }
    exit
}

pub(super) fn error_exit(error: &lc_edit::Error) -> u8 {
    match error {
        lc_edit::Error::Refused { .. } => 5,
        lc_edit::Error::Container(lc_container::Error::Unsupported(_)) => 3,
        lc_edit::Error::Container(_) => 4,
    }
}

pub(super) fn read_ops(path: &Path) -> Result<Vec<EditOp>, ()> {
    // Do not include serde diagnostics: they can contain the supplied text.
    let file = std::fs::File::open(path).map_err(|_| ())?;
    if file.metadata().map_err(|_| ())?.len() > 16 * 1024 * 1024 {
        return Err(());
    }
    let ops: Vec<EditOp> = serde_json::from_reader(file).map_err(|_| ())?;
    if ops.len() > 100_000 {
        return Err(());
    }
    Ok(ops)
}

fn resolved_output(path: &Path) -> Result<PathBuf, ()> {
    if path.exists() {
        return path.canonicalize().map_err(|_| ());
    }
    let name = path.file_name().ok_or(())?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Ok(parent.canonicalize().map_err(|_| ())?.join(name))
}
fn same_path(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

pub(super) fn run(args: impl Iterator<Item = OsString>) -> u8 {
    let args: Vec<_> = args.collect();
    let json = args.iter().any(|a| a == "--json");
    let usage = || {
        failure(
            json,
            2,
            "usage",
            "사용법: leafcanvas edit <입력> -o <출력> --ops <연산.json> [--json] 또는 --move <ID> <dx> <dy> 또는 --set-text <ID> <글> [--collapse-runs]; 입력 덮어쓰기는 --in-place를 사용하세요. 문서·발표 글은 --experimental-text, 발표 이동은 --experimental-move로 새 사본에만 실험할 수 있습니다.",
        )
    };
    let mut input = None;
    let mut output = None;
    let mut ops_file = None;
    let mut ops = Vec::new();
    let mut in_place = false;
    let mut collapse = false;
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
            Some("--in-place") if !in_place => in_place = true,
            Some("--collapse-runs") if !collapse => collapse = true,
            Some("-o" | "--output") if output.is_none() => {
                let Some(value) = iter.next() else {
                    return usage();
                };
                output = Some(PathBuf::from(value));
            }
            Some("--ops") if ops_file.is_none() => {
                let Some(value) = iter.next() else {
                    return usage();
                };
                ops_file = Some(PathBuf::from(value));
            }
            Some("--move") => {
                let parsed = (|| {
                    let id = iter.next()?.to_str()?.parse::<u64>().ok()?;
                    let dx = iter.next()?.to_str()?.parse::<f64>().ok()?;
                    let dy = iter.next()?.to_str()?.parse::<f64>().ok()?;
                    (dx.is_finite() && dy.is_finite()).then_some(EditOp::Move { id, dx, dy })
                })();
                let Some(op) = parsed else {
                    return usage();
                };
                ops.push(op);
            }
            Some("--set-text") => {
                let Some(id) = iter
                    .next()
                    .and_then(|v| v.to_str().and_then(|v| v.parse::<u64>().ok()))
                else {
                    return usage();
                };
                let Some(text) = iter.next().and_then(|v| v.into_string().ok()) else {
                    return usage();
                };
                ops.push(EditOp::SetText {
                    id,
                    text,
                    collapse_runs: false,
                });
            }
            _ if !arg.to_string_lossy().starts_with('-') && input.is_none() => {
                input = Some(PathBuf::from(arg))
            }
            _ => return usage(),
        }
    }
    let Some(input) = input else {
        return usage();
    };
    if placement && experimental_resize
        || (placement || experimental_resize)
            && (experimental_text || experimental_move || collapse || ops_file.is_none())
        || experimental_move && (experimental_text || collapse)
    {
        return usage();
    }
    let experimental = experimental_text || experimental_move || experimental_resize || placement;
    if experimental && (in_place || output.is_none()) {
        return failure(
            json,
            2,
            "usage",
            if experimental_move {
                "실험적 발표 이동은 -o로 새 사본의 경로를 지정해야 합니다. --in-place는 사용할 수 없습니다."
            } else if experimental_resize {
                "실험적 발표 그림 크기 변경은 -o로 새 사본의 경로를 지정해야 합니다. --in-place는 사용할 수 없습니다."
            } else if placement {
                "실험적 발표 그림 배치은 -o로 새 사본의 경로를 지정해야 합니다. --in-place는 사용할 수 없습니다."
            } else {
                "실험적 글 편집은 -o로 새 사본의 경로를 지정해야 합니다. --in-place는 사용할 수 없습니다."
            },
        );
    }
    if in_place && output.is_some()
        || !in_place && output.is_none()
        || ops_file.is_some() && !ops.is_empty()
        || ops_file.is_none() && ops.is_empty()
    {
        return usage();
    }
    match super::dump::allow_content(&input) {
        Ok(()) => {}
        Err(4) => return failure(json, 4, "input-io", "입력 파일을 열 수 없습니다."),
        Err(_) => {
            return failure(
                json,
                5,
                "privacy-protected",
                "샘플 편집은 로컬 검증 실행기에서만 허용합니다.",
            );
        }
    }
    if !experimental && lc_model::DocumentKind::from_path(&input) != lc_model::DocumentKind::Unknown
    {
        return failure(json, 5, "kind-read-only", "이 문서 종류는 읽기 전용입니다.");
    }
    let input = match input.canonicalize() {
        Ok(v) => v,
        Err(_) => return failure(json, 4, "input-io", "입력 파일을 열 수 없습니다."),
    };
    let output = output.unwrap_or_else(|| input.clone());
    let output = match resolved_output(&output) {
        Ok(v) => v,
        Err(_) => return failure(json, 4, "output-io", "출력 폴더를 확인할 수 없습니다."),
    };
    if experimental {
        let kind = lc_model::DocumentKind::from_path(&input);
        if kind == lc_model::DocumentKind::Unknown
            || lc_model::DocumentKind::from_path(&output) != kind
            || (experimental_move || experimental_resize || placement)
                && kind != lc_model::DocumentKind::Presentation
        {
            return failure(
                json,
                5,
                "experimental-kind-mismatch",
                if experimental_move {
                    "실험적 발표 이동은 .key 원본에서 새 .key 사본으로만 저장할 수 있습니다."
                } else if experimental_resize {
                    "실험적 발표 그림 크기 변경은 .key 원본에서 새 .key 사본으로만 저장할 수 있습니다."
                } else if placement {
                    "실험적 발표 그림 배치은 .key 원본에서 새 .key 사본으로만 저장할 수 있습니다."
                } else {
                    "실험적 글 편집은 .pages 또는 .key 원본과 같은 종류의 확장자로 저장해야 합니다."
                },
            );
        }
        if output.exists() {
            return failure(
                json,
                5,
                "output-exists",
                if experimental_move {
                    "실험적 발표 이동은 기존 파일을 덮어쓰지 않습니다. 새 출력 경로를 지정하세요."
                } else if experimental_resize {
                    "실험적 발표 그림 크기 변경은 기존 파일을 덮어쓰지 않습니다. 새 출력 경로를 지정하세요."
                } else if placement {
                    "실험적 발표 그림 배치은 기존 파일을 덮어쓰지 않습니다. 새 출력 경로를 지정하세요."
                } else {
                    "실험적 글 편집은 기존 파일을 덮어쓰지 않습니다. 새 출력 경로를 지정하세요."
                },
            );
        }
    }
    let output_boundary = if output.exists() {
        output.as_path()
    } else {
        output.parent().unwrap_or(Path::new("."))
    };
    if super::dump::allow_content(output_boundary).is_err() {
        return failure(
            json,
            5,
            "privacy-protected",
            "샘플 폴더 안에는 편집본을 저장할 수 없습니다.",
        );
    }
    if same_path(&input, &output) && !in_place {
        return failure(
            json,
            5,
            "input-overwrite",
            "원본 덮어쓰기는 --in-place가 필요합니다.",
        );
    }
    if let Some(path) = ops_file {
        let invalid_ops = || failure(json, 2, "invalid-ops", "편집 연산 JSON을 읽을 수 없습니다.");
        let Ok(path) = path.canonicalize() else {
            return invalid_ops();
        };
        let Ok(loaded_ops) = read_ops(&path) else {
            return invalid_ops();
        };
        if same_path(&path, &output) {
            return failure(
                json,
                5,
                "ops-overwrite",
                "편집 연산 파일에는 편집본을 저장할 수 없습니다.",
            );
        }
        ops = loaded_ops;
    }
    if collapse {
        for op in &mut ops {
            if let EditOp::SetText { collapse_runs, .. } = op {
                *collapse_runs = true;
            }
        }
    }
    if experimental_text
        && (ops.is_empty() || !ops.iter().all(|op| matches!(op, EditOp::SetText { .. })))
    {
        return failure(
            json,
            5,
            "experimental-text-only",
            "실험적 문서·발표 편집은 확인된 기존 글의 변경만 지원합니다. 이동·추가·삭제는 지원하지 않습니다.",
        );
    }
    if experimental_move
        && (ops.is_empty() || !ops.iter().all(|op| matches!(op, EditOp::Move { .. })))
    {
        return failure(
            json,
            5,
            "experimental-move-only",
            "실험적 발표 이동은 확인된 주 슬라이드 객체의 이동만 지원합니다. 글 변경·추가·삭제는 지원하지 않습니다.",
        );
    }
    let source = match FileSource::open(&input) {
        Ok(v) => v,
        Err(_) => return failure(json, 4, "input-io", "입력 파일을 열 수 없습니다."),
    };
    let opened = match lc_container::Opened::new(Box::new(source), false) {
        Ok(v) => v,
        Err(lc_container::Error::Unsupported(reason)) if reason.starts_with("zip ") => {
            return failure(
                json,
                3,
                "unsupported-format",
                "zip 안에 문서가 여러 개 있거나 구조가 달라 열 수 없습니다.",
            );
        }
        Err(_) => return failure(json, 4, "invalid-package", "입력 문서를 읽을 수 없습니다."),
    };
    // The wrapper itself is never rewritten; an edited copy is a plain document.
    if opened.wrapped() && same_path(&input, &output) {
        return failure(
            json,
            5,
            "wrapped-in-place",
            "zip으로 감싼 문서는 제자리에 저장할 수 없습니다. -o로 새 파일을 지정해 주세요.",
        );
    }
    let input = opened.document_path(&input);
    let (source, package) = (opened.source, opened.package);
    if !matches!(package.format(), Format::Iwa | Format::LegacyXml) {
        return failure(
            json,
            3,
            "unsupported-format",
            "현재 편집을 지원하지 않는 문서 형식입니다.",
        );
    }
    let document = match if package.format() == Format::LegacyXml {
        lc_legacy::read::load(&source, &package).map(Some)
    } else {
        super::load_document(&source, &package, &input)
    } {
        Ok(Some(document)) => document,
        Ok(None) => {
            return failure(
                json,
                3,
                "unsupported-format",
                "현재 편집을 지원하지 않는 문서 형식입니다.",
            );
        }
        Err(_) => {
            return failure(
                json,
                4,
                "invalid-document",
                "입력 문서를 해석할 수 없습니다.",
            );
        }
    };
    if !experimental && document.kind != lc_model::DocumentKind::Spreadsheet {
        return failure(json, 5, "kind-read-only", "이 문서 종류는 읽기 전용입니다.");
    }
    let planned = if experimental_text {
        lc_edit::plan_layout_text(&source, &package, &ops, &input)
    } else if placement {
        lc_edit::plan_layout_placement(&source, &package, &ops, &input)
    } else if experimental_resize {
        lc_edit::plan_layout_resize(&source, &package, &ops, &input)
    } else if experimental_move {
        lc_edit::plan_layout_move(&source, &package, &ops, &input)
    } else {
        lc_edit::plan_with_path(&source, &package, &ops, &input)
    };
    let plan = match planned {
        Ok(v) => v,
        Err(e) => {
            let message = match e.code() {
                "kind-read-only" => "이 문서 종류는 읽기 전용입니다.",
                "no-safe-exemplar" => {
                    "안전하게 본뜰 객체가 없어 추가할 수 없습니다. 최소 구성 저장은 실제 앱 확인에 실패하여 차단되었습니다."
                }
                "locked" => "잠긴 객체입니다. 먼저 잠금을 풀어 주세요.",
                "group-child" => "그룹 안의 개별 객체는 편집할 수 없습니다.",
                "merge-archive" => "병합 또는 중복 기록이 있는 객체는 편집할 수 없습니다.",
                "locked-content" => "보호된 글 내용은 편집할 수 없습니다.",
                "mixed-run" => "서식이 섞인 글입니다. --collapse-runs로 서식 합치기를 명시하세요.",
                "formula-cell" => "수식 셀은 편집할 수 없습니다.",
                "out-of-domain" => "편집 값이 허용 범위를 벗어났습니다.",
                "no-evidence" => "쓰기 근거가 없는 대상 또는 연산입니다.",
                _ => "편집을 거절했습니다. 객체 상태와 지원 범위를 확인하세요.",
            };
            return failure(json, error_exit(&e), e.code(), message);
        }
    };
    let written = if placement {
        publish_placement(&source, &package, &plan.save, &ops, &input, &output)
    } else if experimental {
        plan.save.write_atomic_new(&source, &output)
    } else {
        plan.save.write_atomic(&source, &output)
    };
    if written.is_err() {
        return failure(
            json,
            4,
            "save-io",
            "편집본 저장에 실패했습니다. 원본을 보관하세요.",
        );
    }
    if json {
        println!(
            "{}",
            serde_json::json!({"저장":true,"연산수":ops.len(),"수정객체수":plan.dirty_objects.len(),"수정항목수":plan.dirty_entries.len(),"미리보기":"이전 상태","L4":"unconfirmed","생성경로":plan.creation_paths.iter().map(|p| serde_json::json!({"객체":p.id,"방식":if p.path=="clone" {"본뜸"}else {"최소 구성"},"종류":if p.kind=="text" {"글상자"}else {"이미지"}})).collect::<Vec<_>>()})
        );
    } else {
        println!(
            "저장 완료 / 연산: {} / 수정 객체: {} / 수정 항목: {}\n미리보기는 이전 상태입니다. 실제 앱 열기 확인은 대기 중입니다.",
            ops.len(),
            plan.dirty_objects.len(),
            plan.dirty_entries.len()
        );
        for creation in &plan.creation_paths {
            println!(
                "새 객체 {} / {}",
                creation.id,
                if creation.path == "clone" {
                    "본뜸"
                } else {
                    "최소 구성"
                }
            );
        }
    }
    0
}

// Verify the staged copy and publish from the same open file handle.
fn publish_placement(
    source: &dyn lc_container::ByteSource,
    package: &Package,
    plan: &lc_container::SavePlan,
    ops: &[EditOp],
    input: &Path,
    output: &Path,
) -> lc_container::Result<()> {
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| lc_container::Error::Limit)?
        .as_nanos();
    let sibling =
        output.with_file_name(format!(".lc-placement-{}-{stamp}.tmp", std::process::id()));
    plan.write_atomic_new(source, &sibling)?;
    let result = (|| {
        let saved = FileSource::open(&sibling)?;
        let parsed = Package::open(&saved)?;
        let check =
            lc_edit::verify::verify_layout_placement(source, package, &saved, &parsed, ops, input)
                .map_err(|_| lc_container::Error::Corrupt("배치 검증 실패"))?;
        if check.l0 || !check.l1 || check.l2 != Some(true) || check.l3 != Some(true) {
            return Err(lc_container::Error::Corrupt("배치 검증 실패"));
        }
        let len = lc_container::ByteSource::len(&saved)?;
        lc_container::SavePlan::unchanged(len).write_atomic_new(&saved, output)
    })();
    if let Err(error) = fs::remove_file(sibling)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("임시 검증 파일을 정리하지 못했습니다.");
    }
    result
}
