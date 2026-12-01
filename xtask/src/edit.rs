//! Local-only round trips for existing and structural edits. Only counts and fixed test values leave this module.
use lc_container::{FileSource, Package};
use lc_edit::EditOp;
use lc_model::{Document, graph::Graph, table::CellControl};
use std::collections::BTreeMap;
use std::{fs, path::Path};

const TEXT: &str = "학습 답안 😀\n둘째 줄";

pub(crate) fn target_id(op: &EditOp) -> u64 {
    match op {
        EditOp::Move { id, .. }
        | EditOp::Resize { id, .. }
        | EditOp::SetLocked { id, .. }
        | EditOp::SetText { id, .. }
        | EditOp::Delete { id } => *id,
        EditOp::AddTextBox { sheet, .. } | EditOp::AddImage { sheet, .. } => *sheet,
        EditOp::SetCell { table, .. } | EditOp::SetCellControl { table, .. } => *table,
    }
}

pub(crate) fn unlocked_entries(
    graph: &Graph<'_>,
    document: &Document,
) -> Result<BTreeMap<usize, Vec<u8>>, String> {
    let unlocks: Vec<_> = document
        .drawables
        .values()
        .filter(|d| d.observation.locked)
        .map(|d| EditOp::SetLocked {
            id: d.id,
            locked: false,
        })
        .filter(|op| lc_edit::eligibility(graph, document, op).is_none())
        .collect();
    let edits = lc_edit::apply(graph, &unlocks)
        .map_err(|e| format!("명시적 잠금 해제 계획 실패: {}", e.code()))?;
    let mut streams = BTreeMap::<usize, Vec<u8>>::new();
    let mut patches = BTreeMap::<usize, BTreeMap<(usize, usize), Vec<u8>>>::new();
    let mut indices = BTreeMap::<usize, usize>::new();
    for (index, record) in graph.records.iter().enumerate() {
        let target = streams.entry(record.entry).or_default();
        lc_container::iwa::put_varint(record.raw_header.len() as u64, target);
        target.extend(record.raw_header);
        for part in &record.parts {
            target.extend(part.payload);
        }
        let local = indices.entry(record.entry).or_default();
        if let Some(body) = edits.payloads.get(&index) {
            patches
                .entry(record.entry)
                .or_default()
                .insert((*local, 0), body.clone());
        }
        *local += 1;
    }
    for (entry, changes) in patches {
        let raw = streams.get(&entry).ok_or("잠금 해제 항목 없음")?;
        let updated =
            lc_container::iwa::replace_payloads(raw, &changes).map_err(|e| e.to_string())?;
        streams.insert(entry, updated);
    }
    Ok(streams)
}

fn candidates(document: &Document) -> [Vec<EditOp>; 5] {
    let mut result: [Vec<EditOp>; 5] = std::array::from_fn(|_| Vec::new());
    for drawable in document.drawables.values() {
        if let Some(g) = drawable.observation.geometry {
            result[0].push(EditOp::Move {
                id: drawable.id,
                dx: 10.,
                dy: 10.,
            });
            result[1].push(EditOp::Resize {
                id: drawable.id,
                w: g.size[0] + 10.,
                h: g.size[1] + 10.,
            });
        }
        if document.text_owners.contains_key(&drawable.id) {
            result[2].push(EditOp::SetText {
                id: drawable.id,
                text: TEXT.into(),
                collapse_runs: true,
            });
        }
    }
    for table in document.tables.values() {
        for (&(row, col), cell) in &table.cells {
            if let Some(control) = &cell.control {
                let value = match control {
                    CellControl::Checkbox { checked } => serde_json::json!(!checked),
                    CellControl::Rating { value } => serde_json::json!((value + 1) % 6),
                    CellControl::Popup {
                        option_count,
                        selected,
                    } => {
                        if *option_count == 0 {
                            continue;
                        }
                        serde_json::json!(selected.map_or(0, |s| (s + 1) % option_count))
                    }
                };
                result[4].push(EditOp::SetCellControl {
                    table: table.id,
                    row,
                    col,
                    value,
                });
            } else {
                result[3].push(EditOp::SetCell {
                    table: table.id,
                    row,
                    col,
                    value: serde_json::json!(TEXT),
                });
            }
        }
    }
    result
}

