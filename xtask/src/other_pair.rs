//! Read-only authored-pair evidence. IDs and values never enter the report.
use lc_container::{ByteSource, FileSource, Package};
use lc_model::{Document, DocumentKind, graph::Graph, layout::VerifiedLayout};
use lc_schema as s;
use lc_wire::{Field, Value};
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const MAX_SOURCE: u64 = 512 * 1024 * 1024;
const MAX_TARGETS: usize = 4096;
const MAX_DIFF_FIELDS: usize = 32_768;
const MAX_PATH_DEPTH: usize = 8;
type PathSteps = Vec<(u32, usize)>;
type ChangeKey = (u64, PathSteps, Option<u8>, Option<u8>);

fn size(source: &dyn ByteSource) -> Result<u64, String> {
    let length = source.len().map_err(|_| "차이쌍 크기 확인 실패")?;
    if length > MAX_SOURCE {
        return Err("차이쌍 입력 크기 제한 초과".into());
    }
    Ok(length)
}

fn prefix(source: &dyn ByteSource) -> Result<String, String> {
    let length = size(source)?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 65_536];
    let mut at = 0;
    while at < length {
        let count = (length - at).min(buffer.len() as u64) as usize;
        source
            .read_at(at, &mut buffer[..count])
            .map_err(|_| "차이쌍 해시 읽기 실패")?;
        hash.update(&buffer[..count]);
        at += count as u64;
    }
    Ok(format!("{:X}", hash.finalize())[..12].to_owned())
}

fn part<'a>(graph: &'a Graph<'_>, id: u64) -> Result<(u64, &'a [u8]), String> {
    let object = graph.objects.get(&id).ok_or("차이쌍 대상 기록 누락")?;
    let [index] = object.records.as_slice() else {
        return Err("차이쌍 대상 기록 모호".into());
    };
    let record = graph.records.get(*index).ok_or("차이쌍 대상 기록 누락")?;
    let [part] = record.parts.as_slice() else {
        return Err("차이쌍 대상 메시지 모호".into());
    };
    if !object.editable
        || record.identifier != Some(id)
        || record.should_merge
        || part.base_message_index.is_some()
    {
        return Err("차이쌍 병합 또는 별칭 대상은 비교하지 않습니다".into());
    }
    Ok((part.type_id, part.payload))
}

fn typed<'a>(graph: &'a Graph<'_>, id: u64, expected: u64) -> Result<&'a [u8], String> {
    let (kind, bytes) = part(graph, id)?;
    if kind != expected {
        return Err("차이쌍 대상 형식 불일치".into());
    }
    Ok(bytes)
}

fn bytes(data: &[u8], spec: s::FieldSpec) -> Result<&[u8], String> {
    let Some(Value::Bytes(bytes)) = lc_wire::decode_single(data, spec.number, spec.wire)
        .map_err(|_| "차이쌍 구조 필드 모호")?
    else {
        return Err("차이쌍 구조 필드 누락".into());
    };
    Ok(bytes)
}

fn reference(data: &[u8], spec: s::FieldSpec) -> Result<u64, String> {
    let message = lc_wire::decode(bytes(data, spec)?).map_err(|_| "차이쌍 참조 봉투 오류")?;
    let [field] = message.fields() else {
        return Err("차이쌍 참조 봉투 모호".into());
    };
    if field.number() != s::reference::ID.number {
        return Err("차이쌍 참조 봉투 오류".into());
    }
    match field.value().map_err(|_| "차이쌍 참조 봉투 오류")? {
        Value::Varint(id) if id != 0 => Ok(id),
        _ => Err("차이쌍 참조 봉투 오류".into()),
    }
}

#[derive(PartialEq, Eq)]
struct Selection {
    chain: Vec<(u64, u64)>,
    targets: BTreeSet<u64>,
    owners: BTreeMap<u64, u64>,
    table_models: BTreeMap<u64, u64>,
}

