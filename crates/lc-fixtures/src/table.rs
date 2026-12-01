//! Synthetic table values and control domains, authored without sample content.
use crate::{Item, archive, package};
use lc_container::{Result, iwa};
use lc_schema as s;
pub fn n(k: u32, v: u64, o: &mut Vec<u8>) {
    iwa::put_varint(k as u64 * 8, o);
    iwa::put_varint(v, o)
}
pub fn b(k: u32, v: &[u8], o: &mut Vec<u8>) {
    iwa::put_varint(k as u64 * 8 + 2, o);
    iwa::put_varint(v.len() as u64, o);
    o.extend(v)
}
fn f(k: u32, v: f32, o: &mut Vec<u8>) {
    iwa::put_varint(k as u64 * 8 + 5, o);
    o.extend(v.to_le_bytes())
}
fn d(k: u32, v: f64, o: &mut Vec<u8>) {
    iwa::put_varint(k as u64 * 8 + 1, o);
    o.extend(v.to_le_bytes())
}
pub fn reference(k: u32, id: u64, o: &mut Vec<u8>) {
    let mut r = Vec::new();
    n(1, id, &mut r);
    b(k, &r, o)
}
pub fn cell(kind: u8, number: Option<f64>, indices: &[(u8, u32)]) -> Vec<u8> {
    let mut flags = if number.is_some() { 2u32 } else { 0 };
    for (bit, _) in indices {
        flags |= 1 << bit;
    }
    let mut out = vec![5, kind, 0, 0, 0, 0, 0, 0];
    out.extend(flags.to_le_bytes());
    if let Some(v) = number {
        out.extend(v.to_le_bytes())
    }
    let mut indices = indices.to_vec();
    indices.sort_by_key(|(bit, _)| *bit);
    for (_, v) in indices {
        out.extend(v.to_le_bytes())
    }
    out
}
pub fn row(index: u32, cells: &[Vec<u8>]) -> Vec<u8> {
    let mut data = Vec::new();
    let mut offsets = Vec::new();
    for c in cells {
        offsets.extend((data.len() as u16).to_le_bytes());
        data.extend(c)
    }
    let mut out = Vec::new();
    n(1, index as u64, &mut out);
    n(2, cells.len() as u64, &mut out);
    n(5, 5, &mut out);
    b(6, &data, &mut out);
    b(7, &offsets, &mut out);
    out
}
fn headers(values: &[f32]) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, v) in values.iter().enumerate() {
        let mut entry = Vec::new();
        n(1, i as u64, &mut entry);
        f(2, *v, &mut entry);
        b(2, &entry, &mut out)
    }
    out
}
fn strings() -> Vec<u8> {
    let mut out = Vec::new();
    n(1, 1, &mut out);
    for (i, text) in [
        "병합 셀",
        "한글 😀",
        "<script>\"'&\u{1}",
        "첫째",
        "둘째",
        "셋째",
    ]
    .iter()
    .enumerate()
    {
        let mut e = Vec::new();
        n(1, (i + 1) as u64, &mut e);
        b(3, text.as_bytes(), &mut e);
        b(3, &e, &mut out)
    }
    out
}
fn controls() -> Vec<u8> {
    let mut out = Vec::new();
    n(1, 12, &mut out);
    for (id, kind) in [(1, 8), (2, 6), (3, 7)] {
        let mut control = Vec::new();
        n(1, kind, &mut control);
        if kind == 6 {
            d(3, 0., &mut control);
            d(4, 5., &mut control);
            d(5, 1., &mut control)
        }
        if kind == 7 {
            reference(6, 607, &mut control);
        }
        let mut entry = Vec::new();
        n(1, id, &mut entry);
        b(12, &control, &mut entry);
        b(3, &entry, &mut out)
    }
    out
}
pub fn model() -> Vec<u8> {
    let mut store = Vec::new();
    let mut rh = Vec::new();
    reference(2, 601, &mut rh);
    b(1, &rh, &mut store);
    reference(2, 602, &mut store);
    let mut tile = Vec::new();
    n(1, 0, &mut tile);
    reference(2, 603, &mut tile);
    let mut tiles = Vec::new();
    b(1, &tile, &mut tiles);
    n(2, 256, &mut tiles);
    b(3, &tiles, &mut store);
    reference(4, 604, &mut store);
    reference(21, 605, &mut store);
    reference(13, 606, &mut store);
    let mut out = Vec::new();
    b(4, &store, &mut out);
    n(6, 4, &mut out);
    n(7, 4, &mut out);
    d(16, 20., &mut out);
    d(17, 80., &mut out);

    out
}
pub fn streams() -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut root = Vec::new();
    reference(1, 20, &mut root);
    out.extend(archive(1, s::document_root::TYPE_ID, &root)?);
    let mut sh = Vec::new();
    reference(2, 101, &mut sh);
    reference(2, 102, &mut sh);
    out.extend(archive(20, s::sheet_root::TYPE_ID, &sh)?);
    let mut pos = Vec::new();
    f(1, 20., &mut pos);
    f(2, 30., &mut pos);
    let mut size = Vec::new();
    f(1, 360., &mut size);
    f(2, 130., &mut size);
    let mut geo = Vec::new();
    b(1, &pos, &mut geo);
    b(2, &size, &mut geo);
    let mut base = Vec::new();
    b(1, &geo, &mut base);
    let mut table = Vec::new();
    b(1, &base, &mut table);
    reference(2, 501, &mut table);
    out.extend(archive(101, s::table_item::TYPE_ID, &table)?);
    out.extend(archive(102, s::chart_item::TYPE_ID, &[])?);
    out.extend(archive(501, s::table_model::TYPE_ID, &model())?);
    out.extend(archive(
        601,
        s::table_headers::TYPE_ID,
        &headers(&[25., 35., 30., 40.]),
    )?);
    out.extend(archive(
        602,
        s::table_headers::TYPE_ID,
        &headers(&[80., 100., 90., 90.]),
    )?);
    let empty = cell(0, None, &[]);
    let mut tile = Vec::new();
    for (i, cells) in [
        vec![
            cell(3, None, &[(3, 1)]),
            empty.clone(),
            empty.clone(),
            empty.clone(),
        ],
        vec![
            cell(3, None, &[(3, 2)]),
            cell(6, Some(1.), &[]),
            cell(2, Some(-12.5), &[]),
            cell(2, Some(42.), &[(9, 1)]),
        ],
        vec![
            cell(6, Some(1.), &[(10, 1)]),
            cell(2, Some(4.), &[(10, 2)]),
            cell(3, None, &[(3, 5), (10, 3)]),
            empty.clone(),
        ],
        vec![
            cell(3, None, &[(3, 3)]),
            empty.clone(),
            empty.clone(),
            empty,
        ],
    ]
    .iter()
    .enumerate()
    {
        b(5, &row(i as u32, cells), &mut tile)
    }
    out.extend(archive(603, s::table_tile::TYPE_ID, &tile)?);
    out.extend(archive(604, s::table_list::TYPE_ID, &strings())?);
    out.extend(archive(605, s::table_list::TYPE_ID, &controls())?);
    let mut popup = Vec::new();
    for text in ["첫째", "둘째", "셋째"] {
        let mut item = Vec::new();
        n(
            s::table_popup_item::KIND.number,
            s::table_constants::POPUP_TEXT_KIND,
            &mut item,
        );
        let mut text_wrapper = Vec::new();
        b(1, text.as_bytes(), &mut text_wrapper);
        b(5, &text_wrapper, &mut item);
        b(2, &item, &mut popup)
    }
    out.extend(archive(607, s::table_popup::TYPE_ID, &popup)?);
    let mut origin = Vec::new();
    f(1, f32::from_bits(0), &mut origin);
    let mut extent = Vec::new();
    f(1, f32::from_bits(1 | (2 << 16)), &mut extent);
    let mut merge = Vec::new();
    b(1, &origin, &mut merge);
    b(2, &extent, &mut merge);
    let mut merges = Vec::new();
    b(1, &merge, &mut merges);
    out.extend(archive(606, s::table_merges::TYPE_ID, &merges)?);
    Ok(out)
}
pub fn build() -> Result<Vec<u8>> {
    let bytes = iwa::encode_chunks(&streams()?)?;
    package(&[Item::stored("Index/Document.iwa", &bytes)])
}