/// Fixed authored values only; no sample media or strings are copied into output.
pub(crate) fn structural_candidates(document: &Document) -> Vec<(&'static str, Vec<EditOp>)> {
    let deletes = document
        .drawables
        .keys()
        .map(|id| EditOp::Delete { id: *id })
        .collect();
    let text = document
        .sheets
        .iter()
        .map(|sheet| EditOp::AddTextBox {
            sheet: sheet.id,
            x: -20.,
            y: 15000.,
            w: 160.,
            h: 70.,
            text: TEXT.into(),
        })
        .collect();
    let images = document
        .sheets
        .iter()
        .map(|sheet| EditOp::AddImage {
            sheet: sheet.id,
            x: -10.,
            y: 12000.,
            w: 32.,
            h: 24.,
            source: lc_edit::ImageSource::Bytes(lc_fixtures::media::png()),
        })
        .collect();
    vec![
        ("Delete", deletes),
        ("AddTextBox", text),
        ("AddImage", images),
    ]
}

/// A deleted target has no final lock to restore; other operations restore it.
pub(crate) fn edit_sequence(op: &EditOp, unlock_first: bool) -> Vec<EditOp> {
    let mut sequence = Vec::new();
    if unlock_first {
        sequence.push(EditOp::SetLocked {
            id: target_id(op),
            locked: false,
        });
    }
    sequence.push(op.clone());
    if unlock_first && !matches!(op, EditOp::Delete { .. }) {
        sequence.push(EditOp::SetLocked {
            id: target_id(op),
            locked: true,
        });
    }
    sequence
}

// Numeric evidence only: inspect bounded local raster resources, never emit names or bytes.
fn check_asset_evidence(
    source: &FileSource,
    package: &Package,
    graph: &Graph<'_>,
    key: &str,
) -> Result<(), String> {
    use lc_schema as s;
    use lc_wire::Value;
    let mut checked = 0usize;
    let mut matched = 0usize;
    for part in graph
        .records
        .iter()
        .flat_map(|r| &r.parts)
        .filter(|p| p.type_id == s::package_index::TYPE_ID)
    {
        let metadata = lc_wire::decode(part.payload).map_err(|_| "자원 근거 와이어")?;
        for asset in s::asset_catalog::ASSETS
            .values(&metadata)
            .map_err(|_| "자원 근거 목록")?
        {
            let Value::Bytes(asset) = asset else {
                return Err("자원 근거 형식".into());
            };
            let asset = lc_wire::decode(asset).map_err(|_| "자원 근거 항목")?;
            let file = s::asset_record::FILE
                .values(&asset)
                .map_err(|_| "자원 근거 위치")?;
            let hash = s::asset_write::CONTENT_HASH
                .values(&asset)
                .map_err(|_| "자원 근거 체크섬")?;
            let ([Value::Bytes(file)], [Value::Bytes(hash)]) = (file.as_slice(), hash.as_slice())
            else {
                continue;
            };
            let file = std::str::from_utf8(file).map_err(|_| "자원 근거 부호화")?;
            let entries = package.find_all(&format!("Data/{file}"));
            let [entry] = entries.as_slice() else {
                continue;
            };
            if entry.method != 0 || entry.uncompressed_size > 1024 * 1024 {
                continue;
            }
            let b = entry.read(source).map_err(|_| "자원 근거 읽기")?;
            if !matches!(lc_container::sniff(&b), "PNG" | "JPEG") {
                continue;
            }
            checked += 1;
            if *hash == lc_edit::asset_digest(&b) {
                matched += 1;
            }
        }
    }
    println!("SHA={key} 자원체크섬검사={checked} SHA1일치={matched}");
    Ok(())
}

