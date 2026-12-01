//! Optional numeric metadata only; no content, source identities or field values.
use lc_container::Package;
use lc_model::{Document, DrawableKind, graph::Graph, layout::VerifiedLayout, text::IndexUnit};
use lc_wire::Value;
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, BTreeSet};

const MAX_OBJECTS: usize = 4096;
const MAX_FIELDS: usize = 16_384;
const MAX_UNKNOWN_FIELDS: usize = 128;
const MAX_INNER_BYTES: usize = 65_536;
const MAX_REFERENCE_DEPTH: usize = 4;

fn unknown_fields(bytes: &[u8], unknown: &BTreeSet<u32>) -> Option<Vec<Json>> {
    if unknown.len() > MAX_UNKNOWN_FIELDS {
        return None;
    }
    let body = lc_wire::decode(bytes).ok()?;
    let mut remaining = MAX_FIELDS;
    let mut result = Vec::new();
    for field in body.fields() {
        if !unknown.contains(&field.number()) {
            continue;
        }
        let Value::Bytes(bytes) = field.value().ok()? else {
            return None;
        };
        if bytes.len() > MAX_INNER_BYTES || result.len() >= MAX_UNKNOWN_FIELDS {
            return None;
        }
        let inner = lc_wire::decode(bytes).ok()?;
        remaining = remaining.checked_sub(inner.fields().len())?;
        let mut counts = BTreeMap::new();
        for field in inner.fields() {
            *counts
                .entry((field.number(), field.wire_type()))
                .or_insert(0usize) += 1;
        }
        let inner: Vec<_> = counts
            .into_iter()
            .map(|((number, wire), count)| json!({"number":number,"wire":wire,"count":count}))
            .collect();
        result.push(json!({
            "number":field.number(),"wire":field.wire_type(),
            "bytes":bytes.len(),"empty":usize::from(bytes.is_empty()),"inner":inner
        }));
    }
    Some(result)
}

fn word_fields(graph: &Graph<'_>, document: &Document, storage: u64) -> Option<Json> {
    let text = document.texts.get(&storage)?;
    let unknown = text
        .attributes
        .iter()
        .filter(|attribute| attribute.index_unit == IndexUnit::Unknown)
        .map(|attribute| attribute.field_number)
        .collect();
    let [index] = graph.objects.get(&storage)?.records.as_slice() else {
        return None;
    };
    let [part] = graph.records.get(*index)?.parts.as_slice() else {
        return None;
    };
    if part.type_id != lc_schema::text_storage::TYPE_ID {
        return None;
    }
    Some(json!({"word_unknown_fields":unknown_fields(part.payload, &unknown)?}))
}

fn physical_types(graph: &Graph<'_>, ids: &BTreeSet<u64>) -> Option<Vec<Json>> {
    if ids.len() > MAX_OBJECTS {
        return None;
    }
    let mut remaining = MAX_FIELDS;
    let mut counts = BTreeMap::new();
    for id in ids {
        for index in &graph.objects.get(id)?.records {
            let parts = &graph.records.get(*index)?.parts;
            remaining = remaining.checked_sub(parts.len())?;
            for part in parts {
                *counts.entry(part.type_id).or_insert(0usize) += 1;
            }
        }
    }
    Some(
        counts
            .into_iter()
            .map(|(kind, count)| json!({"type":kind,"count":count}))
            .collect(),
    )
}

