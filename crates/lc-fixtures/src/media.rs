//! Original tiny images and authored references; never derived from sample assets.
use crate::{Item, archive, package};
use lc_container::{Result, iwa};
use lc_schema as s;

pub const WEB_URL: &str = "https://example.invalid/watch?a=1&b=\"<clip>\"";

fn bytes(n: u32, value: &[u8], out: &mut Vec<u8>) {
    iwa::put_varint(u64::from(n) * 8 + 2, out);
    iwa::put_varint(value.len() as u64, out);
    out.extend(value);
}
fn number(n: u32, value: u64, out: &mut Vec<u8>) {
    iwa::put_varint(u64::from(n) * 8, out);
    iwa::put_varint(value, out);
}
fn float(n: u32, value: f32, out: &mut Vec<u8>) {
    iwa::put_varint(u64::from(n) * 8 + 5, out);
    out.extend(value.to_le_bytes());
}
fn pair(x: f32, y: f32) -> Vec<u8> {
    let mut out = Vec::new();
    float(1, x, &mut out);
    float(2, y, &mut out);
    out
}
fn reference(n: u32, id: u64, out: &mut Vec<u8>) {
    let mut value = Vec::new();
    number(s::reference::ID.number, id, &mut value);
    bytes(n, &value, out);
}
fn base(x: f32, y: f32, width: f32, height: f32) -> Vec<u8> {
    let mut geometry = Vec::new();
    bytes(
        s::item_placement::POSITION.number,
        &pair(x, y),
        &mut geometry,
    );
    bytes(
        s::item_placement::SIZE.number,
        &pair(width, height),
        &mut geometry,
    );
    let mut out = Vec::new();
    bytes(s::drawing_base::GEOMETRY.number, &geometry, &mut out);
    out
}