fn check_structural(
    source: &FileSource,
    package: &Package,
    graph: &Graph<'_>,
    document: &Document,
    temp: &Path,
    key: &str,
) -> Result<(), String> {
    check_asset_evidence(source, package, graph, key)?;
    let unlocked = unlocked_entries(graph, document)?;
    let unlocked_graph = lc_edit::graph(&unlocked).map_err(|e| e.to_string())?;
    let unlocked_doc = Document::from_graph(&unlocked_graph).map_err(|e| e.to_string())?;
    let mut paths = [0usize; 2];
    for (name, options) in structural_candidates(document) {
        let initial = options
            .iter()
            .filter(|op| lc_edit::eligibility(graph, document, op).is_none())
            .count();
        let eligible = options
            .iter()
            .filter(|op| lc_edit::eligibility(&unlocked_graph, &unlocked_doc, op).is_none())
            .count();
        let mut chosen = None;
        for unlock in [false, true] {
            for op in &options {
                let (g, d) = if unlock {
                    (&unlocked_graph, &unlocked_doc)
                } else {
                    (graph, document)
                };
                if lc_edit::eligibility(g, d, op).is_some()
                    || (unlock
                        && !document
                            .drawables
                            .get(&target_id(op))
                            .is_some_and(|d| d.observation.locked))
                {
                    continue;
                }
                let sequence = edit_sequence(op, unlock);
                match lc_edit::plan(source, package, &sequence) {
                    Ok(plan) => {
                        chosen = Some((sequence, plan, unlock));
                        break;
                    }
                    Err(lc_edit::Error::Refused { .. }) => continue,
                    Err(e) => return Err(format!("구조 편집 계획 실패: {}", e.code())),
                }
            }
            if chosen.is_some() {
                break;
            }
        }
        let (ops, plan, unlock) =
            chosen.ok_or_else(|| format!("필수 구조 편집 대상 없음: {name}"))?;
        for creation in &plan.creation_paths {
            match creation.path {
                "clone" => paths[0] += 1,
                "minimal" => paths[1] += 1,
                _ => return Err("알 수 없는 생성 경로".into()),
            }
        }
        let out = temp.join(format!("structural-{name}.numbers"));
        plan.save
            .write_atomic(source, &out)
            .map_err(|e| e.to_string())?;
        let saved = FileSource::open(&out).map_err(|e| e.to_string())?;
        let saved_package = Package::open(&saved).map_err(|e| e.to_string())?;
        let report = lc_edit::verify::verify(source, package, &saved, &saved_package, Some(&ops))
            .map_err(|e| e.to_string())?;
        if !report.l1 || report.l2 != Some(true) || report.l3 != Some(true) {
            return Err(format!("구조 편집 L1–L3 실패: {name}"));
        }
        drop(saved);
        fs::remove_file(&out).map_err(|_| "구조 편집 임시 파일 삭제 실패")?;
        println!(
            "SHA={key} {name} 가능={eligible} 초기가능={initial} 전체={} 명시적잠금해제={unlock} L1–L3=통과",
            options.len()
        );
    }
    println!(
        "SHA={key} 생성 clone={} minimal={} 새펜=v1.1보류 획100개성능=보류",
        paths[0], paths[1]
    );
    Ok(())
}

pub fn first_move(graph: &Graph<'_>, document: &Document) -> Result<EditOp, String> {
    candidates(document)[0]
        .iter()
        .find(|op| lc_edit::eligibility(graph, document, op).is_none())
        .cloned()
        .ok_or_else(|| "이동 가능한 최상위 객체 없음".into())
}

pub fn benchmark_child(root: &Path) -> Result<(), String> {
    // Locate by the registered SHA prefix; never print paths or document content.
    let mut files = Vec::new();
    super::local::paths(root, &mut files)?;
    let input = files
        .into_iter()
        .max_by_key(|p| fs::metadata(p).map(|m| m.len()).unwrap_or(0))
        .ok_or("저장 성능 대상 없음")?;
    if !super::local::hash(&input)?.starts_with("sample-01") {
        return Err("저장 성능 대상 해시 불일치".into());
    }
    let source = FileSource::open(&input).map_err(|e| e.to_string())?;
    let package = Package::open(&source).map_err(|e| e.to_string())?;
    let entries = lc_edit::read_entries(&package, &source).map_err(|e| e.to_string())?;
    let graph = lc_edit::graph(&entries).map_err(|e| e.to_string())?;
    let document = Document::from_graph(&graph).map_err(|e| e.to_string())?;
    let op = first_move(&graph, &document)?;
    drop(document);
    drop(graph);
    drop(entries);
    let temp = super::local::Temporary::new()?;
    let out = temp.dir.join("save-performance.numbers");
    let plan = lc_edit::plan(&source, &package, &[op]).map_err(|e| e.to_string())?;
    plan.save
        .write_atomic(&source, &out)
        .map_err(|e| e.to_string())?;
    if fs::metadata(&out).map_err(|_| "저장 측정 출력 없음")?.len() < 90_000_000 {
        return Err("저장 측정 출력 크기 불일치".into());
    }
    fs::remove_dir_all(&temp.dir).map_err(|_| "저장 측정 임시 폴더 삭제 실패")?;
    Ok(())
}

