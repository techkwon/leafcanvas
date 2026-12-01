mod dump;
mod edit;
mod export;
mod info;
mod media_check;
mod text;
mod verify;
use lc_container::{Error, Package};
use std::{
    ffi::{OsStr, OsString},
    path::PathBuf,
    process::ExitCode,
};
fn load_document(
    source: &dyn lc_container::ByteSource,
    package: &Package,
    path: &std::path::Path,
) -> lc_container::Result<Option<lc_model::Document>> {
    match package.format() {
        lc_container::Format::Iwa => lc_model::document::load_with_path(source, package, path),
        lc_container::Format::LegacyXml => {
            let legacy = lc_legacy::read::open(source, package)?;
            if legacy.kind != lc_legacy::read::DocumentKind::Spreadsheet {
                return Err(Error::Unsupported("문서·발표 구형 XML 변형"));
            }
            let mut document = legacy.document;
            apply_path_kind(&mut document, path);
            Ok(Some(document))
        }
        lc_container::Format::LegacyBundle => {
            Err(Error::Unsupported("중첩 Index.zip 구형 묶음 변형"))
        }
        _ => Ok(None),
    }
}
fn apply_path_kind(document: &mut lc_model::Document, path: &std::path::Path) {
    let hint = lc_model::DocumentKind::from_path(path);
    if hint != lc_model::DocumentKind::Unknown {
        document.kind = hint;
    }
}
const HELP: &str = "사용법: leafcanvas <명령> [옵션]

명령
  info         문서 구조와 지원되지 않는 요소 확인
  dump         와이어 구조와 참조 후보 조사
  text         글상자와 표의 글 추출
  export       시트를 SVG로 내보내기
  edit         편집 연산을 적용해 저장
  verify       저장본의 변경 범위와 편집 결과 검증
  media-check  미디어 종류와 표시 가능 여부 확인

  -h, --help     도움말 보기
  -V, --version  버전 확인
  help <명령>    명령별 도움말 보기

예: leafcanvas info fixtures/synthetic/text.numbers --json";

fn usage() -> u8 {
    eprintln!("{HELP}");
    2
}

