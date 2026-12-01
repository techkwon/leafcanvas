//! E-0017 primary-list links only; no master, size, or animation interpretation.
use crate::{Sheet, graph::Graph};
use lc_schema as s;
use lc_wire::Value;
use std::collections::BTreeSet;

#[derive(Debug, PartialEq, Eq)]
pub struct PrimaryPresentation {
    pub root: u64,
    pub slides: Vec<Sheet>,
}

fn typed<'a>(graph: &'a Graph<'_>, id: u64, expected: u64) -> Option<&'a [u8]> {
    let (kind, bytes) = super::part(graph, id)?;
    (kind == expected).then_some(bytes)
}

pub(super) fn verified_presentation(graph: &Graph<'_>) -> Option<PrimaryPresentation> {
    // Count physical candidates, including ambiguous or anonymous roots. Ignoring
    // one invalid candidate must not make a second root look unambiguous.
    let mut roots = graph.records.iter().filter(|record| {
        record
            .parts
            .iter()
            .any(|part| part.type_id == s::document_constants::VIEW_DECK_ROOT_TYPE)
    });
    let root = roots.next()?.identifier?;
    if root == 0 || roots.next().is_some() {
        return None;
    }
    let bytes = typed(graph, root, s::document_constants::VIEW_DECK_ROOT_TYPE)?;
    let decks = super::references(bytes, s::view_deck_root::DECK)?;
    let [deck] = decks.as_slice() else {
        return None;
    };
    let bytes = typed(graph, *deck, s::document_constants::VIEW_DECK_TYPE)?;
    let Some(Value::Bytes(order)) =
        lc_wire::decode_single(bytes, s::view_deck::ORDER.number, s::view_deck::ORDER.wire).ok()?
    else {
        return None;
    };
    let lists = super::references(order, s::view_deck_order::LIST)?;
    let [list] = lists.as_slice() else {
        return None;
    };
    let bytes = typed(graph, *list, s::document_constants::VIEW_LIST_TYPE)?;
    let ids = super::references(bytes, s::view_slide_list::SLIDES)?;
    // The limit applies to the whole primary chain, not independently per slide.
    let mut remaining = 131_072usize.checked_sub(2 + ids.len())?;
    let structural_types = [
        s::document_constants::VIEW_DECK_ROOT_TYPE,
        s::document_constants::VIEW_DECK_TYPE,
        s::document_constants::VIEW_LIST_TYPE,
        s::document_constants::VIEW_SLIDE_TYPE,
    ];
    let structural: BTreeSet<_> = graph
        .records
        .iter()
        .filter_map(|record| {
            if record
                .parts
                .iter()
                .any(|part| structural_types.contains(&part.type_id))
            {
                record.identifier
            } else {
                None
            }
        })
        .collect();
    let mut seen = BTreeSet::new();
    let mut slides = Vec::new();
    for id in ids {
        if !seen.insert(id) {
            return None;
        }
        let bytes = typed(graph, id, s::document_constants::VIEW_SLIDE_TYPE)?;
        let drawables = super::references(bytes, s::view_slide::DRAWABLES)?;
        remaining = remaining.checked_sub(drawables.len())?;
        let mut local = BTreeSet::new();
        for drawable in &drawables {
            if structural.contains(drawable)
                || !graph.objects.contains_key(drawable)
                || !local.insert(*drawable)
            {
                return None;
            }
        }
        // Unknown existing objects and cross-slide aliases stay in their source
        // order. The caller decides their rendering and editing capabilities.
        slides.push(Sheet {
            id,
            drawables,
            name: None,
        });
    }
    Some(PrimaryPresentation { root, slides })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use lc_fixtures::{archive, table};

    type Node = (u64, u64, Vec<u8>);

    fn reference(field: u32, id: u64) -> Vec<u8> {
        let mut bytes = Vec::new();
        table::reference(field, id, &mut bytes);
        bytes
    }

    fn nodes() -> Vec<Node> {
        let mut order = Vec::new();
        table::b(
            s::view_deck::ORDER.number,
            &reference(s::view_deck_order::LIST.number, 4),
            &mut order,
        );
        let mut list = reference(s::view_slide_list::SLIDES.number, 30);
        list.extend(reference(s::view_slide_list::SLIDES.number, 20));
        let mut slide = reference(s::view_slide::DRAWABLES.number, 200);
        slide.extend(reference(s::view_slide::DRAWABLES.number, 100));
        // Neither a root alias nor a slide alias grants primary membership.
        let mut root = reference(s::view_deck_root::DECK.number, 2);
        root.extend(reference(42, 50));
        slide.extend(reference(42, 400));
        vec![
            (1, s::document_constants::VIEW_DECK_ROOT_TYPE, root),
            (2, s::document_constants::VIEW_DECK_TYPE, order),
            (4, s::document_constants::VIEW_LIST_TYPE, list),
            (20, s::document_constants::VIEW_SLIDE_TYPE, Vec::new()),
            (30, s::document_constants::VIEW_SLIDE_TYPE, slide),
            (
                50,
                s::document_constants::VIEW_SLIDE_TYPE,
                reference(7, 400),
            ),
            (100, s::shape_item::TYPE_ID, Vec::new()),
            (200, 910_002, Vec::new()),
            (400, s::shape_item::TYPE_ID, Vec::new()),
        ]
    }

    fn read(nodes: &[Node]) -> Option<PrimaryPresentation> {
        let mut raw = Vec::new();
        for (id, kind, bytes) in nodes {
            raw.extend(archive(*id, *kind, bytes).unwrap());
        }
        let mut graph = Graph::default();
        graph.insert_entry(0, &raw).unwrap();
        verified_presentation(&graph)
    }

    fn node(nodes: &mut [Node], id: u64) -> &mut Node {
        nodes.iter_mut().find(|node| node.0 == id).unwrap()
    }

    #[test]
    fn primary_order_empty_slides_and_unknown_objects_are_preserved() {
        let nodes = nodes();
        let presentation = read(&nodes).unwrap();
        assert_eq!(presentation.root, 1);
        assert_eq!(
            presentation.slides,
            [
                Sheet {
                    id: 30,
                    drawables: vec![200, 100],
                    name: None,
                },
                Sheet {
                    id: 20,
                    drawables: Vec::new(),
                    name: None,
                },
            ]
        );
        let mut reordered = nodes;
        reordered.reverse();
        assert_eq!(read(&reordered), Some(presentation));
    }

    #[test]
    fn cross_slide_aliases_are_retained_but_duplicate_order_entries_are_rejected() {
        let mut nodes = nodes();
        node(&mut nodes, 20).2 = reference(s::view_slide::DRAWABLES.number, 100);
        let presentation = read(&nodes).unwrap();
        assert_eq!(presentation.slides[1].drawables, [100]);
        node(&mut nodes, 4)
            .2
            .extend(reference(s::view_slide_list::SLIDES.number, 30));
        assert!(read(&nodes).is_none());
        let mut nodes = self::nodes();
        node(&mut nodes, 30)
            .2
            .extend(reference(s::view_slide::DRAWABLES.number, 100));
        assert!(read(&nodes).is_none());
    }

    #[test]
    fn structural_records_cannot_be_drawable_references() {
        for target in [1, 2, 4, 20, 30, 50] {
            let mut nodes = nodes();
            node(&mut nodes, 30).2 = reference(s::view_slide::DRAWABLES.number, target);
            assert!(read(&nodes).is_none(), "structural target {target}");
        }
    }

    #[test]
    fn empty_primary_list_has_no_invented_slides() {
        let mut nodes = nodes();
        node(&mut nodes, 4).2.clear();
        assert!(read(&nodes).unwrap().slides.is_empty());
    }

    #[test]
    fn missing_or_mistyped_primary_targets_are_rejected() {
        for id in [2, 4, 20, 30, 100, 200] {
            let mut nodes = nodes();
            nodes.retain(|node| node.0 != id);
            assert!(read(&nodes).is_none(), "missing target {id}");
        }
        for id in [2, 4, 20, 30] {
            let mut nodes = nodes();
            node(&mut nodes, id).1 = 910_003;
            assert!(read(&nodes).is_none(), "wrong target type {id}");
        }
    }

    #[test]
    fn ambiguous_roots_and_duplicate_physical_chain_objects_are_rejected() {
        for id in [1, 2, 4, 20, 30] {
            let mut nodes = nodes();
            let duplicate = node(&mut nodes, id).clone();
            nodes.push(duplicate);
            assert!(read(&nodes).is_none(), "duplicate physical object {id}");
        }
        let mut nodes = nodes();
        nodes.push((99, s::document_constants::VIEW_DECK_ROOT_TYPE, Vec::new()));
        assert!(read(&nodes).is_none());
    }

    #[test]
    fn malformed_or_ambiguous_order_and_reference_envelopes_are_rejected() {
        let cases = [
            (1, Vec::new()),
            (1, vec![16, 2]),
            (1, vec![18, 4, 8, 2, 16, 0]),
            (2, Vec::new()),
            (2, vec![24, 4]),
            (2, vec![26, 2, 16, 4]),
            (4, vec![16, 30]),
            (30, vec![56, 100]),
            (30, vec![58, 4, 8, 100, 8, 100]),
        ];
        for (id, bytes) in cases {
            let mut nodes = nodes();
            node(&mut nodes, id).2 = bytes;
            assert!(read(&nodes).is_none(), "malformed object {id}");
        }
        for id in [1, 2] {
            let mut nodes = nodes();
            let object = node(&mut nodes, id);
            object.2.extend(object.2.clone());
            assert!(read(&nodes).is_none(), "duplicate singular field {id}");
        }
    }

    #[test]
    fn primary_reference_budget_is_shared_across_slides() {
        let mut nodes = nodes();
        nodes.retain(|node| node.0 < 20);
        let mut drawables = Vec::new();
        for id in 10_000..11_024 {
            table::reference(s::view_slide::DRAWABLES.number, id, &mut drawables);
            nodes.push((id, 910_002, Vec::new()));
        }
        let mut list = Vec::new();
        for id in 1_000..1_127 {
            table::reference(s::view_slide_list::SLIDES.number, id, &mut list);
            nodes.push((
                id,
                s::document_constants::VIEW_SLIDE_TYPE,
                drawables.clone(),
            ));
        }
        node(&mut nodes, 4).2 = list;
        assert_eq!(read(&nodes).unwrap().slides.len(), 127);
        node(&mut nodes, 4)
            .2
            .extend(reference(s::view_slide_list::SLIDES.number, 1_127));
        nodes.push((1_127, s::document_constants::VIEW_SLIDE_TYPE, drawables));
        assert!(read(&nodes).is_none());
    }
}
