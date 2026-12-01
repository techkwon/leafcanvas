//! Privacy-preserving Phase 11 acceptance; outputs contain counts only.
use lc_container::{FileSource, Package};
use lc_edit::EditOp;
use lc_legacy::read::Legacy;
use std::{fs, path::Path, time::Instant};
const TEXT: &str = "검증 답안 & < > \" 한글😀\n둘째 줄";

pub(crate) fn candidates(legacy: &Legacy) -> Vec<(&'static str, Vec<EditOp>)> {
    let d = &legacy.document;
    let top: Vec<_> = d
        .drawables
        .values()
        .filter(|d| d.observation.parent.is_none())
        .collect();
    let movement = top
        .iter()
        .filter(|d| d.observation.geometry.is_some())
        .map(|d| EditOp::Move {
            id: d.id,
            dx: 10.,
            dy: 10.,
        })
        .collect();
    let resize = top
        .iter()
        .filter_map(|d| {
            d.observation.geometry.map(|g| EditOp::Resize {
                id: d.id,
                w: g.size[0] + 10.,
                h: g.size[1] + 10.,
            })
        })
        .collect();
    let text = top
        .iter()
        .filter(|draw| d.text_owners.contains_key(&draw.id))
        .map(|draw| EditOp::SetText {
            id: draw.id,
            text: TEXT.into(),
            collapse_runs: true,
        })
        .collect();
    let cells = d
        .tables
        .values()
        .flat_map(|t| {
            t.cells
                .iter()
                .filter(|(_, c)| matches!(c.value, lc_model::table::CellValue::Text(_)))
                .map(|(&(row, col), _)| EditOp::SetCell {
                    table: t.id,
                    row,
                    col,
                    value: serde_json::json!(TEXT),
                })
        })
        .collect();
    let delete = top.iter().map(|d| EditOp::Delete { id: d.id }).collect();
    let add_text = d
        .sheets
        .iter()
        .map(|s| EditOp::AddTextBox {
            sheet: s.id,
            x: -20.,
            y: 15000.,
            w: 160.,
            h: 70.,
            text: TEXT.into(),
        })
        .collect();
    let add_image = d
        .sheets
        .iter()
        .map(|s| EditOp::AddImage {
            sheet: s.id,
            x: -10.,
            y: 12000.,
            w: 32.,
            h: 24.,
            source: lc_edit::ImageSource::Bytes(lc_fixtures::media::png()),
        })
        .collect();
    vec![
        ("Move", movement),
        ("Resize", resize),
        ("SetText", text),
        ("SetCell", cells),
        ("Delete", delete),
        ("AddTextBox", add_text),
        ("AddImage", add_image),
    ]
}
pub fn check(
    source: &FileSource,
    package: &Package,
    legacy: &Legacy,
    key: &str,
) -> Result<(), String> {
    let temp = crate::local::Temporary::new()?;
    let mut passed = 0;
    for (name, options) in candidates(legacy) {
        let eligible: Vec<_> = options
            .iter()
            .filter(|op| lc_edit::legacy::eligibility(legacy, op).is_none())
            .collect();
        let Some(op) = eligible.first() else {
            if options.is_empty() {
                println!("SHA={key} 구형{name}=해당없음 대상=0");
                continue;
            }
            return Err(format!("구형 필수 연산 쓰기 근거 또는 대상 없음: {name}"));
        };
        let ops = vec![(**op).clone()];
        let plan = lc_edit::plan(source, package, &ops)
            .map_err(|e| format!("구형 {name} 계획 실패: {}", e.code()))?;
        let output = temp.dir.join("legacy-edited.numbers");
        plan.save
            .write_atomic(source, &output)
            .map_err(|_| "구형 편집 저장 실패")?;
        let saved = FileSource::open(&output).map_err(|_| "구형 저장본 열기 실패")?;
        let after = Package::open(&saved).map_err(|_| "구형 저장본 구조 오류")?;
        let report = lc_edit::verify::verify(source, package, &saved, &after, Some(&ops))
            .map_err(|e| format!("구형 {name} 검증 오류: {}", e.code()))?;
        if !report.l1 || report.l2 != Some(true) || report.l3 != Some(true) {
            return Err(format!(
                "구형 {name} L1–L3 실패: {} {} {}",
                report.l1,
                report.l2 == Some(true),
                report.l3 == Some(true)
            ));
        }
        drop(saved);
        fs::remove_file(&output).map_err(|_| "구형 편집 임시 파일 삭제 실패")?;
        println!(
            "SHA={key} 구형{name} 가능={} 전체={} L1–L3=통과",
            eligible.len(),
            options.len()
        );
        passed += 1;
    }
    println!("SHA={key} 구형연산={passed} 새펜=v1.1보류 컨트롤=해당없음 C6=통과 C7=통과");
    fs::remove_dir_all(&temp.dir).map_err(|_| "구형 검증 임시 폴더 삭제 실패")?;
    Ok(())
}

