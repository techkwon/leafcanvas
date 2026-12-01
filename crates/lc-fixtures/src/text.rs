//! Authored text, styling and UTF-16 boundaries. No sample content.
use crate::{Item, archive, package};
use lc_container::{Result, iwa};
use lc_schema as s;
fn b(n: u32, v: &[u8], o: &mut Vec<u8>) {
    iwa::put_varint(n as u64 * 8 + 2, o);
    iwa::put_varint(v.len() as u64, o);
    o.extend(v)
}
fn n(k: u32, v: u64, o: &mut Vec<u8>) {
    iwa::put_varint(k as u64 * 8, o);
    iwa::put_varint(v, o)
}
fn f(k: u32, v: f32, o: &mut Vec<u8>) {
    iwa::put_varint(k as u64 * 8 + 5, o);
    o.extend(v.to_le_bytes())
}
fn reference(k: u32, id: u64, o: &mut Vec<u8>) {
    let mut r = Vec::new();
    n(s::reference::ID.number, id, &mut r);
    b(k, &r, o)
}
fn pair(x: f32, y: f32) -> Vec<u8> {
    let mut v = Vec::new();
    f(s::position_pair::X.number, x, &mut v);
    f(s::position_pair::Y.number, y, &mut v);
    v
}
fn shape(id: u64, sid: u64, is_box: bool) -> Vec<u8> {
    let mut geometry = Vec::new();
    b(
        s::item_placement::POSITION.number,
        &pair(-40. + (id - 101) as f32 * 330., -20.),
        &mut geometry,
    );
    b(
        s::item_placement::SIZE.number,
        &pair(300., 110.),
        &mut geometry,
    );
    let mut base = Vec::new();
    b(s::drawing_base::GEOMETRY.number, &geometry, &mut base);
    let mut styled = Vec::new();
    b(s::styled_shape::BASE.number, &base, &mut styled);
    let mut shape = Vec::new();
    b(s::shape_outer::STYLED.number, &styled, &mut shape);
    reference(s::text_shape::STORAGE.number, sid, &mut shape);
    reference(s::text_shape::DEPRECATED_STORAGE.number, sid, &mut shape);
    n(s::text_shape::IS_BOX.number, u64::from(is_box), &mut shape);
    shape
}
pub fn table(rows: &[(usize, Option<u64>)]) -> Vec<u8> {
    let mut table = Vec::new();
    for (at, id) in rows {
        let mut row = Vec::new();
        n(s::text_entry::INDEX.number, *at as u64, &mut row);
        if let Some(id) = id {
            reference(s::text_entry::REFERENCE.number, *id, &mut row);
        }
        b(s::text_table::ENTRIES.number, &row, &mut table);
    }
    table
}
pub fn storage(text: &str, styles: &[(usize, Option<u64>)], field: Option<u64>) -> Vec<u8> {
    let mut body = Vec::new();
    b(s::text_storage::CHUNKS.number, text.as_bytes(), &mut body);
    b(
        s::text_storage::PARAGRAPHS.number,
        &table(&[(0, Some(601))]),
        &mut body,
    );
    if !styles.is_empty() {
        b(
            s::text_storage::CHARACTERS.number,
            &table(styles),
            &mut body,
        );
    }
    if let Some(id) = field {
        b(
            s::text_storage::FIELDS.number,
            &table(&[(0, Some(id)), (text.encode_utf16().count(), None)]),
            &mut body,
        );
    }
    body
}
pub fn streams() -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    let mut root = Vec::new();
    reference(s::document_root::SHEETS.number, 20, &mut root);
    reference(s::document_root::SHEETS.number, 10, &mut root);
    raw.extend(archive(1, s::document_root::TYPE_ID, &root)?);
    let mut sheet = Vec::new();
    for id in 101..=104 {
        reference(s::sheet_root::DRAWABLES.number, id, &mut sheet)
    }
    raw.extend(archive(20, s::sheet_root::TYPE_ID, &sheet)?);
    let mut sheet = Vec::new();
    reference(s::sheet_root::DRAWABLES.number, 105, &mut sheet);
    raw.extend(archive(10, s::sheet_root::TYPE_ID, &sheet)?);
    for id in 101..=105 {
        raw.extend(archive(
            id,
            s::shape_item::TYPE_ID,
            &shape(id, id + 400, id != 102),
        )?);
    }
    for (id, text, styles, field) in [
        (501, "한글 Latin 😀\n둘째 줄", vec![(0, Some(602))], None),
        (
            502,
            "가😀ABC 나",
            vec![(0, Some(602)), (3, Some(603)), (6, None)],
            None,
        ),
        (503, "안전한 링크", vec![(0, Some(602))], Some(700)),
        (504, "", vec![], None),
        (
            505,
            "<&>\"'\u{1} CSS url(https://example.invalid) 😀",
            vec![(0, Some(604))],
            None,
        ),
    ] {
        raw.extend(archive(
            id,
            s::text_storage::TYPE_ID,
            &storage(text, &styles, field),
        )?);
    }
    let mut color = Vec::new();
    n(s::paint_color::MODEL.number, 1, &mut color);
    f(s::paint_color::RED.number, 0.2, &mut color);
    f(s::paint_color::GREEN.number, 0.4, &mut color);
    f(s::paint_color::BLUE.number, 0.6, &mut color);
    f(s::paint_color::ALPHA.number, 0.8, &mut color);
    let mut props = Vec::new();
    f(s::text_properties::SIZE.number, 18., &mut props);
    b(s::text_properties::FONT.number, b"Helvetica", &mut props);
    b(s::text_properties::COLOR.number, &color, &mut props);
    let mut pprops = Vec::new();
    n(
        s::text_paragraph_properties::ALIGNMENT.number,
        2,
        &mut pprops,
    );
    let mut pstyle = Vec::new();
    b(
        s::text_paragraph_style::CHARACTERS.number,
        &props,
        &mut pstyle,
    );
    b(
        s::text_paragraph_style::PROPERTIES.number,
        &pprops,
        &mut pstyle,
    );
    raw.extend(archive(601, s::text_paragraph_style::TYPE_ID, &pstyle)?);
    for id in 602..=604 {
        let mut props = Vec::new();
        if id == 602 {
            b(
                s::text_properties::FONT.number,
                "없는 글꼴".as_bytes(),
                &mut props,
            );
        } else if id == 603 {
            n(s::text_properties::BOLD.number, 1, &mut props);
            n(s::text_properties::ITALIC.number, 1, &mut props);
            f(s::text_properties::SIZE.number, 24., &mut props);
        } else {
            b(
                s::text_properties::FONT.number,
                b"\";background:url(https://example.invalid)",
                &mut props,
            );
        }
        let mut style = Vec::new();
        if id == 603 {
            let mut base = Vec::new();
            reference(s::text_style_base::PARENT.number, 602, &mut base);
            b(s::text_character_style::BASE.number, &base, &mut style);
        }
        b(
            s::text_character_style::PROPERTIES.number,
            &props,
            &mut style,
        );
        raw.extend(archive(id, s::text_character_style::TYPE_ID, &style)?);
    }
    // A link is a field reference; it is intentionally never rendered as an anchor.
    let mut link = Vec::new();
    b(
        s::text_hyperlink::TARGET.number,
        b"https://example.invalid/?a=1&b=2",
        &mut link,
    );
    raw.extend(archive(700, s::text_hyperlink::TYPE_ID, &link)?);
    Ok(raw)
}
pub fn build() -> Result<Vec<u8>> {
    let compressed = iwa::encode_chunks(&streams()?)?;
    package(&[Item::stored("Index/Document.iwa", &compressed)])
}