pub fn benchmark() -> Result<(), String> {
    if !cfg!(windows) {
        return Err("저장 최대 작업 집합은 Windows에서 측정해야 합니다".into());
    }
    let executable = std::env::current_exe().map_err(|_| "저장 측정 실행 파일 없음")?;
    let output = std::process::Command::new("pwsh")
        .args(["-NoProfile", "-NonInteractive", "-File"])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/Measure-Save.ps1"))
        .arg("-Executable")
        .arg(executable)
        .output()
        .map_err(|_| "저장 성능 측정 실행 실패")?;
    let result: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "저장 성능 측정 출력 오류(본문 출력 차단)")?;
    let ms = result
        .get("중앙값ms")
        .and_then(serde_json::Value::as_f64)
        .ok_or("저장 측정 시간 없음")?;
    let peak = result
        .get("최대작업집합바이트")
        .and_then(serde_json::Value::as_u64)
        .ok_or("저장 측정 메모리 없음")?;
    println!(
        "저장 성능: 중앙값ms={ms:.2} 최대작업집합바이트={peak} 측정횟수=5 예산ms=2000 예산바이트=67108864"
    );
    if !output.status.success() || ms > 2000. || peak > 64 * 1024 * 1024 {
        return Err("저장 성능 예산 초과".into());
    }
    Ok(())
}

