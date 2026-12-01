#![allow(clippy::unwrap_used)]
use lc_model::{
    Document,
    graph::Graph,
    style,
    text::{self, Editability, IndexUnit},
};
use lc_schema as s;
fn with_raw(raw: &[u8]) -> Document {
    let mut g = Graph::default();
    g.insert_entry(0, raw).unwrap();
    Document::from_graph(&g).unwrap()
}
fn read_extra(payload: &[u8]) -> lc_container::Result<text::TextStorage> {
    let raw = lc_fixtures::text::streams().unwrap();
    let extra = lc_fixtures::archive(900, s::text_storage::TYPE_ID, payload).unwrap();
    let mut g = Graph::default();
    g.insert_entry(0, &raw).unwrap();
    g.insert_entry(1, &extra).unwrap();
    text::read(&g, 900)
}
fn blob(n: u32, b: &[u8], out: &mut Vec<u8>) {
    lc_container::iwa::put_varint(n as u64 * 8 + 2, out);
    lc_container::iwa::put_varint(b.len() as u64, out);
    out.extend(b)
}
#[test]
fn expanded_text_model_is_bounded_before_allocation() {
    // 1,000,000 empty paragraphs fit the 16 MiB text cap but each would hold
    // its own style copy; the storage must be refused instead of expanded.
    let many = "\n".repeat(1_000_000);
    assert!(matches!(
        read_extra(&lc_fixtures::text::storage(&many, &[], None)),
        Err(lc_container::Error::Limit)
    ));
    // Many paragraphs with many style rows stay linear and within budget.
    let text = "ab\n".repeat(20_000);
    let rows: Vec<_> = (0..text.encode_utf16().count())
        .step_by(3)
        .map(|i| (i, None))
        .collect();
    let started = std::time::Instant::now();
    let storage = read_extra(&lc_fixtures::text::storage(&text, &rows, None)).unwrap();
    assert_eq!(storage.paragraphs.len(), 20_001);
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}
#[test]
fn authored_text_has_all_three_classes_and_unchanged_wire() {
    let raw = lc_fixtures::text::streams().unwrap();
    let mut graph = Graph::default();
    graph.insert_entry(0, &raw).unwrap();
    let doc = Document::from_graph(&graph).unwrap();
    assert_eq!(doc.text_owners.len(), 5);
    assert_eq!(doc.text_boxes.len(), 4);
    assert_eq!(doc.texts[&501].editability, Editability::SingleRun);
    assert_eq!(doc.texts[&502].editability, Editability::Collapsible);
    assert_eq!(doc.texts[&503].editability, Editability::LockedContent);
    assert_eq!(doc.texts[&504].text, "");
    assert_eq!(doc.texts[&504].paragraphs.len(), 1);
    assert_eq!(doc.texts[&501].paragraphs.len(), 2);
    graph.verify_payload_roundtrips().unwrap();
}
#[test]
fn utf16_runs_do_not_split_emoji_and_inherit_style() {
    let raw = lc_fixtures::text::streams().unwrap();
    let d = with_raw(&raw);
    let storage = &d.texts[&502];
    let runs = &storage.paragraphs[0].runs;
    assert_eq!(storage.utf16_len, 8);
    assert_eq!(storage.text.chars().count(), 7);
    assert_eq!(storage.slice(runs[0].start, runs[0].end).unwrap(), "가😀");
    assert_eq!(storage.slice(runs[1].start, runs[1].end).unwrap(), "ABC");
    assert_eq!(storage.slice(runs[2].start, runs[2].end).unwrap(), " 나");
    assert!(runs[1].style.bold && runs[1].style.italic);
    assert_eq!(runs[1].style.size, 24.);
    assert_eq!(runs[1].style.font.as_deref(), Some("없는 글꼴"));
    assert_eq!(runs[0].style.size, 18.);
    assert_eq!(runs[2].style.font.as_deref(), Some("Helvetica"));
    assert_eq!(
        storage.paragraphs[0].style.alignment,
        style::Alignment::Center
    );
    assert!(
        storage
            .attributes
            .iter()
            .all(|a| a.index_unit == IndexUnit::Utf16)
    );
}
#[test]
fn invalid_surrogate_indices_unsorted_duplicate_and_outside_ranges_fail() {
    for positions in [
        vec![(2, Some(602))],
        vec![(4, Some(602))],
        vec![(0, Some(602)), (0, None)],
        vec![(3, None), (0, None)],
    ] {
        assert!(read_extra(&lc_fixtures::text::storage("가😀", &positions, None)).is_err());
    }
    let end = read_extra(&lc_fixtures::text::storage(
        "가😀",
        &[(0, Some(602)), (3, None)],
        None,
    ))
    .unwrap();
    assert_eq!(end.editability, Editability::SingleRun);
}
#[test]
fn links_attachments_fields_and_unknown_tables_are_conservatively_locked() {
    for field in [
        s::text_storage::ATTACHMENTS,
        s::text_storage::FIELDS,
        s::text_storage::SMART_FIELDS,
        s::text_extra_attributes::STYLES,
    ] {
        let mut payload = lc_fixtures::text::storage("글", &[], None);
        blob(
            field.number,
            &lc_fixtures::text::table(&[(0, Some(700))]),
            &mut payload,
        );
        assert_eq!(
            read_extra(&payload).unwrap().editability,
            Editability::LockedContent
        );
        let mut payload = lc_fixtures::text::storage("글", &[], None);
        blob(
            field.number,
            &lc_fixtures::text::table(&[(0, None)]),
            &mut payload,
        );
        assert_eq!(
            read_extra(&payload).unwrap().editability,
            Editability::SingleRun
        );
    }
    let mut payload = lc_fixtures::text::storage("글", &[], None);
    blob(400, &[], &mut payload);
    let storage = read_extra(&payload).unwrap();
    assert_eq!(storage.editability, Editability::LockedContent);
    assert_eq!(
        storage.attributes.last().unwrap().index_unit,
        IndexUnit::Unknown
    );
}
#[test]
fn repeated_utf8_chunks_and_trailing_empty_paragraphs_survive() {
    let mut payload = lc_fixtures::text::storage("한글", &[], None);
    blob(
        s::text_storage::CHUNKS.number,
        " Latin 😀\n\n".as_bytes(),
        &mut payload,
    );
    let storage = read_extra(&payload).unwrap();
    assert_eq!(storage.text, "한글 Latin 😀\n\n");
    assert_eq!(storage.paragraphs.len(), 3);
    let mut m = lc_wire::decode(&lc_fixtures::text::storage("글", &[], None))
        .unwrap()
        .encode();
    // Invalid UTF-8 in an independently authored chunk is rejected.
    blob(s::text_storage::CHUNKS.number, &[255], &mut m);
    assert!(matches!(
        read_extra(&m),
        Err(lc_container::Error::Corrupt("글 UTF-8"))
    ));
    // The storage's chunk field types are checked before any UTF-8 conversion.
    lc_container::iwa::put_varint(u64::from(s::text_storage::CHUNKS.number) << 3, &mut m);
    lc_container::iwa::put_varint(0, &mut m);
    assert!(matches!(
        read_extra(&m),
        Err(lc_container::Error::Corrupt("글 표"))
    ));
}
#[test]
fn corrupt_text_is_isolated_and_unknown_bytes_remain_exact() {
    let mut raw = lc_fixtures::text::streams().unwrap();
    raw.extend(lc_fixtures::archive(900, s::text_storage::TYPE_ID, &[26, 1, 255]).unwrap());
    let d = with_raw(&raw);
    assert_eq!(d.texts.len(), 5);
    assert!(
        d.unsupported
            .iter()
            .any(|u| u.object_id == 900 && u.reason == "unsupported-text")
    );
    let mut graph = Graph::default();
    graph.insert_entry(0, &raw).unwrap();
    graph.verify_payload_roundtrips().unwrap(); // Invalid UTF-8 stays lossless at the wire layer.
}
#[test]
fn merged_storage_and_style_cycles_never_become_directly_editable() {
    let raw = lc_fixtures::text::streams().unwrap();
    let mut graph = Graph::default();
    graph.insert_entry(0, &raw).unwrap();
    graph.objects.get_mut(&501).unwrap().editable = false;
    assert_eq!(
        text::read(&graph, 501).unwrap().editability,
        Editability::LockedContent
    );
    // Self-reference in a new style is rejected rather than looping.
    let mut base = Vec::new();
    blob(s::text_style_base::PARENT.number, &[8, 0x86, 7], &mut base); // 902
    let mut style = Vec::new();
    blob(s::text_character_style::BASE.number, &base, &mut style);
    let archive = lc_fixtures::archive(902, s::text_character_style::TYPE_ID, &style).unwrap();
    graph.insert_entry(1, &archive).unwrap();
    let payload = lc_fixtures::text::storage("가", &[(0, Some(902))], None);
    let archive = lc_fixtures::archive(901, s::text_storage::TYPE_ID, &payload).unwrap();
    graph.insert_entry(2, &archive).unwrap();
    assert!(text::read(&graph, 901).is_err());
}
#[test]
fn font_fallback_never_interpolates_untrusted_font_names() {
    assert_eq!(
        style::font_stack(None),
        "\"Malgun Gothic\", \"Noto Sans KR\", sans-serif"
    );
    assert_eq!(
        style::font_stack(Some("\";background:url(https://example.invalid)")),
        style::font_stack(None)
    );
    assert!(style::font_stack(Some("Helvetica")).starts_with("\"Arial\""));
}
#[test]
fn arbitrary_storage_payloads_return_without_panicking() {
    let mut seed = 17u64;
    for len in 0..512 {
        let mut payload = vec![0; len];
        for b in &mut payload {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            *b = (seed >> 32) as u8;
        }
        let archive = lc_fixtures::archive(900, s::text_storage::TYPE_ID, &payload).unwrap();
        let mut graph = Graph::default();
        if graph.insert_entry(0, &archive).is_ok() {
            let _ = text::read(&graph, 900);
        }
        let mut framed = Vec::new();
        blob(s::text_storage::CHUNKS.number, &payload, &mut framed);
        let archive = lc_fixtures::archive(901, s::text_storage::TYPE_ID, &framed).unwrap();
        let mut graph = Graph::default();
        graph.insert_entry(0, &archive).unwrap();
        let _ = text::read(&graph, 901);
    }
}

#[test]
fn unknown_attribute_columns_are_locked_and_duplicate_tables_fail() {
    let mut row = Vec::new();
    blob(2, &[8, 0xda, 4], &mut row); // style 602
    row.extend([8, 0]);
    blob(400, &[1], &mut row);
    let mut table = Vec::new();
    blob(s::text_table::ENTRIES.number, &row, &mut table);
    let mut payload = lc_fixtures::text::storage("가", &[], None);
    blob(s::text_storage::CHARACTERS.number, &table, &mut payload);
    assert_eq!(
        read_extra(&payload).unwrap().editability,
        Editability::LockedContent
    );
    let mut payload = lc_fixtures::text::storage("가", &[], None);
    blob(
        s::text_storage::PARAGRAPHS.number,
        &lc_fixtures::text::table(&[(0, None)]),
        &mut payload,
    );
    assert!(read_extra(&payload).is_err());
}
