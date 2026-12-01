//! Authored fallback-algorithm input, not a real application-format fixture.
use crate::{Item, archive, package};
use lc_container::{Result, iwa};
use lc_schema as s;

pub const PRIVATE_MARKER: &str = "LC-OTHER-KINDS-PRIVATE-MARKER";

fn bytes(field: u32, value: &[u8], out: &mut Vec<u8>) {
    iwa::put_varint(u64::from(field) * 8 + 2, out);
    iwa::put_varint(value.len() as u64, out);
    out.extend(value);
}
fn number(field: u32, value: u64, out: &mut Vec<u8>) {
    iwa::put_varint(u64::from(field) * 8, out);
    iwa::put_varint(value, out);
}
fn reference(field: u32, id: u64, out: &mut Vec<u8>) {
    let mut value = Vec::new();
    number(s::reference::ID.number, id, &mut value);
    bytes(field, &value, out);
}
fn pair(x: f32, y: f32) -> Vec<u8> {
    let mut value = Vec::new();
    for (field, number) in [
        (s::position_pair::X.number, x),
        (s::position_pair::Y.number, y),
    ] {
        iwa::put_varint(u64::from(field) * 8 + 5, &mut value);
        value.extend(number.to_le_bytes());
    }
    value
}
fn base(x: f32, y: f32, parent: u64) -> Vec<u8> {
    let mut geometry = Vec::new();
    bytes(
        s::item_placement::POSITION.number,
        &pair(x, y),
        &mut geometry,
    );
    bytes(
        s::item_placement::SIZE.number,
        &pair(120., 60.),
        &mut geometry,
    );
    let mut value = Vec::new();
    bytes(s::drawing_base::GEOMETRY.number, &geometry, &mut value);
    reference(s::drawing_ownership::PARENT.number, parent, &mut value);
    value
}
fn shape(x: f32, parent: u64, text: bool) -> Vec<u8> {
    let mut rounded = Vec::new();
    number(s::rounded_source::KIND.number, 0, &mut rounded);
    bytes(
        s::rounded_source::NATURAL_SIZE.number,
        &pair(120., 60.),
        &mut rounded,
    );
    let mut path = Vec::new();
    bytes(s::path_source::ROUNDED.number, &rounded, &mut path);
    let mut styled = Vec::new();
    bytes(
        s::styled_shape::BASE.number,
        &base(x, -15., parent),
        &mut styled,
    );
    bytes(s::shape_detail::PATH.number, &path, &mut styled);
    reference(s::shape_detail::STYLE.number, 500, &mut styled);
    let mut value = Vec::new();
    bytes(s::shape_outer::STYLED.number, &styled, &mut value);
    if text {
        reference(s::text_shape::STORAGE.number, 501, &mut value);
        number(s::text_shape::IS_BOX.number, 1, &mut value);
    }
    value
}

pub fn streams() -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    // Arbitrary unknown fields/types deliberately have no format semantics.
    let mut root = Vec::new();
    for id in [20, 10] {
        reference(42, id, &mut root);
    }
    bytes(43, PRIVATE_MARKER.as_bytes(), &mut root);
    raw.extend(archive(1, 910000, &root)?);
    for (id, children) in [(20, [200, 102]), (10, [103, 104])] {
        let mut parent = Vec::new();
        for child in children {
            reference(42, child, &mut parent);
        }
        raw.extend(archive(id, 910001, &parent)?);
    }
    let mut group = Vec::new();
    bytes(
        s::other_outer::BASE.number,
        &base(-30., 20., 20),
        &mut group,
    );
    reference(s::group_item::CHILDREN.number, 101, &mut group);
    raw.extend(archive(200, s::group_item::TYPE_ID, &group)?);
    raw.extend(archive(
        101,
        s::shape_item::TYPE_ID,
        &shape(5., 200, false),
    )?);
    raw.extend(archive(
        102,
        s::shape_item::TYPE_ID,
        &shape(130., 20, true),
    )?);
    let mut image = Vec::new();
    bytes(
        s::other_outer::BASE.number,
        &base(-40., 30., 10),
        &mut image,
    );
    reference(s::image_source::DATA.number, 1000, &mut image);
    raw.extend(archive(103, s::image_item::TYPE_ID, &image)?);
    raw.extend(archive(
        104,
        s::shape_item::TYPE_ID,
        &shape(100., 10, false),
    )?);
    raw.extend(archive(
        501,
        s::text_storage::TYPE_ID,
        &crate::text::storage("자체 작성한 추정 보기 😀", &[], None),
    )?);
    raw.extend(archive(601, s::text_paragraph_style::TYPE_ID, &[])?);
    raw.extend(archive(500, 2025, &crate::geometry::style())?);
    let mut asset = Vec::new();
    number(s::asset_record::ID.number, 1000, &mut asset);
    bytes(s::asset_record::FILE.number, b"authored.png", &mut asset);
    let mut catalog = Vec::new();
    bytes(s::asset_catalog::ASSETS.number, &asset, &mut catalog);
    raw.extend(archive(2, s::package_index::TYPE_ID, &catalog)?);
    Ok(raw)
}

pub fn build() -> Result<Vec<u8>> {
    let encoded = iwa::encode_chunks(&streams()?)?;
    let png = crate::media::png();
    package(&[
        Item::stored("Index/Document.iwa", &encoded),
        Item::stored("Data/authored.png", &png),
        Item::stored("QuickLook/Preview.png", &png),
    ])
}