fn table_reference_paths(
    graph: &Graph<'_>,
    sources: &BTreeSet<u64>,
    tables: &BTreeSet<u64>,
) -> Option<Vec<Json>> {
    if sources.len() > MAX_OBJECTS || tables.len() > MAX_OBJECTS {
        return None;
    }
    let mut counts = BTreeMap::new();
    let mut remaining = MAX_FIELDS;
    fn walk(
        bytes: &[u8],
        kind: u64,
        tables: &BTreeSet<u64>,
        path: &mut Vec<u32>,
        remaining: &mut usize,
        counts: &mut BTreeMap<(u64, Vec<u32>), usize>,
    ) -> Option<()> {
        if bytes.len() > MAX_INNER_BYTES {
            return None;
        }
        // Arbitrary byte fields can be text or media. A failed nested decode is
        // not a reference, and its source bytes/errors must never be printed.
        let Ok(message) = lc_wire::decode(bytes) else {
            return Some(());
        };
        *remaining = remaining.checked_sub(message.fields().len())?;
        if !path.is_empty()
            && let [field] = message.fields()
            && field.number() == lc_schema::reference::ID.number
            && let Value::Varint(target) = field.value().ok()?
            && tables.contains(&target)
        {
            *counts.entry((kind, path.clone())).or_insert(0) += 1;
            return Some(());
        }
        if path.len() == MAX_REFERENCE_DEPTH {
            return Some(());
        }
        for field in message.fields() {
            if let Value::Bytes(inner) | Value::Group(inner) = field.value().ok()? {
                path.push(field.number());
                walk(inner, kind, tables, path, remaining, counts)?;
                path.pop();
            }
        }
        Some(())
    }
    if !tables.is_empty() {
        for id in sources {
            let object = graph.objects.get(id)?;
            remaining = remaining.checked_sub(object.records.len())?;
            for index in &object.records {
                let record = graph.records.get(*index)?;
                remaining = remaining.checked_sub(record.parts.len())?;
                for part in &record.parts {
                    walk(
                        part.payload,
                        part.type_id,
                        tables,
                        &mut Vec::new(),
                        &mut remaining,
                        &mut counts,
                    )?;
                }
            }
        }
    }
    Some(
        counts
            .into_iter()
            .map(|((kind, path), count)| json!({"type":kind,"path":path,"count":count}))
            .collect(),
    )
}