pub fn check(
    input: &Path,
    source: &FileSource,
    package: &Package,
    graph: &Graph<'_>,
    document: &Document,
    required: bool,
    key: &str,
) -> Result<(), String> {
    let temp = super::local::Temporary::new()?;
    let mut eligible = [0usize; 5];
    let mut totals = [0usize; 5];
    let mut tested = [0usize; 5];
    let options = candidates(document);
    let needs_unlock = options.iter().enumerate().any(|(kind, candidates)| {
        (required || kind == 0)
            && !candidates.is_empty()
            && candidates
                .iter()
                .all(|op| lc_edit::eligibility(graph, document, op).is_some())
    });
    let unlocked = if needs_unlock {
        Some(unlocked_entries(graph, document)?)
    } else {
        None
    };
    let unlocked_graph = unlocked
        .as_ref()
        .map(lc_edit::graph)
        .transpose()
        .map_err(|e| e.to_string())?;
    let unlocked_model = unlocked_graph
        .as_ref()
        .map(Document::from_graph)
        .transpose()
        .map_err(|e| e.to_string())?;
    let mut original_eligible = [0usize; 5];
    for (kind, options) in options.into_iter().enumerate() {
        totals[kind] = options.len();
        let mut permitted: Vec<_> = options
            .iter()
            .filter(|op| lc_edit::eligibility(graph, document, op).is_none())
            .collect();
        original_eligible[kind] = permitted.len();
        let mut unlock_first = false;
        if permitted.is_empty()
            && let (Some(g), Some(d)) = (&unlocked_graph, &unlocked_model)
        {
            permitted = options
                .iter()
                .filter(|op| lc_edit::eligibility(g, d, op).is_none())
                .collect();
            unlock_first = !permitted.is_empty();
        }
        eligible[kind] = permitted.len();
        if kind > 0 && !required {
            continue;
        }
        let Some(op) = permitted.first() else {
            if kind == 0 {
                return Err("이동 가능한 최상위 객체 없음".into());
            }
            continue;
        };
        let out = temp.dir.join(format!("edit-{kind}.numbers"));
        let mut ops = Vec::new();
        if unlock_first {
            ops.push(EditOp::SetLocked {
                id: target_id(op),
                locked: false,
            });
        }
        ops.push((*op).clone());
        if unlock_first {
            ops.push(EditOp::SetLocked {
                id: target_id(op),
                locked: true,
            });
        }
        let plan = lc_edit::plan(source, package, &ops).map_err(|e| {
            format!(
                "편집 계획 실패: 연산={kind} 객체={} {}",
                target_id(op),
                e.code()
            )
        })?;
        plan.save
            .write_atomic(source, &out)
            .map_err(|e| e.to_string())?;
        // The verifier checks exact expected payloads and reopened semantic values.
        let saved = FileSource::open(&out).map_err(|e| e.to_string())?;
        let saved_package = Package::open(&saved).map_err(|e| e.to_string())?;
        let report = lc_edit::verify::verify(source, package, &saved, &saved_package, Some(&ops))
            .map_err(|e| e.to_string())?;
        if !report.l1 || report.l2 != Some(true) || report.l3 != Some(true) {
            return Err(format!("편집 L1–L3 실패: 연산={kind}"));
        }
        drop(saved);
        if input == out {
            return Err("편집 원본 경로 보호 오류".into());
        }
        fs::remove_file(&out).map_err(|_| "편집 임시 파일 삭제 실패")?;
        tested[kind] = 1;
    }
    if required && !document.text_boxes.is_empty() && eligible[2] == 0 {
        return Err("필수 파일의 편집 가능한 글 저장소 없음".into());
    }
    for (index, label) in ["이동", "크기", "글", "셀글", "컨트롤"].iter().enumerate() {
        println!(
            "SHA={key} {label} 가능={} 초기가능={} 전체={} 명시적잠금해제={} L1–L3={}",
            eligible[index],
            original_eligible[index],
            totals[index],
            eligible[index] > original_eligible[index],
            if tested[index] > 0 { "통과" } else { "n/a" }
        );
    }
    if required {
        check_structural(source, package, graph, document, &temp.dir, key)?;
    }
    fs::remove_dir_all(&temp.dir).map_err(|_| "편집 임시 폴더 삭제 실패")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    #[test]
    fn fully_locked_document_requires_real_unlock_edit_relock_operations() {
        let mut stream = lc_fixtures::text::streams().unwrap();
        // This test exercises every mandatory structural op. Supply an authored
        // image exemplar instead of relying on the L4-rejected minimum fallback.
        let archives = lc_container::iwa::decode_archives(&stream).unwrap();
        let sheet = archives
            .iter()
            .position(|a| a.identifier == Some(10))
            .unwrap();
        let mut parent = archives[sheet].payloads[0].to_vec();
        let mut reference = vec![];
        lc_container::iwa::put_varint(
            u64::from(lc_schema::reference::ID.number) << 3,
            &mut reference,
        );
        lc_container::iwa::put_varint(900, &mut reference);
        lc_container::iwa::put_varint(
            (u64::from(lc_schema::sheet_root::DRAWABLES.number) << 3) | 2,
            &mut parent,
        );
        lc_container::iwa::put_varint(reference.len() as u64, &mut parent);
        parent.extend(reference);
        stream =
            lc_container::iwa::replace_payloads(&stream, &BTreeMap::from([((sheet, 0), parent)]))
                .unwrap();
        let media = lc_fixtures::media::streams().unwrap();
        for a in lc_container::iwa::decode_archives(&media).unwrap() {
            if a.identifier == Some(2) {
                stream.extend(a.encode());
            }
            if a.identifier == Some(101) {
                stream.extend(
                    lc_fixtures::archive(900, lc_schema::image_item::TYPE_ID, a.payloads[0])
                        .unwrap(),
                );
            }
        }
        let stream = lc_container::iwa::encode_chunks(&stream).unwrap();
        let media = lc_fixtures::media::assets();
        let mut entries = vec![lc_fixtures::Item::stored("Index/Document.iwa", &stream)];
        entries.extend(
            media
                .iter()
                .map(|(name, bytes)| lc_fixtures::Item::stored(name, bytes)),
        );
        let fixture = lc_fixtures::package(&entries).unwrap();
        let package = Package::open(&fixture).unwrap();
        let entries = lc_edit::read_entries(&package, &fixture).unwrap();
        let graph = lc_edit::graph(&entries).unwrap();
        let doc = Document::from_graph(&graph).unwrap();
        let locks: Vec<_> = doc
            .drawables
            .keys()
            .map(|id| EditOp::SetLocked {
                id: *id,
                locked: true,
            })
            .filter(|op| lc_edit::eligibility(&graph, &doc, op).is_none())
            .collect();
        let plan = lc_edit::plan(&fixture, &package, &locks).unwrap();
        let mut locked_bytes = Vec::new();
        plan.save.write(&fixture, &mut locked_bytes).unwrap();
        let temp = super::super::local::Temporary::new().unwrap();
        let path = temp.dir.join("authored-locked.numbers");
        fs::write(&path, &locked_bytes).unwrap();
        let source = FileSource::open(&path).unwrap();
        let package = Package::open(&source).unwrap();
        let entries = lc_edit::read_entries(&package, &source).unwrap();
        let graph = lc_edit::graph(&entries).unwrap();
        let doc = Document::from_graph(&graph).unwrap();
        assert!(first_move(&graph, &doc).is_err());
        check(&path, &source, &package, &graph, &doc, true, "000000000000").unwrap();
        assert_eq!(fs::read(&path).unwrap(), locked_bytes);
        drop(source);
        fs::remove_dir_all(&temp.dir).unwrap();
    }
}