fn command_help(command: &str) -> u8 {
    let help = match command {
        "info" => {
            "사용법: leafcanvas info <파일> [--json] [--redact]

문서 형식, 시트 및 객체 개수, 지원되지 않는 요소를 확인합니다.
기본 출력에서도 본문을 가립니다. --json으로 구조화된 결과를 받습니다.

예: leafcanvas info fixtures/synthetic/text.numbers --json"
        }
        "dump" => {
            "사용법: leafcanvas dump <파일> [--entry <이름>] [--object <ID>]
                 [--type <형식 ID>] [--path <번호.번호>] [--references]
                 [--json] [--redact | --show-content]

기본 JSON 출력에서는 문자열과 바이트의 길이와 해시를 보여 줍니다.
--show-content는 보호된 경로 밖에서만 사용할 수 있습니다.
--references는 참조 후보의 개수를 표시합니다. --type은 출발 형식 ID를,
--path는 숫자 경로의 앞부분을 기준으로 후보를 고릅니다.

예: leafcanvas dump fixtures/synthetic/text.numbers --references --type 2001 --path 5.1"
        }
        "text" => {
            "사용법: leafcanvas text <파일> [--sheet <번호>] [--json]

글상자와 표의 글을 추출합니다. --sheet 번호는 1부터 시작합니다.
보호된 경로에서는 본문 추출을 거절합니다.

예: leafcanvas text fixtures/synthetic/text.numbers --sheet 1"
        }
        "export" => {
            "사용법: leafcanvas export <파일> --sheet <번호|all> --format svg -o <폴더>
                 [--media <none|link|embed>] [--primary-slides | --saved-preview]

시트 번호는 1부터 시작합니다. all은 모든 시트를 뜻합니다.
--primary-slides는 Keynote에서 구조가 확인된 주 슬라이드 순서를 사용합니다.
--saved-preview는 미지원 .pages·.key 압축 문서의 저장 미리보기 한 장을 SVG로 내보냅니다.
--saved-preview의 미디어 기본값은 embed이고, 일반 내보내기의 기본값은 none입니다.
link는 미디어 파일을 함께 만들고, embed는 SVG 안에 미디어를 넣습니다.
기존 출력 파일은 보존합니다.

예: leafcanvas export fixtures/synthetic/text.numbers --sheet 1 --format svg -o out"
        }
        "edit" => {
            "사용법: leafcanvas edit <입력> (-o <출력> | --in-place)
                 (--ops <연산.json> | --move <ID> <dx> <dy> | --set-text <ID> <글>)
                 [--collapse-runs] [--experimental-text | --experimental-move | --experimental-resize | --experimental-placement] [--json]

-o 또는 --output으로 편집본의 출력 경로를 지정합니다.
원본을 덮어쓰려면 -o 없이 --in-place를 명시합니다.
서식이 섞인 글을 수정할 때 --collapse-runs로 합치기를 승인합니다.
문서(.pages)·발표(.key)의 기존 글만 실험적으로 바꾸려면 --experimental-text를 명시합니다.
--experimental-text는 확인된 글만 지원하며 이동·추가·삭제는 거부합니다.
발표 그림의 이동과 비례 확대·축소를 한 사본에 저장하려면 --experimental-placement와 같은 그림의 Move, Resize 순서로 작성한 --ops를 사용합니다.
발표 그림의 비례 크기 변경은 --experimental-resize와 --ops로 새 사본에 저장합니다.
발표(.key) 주 슬라이드 객체의 이동만 실험하려면 --experimental-move와 --move 또는 --ops를 사용합니다.
실험 옵션 둘은 함께 사용할 수 없으며 이동 모드에는 글 변경·추가·삭제를 섞을 수 없습니다.
실험 모드는 같은 종류의 확장자를 가진 새 -o 사본만 만들며 원본·기존 파일을 덮어쓰지 않습니다.
실제 앱 호환성(L4)은 별도 확인이 필요합니다.

예: leafcanvas edit fixtures/synthetic/text.numbers -o edited.numbers --move 101 10 0"
        }
        "verify" => {
            "사용법: leafcanvas verify <원본> <저장본> [--expect <연산.json>] [--experimental-text | --experimental-move | --experimental-resize | --experimental-placement] [--json]

바이트 일치(L0)와 패키지 보존(L1)을 검사합니다. --expect를 주면
허용된 필드 변경(L2)과 편집 의도(L3)도 검증합니다.
문서·발표의 실험적 글 편집 검증에는 --experimental-text와 --expect를 함께 지정합니다.
발표 이동 검증에는 --experimental-move와 이동 연산만 담긴 --expect를 함께 지정합니다.
실험 옵션 둘은 함께 사용할 수 없으며 이동 검증은 .key 원본·저장본만 지원합니다.
원본과 저장본의 확장자는 같은 종류여야 하며 실제 앱 재열기(L4)는 별도 확인이 필요합니다.

예: leafcanvas verify fixtures/synthetic/text.numbers edited.numbers"
        }
        "media-check" => {
            "사용법: leafcanvas media-check <파일> [--json]

미디어 종류와 바로 표시할 수 있는 항목, 변환이 필요한 항목을 집계합니다.
파일 이름이나 미디어 본문은 출력하지 않습니다.

예: leafcanvas media-check fixtures/synthetic/text.numbers --json"
        }
        _ => return usage(),
    };
    println!("{help}");
    0
}