fn selection(graph: &Graph<'_>, document: &Document) -> Result<Selection, String> {
    let mut result = Selection {
        chain: Vec::new(),
        targets: BTreeSet::new(),
        owners: BTreeMap::new(),
        table_models: BTreeMap::new(),
    };
    match document
        .verified_layout
        .as_ref()
        .ok_or("차이쌍의 근거 있는 문서 구조가 필요합니다")?
    {
        VerifiedLayout::WordBody(body) => {
            let root = typed(graph, body.root, s::view_word_root::TYPE_ID)?;
            let layout = reference(root, s::view_word_root::LAYOUT)?;
            let flow = reference(root, s::view_word_root::FLOW)?;
            typed(graph, layout, s::view_word_layout::TYPE_ID)?;
            let flow_bytes = typed(graph, flow, s::view_word_flow::TYPE_ID)?;
            if reference(root, s::view_word_root::BODY)? != body.storage
                || reference(flow_bytes, s::view_word_flow::BODY)? != body.storage
            {
                return Err("차이쌍 본문 연결 불일치".into());
            }
            typed(graph, body.storage, s::text_storage::TYPE_ID)?;
            if !document.texts.contains_key(&body.storage)
                || document.text_owners.get(&body.root) != Some(&body.storage)
            {
                return Err("차이쌍 본문 모델 미해석".into());
            }
            result.chain = vec![
                (body.root, s::view_word_root::TYPE_ID),
                (layout, s::view_word_layout::TYPE_ID),
                (flow, s::view_word_flow::TYPE_ID),
            ];
            result.targets.insert(body.storage);
            result.owners.insert(body.root, body.storage);
        }
        VerifiedLayout::Presentation(deck) => {
            let root = typed(graph, deck.root, s::document_constants::VIEW_DECK_ROOT_TYPE)?;
            let deck_id = reference(root, s::view_deck_root::DECK)?;
            let deck_bytes = typed(graph, deck_id, s::document_constants::VIEW_DECK_TYPE)?;
            let list = reference(
                bytes(deck_bytes, s::view_deck::ORDER)?,
                s::view_deck_order::LIST,
            )?;
            typed(graph, list, s::document_constants::VIEW_LIST_TYPE)?;
            result.chain = vec![
                (deck.root, s::document_constants::VIEW_DECK_ROOT_TYPE),
                (deck_id, s::document_constants::VIEW_DECK_TYPE),
                (list, s::document_constants::VIEW_LIST_TYPE),
            ];
            for slide in &deck.slides {
                typed(graph, slide.id, s::document_constants::VIEW_SLIDE_TYPE)?;
                result
                    .chain
                    .push((slide.id, s::document_constants::VIEW_SLIDE_TYPE));
                result.targets.extend(&slide.drawables);
                if result.targets.len() > MAX_TARGETS {
                    return Err("차이쌍 대상 개수 제한 초과".into());
                }
                for id in &slide.drawables {
                    let (kind, payload) = part(graph, *id)?;
                    if let Some(storage) = document.text_owners.get(id) {
                        typed(graph, *storage, s::text_storage::TYPE_ID)?;
                        if !document.texts.contains_key(storage) {
                            return Err("차이쌍 글 저장소 모델 미해석".into());
                        }
                        result.owners.insert(*id, *storage);
                    }
                    if kind == s::table_item::TYPE_ID {
                        let model = reference(payload, s::table_outer::MODEL)?;
                        typed(graph, model, s::table_model::TYPE_ID)?;
                        result.table_models.insert(*id, model);
                    }
                }
            }
            result.targets.extend(result.owners.values());
        }
    }
    if result.targets.len() > MAX_TARGETS || result.chain.len() > MAX_TARGETS {
        return Err("차이쌍 대상 개수 제한 초과".into());
    }
    Ok(result)
}

#[derive(Clone, Copy)]
enum Context {
    Flat,
    Shape,
    Outer,
    Styled,
    Base,
    Placement,
}
fn context(kind: u64) -> Context {
    match kind {
        s::shape_item::TYPE_ID => Context::Shape,
        s::image_item::TYPE_ID | s::table_item::TYPE_ID => Context::Outer,
        _ => Context::Flat,
    }
}
fn child(parent: Context, number: u32) -> Option<Context> {
    match parent {
        Context::Shape if number == s::shape_outer::STYLED.number => Some(Context::Styled),
        Context::Outer if number == s::other_outer::BASE.number => Some(Context::Base),
        Context::Styled if number == s::styled_shape::BASE.number => Some(Context::Base),
        Context::Base if number == s::drawing_base::GEOMETRY.number => Some(Context::Placement),
        Context::Placement
            if number == s::item_placement::POSITION.number
                || number == s::item_placement::SIZE.number =>
        {
            Some(Context::Flat)
        }
        _ => None,
    }
}