/// Complete 1x1 RGBA PNG: own pixel, stored zlib block, checksummed chunks.
pub fn png() -> Vec<u8> {
    fn chunk(kind: &[u8; 4], body: &[u8], out: &mut Vec<u8>) {
        out.extend((body.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend(kind);
        out.extend(body);
        out.extend(crc32fast::hash(&out[start..]).to_be_bytes());
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend(1u32.to_be_bytes());
    header.extend(1u32.to_be_bytes());
    header.extend([8, 6, 0, 0, 0]);
    chunk(b"IHDR", &header, &mut out);
    let pixel = [0u8, 40, 100, 180, 255];
    let mut zlib = vec![0x78, 0x01, 1, 5, 0, 250, 255];
    zlib.extend(pixel);
    let (mut a, mut b) = (1u32, 0u32);
    for value in pixel {
        a = (a + u32::from(value)) % 65521;
        b = (b + a) % 65521;
    }
    zlib.extend(((b << 16) | a).to_be_bytes());
    chunk(b"IDAT", &zlib, &mut out);
    chunk(b"IEND", &[], &mut out);
    out
}

/// Original 1x1 gray baseline JPEG, using one zero DC and one EOB Huffman code.
fn jpeg() -> Vec<u8> {
    let mut out = vec![0xff, 0xd8, 0xff, 0xdb, 0, 67, 0];
    out.extend([1; 64]);
    out.extend([0xff, 0xc0, 0, 11, 8, 0, 1, 0, 1, 1, 1, 0x11, 0]);
    out.extend([0xff, 0xc4, 0, 38]);
    for table in [0, 0x10] {
        out.extend([table, 1]);
        out.extend([0; 15]);
        out.push(0);
    }
    out.extend([0xff, 0xda, 0, 8, 1, 1, 0, 0, 63, 0, 0x3f, 0xff, 0xd9]);
    out
}

/// ZIP names deliberately differ in normalization from their metadata names.
/// Non-raster formats are magic-only placeholders, never decoder test vectors.
pub fn assets() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("Data/그림.png", png()),
        ("Data/photo.jpg", jpeg()),
        ("Data/pixel.gif", b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0;".to_vec()),
        ("Data/page.pdf", b"%PDF-1.4\n% authored classification fixture\n%%EOF\n".to_vec()),
        ("Data/scan.tiff", b"II\x2a\0\x08\0\0\0\0\0\0\0\0\0".to_vec()),
        ("Data/camera.heif", b"\0\0\0\x18ftypheic\0\0\0\0heicmif1".to_vec()),
        ("Data/misnamed.jp2", jpeg()),
        ("Data/wavelet.jp2", b"\0\0\0\x0cjP  \r\n\x87\n".to_vec()),
        ("Data/film.mov", b"\0\0\0\x14ftypqt  \0\0\0\0qt  ".to_vec()),
        ("Data/sound.m4a", b"\0\0\0\x14ftypM4A \0\0\0\0M4A ".to_vec()),
        ("Data/축소.png", png()),
        ("Data/opaque.png", b"authored unknown media".to_vec()),
    ]
}

pub fn streams() -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    let mut root = Vec::new();
    reference(s::document_root::SHEETS.number, 10, &mut root);
    raw.extend(archive(1, s::document_root::TYPE_ID, &root)?);
    let mut sheet = Vec::new();
    for id in 100..=112 {
        reference(s::sheet_root::DRAWABLES.number, id, &mut sheet);
    }
    raw.extend(archive(10, s::sheet_root::TYPE_ID, &sheet)?);
    let mut catalog = Vec::new();
    for (index, filename) in [
        "그림.png",
        "photo.jpg",
        "pixel.gif",
        "page.pdf",
        "scan.tiff",
        "camera.heif",
        "misnamed.jp2",
        "wavelet.jp2",
        "film.mov",
        "sound.m4a",
        "축소.png",
        "opaque.png",
    ]
    .iter()
    .enumerate()
    {
        let mut record = Vec::new();
        number(s::asset_record::ID.number, 1000 + index as u64, &mut record);
        bytes(
            s::asset_record::FILE.number,
            filename.as_bytes(),
            &mut record,
        );
        bytes(s::asset_catalog::ASSETS.number, &record, &mut catalog);
    }
    raw.extend(archive(2, s::package_index::TYPE_ID, &catalog)?);
    for id in 100..=112 {
        let mut image = Vec::new();
        bytes(
            s::other_outer::BASE.number,
            &base(
                ((id - 100) % 4) as f32 * 100.,
                ((id - 100) / 4) as f32 * 80.,
                90.,
                60.,
            ),
            &mut image,
        );
        let kind = if id == 108 || id == 109 {
            reference(s::media_source::DATA.number, 1000 + id - 100, &mut image);
            reference(s::media_source::POSTER.number, 1010, &mut image);
            s::media_item::TYPE_ID
        } else {
            if id == 110 {
                let mut web = Vec::new();
                bytes(s::web_source::URL.number, WEB_URL.as_bytes(), &mut web);
                reference(s::web_source::POSTER.number, 1010, &mut web);
                bytes(s::image_source::WEB.number, &web, &mut image);
            } else {
                reference(
                    s::image_source::DATA.number,
                    if id == 112 { 1000 } else { 1000 + id - 100 },
                    &mut image,
                );
            }
            if id == 100 {
                reference(s::image_source::MASK.number, 500, &mut image);
            }
            if id == 105 {
                reference(s::image_source::PREVIEW.number, 1010, &mut image);
            }
            s::image_item::TYPE_ID
        };
        raw.extend(archive(id, kind, &image)?);
    }
    let mut mask = Vec::new();
    bytes(
        s::mask_source::BASE.number,
        &base(5., 4., 70., 50.),
        &mut mask,
    );
    let mut rounded = Vec::new();
    number(s::rounded_source::KIND.number, 0, &mut rounded);
    float(s::rounded_source::RADIUS.number, 8., &mut rounded);
    bytes(
        s::rounded_source::NATURAL_SIZE.number,
        &pair(70., 50.),
        &mut rounded,
    );
    let mut path = Vec::new();
    bytes(s::path_source::ROUNDED.number, &rounded, &mut path);
    bytes(s::mask_source::PATH.number, &path, &mut mask);
    raw.extend(archive(500, s::mask_source::TYPE_ID, &mask)?);
    Ok(raw)
}

pub fn build() -> Result<Vec<u8>> {
    let compressed = iwa::encode_chunks(&streams()?)?;
    let data = assets();
    let mut items = vec![Item::stored("Index/Document.iwa", &compressed)];
    items.extend(data.iter().map(|(name, body)| Item::stored(name, body)));
    package(&items)
}
