//! Pure authored model fixture. No sample strings or assets.
use crate::{Item, archive, package};
use lc_container::{Result, iwa};
use lc_schema as s;
fn field(number: u32, body: &[u8], out: &mut Vec<u8>) {
    iwa::put_varint(((number as u64) << 3) | 2, out);
    iwa::put_varint(body.len() as u64, out);
    out.extend(body);
}
fn reference(number: u32, id: u64, out: &mut Vec<u8>) {
    let mut b = Vec::new();
    iwa::put_varint((s::reference::ID.number as u64) << 3, &mut b);
    iwa::put_varint(id, &mut b);
    field(number, &b, out);
}
pub fn streams() -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    let mut root = Vec::new();
    reference(s::document_root::SHEETS.number, 20, &mut root);
    reference(s::document_root::SHEETS.number, 10, &mut root);
    raw.extend(archive(1, s::document_root::TYPE_ID, &root)?);
    let mut first = Vec::new();
    for id in [101, 102, 103, 104, 105, 106, 107] {
        reference(s::sheet_root::DRAWABLES.number, id, &mut first);
    }
    raw.extend(archive(20, s::sheet_root::TYPE_ID, &first)?);
    raw.extend(archive(10, s::sheet_root::TYPE_ID, &[])?);
    for (id, tid) in [
        (101, s::shape_item::TYPE_ID),
        (102, s::image_item::TYPE_ID),
        (103, s::media_item::TYPE_ID),
        (104, s::group_item::TYPE_ID),
        (105, s::table_item::TYPE_ID),
        (106, s::chart_item::TYPE_ID),
        (107, 987654),
    ] {
        let mut b = Vec::new();
        if tid == s::group_item::TYPE_ID {
            reference(s::group_item::CHILDREN.number, 101, &mut b);
        }
        // Deliberately unknown field and private marker; reader must preserve it.
        field(12345, b"LC-MODEL-PRIVATE-MARKER", &mut b);
        raw.extend(archive(id, tid, &b)?);
    }
    Ok(raw)
}
pub fn build() -> Result<Vec<u8>> {
    let c = iwa::encode_chunks(&streams()?)?;
    package(&[Item::stored("Index/Document.iwa", &c)])
}