#[derive(Default)]
struct Differences {
    paths: BTreeMap<ChangeKey, usize>,
    emitted: usize,
}
impl Differences {
    fn add(
        &mut self,
        kind: u64,
        path: &PathSteps,
        before: Option<&Field<'_>>,
        after: Option<&Field<'_>>,
    ) {
        *self
            .paths
            .entry((
                kind,
                path.clone(),
                before.map(Field::wire_type),
                after.map(Field::wire_type),
            ))
            .or_default() += 1;
        self.emitted += 1;
    }
}

fn indexed<'a>(message: &lc_wire::Message<'a>) -> BTreeMap<(u32, usize), Field<'a>> {
    let mut counts = BTreeMap::new();
    message
        .fields()
        .iter()
        .map(|field| {
            let occurrence = counts.entry(field.number()).or_insert(0usize);
            let key = (field.number(), *occurrence);
            *occurrence += 1;
            (key, field.clone())
        })
        .collect()
}

fn difference(
    before: &[u8],
    after: &[u8],
    kind: u64,
    context: Context,
    path: &mut PathSteps,
    remaining: &mut usize,
    output: &mut Differences,
) -> Result<(), String> {
    if before == after {
        return Ok(());
    }
    if path.len() >= MAX_PATH_DEPTH {
        return Err("차이쌍 경로 깊이 제한 초과".into());
    }
    let left = lc_wire::decode(before).map_err(|_| "차이쌍 대상 와이어 오류")?;
    let right = lc_wire::decode(after).map_err(|_| "차이쌍 대상 와이어 오류")?;
    *remaining = remaining
        .checked_sub(left.fields().len())
        .and_then(|n| n.checked_sub(right.fields().len()))
        .ok_or("차이쌍 필드 개수 제한 초과")?;
    let left = indexed(&left);
    let right = indexed(&right);
    let keys: BTreeSet<_> = left.keys().chain(right.keys()).copied().collect();
    for key in keys {
        let a = left.get(&key);
        let b = right.get(&key);
        if a.zip(b)
            .is_some_and(|(a, b)| a.original_bytes() == b.original_bytes())
        {
            continue;
        }
        path.push(key);
        let previous = output.emitted;
        // Descend only through evidenced structural fields. Text and unknown
        // length-delimited fields remain opaque even if they resemble messages.
        if let (Some(a), Some(b), Some(next)) = (a, b, child(context, key.0))
            && let (Ok(Value::Bytes(a)), Ok(Value::Bytes(b))) = (a.value(), b.value())
        {
            difference(a, b, kind, next, path, remaining, output)?;
        }
        if output.emitted == previous {
            output.add(kind, path, a, b);
        }
        path.pop();
    }
    Ok(())
}

fn same_physical(graph_a: &Graph<'_>, graph_b: &Graph<'_>, id: u64) -> bool {
    let (Some(a), Some(b)) = (graph_a.objects.get(&id), graph_b.objects.get(&id)) else {
        return false;
    };
    a.records.len() == b.records.len()
        && a.records.iter().zip(&b.records).all(|(a, b)| {
            let a = &graph_a.records[*a];
            let b = &graph_b.records[*b];
            a.should_merge == b.should_merge
                && a.parts.len() == b.parts.len()
                && a.parts.iter().zip(&b.parts).all(|(a, b)| {
                    a.type_id == b.type_id
                        && a.base_message_index == b.base_message_index
                        && a.payload == b.payload
                })
        })
}

fn protected_scalar(ch: char) -> bool {
    ch.is_control()
        || matches!(ch, '\u{00ad}' | '\u{061c}' | '\u{180e}' |
        '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' |
        '\u{feff}' | '\u{fff9}'..='\u{fffb}')
}

fn text_chunks(message: &lc_wire::Message<'_>, model: &str) -> Option<Vec<usize>> {
    let mut remaining = model.as_bytes();
    let mut lengths = Vec::new();
    for field in message
        .fields()
        .iter()
        .filter(|f| f.number() == s::text_storage::CHUNKS.number)
    {
        let Value::Bytes(chunk) = field.value().ok()? else {
            return None;
        };
        std::str::from_utf8(chunk).ok()?;
        remaining = remaining.strip_prefix(chunk)?;
        lengths.push(chunk.len());
    }
    (remaining.is_empty() && !lengths.is_empty()).then_some(lengths)
}