fn run(args: impl Iterator<Item = OsString>) -> u8 {
    let mut args = args.peekable();
    let command = args.next();
    let Some(command) = command.as_deref().and_then(OsStr::to_str) else {
        return usage();
    };
    match command {
        "help" | "--help" | "-h" if args.peek().is_none() => {
            println!("{HELP}");
            return 0;
        }
        "--version" | "-V" if args.peek().is_none() => {
            println!("leafcanvas {}", env!("CARGO_PKG_VERSION"));
            return 0;
        }
        "help" => {
            let topic = args.next();
            if args.peek().is_some() {
                return usage();
            }
            return topic
                .as_deref()
                .and_then(OsStr::to_str)
                .map_or_else(usage, command_help);
        }
        _ => {}
    }
    // Treat help as a standalone request. All other arguments still reach the
    // command parser, including a literal "--help" used as an edit value.
    let first = args.next();
    if matches!(
        first.as_deref().and_then(OsStr::to_str),
        Some("--help" | "-h")
    ) && args.peek().is_none()
    {
        return command_help(command);
    }
    let args = first.into_iter().chain(args);
    match command {
        "media-check" => return media_check::run(args),
        "edit" => return edit::run(args),
        "verify" => return verify::run(args),
        "text" => return text::run(args),
        "export" => return export::run(args),
        "dump" => return dump::run(args),
        "info" => {}
        _ => return usage(),
    }
    let mut path = None;
    let mut json = false;
    for arg in args {
        if arg == "--json" {
            json = true;
        } else if arg == "--redact" { /* All Phase 1 output is always redacted. */
        } else if arg.to_string_lossy().starts_with('-') || path.is_some() {
            return usage();
        } else {
            path = Some(PathBuf::from(arg));
        }
    }
    let Some(path) = path else {
        return usage();
    };
    let result = (|| -> lc_container::Result<_> {
        let opened = lc_container::Opened::path(&path, true)?;
        let wrapped = opened.wrapped();
        let path = opened.document_path(&path);
        let (source, package) = (opened.source, opened.package);
        let media = package.media_counts(&source)?;
        let legacy = if package.format() == lc_container::Format::LegacyXml {
            Some(lc_legacy::read::open(&source, &package)?)
        } else {
            None
        };
        let (document, legacy_meta) = if let Some(legacy) = legacy {
            if legacy.kind != lc_legacy::read::DocumentKind::Spreadsheet {
                return Err(Error::Unsupported("문서·발표 구형 XML 변형"));
            }
            let mut document = legacy.document;
            apply_path_kind(&mut document, &path);
            (Some(document), Some((legacy.kind, legacy.counts)))
        } else {
            (load_document(&source, &package, &path)?, None)
        };
        Ok((package, media, document, legacy_meta, wrapped))
    })();
    match result {
        Ok((package, media, document, legacy_meta, wrapped)) => {
            if json {
                if info::print_json(
                    &package,
                    &media,
                    document.as_ref(),
                    legacy_meta.as_ref(),
                    wrapped,
                )
                .is_err()
                {
                    eprintln!("정보 출력에 실패했습니다.");
                    return 4;
                }
            } else {
                println!(
                    "형식: {} / 항목: {} / IWA: {}",
                    package.format().label(),
                    package.entries.len(),
                    package.iwa_count()
                );
                if wrapped {
                    println!("감싼 형태: zip 안의 문서");
                }
                if let Some(d) = &document {
                    println!(
                        "문서종류: {} / 보기: {}",
                        d.kind.label(),
                        if d.estimated_view {
                            "추정 보기"
                        } else {
                            "일반 보기"
                        }
                    );
                    match &d.verified_layout {
                        Some(lc_model::layout::VerifiedLayout::WordBody(_)) => {
                            println!("본문 연결 확인")
                        }
                        Some(lc_model::layout::VerifiedLayout::Presentation(deck)) => {
                            println!("확인된 주 슬라이드 참조: {}개", deck.slides.len())
                        }
                        None => {}
                    }
                    println!(
                        "시트: {} / 표: {} / 그룹: {} / 이미지: {} / 미지원: {}",
                        d.sheets.len(),
                        d.count(lc_model::DrawableKind::Table),
                        d.count(lc_model::DrawableKind::Group),
                        d.count(lc_model::DrawableKind::Image),
                        d.unsupported.len()
                    );
                    let mut unsupported = std::collections::BTreeMap::new();
                    for u in &d.unsupported {
                        *unsupported
                            .entry((info::unsupported_kind(d, u), info::reason_label(u.reason)))
                            .or_insert(0usize) += 1;
                    }
                    for ((kind, reason), count) in unsupported {
                        println!("미지원 {kind} / {reason}: {count}");
                    }
                    println!("미해석 형식 ID: {:?}", d.unknown_type_ids);
                }
                for (kind, count) in media {
                    println!("미디어 {kind}: {count}");
                }
                if let Some((_, counts)) = &legacy_meta {
                    println!(
                        "구형 도형: {} / 베지어: {} / 글저장소: {} / 포스트잇: {}",
                        counts.shapes, counts.beziers, counts.text_storages, counts.sticky_notes
                    );
                }
            }
            let code = if legacy_meta.is_some() {
                0
            } else {
                package.format().exit_code()
            };
            if code == 3 {
                eprintln!(
                    "패키지 구조 변형은 지원하지 않습니다. 원래 앱에서 새 형식으로 다시 저장해 주세요."
                );
            }
            code
        }
        Err(error) => {
            let code = if matches!(error, Error::Unsupported(_)) {
                3
            } else {
                4
            };
            if json {
                println!(
                    "{}",
                    serde_json::json!({"오류":error.to_string(), "종료코드":code})
                );
            } else {
                eprintln!("{error}");
            }
            code
        }
    }
}
fn main() -> ExitCode {
    ExitCode::from(run(std::env::args_os().skip(1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unsafe_or_unknown_options() {
        for args in [
            vec!["unknown", "x"],
            vec!["info"],
            vec!["info", "x", "--show-content"],
            vec!["info", "x", "y"],
        ] {
            assert_eq!(run(args.into_iter().map(OsString::from)), 2);
        }
    }
}
