use lc_container::{Error, Format, iwa};
use lc_model::graph::Graph;
use lc_wire::Value;
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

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
pub(super) fn allow_content(path: &Path) -> Result<(), u8> {
    let path = path.canonicalize().map_err(|_| 4u8)?;
    // The repository samples remain protected even when the environment is unset/overridden.
    let built_in = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples");
    let mut roots = vec![(built_in, false)];
    if let Some(root) = std::env::var_os("LEAFCANVAS_SAMPLES") {
        if root.is_empty() {
            return Err(2);
        }
        roots.push((PathBuf::from(root), true));
    }
    for (root, required) in roots {
        if !root.exists() {
            // A configured root must resolve before granting content access.
            if required {
                return Err(2);
            }
            continue;
        }
        if required && !root.is_dir() {
            return Err(2);
        }
        let root = root.canonicalize().map_err(|_| 2u8)?;
        if contains(&root, &path) {
            return Err(2);
        }
    }
    Ok(())
}
fn byte_value(bytes: &[u8], show: bool) -> Json {
    let hash = format!("{:x}", Sha256::digest(bytes));
    if show {
        json!({"길이":bytes.len(),"해시":&hash[..8],"내용":String::from_utf8_lossy(bytes),"바이트":bytes})
    } else {
        json!({"길이":bytes.len(),"해시":&hash[..8]})
    }
}
fn dump(
    path: &Path,
    entry_name: Option<&str>,
    object: Option<u64>,
    show: bool,
    references: bool,
    field_path: &[u32],
    type_id: Option<u64>,
) -> lc_container::Result<Json> {
    let opened = lc_container::Opened::path(path, false)?;
    let (source, package) = (opened.source, opened.package);
    if package.format() == Format::LegacyXml {
        if show
            || object.is_some()
            || references
            || !field_path.is_empty()
            || type_id.is_some()
            || entry_name.is_some_and(|name| name != "index.xml")
        {
            return Err(Error::Unsupported("구형 XML은 전체 가림 덤프만 지원합니다"));
        }
        let index = lc_legacy::inflate::open(&source, &package)?;
        return Ok(lc_legacy::redacted::dump(&index));
    }
    if package.format() != Format::Iwa {
        return Err(Error::Unsupported("예전 형식이거나 알 수 없는 형식"));
    }
    let mut streams = Vec::new();
    let mut total = 0usize;
    for (index, entry) in package
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.name.starts_with("Index/") && e.name.ends_with(".iwa"))
    {
        if entry_name.is_some_and(|n| entry.name != n) {
            continue;
        }
        if entry.method != 0 {
            return Err(Error::Unsupported("압축된 IWA 항목"));
        }
        let raw = iwa::decode_chunks(&entry.read(&source)?)?;
        total = total.checked_add(raw.len()).ok_or(Error::Limit)?;
        if total > 64 * 1024 * 1024 {
            return Err(Error::Limit);
        }
        streams.push((index, raw));
    }
    if entry_name.is_some() && streams.is_empty() {
        return Err(Error::Corrupt("항목 없음"));
    }
    let mut graph = Graph::default();
    for (index, raw) in &streams {
        graph.insert_entry(*index, raw)?;
    }
    if object.is_some_and(|id| !graph.objects.contains_key(&id)) {
        return Err(Error::Corrupt("객체 없음"));
    }
    if references {
        let mut counts = std::collections::BTreeMap::new();
        for record in &graph.records {
            if object.is_some_and(|id| record.identifier != Some(id)) {
                continue;
            }
            for part in &record.parts {
                if type_id.is_some_and(|t| t != part.type_id) {
                    continue;
                }
                reference_paths(
                    &graph,
                    part.type_id,
                    part.payload,
                    &mut Vec::new(),
                    &mut counts,
                );
            }
        }
        let rows: Vec<_> = counts
            .into_iter()
            .filter(|((_, path, _), _)| path.starts_with(field_path))
            .map(|((source, path, target), count)| {
                json!({"형식ID":source,"경로":path,"대상형식ID":target,"개수":count})
            })
            .collect();
        return Ok(json!({"참조": rows}));
    }
    let mut records = Vec::new();
    for record in &graph.records {
        if object.is_some_and(|id| record.identifier != Some(id)) {
            continue;
        }
        let mut parts = Vec::new();
        for part in &record.parts {
            if type_id.is_some_and(|t| t != part.type_id) {
                continue;
            }
            let mut selected = vec![part.payload.to_vec()];
            for number in field_path {
                let mut next = Vec::new();
                for bytes in selected {
                    let m =
                        lc_wire::decode(&bytes).map_err(|_| Error::Corrupt("탐색 경로 와이어"))?;
                    for f in m.fields().iter().filter(|f| f.number() == *number) {
                        if let Value::Bytes(b) =
                            f.value().map_err(|_| Error::Corrupt("탐색 경로"))?
                        {
                            next.push(b.to_vec());
                        }
                    }
                }
                selected = next;
            }
            for selected in selected {
                let message =
                    lc_wire::decode(&selected).map_err(|_| Error::Corrupt("객체 와이어"))?;
                let mut fields = Vec::new();
                for field in message.fields() {
                    let value = match field.value().map_err(|_| Error::Corrupt("객체 와이어"))?
                    {
                        Value::Varint(v) | Value::Fixed64(v) => json!(v),
                        Value::Fixed32(v) => json!(v),
                        Value::Bytes(b) | Value::Group(b) => byte_value(b, show),
                    };
                    fields
                        .push(json!({"번호":field.number(),"와이어":field.wire_type(),"값":value}));
                }
                parts.push(json!({"형식ID":part.type_id,"기준메시지":part.base_message_index,"본문":byte_value(part.payload,false),"필드":fields}));
            }
        }
        if parts.is_empty() && (type_id.is_some() || !field_path.is_empty()) {
            continue;
        }
        records.push(json!({"항목번호":record.entry,"객체ID":record.identifier,"병합":record.should_merge,
            "편집가능":record.identifier.and_then(|id| graph.objects.get(&id)).is_some_and(|o|o.editable),
            "메시지":parts}));
    }
    Ok(
        json!({"가림":!show,"객체수":graph.objects.len(),"본문수":graph.payload_count(),"형식ID종류수":graph.type_ids().len(),"아카이브":records}),
    )
}
pub fn run(mut args: impl Iterator<Item = OsString>) -> u8 {
    let mut path = None;
    let mut entry = None;
    let mut object = None;
    let mut show = false;
    let mut redact = false;
    let mut references = false;
    let mut field_path = Vec::new();
    let mut type_id = None;
    while let Some(arg) = args.next() {
        if arg == "--type" {
            let Some(t) = args
                .next()
                .and_then(|s| s.into_string().ok())
                .and_then(|s| s.parse().ok())
            else {
                return super::usage();
            };
            if type_id.replace(t).is_some() {
                return super::usage();
            }
        } else if arg == "--path" {
            let Some(path) = args.next().and_then(|s| s.into_string().ok()) else {
                return super::usage();
            };
            let Ok(numbers) = path
                .split('.')
                .map(str::parse::<u32>)
                .collect::<Result<Vec<_>, _>>()
            else {
                return super::usage();
            };
            if !field_path.is_empty()
                || numbers.is_empty()
                || numbers.len() > 16
                || numbers.contains(&0)
            {
                return super::usage();
            }
            field_path = numbers;
        } else if arg == "--references" {
            references = true;
        } else if arg == "--show-content" {
            show = true;
        } else if arg == "--redact" {
            redact = true;
        } else if arg == "--json" {
        } else if arg == "--entry" {
            let Some(value) = args.next().and_then(|s| s.into_string().ok()) else {
                return super::usage();
            };
            if entry.replace(value).is_some() {
                return super::usage();
            }
        } else if arg == "--object" {
            let Some(value) = args
                .next()
                .and_then(|s| s.into_string().ok())
                .and_then(|s| s.parse::<u64>().ok())
            else {
                return super::usage();
            };
            if object.replace(value).is_some() {
                return super::usage();
            }
        } else if arg.to_string_lossy().starts_with('-') || path.is_some() {
            return super::usage();
        } else {
            path = Some(PathBuf::from(arg));
        }
    }
    let Some(path) = path else {
        return super::usage();
    };
    if show && redact {
        return super::usage();
    }
    if show && let Err(code) = allow_content(&path) {
        eprintln!("내용 표시를 허용할 수 없는 경로입니다.");
        return code;
    }
    match dump(
        &path,
        entry.as_deref(),
        object,
        show,
        references,
        &field_path,
        type_id,
    ) {
        Ok(value) => {
            println!("{value}");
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

// Discovery emits only counts and field-number paths, never decoded strings or values.
fn reference_paths(
    graph: &Graph<'_>,
    source: u64,
    bytes: &[u8],
    path: &mut Vec<u32>,
    counts: &mut std::collections::BTreeMap<(u64, Vec<u32>, u64), usize>,
) {
    if path.len() >= 4 {
        return;
    }
    let Ok(message) = lc_wire::decode(bytes) else {
        return;
    };
    for field in message.fields() {
        path.push(field.number());
        match field.value() {
            Ok(Value::Varint(id)) => {
                if let Some(object) = graph.objects.get(&id)
                    && let Some(part) = object
                        .records
                        .first()
                        .and_then(|i| graph.records.get(*i))
                        .and_then(|r| r.parts.first())
                {
                    *counts
                        .entry((source, path.clone(), part.type_id))
                        .or_default() += 1;
                }
            }
            Ok(Value::Bytes(b)) => reference_paths(graph, source, b, path, counts),
            _ => {}
        }
        path.pop();
    }
}