fn index_evidence(a: &lc_wire::Message<'_>, b: &lc_wire::Message<'_>, number: u32) -> Json {
    let inspect =
        |field: &Field<'_>| {
            let Ok(Value::Bytes(payload)) = field.value() else {
                return false;
            };
            // The observed envelope is nine bytes with one opaque length-delimited child.
            payload.len() == 9 && lc_wire::decode(payload).is_ok_and(|m|
            matches!(m.fields(), [child] if child.number() == 1 && child.wire_type() == 2))
        };
    let mut left = a.fields().iter().filter(|f| f.number() == number);
    let mut right = b.fields().iter().filter(|f| f.number() == number);
    let x = left.next();
    let y = right.next();
    let single = x.is_some() && y.is_some() && left.next().is_none() && right.next().is_none();
    json!({"present_once_in_both": single,
           "observed_shape_in_both": single && x.is_some_and(inspect) && y.is_some_and(inspect),
           "raw_identical": single && x.zip(y).is_some_and(|(x,y)| x.original_bytes() == y.original_bytes())})
}

fn body_evidence(before: &[u8], after: &[u8], old: &str, new: &str) -> Option<Json> {
    let a = lc_wire::decode(before).ok()?;
    let b = lc_wire::decode(after).ok()?;
    if a.fields().len().checked_add(b.fields().len())? > MAX_DIFF_FIELDS {
        return None;
    }
    let boundaries = text_chunks(&a, old)
        .zip(text_chunks(&b, new))
        .is_some_and(|(a, b)| a == b);
    let mut replacements = 0usize;
    let mut editing = false;
    let mut right = new.chars();
    let shape = old.chars().all(|x| {
        let Some(y) = right.next() else { return false };
        if x != y && !editing {
            replacements += 1;
        }
        editing = x != y;
        x.len_utf8() == y.len_utf8()
            && x.len_utf16() == y.len_utf16()
            && (x == y || !(protected_scalar(x) || protected_scalar(y)))
    }) && right.next().is_none();
    let candidate = boundaries && shape && replacements == 1;
    let mut matches = false;
    if candidate {
        let mut predicted = Vec::with_capacity(before.len());
        let mut replacement = new.as_bytes();
        for field in a.fields() {
            let raw = field.original_bytes();
            if field.number() == s::text_storage::CHUNKS.number {
                let Value::Bytes(chunk) = field.value().ok()? else {
                    return None;
                };
                let (next, rest) = replacement.split_at_checked(chunk.len())?;
                predicted.extend_from_slice(&raw[..raw.len() - chunk.len()]);
                predicted.extend_from_slice(next);
                replacement = rest;
            } else {
                predicted.extend_from_slice(raw);
            }
        }
        matches = replacement.is_empty() && predicted == after;
    }
    Some(
        json!({"single_replacement_candidate":candidate, "predicted_body_matches":matches,
        "chunk_boundaries_match":boundaries, "scalar_widths_and_controls_match":shape,
        "field_12":index_evidence(&a,&b,12), "field_17":index_evidence(&a,&b,17)}),
    )
}

