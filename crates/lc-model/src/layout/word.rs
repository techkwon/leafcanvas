//! E-0017 primary-body links only; no page order or pagination is inferred.
use super::{part, references};
use crate::graph::Graph;
use lc_schema as s;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordBody {
    pub root: u64,
    pub storage: u64,
}

pub(super) fn verified_word_body(graph: &Graph<'_>) -> Option<WordBody> {
    // A second declared root is ambiguous even if its own links are malformed.
    let mut roots = graph.records.iter().filter(|record| {
        record
            .parts
            .iter()
            .any(|part| part.type_id == s::view_word_root::TYPE_ID)
    });
    let root = roots.next()?.identifier?;
    if root == 0 || roots.next().is_some() {
        return None;
    }
    let (kind, bytes) = part(graph, root)?;
    if kind != s::view_word_root::TYPE_ID {
        return None;
    }
    let [layout]: [u64; 1] = references(bytes, s::view_word_root::LAYOUT)?
        .try_into()
        .ok()?;
    let [storage]: [u64; 1] = references(bytes, s::view_word_root::BODY)?
        .try_into()
        .ok()?;
    let [flow]: [u64; 1] = references(bytes, s::view_word_root::FLOW)?
        .try_into()
        .ok()?;
    // Only the layout record's identity/type is evidenced. Its fields stay opaque.
    if part(graph, layout)?.0 != s::view_word_layout::TYPE_ID {
        return None;
    }
    let (kind, bytes) = part(graph, flow)?;
    if kind != s::view_word_flow::TYPE_ID {
        return None;
    }
    let [flow_storage]: [u64; 1] = references(bytes, s::view_word_flow::BODY)?
        .try_into()
        .ok()?;
    if flow_storage != storage || part(graph, storage)?.0 != s::text_storage::TYPE_ID {
        return None;
    }
    Some(WordBody { root, storage })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::graph::Part;
    use lc_fixtures::{archive, table::reference};

    const ROOT: u64 = 10;
    const LAYOUT: u64 = 11;
    const FLOW: u64 = 12;
    const STORAGE: u64 = 13;

    fn root_body(layout: &[u64], storage: &[u64], flow: &[u64]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for (field, ids) in [
            (s::view_word_root::LAYOUT, layout),
            (s::view_word_root::BODY, storage),
            (s::view_word_root::FLOW, flow),
        ] {
            for id in ids {
                reference(field.number, *id, &mut bytes);
            }
        }
        bytes
    }

    fn streams(root: &[u8], flow_targets: &[u64]) -> Vec<u8> {
        let mut flow = Vec::new();
        for id in flow_targets {
            reference(s::view_word_flow::BODY.number, *id, &mut flow);
        }
        let storage = lc_fixtures::text::storage("자체 본문 😀", &[], None);
        let mut raw = Vec::new();
        for (id, kind, body) in [
            (ROOT, s::view_word_root::TYPE_ID, root),
            (LAYOUT, s::view_word_layout::TYPE_ID, &[]),
            (FLOW, s::view_word_flow::TYPE_ID, flow.as_slice()),
            (STORAGE, s::text_storage::TYPE_ID, storage.as_slice()),
            (601, s::text_paragraph_style::TYPE_ID, &[]),
        ] {
            raw.extend(archive(id, kind, body).unwrap());
        }
        raw
    }

    fn valid_streams() -> Vec<u8> {
        streams(&root_body(&[LAYOUT], &[STORAGE], &[FLOW]), &[STORAGE])
    }

    fn graph(raw: &[u8]) -> Graph<'_> {
        let mut graph = Graph::default();
        graph.insert_entry(0, raw).unwrap();
        graph
    }

    #[test]
    fn verifies_only_the_evidenced_primary_body_identity() {
        let raw = valid_streams();
        let graph = graph(&raw);
        assert_eq!(
            verified_word_body(&graph),
            Some(WordBody {
                root: ROOT,
                storage: STORAGE
            })
        );
        graph.verify_payload_roundtrips().unwrap();
        assert_eq!(graph.records.len(), 5);
    }

    #[test]
    fn every_root_link_is_required_single_and_resolves() {
        for position in 0..3 {
            let valid = [LAYOUT, STORAGE, FLOW][position];
            for invalid in [vec![], vec![valid, valid], vec![0], vec![999]] {
                let mut links = [vec![LAYOUT], vec![STORAGE], vec![FLOW]];
                links[position] = invalid;
                let raw = streams(&root_body(&links[0], &links[1], &links[2]), &[STORAGE]);
                assert_eq!(verified_word_body(&graph(&raw)), None);
            }
        }
    }

    #[test]
    fn flow_must_resolve_once_to_the_same_actual_text_storage() {
        for targets in [vec![], vec![STORAGE, STORAGE], vec![999], vec![14]] {
            let mut raw = streams(&root_body(&[LAYOUT], &[STORAGE], &[FLOW]), &targets);
            // The alternative is also a real storage: type alone cannot prove ownership.
            raw.extend(archive(14, s::text_storage::TYPE_ID, &[]).unwrap());
            assert_eq!(verified_word_body(&graph(&raw)), None);
        }
        let raw = valid_streams();
        for id in [ROOT, LAYOUT, FLOW, STORAGE] {
            let mut graph = graph(&raw);
            let index = graph.objects[&id].records[0];
            graph.records[index].parts[0].type_id = 987_654;
            assert_eq!(verified_word_body(&graph), None);
        }
    }

    #[test]
    fn additional_or_anonymous_word_roots_never_grant_body_access() {
        assert_eq!(verified_word_body(&Graph::default()), None);
        for extra in [Vec::new(), root_body(&[LAYOUT], &[STORAGE], &[FLOW])] {
            let mut raw = valid_streams();
            raw.extend(archive(100, s::view_word_root::TYPE_ID, &extra).unwrap());
            assert_eq!(verified_word_body(&graph(&raw)), None);
        }
        let raw = valid_streams();
        let mut graph = graph(&raw);
        graph.records[0].identifier = None;
        assert_eq!(verified_word_body(&graph), None);
    }

    #[test]
    fn reference_envelopes_with_extra_fields_are_not_identity_evidence() {
        let mut root = root_body(&[], &[STORAGE], &[FLOW]);
        let envelope = [8, LAYOUT as u8, 16, 0];
        lc_container::iwa::put_varint(
            u64::from(s::view_word_root::LAYOUT.number) * 8 + 2,
            &mut root,
        );
        lc_container::iwa::put_varint(envelope.len() as u64, &mut root);
        root.extend(envelope);
        let raw = streams(&root, &[STORAGE]);
        assert_eq!(verified_word_body(&graph(&raw)), None);
    }

    #[test]
    fn merged_multipart_or_aliased_records_cannot_verify_any_required_node() {
        let raw = valid_streams();
        for id in [ROOT, LAYOUT, FLOW, STORAGE] {
            for defect in 0..3 {
                let mut graph = graph(&raw);
                let index = graph.objects[&id].records[0];
                match defect {
                    0 => graph.records[index].should_merge = true,
                    1 => graph.records[index].parts[0].base_message_index = Some(0),
                    _ => graph.records[index].parts.push(Part {
                        type_id: 0,
                        base_message_index: Some(0),
                        payload: &[],
                    }),
                }
                assert_eq!(verified_word_body(&graph), None);
            }
            let duplicate = archive(id, 987_654, &[]).unwrap();
            let mut graph = graph(&raw);
            graph.insert_entry(1, &duplicate).unwrap();
            assert_eq!(verified_word_body(&graph), None);
        }
    }
}
