//! Counts-only diagnostics for the existing opt-in, local document trial.
use lc_model::{Document, DrawableKind, layout::VerifiedLayout, table::CellValue, text::IndexUnit};
use std::collections::BTreeSet;

const VISIT_LIMIT: usize = 131_072;

fn mapped_text(document: &Document, id: u64) -> bool {
    document
        .text_owners
        .get(&id)
        .is_some_and(|storage| document.texts.contains_key(storage))
}

// Text, number, boolean, formula, unsupported, and explicitly modeled empty.
// Plain/rich strings have already been combined by the semantic table reader.
fn cell_counts(document: &Document, ids: &BTreeSet<u64>) -> [usize; 6] {
    let mut counts = [0usize; 6];
    for cell in ids
        .iter()
        .filter_map(|id| document.tables.get(id))
        .flat_map(|table| table.cells.values())
    {
        let index = match cell.value {
            CellValue::Text(_) => 0,
            CellValue::Number(_) => 1,
            CellValue::Bool(_) => 2,
            CellValue::Formula { .. } => 3,
            CellValue::Unsupported { .. } => 4,
            CellValue::Empty => 5,
        };
        // Do not inspect formula results or print any scalar cell value.
        counts[index] += 1;
    }
    counts
}

pub(super) fn describe(document: &Document) -> Option<String> {
    match document.verified_layout.as_ref()? {
        VerifiedLayout::WordBody(body) => {
            let storage = document.texts.get(&body.storage);
            let editability = storage.map_or("unresolved", |storage| storage.editability.code());
            let unknown = storage.map_or(0, |storage| {
                storage
                    .attributes
                    .iter()
                    .filter(|table| table.index_unit == IndexUnit::Unknown)
                    .count()
            });
            let unknown_fields: BTreeSet<_> = storage
                .into_iter()
                .flat_map(|storage| &storage.attributes)
                .filter(|table| table.index_unit == IndexUnit::Unknown)
                .map(|table| table.field_number)
                .collect();
            let fields = if unknown_fields.is_empty() {
                "none".to_owned()
            } else {
                unknown_fields
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            };
            let tables = storage.map_or(0, |storage| storage.attributes.len());
            let unknown_entries = storage.map_or(0, |storage| {
                storage
                    .attributes
                    .iter()
                    .filter(|table| table.index_unit == IndexUnit::Unknown)
                    .map(|table| table.indices.len())
                    .sum::<usize>()
            });
            let paragraphs = storage.map_or(0, |storage| storage.paragraphs.len());
            let runs = storage.map_or(0, |storage| {
                storage
                    .paragraphs
                    .iter()
                    .map(|paragraph| paragraph.runs.len())
                    .sum::<usize>()
            });
            Some(format!(
                "글진단=본문 본문등급={editability} 미확인색인표={unknown} 미확인색인번호={fields} 속성표={tables} 미확인색인항목={unknown_entries} 문단={paragraphs} 서식구간={runs}"
            ))
        }
        VerifiedLayout::Presentation(deck) => {
            let direct: BTreeSet<_> = deck
                .slides
                .iter()
                .flat_map(|slide| &slide.drawables)
                .copied()
                .collect();
            let mut kinds = [0usize; 8];
            for id in &direct {
                let index = match document.drawables.get(id).map(|object| object.kind) {
                    Some(DrawableKind::Shape) => 0,
                    Some(DrawableKind::Group) => 1,
                    Some(DrawableKind::Table) => 2,
                    Some(DrawableKind::Image) => 3,
                    Some(DrawableKind::Media) => 4,
                    Some(DrawableKind::Chart) => 5,
                    Some(DrawableKind::Unknown) => 6,
                    None => 7,
                };
                kinds[index] += 1;
            }
            let mut visited = direct.clone();
            let mut pending: Vec<_> = direct.iter().copied().collect();
            let mut remaining = VISIT_LIMIT;
            let mut complete = direct.len() <= VISIT_LIMIT;
            while complete {
                let Some(id) = pending.pop() else { break };
                let Some(group) = document.drawables.get(&id) else {
                    continue;
                };
                if group.kind != DrawableKind::Group {
                    continue;
                }
                let Some(next) = remaining.checked_sub(group.children.len()) else {
                    complete = false;
                    break;
                };
                remaining = next;
                for child in &group.children {
                    if !visited.contains(child) {
                        if visited.len() == VISIT_LIMIT {
                            complete = false;
                            break;
                        }
                        visited.insert(*child);
                        pending.push(*child);
                    }
                }
            }
            // Only evidenced group children are followed: ownership-only ink,
            // arbitrary references, detached parents, and previews are excluded.
            let nested: BTreeSet<_> = visited.difference(&direct).copied().collect();
            let direct_text = direct
                .iter()
                .filter(|id| mapped_text(document, **id))
                .count();
            let nested_text = nested
                .iter()
                .filter(|id| mapped_text(document, **id))
                .count();
            let unresolved_tables = visited
                .iter()
                .filter(|id| {
                    document
                        .drawables
                        .get(id)
                        .is_some_and(|object| object.kind == DrawableKind::Table)
                        && !document.tables.contains_key(id)
                })
                .count();
            let direct_cells = cell_counts(document, &direct);
            let nested_cells = cell_counts(document, &nested);
            let primary_slides: BTreeSet<_> = deck.slides.iter().map(|slide| slide.id).collect();
            let mut table_canvas_aliases = [0usize; 3];
            for id in &direct {
                if document
                    .drawables
                    .get(id)
                    .is_none_or(|object| object.kind != DrawableKind::Table)
                {
                    continue;
                }
                for canvas in document
                    .sheets
                    .iter()
                    .filter(|canvas| canvas.drawables.contains(id))
                {
                    let index = if primary_slides.contains(&canvas.id) {
                        0
                    } else if document
                        .tables
                        .get(id)
                        .is_some_and(|table| table.model_id == canvas.id)
                    {
                        1
                    } else {
                        2
                    };
                    table_canvas_aliases[index] += 1;
                }
            }
            Some(format!(
                "글진단=주목록 주직접={} 도형={} 묶음={} 표={} 그림={} 미디어={} 차트={} 미해석={} 모델없음={} 직접글연결={} 묶음하위={} 묶음하위글연결={} 직접표글셀={} 묶음하위표글셀={} 직접표숫자셀={} 직접표논리셀={} 직접표수식셀={} 직접표미지원셀={} 직접표빈셀={} 묶음하위표숫자셀={} 묶음하위표논리셀={} 묶음하위표수식셀={} 묶음하위표미지원셀={} 묶음하위표빈셀={} 표모델없음={} 직접표주캔버스참조={} 직접표모델캔버스참조={} 직접표기타캔버스참조={} 순회={}",
                direct.len(),
                kinds[0],
                kinds[1],
                kinds[2],
                kinds[3],
                kinds[4],
                kinds[5],
                kinds[6],
                kinds[7],
                direct_text,
                nested.len(),
                nested_text,
                direct_cells[0],
                nested_cells[0],
                direct_cells[1],
                direct_cells[2],
                direct_cells[3],
                direct_cells[4],
                direct_cells[5],
                nested_cells[1],
                nested_cells[2],
                nested_cells[3],
                nested_cells[4],
                nested_cells[5],
                unresolved_tables,
                table_canvas_aliases[0],
                table_canvas_aliases[1],
                table_canvas_aliases[2],
                if complete { "complete" } else { "limit" },
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use lc_model::{
        Sheet,
        graph::Graph,
        layout::{PrimaryPresentation, WordBody},
        table::{Cell, Table},
        text::{AttributeTable, Editability},
    };

    #[test]
    fn primary_group_text_is_counted_without_source_text_or_identifiers() {
        let raw = lc_fixtures::other_kinds::streams().unwrap();
        let mut graph = Graph::default();
        graph.insert_entry(0, &raw).unwrap();
        let mut document = Document::from_graph(&graph).unwrap();
        document.verified_layout = Some(VerifiedLayout::Presentation(PrimaryPresentation {
            root: 1,
            slides: vec![Sheet {
                id: 20,
                drawables: vec![200, 102],
                name: None,
            }],
        }));
        let description = describe(&document).unwrap();
        assert!(description.contains("주직접=2 도형=1 묶음=1 표=0"));
        assert!(description.contains("직접글연결=1 묶음하위=1 묶음하위글연결=0"));
        assert!(description.contains("순회=complete"));
        assert!(!description.contains(&document.texts[&501].text));
        assert!(!description.contains("200"));
        assert!(!description.contains("501"));
    }

    #[test]
    fn body_diagnostic_reports_only_editability_and_unknown_index_count() {
        let raw = lc_fixtures::other_kinds::streams().unwrap();
        let mut graph = Graph::default();
        graph.insert_entry(0, &raw).unwrap();
        let mut document = Document::from_graph(&graph).unwrap();
        assert!(describe(&document).is_none());
        document.verified_layout = Some(VerifiedLayout::WordBody(WordBody {
            root: 10,
            storage: 501,
        }));
        let storage = document.texts.get_mut(&501).unwrap();
        storage.editability = Editability::LockedContent;
        storage.attributes = vec![
            AttributeTable {
                field_number: 99,
                indices: vec![314_159],
                index_unit: IndexUnit::Unknown,
            },
            AttributeTable {
                field_number: 17,
                indices: vec![2, 3],
                index_unit: IndexUnit::Unknown,
            },
            AttributeTable {
                field_number: 99,
                indices: Vec::new(),
                index_unit: IndexUnit::Unknown,
            },
            AttributeTable {
                field_number: 88,
                indices: vec![0],
                index_unit: IndexUnit::Utf16,
            },
        ];
        let description = describe(&document).unwrap();
        assert!(
            description.contains("본문등급=locked-content 미확인색인표=3 미확인색인번호=17,99")
        );
        assert!(description.contains("속성표=4 미확인색인항목=3"));
        assert!(!description.contains("314159"));
        assert!(!description.contains(&document.texts[&501].text));
        document.texts.clear();
        assert_eq!(
            describe(&document).unwrap(),
            "글진단=본문 본문등급=unresolved 미확인색인표=0 미확인색인번호=none 속성표=0 미확인색인항목=0 문단=0 서식구간=0"
        );
    }

    #[test]
    fn table_categories_and_canvas_roles_never_disclose_cell_values() {
        let raw = lc_fixtures::other_kinds::streams().unwrap();
        let mut graph = Graph::default();
        graph.insert_entry(0, &raw).unwrap();
        let mut document = Document::from_graph(&graph).unwrap();
        document.verified_layout = Some(VerifiedLayout::Presentation(PrimaryPresentation {
            root: 1,
            slides: vec![Sheet {
                id: 20,
                drawables: vec![102, 200],
                name: None,
            }],
        }));
        document.text_owners.clear();
        let values = [
            CellValue::Text("PRIVATE_CELL_TEXT".into()),
            CellValue::Number(932_475.0),
            CellValue::Bool(true),
            CellValue::Formula {
                stored: Box::new(CellValue::Text("PRIVATE_FORMULA_TEXT".into())),
            },
            CellValue::Unsupported { kind: 249 },
            CellValue::Empty,
        ];
        let cells = values
            .into_iter()
            .enumerate()
            .map(|(column, value)| {
                (
                    (0, column as u32),
                    Cell {
                        value,
                        control: None,
                        fill: None,
                        text: None,
                    },
                )
            })
            .collect();
        let table = Table {
            id: 102,
            model_id: 999,
            rows: 1,
            columns: 6,
            row_heights: Vec::new(),
            column_widths: Vec::new(),
            cells,
            merges: Vec::new(),
            name: None,
            name_shown: false,
            header_rows: 0,
            header_columns: 0,
            looks: Default::default(),
        };
        for id in [101, 102] {
            document.drawables.get_mut(&id).unwrap().kind = DrawableKind::Table;
            let mut value = table.clone();
            value.id = id;
            document.tables.insert(id, value);
        }
        for id in [999, 888] {
            document.sheets.push(Sheet {
                id,
                drawables: vec![102],
                name: None,
            });
        }
        let description = describe(&document).unwrap();
        for role in ["직접", "묶음하위"] {
            for category in ["글", "숫자", "논리", "수식", "미지원", "빈"] {
                assert!(description.contains(&format!("{role}표{category}셀=1")));
            }
        }
        assert!(
            description
                .contains("직접표주캔버스참조=1 직접표모델캔버스참조=1 직접표기타캔버스참조=1")
        );
        for private in [
            "PRIVATE_CELL_TEXT",
            "PRIVATE_FORMULA_TEXT",
            "932475",
            "249",
            "true",
        ] {
            assert!(!description.contains(private));
        }
    }
}