fn comparison(
    before: &dyn ByteSource,
    after: &dyn ByteSource,
    kind: DocumentKind,
) -> Result<Json, String> {
    size(before)?;
    size(after)?;
    let a = Package::open(before).map_err(|_| "변경 전 패키지 읽기 실패")?;
    let b = Package::open(after).map_err(|_| "변경 후 패키지 읽기 실패")?;
    let entries_a = lc_edit::read_entries(&a, before).map_err(|_| "변경 전 IWA 읽기 실패")?;
    let entries_b = lc_edit::read_entries(&b, after).map_err(|_| "변경 후 IWA 읽기 실패")?;
    let graph_a = lc_edit::graph(&entries_a).map_err(|_| "변경 전 객체 그래프 오류")?;
    let graph_b = lc_edit::graph(&entries_b).map_err(|_| "변경 후 객체 그래프 오류")?;
    let model_a =
        Document::from_graph_with_kind(&graph_a, kind).map_err(|_| "변경 전 모델 오류")?;
    let model_b =
        Document::from_graph_with_kind(&graph_b, kind).map_err(|_| "변경 후 모델 오류")?;
    if model_a.kind != kind
        || model_b.kind != kind
        || model_a.verified_layout != model_b.verified_layout
    {
        return Err("차이쌍 문서 구조 또는 대상 식별자가 바뀌었습니다".into());
    }
    let selected = selection(&graph_a, &model_a)?;
    if selected != selection(&graph_b, &model_b)? {
        return Err("차이쌍 연결 식별자가 바뀌어 비교를 거부합니다".into());
    }
    let mut output = Differences::default();
    let mut remaining = MAX_DIFF_FIELDS;
    let mut changed = 0usize;
    for id in &selected.targets {
        let (kind_a, a) = part(&graph_a, *id)?;
        let (kind_b, b) = part(&graph_b, *id)?;
        if kind_a != kind_b {
            return Err("차이쌍 대상 형식 식별자가 바뀌었습니다".into());
        }
        if a != b {
            changed += 1;
        }
        difference(
            a,
            b,
            kind_a,
            context(kind_a),
            &mut Vec::new(),
            &mut remaining,
            &mut output,
        )?;
    }
    let outside_a: BTreeSet<_> = graph_a
        .objects
        .keys()
        .filter(|id| !selected.targets.contains(*id))
        .copied()
        .collect();
    let outside_b: BTreeSet<_> = graph_b
        .objects
        .keys()
        .filter(|id| !selected.targets.contains(*id))
        .copied()
        .collect();
    let outside_changed = outside_a
        .intersection(&outside_b)
        .filter(|id| !same_physical(&graph_a, &graph_b, **id))
        .count();
    let changes:Vec<_>=output.paths.into_iter().map(|((kind,path,a,b),count)| json!({"type":kind,"path":path,"before_present":usize::from(a.is_some()),"after_present":usize::from(b.is_some()),"before_wire":a.unwrap_or(0),"after_wire":b.unwrap_or(0),"count":count})).collect();
    let mut report = json!({"before_sha":prefix(before)?,"after_sha":prefix(after)?,"verified_layout":1,"selected_topology_stable":1,"native_compatibility_proven":0,"targets":selected.targets.len(),"target_payload_changes":changed,"outside_added":outside_b.difference(&outside_a).count(),"outside_removed":outside_a.difference(&outside_b).count(),"outside_changed":outside_changed,"changes":changes});
    if let Some(VerifiedLayout::WordBody(word)) = model_a.verified_layout.as_ref()
        && selected.targets.len() == 1
        && let Some(evidence) = body_evidence(
            part(&graph_a, word.storage)?.1,
            part(&graph_b, word.storage)?.1,
            &model_a.texts[&word.storage].text,
            &model_b.texts[&word.storage].text,
        )
    {
        report["body_evidence"] = evidence;
    }
    Ok(report)
}