pub fn benchmark_child(root: &Path) -> Result<(), String> {
    // Match the expected hash; never print file contents or XML attributes.
    let mut files = Vec::new();
    crate::local::paths(root, &mut files)?;
    let mut input = None;
    for path in files {
        if fs::metadata(&path)
            .map_err(|_| "구형 계측 대상 오류")?
            .len()
            == 7_063_870
            && crate::local::hash(&path)?.starts_with("sample-10")
        {
            input = Some(path);
            break;
        }
    }
    let path = input.ok_or("구형 계측 대상 없음")?;
    let started = Instant::now();
    let source = FileSource::open(path).map_err(|_| "구형 계측 입력 오류")?;
    let package = Package::open(&source).map_err(|_| "구형 계측 구조 오류")?;
    let legacy = lc_legacy::read::open(&source, &package).map_err(|_| "구형 계측 읽기 오류")?;
    let op = candidates(&legacy)
        .into_iter()
        .find(|(name, _)| *name == "SetText")
        .and_then(|(_, options)| {
            options
                .into_iter()
                .find(|op| lc_edit::legacy::eligibility(&legacy, op).is_none())
        })
        .ok_or("구형 계측 글 대상 없음")?;
    let temp = crate::local::Temporary::new()?;
    let output = temp.dir.join("legacy-performance.numbers");
    let plan = lc_edit::legacy::plan_opened(&source, &package, legacy, &[op])
        .map_err(|_| "구형 계측 계획 실패")?;
    plan.save
        .write_atomic(&source, &output)
        .map_err(|_| "구형 계측 저장 실패")?;
    let ms = started.elapsed().as_secs_f64() * 1000.;
    if fs::metadata(&output)
        .map_err(|_| "구형 계측 출력 없음")?
        .len()
        == 0
    {
        return Err("구형 계측 빈 출력".into());
    }
    fs::remove_dir_all(&temp.dir).map_err(|_| "구형 계측 임시 폴더 삭제 실패")?;
    // Parent measures the entire child lifetime, including this stricter span.
    println!("{{\"시간ms\":{ms:.2}}}");
    Ok(())
}

pub fn benchmark() -> Result<(), String> {
    let executable = std::env::current_exe().map_err(|_| "구형 계측 실행기 없음")?;
    let output = std::process::Command::new("pwsh")
        .args(["-NoProfile", "-NonInteractive", "-File"])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/Measure-LegacyEdit.ps1"))
        .arg("-Executable")
        .arg(executable)
        .output()
        .map_err(|_| "구형 저장 성능 측정 실행 실패")?;
    let result: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "구형 저장 측정 출력 오류(본문 차단)")?;
    let ms = result
        .get("중앙값ms")
        .and_then(|v| v.as_f64())
        .ok_or("구형 저장 시간 없음")?;
    let peak = result
        .get("최대작업집합바이트")
        .and_then(|v| v.as_u64())
        .ok_or("구형 저장 메모리 없음")?;
    println!(
        "구형 글편집 저장 성능: 중앙값ms={ms:.2} 최대작업집합바이트={peak} 측정횟수=5 예산ms=1500"
    );
    if !output.status.success() || ms > 1500. {
        return Err("구형 저장 성능 예산 초과".into());
    }
    Ok(())
}
