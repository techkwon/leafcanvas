//! Manual L4 preparation. Never invoked automatically by local-samples.
use crate::edit::{edit_sequence, structural_candidates, target_id, unlocked_entries};
use lc_container::{FileSource, Format, Package};
use lc_edit::EditOp;
use lc_model::{
    Document,
    table::{CellControl, CellValue},
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

fn paths(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    for item in fs::read_dir(dir).map_err(|_| "입력 폴더 읽기 실패")? {
        let item = item.map_err(|_| "입력 항목 읽기 실패")?;
        let kind = item.file_type().map_err(|_| "입력 종류 확인 실패")?;
        if kind.is_dir() {
            paths(&item.path(), out)?;
        } else if kind.is_file()
            && item
                .path()
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("numbers"))
        {
            out.push(item.path());
        }
        if out.len() > 10_000 {
            return Err("입력 파일 수 제한 초과".into());
        }
    }
    Ok(())
}
fn sha(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|_| "입력 해시 열기 실패")?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let n = file.read(&mut buffer).map_err(|_| "입력 해시 읽기 실패")?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(format!("{:x}", hash.finalize())[..12].to_owned())
}
fn contains(root: &Path, path: &Path) -> bool {
    #[cfg(windows)]
    {
        PathBuf::from(path.to_string_lossy().to_lowercase())
            .starts_with(PathBuf::from(root.to_string_lossy().to_lowercase()))
    }
    #[cfg(not(windows))]
    {
        path.starts_with(root)
    }
}
fn output_allowed(output: &Path) -> Result<(), String> {
    let mut roots = vec![crate::root().join("samples")];
    if let Some(p) = std::env::var_os("LEAFCANVAS_SAMPLES") {
        if p.is_empty() {
            return Err("샘플 보호 경로가 비어 있습니다.".into());
        }
        roots.push(PathBuf::from(p));
    }
    for root in roots {
        if root.exists()
            && contains(
                &root
                    .canonicalize()
                    .map_err(|_| "샘플 보호 경로 확인 실패")?,
                output,
            )
        {
            return Err("샘플 폴더 안에는 편집본을 저장할 수 없습니다.".into());
        }
    }
    Ok(())
}
fn candidates(doc: &Document) -> Vec<(&'static str, Vec<EditOp>)> {
    let mut move_ops = Vec::new();
    let mut resize = Vec::new();
    let mut locked = Vec::new();
    let mut text = Vec::new();
    let mut cell = Vec::new();
    let mut controls = Vec::new();
    for d in doc.drawables.values() {
        move_ops.push(EditOp::Move {
            id: d.id,
            dx: 12.,
            dy: -8.,
        });
        if let Some(g) = d.observation.geometry {
            resize.push(EditOp::Resize {
                id: d.id,
                w: g.size[0] + 4.,
                h: g.size[1] + 4.,
            });
        }
        locked.push(EditOp::SetLocked {
            id: d.id,
            locked: !d.observation.locked,
        });
    }
    for id in doc.text_owners.keys() {
        text.push(EditOp::SetText {
            id: *id,
            text: "편집 시험 😀\n둘째 줄".into(),
            collapse_runs: true,
        });
    }
    for t in doc.tables.values() {
        for (&(row, col), c) in &t.cells {
            if c.control.is_none() && !matches!(c.value, CellValue::Formula { .. }) {
                cell.push(EditOp::SetCell {
                    table: t.id,
                    row,
                    col,
                    value: serde_json::json!("셀 시험 😀"),
                });
            }
            let value = match &c.control {
                Some(CellControl::Checkbox { checked }) => Some(serde_json::json!(!checked)),
                Some(CellControl::Rating { value }) => Some(serde_json::json!((value + 1) % 6)),
                Some(CellControl::Popup {
                    option_count,
                    selected,
                }) if *option_count > 0 => Some(serde_json::json!(
                    (selected.unwrap_or(0) + 1) % option_count
                )),
                _ => None,
            };
            if let Some(value) = value {
                controls.push(EditOp::SetCellControl {
                    table: t.id,
                    row,
                    col,
                    value,
                });
            }
        }
    }
    let mut options = vec![
        ("Move", move_ops),
        ("Resize", resize),
        ("SetLocked", locked),
        ("SetText", text),
        ("SetCell", cell),
        ("SetCellControl", controls),
    ];
    options.extend(structural_candidates(doc));
    options
}
pub(crate) fn run(input: &Path, output: &Path) -> Result<(), String> {
    let input = input.canonicalize().map_err(|_| "입력 폴더 확인 실패")?;
    if !input.is_dir() {
        return Err("입력은 폴더여야 합니다.".into());
    }
    // Resolve existing ancestors before creating any output so aliases cannot bypass protection.
    let mut ancestor = output.to_path_buf();
    let mut suffix = Vec::new();
    while !ancestor.exists() {
        suffix.push(
            ancestor
                .file_name()
                .ok_or("출력 폴더 경로 오류")?
                .to_owned(),
        );
        ancestor = ancestor
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .to_path_buf();
    }
    let mut output = ancestor.canonicalize().map_err(|_| "출력 폴더 확인 실패")?;
    for name in suffix.into_iter().rev() {
        output.push(name);
    }
    output_allowed(&output)?;
    if contains(&input, &output) {
        return Err("출력 폴더는 입력 폴더 밖에 지정하세요.".into());
    }
    if output.exists()
        && fs::read_dir(&output)
            .map_err(|_| "출력 폴더 읽기 실패")?
            .next()
            .is_some()
    {
        return Err("출력 폴더는 비어 있어야 합니다.".into());
    }
    let mut files = Vec::new();
    paths(&input, &mut files)?;
    files.sort();
    if files.is_empty() {
        return Err("입력 문서가 없습니다.".into());
    }
    fs::create_dir_all(&output).map_err(|_| "출력 폴더 생성 실패")?;
    let mut checklist = String::from(
        "# 실제 앱 열기 수동 확인\n\nL4 check ① pending (user)\nL4 check ② pending (user)\nL4 check ③ pending (user): 구형 저장본을 현재 앱에서 열 수 있는지 확인\n\n새 펜 생성·획100개 성능은 v1.1 보류입니다.\n\n원본을 보관하세요. 이 폴더는 수동 시험용 편집본입니다. 자동 검증 통과는 실제 앱 호환성 통과를 뜻하지 않습니다. 미리보기(QuickLook)는 갱신하지 않았으므로 이전 모습이 표시됩니다. 잠금 때문에 직접 편집할 대상이 없으면 명시적 잠금 해제→편집→다시 잠금 연산을 기록하여 마지막 잠금 상태를 보존합니다. 대상 수는 처음 편집 가능/명시적 잠금 해제 후 편집 가능/전체 후보 순서입니다.\n\n1. 아래 각 편집본을 사용자가 웹·맥·아이패드의 해당 앱에서 직접 엽니다.\n2. 복구·손상 경고 없이 열리는지 확인합니다.\n3. 실제 시트에서 해당 연산의 값과 나머지 객체 및 잠금 상태를 확인합니다. 미리보기만으로 판정하지 마세요.\n4. 통과·실패와 앱 종류/버전을 기록하고, 실패 파일은 원본과 함께 로컬에 보관합니다.\n\n| 원본 해시 | 연산 | 대상 수 (처음/해제 후/전체) | 파일 또는 사유 | L1–L3 | L4 수동 결과 |\n|---|---|---|---|---|---|\n",
    );
    let mut count = 0;
    let mut creation_counts = [0usize; 2];
    for path in files {
        let hash = sha(&path)?;
        let source = FileSource::open(&path).map_err(|_| "입력 문서 열기 실패")?;
        let package = Package::open(&source).map_err(|_| "입력 문서 해석 실패")?;
        if package.format() == Format::LegacyXml {
            let legacy =
                lc_legacy::read::open(&source, &package).map_err(|_| "구형 문서 해석 실패")?;
            for (name, options) in crate::legacy_edit::candidates(&legacy) {
                let permitted: Vec<_> = options
                    .iter()
                    .filter(|op| lc_edit::legacy::eligibility(&legacy, op).is_none())
                    .collect();
                let Some(op) = permitted.first() else {
                    checklist.push_str(&format!("| {hash} | 구형{name} | 0/0/{} | 편집 가능 대상 없음 | 해당 없음 | 해당 없음 |\n",options.len()));
                    continue;
                };
                let ops = vec![(**op).clone()];
                let plan = lc_edit::plan(&source, &package, &ops)
                    .map_err(|_| "구형 수동 확인 계획 실패")?;
                let filename = format!("{hash}-{name}.numbers");
                let destination = output.join(&filename);
                if destination.exists() {
                    return Err("중복된 입력 해시 또는 출력 파일입니다.".into());
                }
                plan.save
                    .write_atomic(&source, &destination)
                    .map_err(|_| "구형 수동 확인 저장 실패")?;
                let saved =
                    FileSource::open(&destination).map_err(|_| "구형 수동 확인 열기 실패")?;
                let after = Package::open(&saved).map_err(|_| "구형 수동 확인 구조 오류")?;
                let report = lc_edit::verify::verify(&source, &package, &saved, &after, Some(&ops))
                    .map_err(|_| "구형 수동 확인 검증 오류")?;
                if !report.passed() {
                    return Err("구형 수동 확인 L1–L3 실패".into());
                }
                fs::write(
                    output.join(format!("{hash}-{name}.ops.json")),
                    serde_json::to_vec_pretty(&ops).map_err(|_| "구형 연산 기록 오류")?,
                )
                .map_err(|_| "구형 연산 저장 오류")?;
                fs::write(
                    output.join(format!("{hash}-{name}.metadata.json")),
                    serde_json::to_vec_pretty(
                        &serde_json::json!({"operation":name,"creation_paths":plan.creation_paths}),
                    )
                    .map_err(|_| "구형 생성 경로 기록 오류")?,
                )
                .map_err(|_| "구형 생성 경로 저장 오류")?;
                checklist.push_str(&format!(
                    "| {hash} | 구형{name} | {0}/{0}/{1} | {filename} | 통과 | 대기 |\n",
                    permitted.len(),
                    options.len()
                ));
                creation_counts[0] += plan.creation_paths.len();
                count += 1;
            }
            continue;
        }
        if package.format() != Format::Iwa {
            checklist.push_str(&format!(
                "| {hash} | 전체 | n/a | 지원하지 않는 형식 | n/a | 해당 없음 |\n"
            ));
            continue;
        }
        let entries = lc_edit::read_entries(&package, &source).map_err(|_| "IWA 해석 실패")?;
        let graph = lc_edit::graph(&entries).map_err(|_| "객체 해석 실패")?;
        let doc = Document::from_graph(&graph).map_err(|_| "문서 모델 해석 실패")?;
        let options = candidates(&doc);
        let needs_unlock = options.iter().any(|(_, ops)| {
            ops.iter()
                .any(|op| lc_edit::eligibility(&graph, &doc, op) == Some("locked"))
        });
        let unlocked = if needs_unlock {
            Some(unlocked_entries(&graph, &doc)?)
        } else {
            None
        };
        let unlocked_graph = unlocked
            .as_ref()
            .map(lc_edit::graph)
            .transpose()
            .map_err(|_| "잠금 해제 객체 해석 실패")?;
        let unlocked_doc = unlocked_graph
            .as_ref()
            .map(Document::from_graph)
            .transpose()
            .map_err(|_| "잠금 해제 문서 모델 해석 실패")?;
        for (name, ops) in options {
            let label = match name {
                "Move" => "이동",
                "Resize" => "크기",
                "SetLocked" => "잠금",
                "SetText" => "글",
                "SetCell" => "셀글",
                "Delete" => "삭제",
                "AddTextBox" => "글상자추가",
                "AddImage" => "이미지추가",
                _ => "컨트롤",
            };
            let initial_count = ops
                .iter()
                .filter(|op| lc_edit::eligibility(&graph, &doc, op).is_none())
                .count();
            let unlocked_count = match (&unlocked_graph, &unlocked_doc) {
                (Some(g), Some(d)) => ops
                    .iter()
                    .filter(|op| lc_edit::eligibility(g, d, op).is_none())
                    .count(),
                _ => initial_count,
            };
            let counts = format!("{initial_count}/{unlocked_count}/{}", ops.len());
            let mut chosen = None;
            for op in &ops {
                if lc_edit::eligibility(&graph, &doc, op).is_some() {
                    continue;
                }
                match lc_edit::plan(&source, &package, std::slice::from_ref(op)) {
                    Ok(plan) => {
                        chosen = Some((vec![op.clone()], plan, false));
                        break;
                    }
                    Err(lc_edit::Error::Refused { .. }) => continue,
                    Err(_) => return Err("편집 계획 해석 실패".into()),
                }
            }
            if chosen.is_none()
                && name != "SetLocked"
                && let (Some(g), Some(d)) = (&unlocked_graph, &unlocked_doc)
            {
                for op in &ops {
                    let id = target_id(op);
                    if !doc.drawables.get(&id).is_some_and(|d| d.observation.locked)
                        || lc_edit::eligibility(g, d, op).is_some()
                    {
                        continue;
                    }
                    let sequence = edit_sequence(op, true);
                    match lc_edit::plan(&source, &package, &sequence) {
                        Ok(plan) => {
                            chosen = Some((sequence, plan, true));
                            break;
                        }
                        Err(lc_edit::Error::Refused { .. }) => continue,
                        Err(_) => return Err("명시적 잠금 해제 편집 계획 해석 실패".into()),
                    }
                }
            }
            let Some((sequence, plan, unlock_first)) = chosen else {
                checklist.push_str(&format!(
                    "| {hash} | {label} | {counts} | 편집 가능 대상 없음 | n/a | 해당 없음 |\n"
                ));
                continue;
            };
            let mut creation_metadata = Vec::new();
            for creation in &plan.creation_paths {
                match creation.path {
                    "clone" => creation_counts[0] += 1,
                    "minimal" => creation_counts[1] += 1,
                    _ => return Err("알 수 없는 생성 경로".into()),
                }
                creation_metadata.push(serde_json::json!({
                    "id": creation.id, "path": creation.path, "kind": creation.kind, "exemplar": creation.exemplar, "strategy": creation.strategy,
                }));
            }
            let name_file = format!("{hash}-{name}.numbers");
            let saved_path = output.join(&name_file);
            if saved_path.exists() {
                return Err("중복된 입력 해시 또는 출력 파일입니다.".into());
            }
            plan.save
                .write_atomic(&source, &saved_path)
                .map_err(|_| "편집본 저장 실패")?;
            let saved = FileSource::open(&saved_path).map_err(|_| "저장본 열기 실패")?;
            let saved_package = Package::open(&saved).map_err(|_| "저장본 해석 실패")?;
            let report =
                lc_edit::verify::verify(&source, &package, &saved, &saved_package, Some(&sequence))
                    .map_err(|_| "저장본 검증 실패")?;
            if !report.passed() {
                return Err("저장본 보존 검증 실패".into());
            }
            let bytes = serde_json::to_vec_pretty(&sequence).map_err(|_| "시험 연산 기록 실패")?;
            fs::write(output.join(format!("{hash}-{name}.ops.json")), bytes)
                .map_err(|_| "시험 연산 저장 실패")?;
            let metadata =
                serde_json::json!({"operation": name, "creation_paths": creation_metadata});
            fs::write(
                output.join(format!("{hash}-{name}.metadata.json")),
                serde_json::to_vec_pretty(&metadata).map_err(|_| "생성 경로 기록 실패")?,
            )
            .map_err(|_| "생성 경로 저장 실패")?;
            let lock_note = if unlock_first && name == "Delete" {
                " (명시적 잠금 해제→삭제)"
            } else if unlock_first {
                " (잠금 해제→편집→잠금 복원)"
            } else {
                ""
            };
            checklist.push_str(&format!(
                "| {hash} | {label}{lock_note} | {counts} | {name_file} | 통과 | 대기 |\n"
            ));
            count += 1;
        }
    }
    checklist.push_str(&format!(
        "\n생성 경로: clone={} minimal={}. 새 펜 생성·획100개 성능: v1.1 보류.\n",
        creation_counts[0], creation_counts[1]
    ));
    fs::write(output.join("체크리스트.md"), checklist).map_err(|_| "체크리스트 저장 실패")?;
    println!(
        "수동 확인용 편집본 {count}개 생성 / clone={} minimal={} / L4 확인 대기 / 미리보기 이전 상태",
        creation_counts[0], creation_counts[1]
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "lc-l4-synthetic-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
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
    fn synthetic_kit_has_separate_verified_copies_and_manual_preview_notice() {
        let temp = Temp::new();
        let input = temp.0.join("input");
        let out = temp.0.join("output");
        fs::create_dir(&input).unwrap();
        let text = lc_fixtures::text::build().unwrap();
        fs::write(input.join("authored-text.numbers"), &text).unwrap();
        fs::write(
            input.join("authored-table.numbers"),
            lc_fixtures::table::build().unwrap(),
        )
        .unwrap();
        fs::write(
            input.join("authored-media.numbers"),
            lc_fixtures::media::build().unwrap(),
        )
        .unwrap();
        fs::write(
            input.join("authored-legacy.numbers"),
            lc_fixtures::legacy::build().unwrap(),
        )
        .unwrap();
        run(&input, &out).unwrap();
        assert_eq!(fs::read(input.join("authored-text.numbers")).unwrap(), text);
        let checklist = fs::read_to_string(out.join("체크리스트.md")).unwrap();
        assert!(checklist.contains("L4 check ① pending (user)"));
        assert!(checklist.contains("이전 모습"));
        assert!(!checklist.contains("한글 Latin"));
        for op in [
            "Move",
            "Resize",
            "SetText",
            "SetCell",
            "SetCellControl",
            "Delete",
            "AddTextBox",
            "AddImage",
        ] {
            assert!(
                fs::read_dir(&out).unwrap().filter_map(Result::ok).any(|e| e
                    .file_name()
                    .to_string_lossy()
                    .ends_with(&format!("-{op}.numbers"))),
                "missing {op}"
            );
        }
        let files: Vec<_> = fs::read_dir(&out)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        let edited_count = files
            .iter()
            .filter(|path| path.extension().is_some_and(|ext| ext == "numbers"))
            .count();
        let metadata: Vec<_> = files
            .iter()
            .filter(|path| path.to_string_lossy().ends_with(".metadata.json"))
            .collect();
        assert_eq!(edited_count, metadata.len());
        let mut additions = 0;
        for path in metadata {
            let value: serde_json::Value =
                serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            let op = value["operation"].as_str().unwrap();
            let creations = value["creation_paths"].as_array().unwrap();
            if matches!(op, "AddTextBox" | "AddImage") {
                assert_eq!(creations.len(), 1);
                assert!(matches!(creations[0]["path"].as_str().unwrap(), "clone"));
                assert!(creations[0]["id"].as_u64().is_some());
                additions += 1;
            } else {
                assert!(creations.is_empty());
            }
        }
        assert_eq!(additions, 4);
        assert!(checklist.contains("L4 check ② pending (user)"));
        assert!(checklist.contains("생성 경로: clone="));
        assert!(checklist.contains("획100개 성능: v1.1 보류"));
        assert!(run(&input, &out).is_err());
        assert!(run(&input, &input.join("nested")).is_err());
    }

    #[test]
    fn fully_locked_synthetic_kit_explicitly_unlocks_and_restores_every_mandatory_target() {
        let temp = Temp::new();
        let input = temp.0.join("input");
        let out = temp.0.join("output");
        fs::create_dir(&input).unwrap();
        for (name, bytes) in [
            ("text.numbers", lc_fixtures::text::build().unwrap()),
            ("tables.numbers", lc_fixtures::table::build().unwrap()),
        ] {
            let package = Package::open(&bytes).unwrap();
            let entries = lc_edit::read_entries(&package, &bytes).unwrap();
            let graph = lc_edit::graph(&entries).unwrap();
            let doc = Document::from_graph(&graph).unwrap();
            let locks: Vec<_> = doc
                .drawables
                .values()
                .map(|d| EditOp::SetLocked {
                    id: d.id,
                    locked: true,
                })
                .filter(|op| lc_edit::eligibility(&graph, &doc, op).is_none())
                .collect();
            lc_edit::plan(&bytes, &package, &locks)
                .unwrap()
                .save
                .write_atomic(&bytes, input.join(name))
                .unwrap();
        }
        run(&input, &out).unwrap();
        let mut observed = std::collections::BTreeSet::new();
        for source_path in [input.join("text.numbers"), input.join("tables.numbers")] {
            let hash = sha(&source_path).unwrap();
            let source = FileSource::open(&source_path).unwrap();
            let package = Package::open(&source).unwrap();
            let entries = lc_edit::read_entries(&package, &source).unwrap();
            let graph = lc_edit::graph(&entries).unwrap();
            let doc = Document::from_graph(&graph).unwrap();
            for op_name in ["Move", "Resize", "SetText", "SetCell", "SetCellControl"] {
                let path = out.join(format!("{hash}-{op_name}.ops.json"));
                if !path.exists() {
                    continue;
                }
                observed.insert(op_name);
                let sequence: Vec<EditOp> =
                    serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
                assert_eq!(sequence.len(), 3);
                let id = target_id(&sequence[1]);
                assert!(
                    matches!(sequence[0], EditOp::SetLocked { id: first, locked: false } if first == id)
                );
                assert!(
                    matches!(sequence[2], EditOp::SetLocked { id: last, locked: true } if last == id)
                );
                assert_eq!(
                    lc_edit::eligibility(&graph, &doc, &sequence[1]),
                    Some("locked")
                );
                let saved =
                    FileSource::open(out.join(format!("{hash}-{op_name}.numbers"))).unwrap();
                let saved_package = Package::open(&saved).unwrap();
                assert!(
                    lc_edit::verify::verify(
                        &source,
                        &package,
                        &saved,
                        &saved_package,
                        Some(&sequence)
                    )
                    .unwrap()
                    .passed()
                );
                let saved_entries = lc_edit::read_entries(&saved_package, &saved).unwrap();
                let saved_graph = lc_edit::graph(&saved_entries).unwrap();
                let saved_doc = Document::from_graph(&saved_graph).unwrap();
                for (id, drawable) in &doc.drawables {
                    assert_eq!(
                        saved_doc.drawables[id].observation.locked,
                        drawable.observation.locked
                    );
                }
            }
        }
        let mut unlocked_deletions = 0;
        for source_path in [input.join("text.numbers"), input.join("tables.numbers")] {
            let hash = sha(&source_path).unwrap();
            let sequence: Vec<EditOp> = serde_json::from_slice(
                &fs::read(out.join(format!("{hash}-Delete.ops.json"))).unwrap(),
            )
            .unwrap();
            let deleted = target_id(sequence.last().unwrap());
            assert!(matches!(sequence.last().unwrap(), EditOp::Delete { id } if *id == deleted));
            let original = fs::read(source_path).unwrap();
            let saved = fs::read(out.join(format!("{hash}-Delete.numbers"))).unwrap();
            let original_package = Package::open(&original).unwrap();
            let saved_package = Package::open(&saved).unwrap();
            let original_entries = lc_edit::read_entries(&original_package, &original).unwrap();
            let saved_entries = lc_edit::read_entries(&saved_package, &saved).unwrap();
            let before = Document::from_graph(&lc_edit::graph(&original_entries).unwrap()).unwrap();
            let after = Document::from_graph(&lc_edit::graph(&saved_entries).unwrap()).unwrap();
            if before.drawables[&deleted].observation.locked {
                assert_eq!(sequence.len(), 2);
                assert!(
                    matches!(sequence[0], EditOp::SetLocked { id, locked: false } if id == deleted)
                );
                unlocked_deletions += 1;
            } else {
                assert_eq!(sequence.len(), 1);
            }
            assert!(!after.drawables.contains_key(&deleted));
            for (id, drawable) in &after.drawables {
                assert_eq!(
                    drawable.observation.locked,
                    before.drawables[id].observation.locked
                );
            }
        }
        assert!(unlocked_deletions > 0);
        assert_eq!(observed.len(), 5);
        let checklist = fs::read_to_string(out.join("체크리스트.md")).unwrap();
        assert!(checklist.contains("대상 수 (처음/해제 후/전체)"));
        assert!(checklist.contains("잠금 해제→편집→잠금 복원"));
    }
}