pub(crate) fn compare(before: &Path, after: &Path) -> Result<(), String> {
    let kind = DocumentKind::from_path(before);
    if !matches!(
        kind,
        DocumentKind::WordProcessing | DocumentKind::Presentation
    ) || DocumentKind::from_path(after) != kind
    {
        return Err("같은 종류의 .pages 또는 .key 차이쌍이 필요합니다".into());
    }
    let before = FileSource::open(before).map_err(|_| "변경 전 파일 열기 실패")?;
    let after = FileSource::open(after).map_err(|_| "변경 후 파일 열기 실패")?;
    let report = comparison(&before, &after, kind)?;
    println!("{report}");
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use lc_fixtures::{Item, archive, package, table};

    fn word(text: &str, storage: u64) -> Vec<u8> {
        let mut root = Vec::new();
        table::reference(s::view_word_root::LAYOUT.number, 11, &mut root);
        table::reference(s::view_word_root::BODY.number, storage, &mut root);
        table::reference(s::view_word_root::FLOW.number, 12, &mut root);
        let mut flow = Vec::new();
        table::reference(s::view_word_flow::BODY.number, storage, &mut flow);
        let mut raw = Vec::new();
        for (id, kind, body) in [
            (10, s::view_word_root::TYPE_ID, root),
            (11, s::view_word_layout::TYPE_ID, Vec::new()),
            (12, s::view_word_flow::TYPE_ID, flow),
            (
                storage,
                s::text_storage::TYPE_ID,
                lc_fixtures::text::storage(text, &[], None),
            ),
            (601, s::text_paragraph_style::TYPE_ID, Vec::new()),
        ] {
            raw.extend(archive(id, kind, &body).unwrap());
        }
        let encoded = lc_container::iwa::encode_chunks(&raw).unwrap();
        package(&[Item::stored("Index/Document.iwa", &encoded)]).unwrap()
    }

    #[test]
    fn body_prediction_preserves_opaque_fields_and_chunk_boundaries() {
        fn payload(parts: &[&str], marker: u8) -> Vec<u8> {
            let mut out = Vec::new();
            for text in parts {
                table::b(s::text_storage::CHUNKS.number, text.as_bytes(), &mut out);
            }
            for (field, value) in [(12, marker), (17, 88)] {
                let mut child = Vec::new();
                table::b(1, &[value; 7], &mut child);
                table::b(field, &child, &mut out);
            }
            out
        }
        let original = payload(&["PRIVATE", "😀끝"], 42);
        let evidence = |parts: &[&str], marker| {
            body_evidence(
                &original,
                &payload(parts, marker),
                "PRIVATE😀끝",
                &parts.concat(),
            )
            .unwrap()
        };
        let positive = evidence(&["PRIVATE", "🐬끝"], 42);
        assert_eq!(positive["predicted_body_matches"], true);
        for field in ["field_12", "field_17"] {
            assert_eq!(positive[field]["present_once_in_both"], true);
            assert_eq!(positive[field]["observed_shape_in_both"], true);
            assert_eq!(positive[field]["raw_identical"], true);
        }
        assert!(!positive.to_string().contains("PRIVATE"));
        let mutation = evidence(&["PRIVATE", "🐬끝"], 43);
        assert_eq!(mutation["field_12"]["raw_identical"], false);
        assert_eq!(mutation["predicted_body_matches"], false);
        for negative in [
            evidence(&["PRIVATE", "😀끝"], 42),
            evidence(&["PRIVAT", "E🐬끝"], 42),
            evidence(&["PRIVATE", "끝🐬"], 42),
            evidence(&["PRIVAT\n", "😀끝"], 42),
            evidence(&["XRIVATE", "🐬끝"], 42),
        ] {
            assert_eq!(negative["predicted_body_matches"], false);
        }
    }

    #[test]
    fn authored_word_pair_reports_only_prefixes_and_chunk_path_metadata() {
        let report = comparison(
            &word("PRIVATE-BEFORE", 13),
            &word("PRIVATE-AFTER", 13),
            DocumentKind::WordProcessing,
        )
        .unwrap();
        assert_eq!(report["target_payload_changes"], 1);
        assert_eq!(
            report["changes"][0]["path"],
            json!([[s::text_storage::CHUNKS.number, 0]])
        );
        assert_eq!(report["before_sha"].as_str().unwrap().len(), 12);
        assert_eq!(report["after_sha"].as_str().unwrap().len(), 12);
        assert!(!report.to_string().contains("PRIVATE"));
        assert_eq!(report["native_compatibility_proven"], 0);
    }

    #[test]
    fn regenerated_body_identity_is_refused_instead_of_matching_contents() {
        assert!(
            comparison(
                &word("same", 13),
                &word("same", 14),
                DocumentKind::WordProcessing
            )
            .is_err()
        );
        assert!(compare(Path::new("private-name.pages"), Path::new("other.key")).is_err());
    }

    #[test]
    fn unknown_bytes_are_opaque_even_when_both_resemble_wire_messages() {
        let (mut before, mut after) = (Vec::new(), Vec::new());
        table::b(900, &[8, 17], &mut before);
        table::b(900, &[8, 18], &mut after);
        let mut output = Differences::default();
        let mut remaining = MAX_DIFF_FIELDS;
        difference(
            &before,
            &after,
            s::text_storage::TYPE_ID,
            Context::Flat,
            &mut Vec::new(),
            &mut remaining,
            &mut output,
        )
        .unwrap();
        assert_eq!(output.paths.len(), 1);
        assert_eq!(output.paths.keys().next().unwrap().1, vec![(900, 0)]);
    }
}
