use lc_container::Error;
use serde_json::{Value, json};
use std::{collections::BTreeSet, ffi::OsString, path::Path};
fn cell_text(mut value: &lc_model::table::CellValue) -> lc_container::Result<Option<&str>> {
    use lc_model::table::CellValue;
    for _ in 0..64 {
        match value {
            CellValue::Text(text) => return Ok(Some(text)),
            CellValue::Formula { stored } => value = stored,
            _ => return Ok(None),
        }
    }
    Err(Error::Limit)
}
fn extract(path: &Path, sheet: Option<usize>) -> lc_container::Result<Value> {
    let opened = lc_container::Opened::path(path, false)?;
    let path = &opened.document_path(path);
    let (source, package) = (opened.source, opened.package);
    let doc = super::load_document(&source, &package, path)?
        .ok_or(Error::Unsupported("알 수 없는 형식"))?;
    if sheet.is_some_and(|n| n >= doc.sheets.len()) {
        return Err(Error::Corrupt("시트 번호 범위"));
    }
    let mut rows = Vec::new();
    let mut output_bytes = 0usize;
    for (n, s) in doc.sheets.iter().enumerate() {
        if sheet.is_some_and(|i| i != n) {
            continue;
        }
        let mut stack: Vec<_> = s.drawables.iter().rev().map(|id| (*id, 0)).collect();
        let mut seen = BTreeSet::new();
        while let Some((id, depth)) = stack.pop() {
            if depth > 64 || seen.len() > 131072 {
                return Err(Error::Limit);
            }
            if !seen.insert(id) {
                continue;
            }
            let d = doc
                .drawables
                .get(&id)
                .ok_or(Error::Corrupt("그릴 객체 없음"))?;
            if let Some(sid) = doc.text_owners.get(&id) {
                let storage = doc
                    .texts
                    .get(sid)
                    .ok_or(Error::Corrupt("글 저장소 해석 실패"))?;
                output_bytes = output_bytes
                    .checked_add(storage.text.len())
                    .filter(|n| *n <= 64 * 1024 * 1024)
                    .ok_or(Error::Limit)?;
                rows.push(json!({"시트번호":n+1,"객체ID":id,"저장소ID":sid,"글":storage.text,"편집등급":storage.editability.label()}));
            }
            if let Some(table) = doc.tables.get(&id) {
                for (&(row, column), cell) in &table.cells {
                    if let Some(text) = cell_text(&cell.value)? {
                        output_bytes = output_bytes
                            .checked_add(text.len())
                            .filter(|n| *n <= 64 * 1024 * 1024)
                            .ok_or(Error::Limit)?;
                        let formula =
                            matches!(cell.value, lc_model::table::CellValue::Formula { .. });
                        rows.push(json!({"시트번호":n+1,"객체ID":id,"행번호":row+1,"열번호":column+1,"글":text,"수식":formula,"편집등급":if formula {"수식의 저장값"} else {"표 셀"}}));
                    }
                }
            }
            stack.extend(d.owned_strokes.iter().rev().map(|id| (*id, depth + 1)));
            stack.extend(d.children.iter().rev().map(|id| (*id, depth + 1)));
        }
    }
    Ok(json!({"글목록":rows}))
}
pub fn run(mut args: impl Iterator<Item = OsString>) -> u8 {
    let Some(path) = args
        .next()
        .filter(|s| !s.to_string_lossy().starts_with('-'))
    else {
        return super::usage();
    };
    let mut sheet = None;
    let mut json = false;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--sheet") if sheet.is_none() => {
                sheet = args
                    .next()
                    .and_then(|s| s.to_str().and_then(|s| s.parse::<usize>().ok()))
                    .filter(|n| *n > 0)
                    .map(|n| n - 1);
                if sheet.is_none() {
                    return super::usage();
                }
            }
            Some("--json") if !json => json = true,
            _ => return super::usage(),
        }
    }
    let path = Path::new(&path);
    if let Err(code) = super::dump::allow_content(path) {
        eprintln!("내용 표시를 허용할 수 없는 경로입니다.");
        return code;
    }
    match extract(path, sheet) {
        Ok(value) => {
            if json {
                println!("{value}")
            } else if let Some(rows) = value["글목록"].as_array() {
                for row in rows {
                    println!(
                        "시트 {} / 객체 {} / {}\n{}",
                        row["시트번호"],
                        row["객체ID"],
                        row["편집등급"].as_str().unwrap_or_default(),
                        row["글"].as_str().unwrap_or_default()
                    );
                }
            }
            0
        }
        Err(e) => {
            eprintln!("{e}");
            if matches!(e, Error::Unsupported(_)) {
                3
            } else {
                4
            }
        }
    }
}