pub(super) fn describe(
    source: &dyn lc_container::ByteSource,
    package: &Package,
    document: &Document,
) -> Option<String> {
    let layout = document.verified_layout.as_ref()?;
    let entries = lc_edit::read_entries(package, source).ok()?;
    let graph = lc_edit::graph(&entries).ok()?;
    let summary = match layout {
        VerifiedLayout::WordBody(body) => word_fields(&graph, document, body.storage)?,
        VerifiedLayout::Presentation(deck) => {
            let direct: BTreeSet<_> = deck
                .slides
                .iter()
                .flat_map(|slide| &slide.drawables)
                .copied()
                .collect();
            if direct.len() > MAX_OBJECTS || document.sheets.len() > MAX_OBJECTS {
                return None;
            }
            let unmodeled = direct
                .iter()
                .filter(|id| {
                    document
                        .drawables
                        .get(*id)
                        .is_none_or(|draw| draw.kind == DrawableKind::Unknown)
                })
                .copied()
                .collect();
            let tables: BTreeSet<_> = direct
                .iter()
                .filter(|id| document.tables.contains_key(*id))
                .copied()
                .collect();
            let primary: BTreeSet<_> = deck.slides.iter().map(|slide| slide.id).collect();
            let preview = document.preview.as_ref().map(|preview| preview.sheet);
            // These memberships are the existing guessed-canvas observation;
            // their record types do not establish new ownership or field meaning.
            let guessed = document
                .sheets
                .iter()
                .filter(|sheet| !primary.contains(&sheet.id) && preview != Some(sheet.id))
                .filter(|sheet| sheet.drawables.iter().any(|id| tables.contains(id)))
                .map(|sheet| sheet.id)
                .collect();
            let paths = table_reference_paths(&graph, &guessed, &tables);
            // Numeric matches are observations only, even when their path looks
            // like a reference. They do not grant new ownership/edit semantics.
            json!({
                "deck_unmodeled_types":physical_types(&graph, &unmodeled)?,
                "deck_guessed_table_canvas_types":physical_types(&graph, &guessed)?,
                "deck_guessed_table_reference_paths_complete":usize::from(paths.is_some()),
                "deck_guessed_table_reference_paths":paths
            })
        }
    };
    Some(summary.to_string())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use lc_fixtures::table::{b, n, reference};

    fn nested_reference(path: &[u32], target: u64) -> Vec<u8> {
        let (last, parents) = path.split_last().unwrap();
        let mut body = Vec::new();
        reference(*last, target, &mut body);
        for field in parents.iter().rev() {
            let mut outer = Vec::new();
            b(*field, &body, &mut outer);
            body = outer;
        }
        body
    }

    #[test]
    fn empty_fields_and_inner_tags_are_reported_without_values_or_body_content() {
        let mut inner = Vec::new();
        n(7, 123_456_789, &mut inner);
        n(7, 987_654_321, &mut inner);
        b(9, b"PRIVATE-INNER-CONTENT", &mut inner);
        let mut body = Vec::new();
        b(
            lc_schema::text_storage::CHUNKS.number,
            b"PRIVATE-BODY-CONTENT",
            &mut body,
        );
        b(900, &inner, &mut body);
        b(901, &[], &mut body);
        let result = unknown_fields(&body, &BTreeSet::from([900, 901])).unwrap();
        assert_eq!(
            result[0]["inner"],
            json!([
                {"number":7,"wire":0,"count":2}, {"number":9,"wire":2,"count":1}
            ])
        );
        assert_eq!(
            result[1],
            json!({"number":901,"wire":2,"bytes":0,"empty":1,"inner":[]})
        );
        let output = json!(result).to_string();
        assert!(!output.contains("PRIVATE"));
        assert!(!output.contains("123456789"));
        assert!(!output.contains("987654321"));
    }

    #[test]
    fn invalid_or_oversized_inner_wire_produces_no_diagnostic() {
        for inner in [vec![0], vec![0; MAX_INNER_BYTES + 1]] {
            let mut body = Vec::new();
            b(900, &inner, &mut body);
            assert!(unknown_fields(&body, &BTreeSet::from([900])).is_none());
        }
    }

    #[test]
    fn table_reference_paths_report_exact_numeric_observations_without_id_or_values() {
        const TARGET: u64 = 987_654_321;
        let mut repeated = nested_reference(&[3, 2], TARGET);
        repeated.extend(nested_reference(&[3, 2], TARGET));
        n(22, TARGET, &mut repeated);
        b(90, b"PRIVATE-RECORD-CONTENT", &mut repeated);
        repeated.extend(nested_reference(&[30], 123_456_789));
        let mut ambiguous = Vec::new();
        n(1, TARGET, &mut ambiguous);
        b(2, b"PRIVATE-ENVELOPE-CONTENT", &mut ambiguous);
        b(31, &ambiguous, &mut repeated);
        let nodes = [
            (101_010_101, 4000, repeated),
            (202_020_202, 4000, nested_reference(&[3, 2], TARGET)),
            (303_030_303, 4008, nested_reference(&[7], TARGET)),
            (404_040_404, 6316, nested_reference(&[4, 9, 11], TARGET)),
            (505_050_505, 6317, nested_reference(&[5, 6, 7, 8], TARGET)),
            (
                606_060_606,
                6318,
                nested_reference(&[5, 6, 7, 8, 9], TARGET),
            ),
        ];
        let mut raw = Vec::new();
        let mut sources = BTreeSet::new();
        for (id, kind, body) in nodes {
            raw.extend(lc_fixtures::archive(id, kind, &body).unwrap());
            sources.insert(id);
        }
        raw.extend(lc_fixtures::archive(TARGET, lc_schema::table_item::TYPE_ID, &[]).unwrap());
        let mut graph = Graph::default();
        graph.insert_entry(0, &raw).unwrap();
        let result = table_reference_paths(&graph, &sources, &BTreeSet::from([TARGET])).unwrap();
        assert_eq!(
            result,
            [
                json!({"type":4000,"path":[3,2],"count":3}),
                json!({"type":4008,"path":[7],"count":1}),
                json!({"type":6316,"path":[4,9,11],"count":1}),
                json!({"type":6317,"path":[5,6,7,8],"count":1}),
            ]
        );
        let output = json!(result).to_string();
        for private in [
            "PRIVATE",
            "987654321",
            "123456789",
            "101010101",
            "202020202",
            "303030303",
            "404040404",
            "505050505",
            "606060606",
        ] {
            assert!(!output.contains(private));
        }
    }

    #[test]
    fn table_reference_path_budget_is_aggregate_across_physical_records() {
        let mut body = Vec::new();
        for _ in 0..MAX_FIELDS / 2 {
            n(20, 7, &mut body);
        }
        let mut raw = Vec::new();
        for id in [10, 20] {
            raw.extend(lc_fixtures::archive(id, 4000, &body).unwrap());
        }
        let mut graph = Graph::default();
        graph.insert_entry(0, &raw).unwrap();
        assert!(
            table_reference_paths(&graph, &BTreeSet::from([10]), &BTreeSet::from([99])).is_some()
        );
        assert!(
            table_reference_paths(&graph, &BTreeSet::from([10, 20]), &BTreeSet::from([99]))
                .is_none()
        );
    }
}
