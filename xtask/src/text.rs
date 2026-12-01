//! Sample text metrics: never print text, style/font names, links or wire bytes.
use lc_model::{Document, DrawableKind, graph::Graph, text::Editability};
use std::collections::{BTreeMap, BTreeSet};
pub fn check(
    doc: &Document,
    graph: &Graph<'_>,
    row: &toml::Table,
    sha: &str,
) -> Result<[usize; 2], String> {
    let mut boxes = 0;
    let mut shapes = 0;
    let inks: BTreeSet<_> = doc
        .drawables
        .values()
        .filter(|d| d.observation.freehand)
        .map(|d| d.id)
        .collect();
    for d in doc
        .drawables
        .values()
        .filter(|d| d.kind == DrawableKind::Shape)
    {
        if d.observation.parent.is_some_and(|p| inks.contains(&p)) {
            continue;
        }
        if doc
            .text_owners
            .get(&d.id)
            .and_then(|sid| doc.texts.get(sid))
            .is_none()
        {
            return Err("글 객체의 저장소 연결 누락".into());
        }
        if doc.text_boxes.contains(&d.id) {
            boxes += 1;
        } else {
            shapes += 1;
        }
    }
    let chars: usize = doc.texts.values().map(|s| s.text.chars().count()).sum();
    let mut classes = [0; 3];
    let mut attributes = BTreeMap::new();
    let mut supplementary = 0;
    let mut decisive_utf16 = 0;
    for s in doc.texts.values() {
        classes[match s.editability {
            Editability::SingleRun => 0,
            Editability::Collapsible => 1,
            Editability::LockedContent => 2,
        }] += 1;
        supplementary += s.utf16_len - s.text.chars().count();
        for a in &s.attributes {
            *attributes.entry(a.field_number).or_insert(0usize) += a.indices.len();
            decisive_utf16 += a
                .indices
                .iter()
                .filter(|i| **i > s.text.chars().count())
                .count();
        }
    }
    let mut errors = BTreeMap::new();
    for id in graph.objects.keys() {
        if graph
            .objects
            .get(id)
            .and_then(|o| o.records.first())
            .and_then(|i| graph.records.get(*i))
            .and_then(|r| r.parts.first())
            .is_some_and(|p| p.type_id == lc_schema::text_storage::TYPE_ID)
            && let Err(e) = lc_model::text::read(graph, *id)
        {
            *errors.entry(e.to_string()).or_insert(0usize) += 1;
        }
    }
    println!(
        "SHA={sha} 글검사 글상자={boxes} 글도형={shapes} 저장소={} 글자수={chars} 단일서식={} 합치기가능={} 편집불가={} 보조문자={supplementary} UTF16판별색인={decisive_utf16} 속성표={attributes:?} 해석오류={errors:?}",
        doc.texts.len(),
        classes[0],
        classes[1],
        classes[2]
    );
    for (key, n) in [("text_boxes", boxes), ("text_shapes", shapes)] {
        if row
            .get(key)
            .and_then(toml::Value::as_integer)
            .is_some_and(|v| v != n as i64)
        {
            return Err("글 객체 기대값 불일치".into());
        }
    }
    if !errors.is_empty() {
        return Err("글 저장소 해석 실패".into());
    }
    if boxes + shapes > 0 && chars == 0 {
        return Err("본문 글자 수 0".into());
    }
    Ok([boxes, shapes])
}
