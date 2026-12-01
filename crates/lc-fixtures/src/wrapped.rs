//! Ordinary ZIP files around one authored document, as mail and chat apps
//! deliver them. Built from this crate's own fixtures only.
use crate::{Item, package};
use lc_container::{Package, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// The single-file document is one entry of the outer ZIP.
    File,
    /// One folder holding a nested index ZIP beside the other entries.
    Bundle,
    /// The document's entries under one folder.
    Folder,
}

pub struct Owned {
    pub name: String,
    pub bytes: Vec<u8>,
    pub method: u16,
    pub size: u32,
    pub crc: u32,
}
impl Owned {
    pub fn new(name: impl Into<String>, bytes: &[u8], deflate: bool) -> Self {
        let (method, stored) = if deflate {
            (8, miniz_oxide::deflate::compress_to_vec(bytes, 6))
        } else {
            (0, bytes.to_vec())
        };
        Self {
            name: name.into(),
            bytes: stored,
            method,
            size: bytes.len() as u32,
            crc: crc32fast::hash(bytes),
        }
    }
    /// DEFLATE made only of stored blocks: valid, but not compressed.
    pub fn stored_blocks(name: impl Into<String>, bytes: &[u8]) -> Self {
        let mut stream = Vec::new();
        let mut chunks = bytes.chunks(65_535).peekable();
        if chunks.peek().is_none() {
            stream.extend([1, 0, 0, 0xff, 0xff]);
        }
        while let Some(chunk) = chunks.next() {
            stream.push(u8::from(chunks.peek().is_none()));
            stream.extend((chunk.len() as u16).to_le_bytes());
            stream.extend((!(chunk.len() as u16)).to_le_bytes());
            stream.extend(chunk);
        }
        Self {
            name: name.into(),
            bytes: stream,
            method: 8,
            size: bytes.len() as u32,
            crc: crc32fast::hash(bytes),
        }
    }
}
pub fn zip(items: &[Owned]) -> Result<Vec<u8>> {
    let items: Vec<_> = items
        .iter()
        .map(|item| Item {
            name: &item.name,
            bytes: &item.bytes,
            method: item.method,
            size: item.size,
            crc: item.crc,
        })
        .collect();
    package(&items)
}
/// Desktop archivers add these beside the real content.
pub fn junk(folder: &str) -> Vec<Owned> {
    vec![
        Owned::new(format!("__MACOSX/{folder}._junk"), b"resource fork", false),
        Owned::new(".DS_Store", b"finder", false),
        Owned::new(format!("{folder}.DS_Store"), b"finder", true),
    ]
}
/// The original entries of `document`, each kept exactly as stored.
pub fn entries(document: &[u8]) -> Result<Vec<Owned>> {
    let bytes = document.to_vec();
    let package = Package::open(&bytes)?;
    package
        .entries
        .iter()
        .map(|entry| {
            let start = entry.data_offset as usize;
            Ok(Owned {
                name: entry.name.clone(),
                bytes: bytes[start..start + entry.compressed_size as usize].to_vec(),
                method: entry.method,
                size: entry.uncompressed_size as u32,
                crc: entry.crc32,
            })
        })
        .collect()
}
pub fn items(document: &[u8], form: Form, name: &str, deflate: bool) -> Result<Vec<Owned>> {
    if form == Form::File {
        return Ok(vec![Owned::new(name, document, deflate)]);
    }
    let folder = format!("{name}/");
    let mut index = Vec::new();
    let mut out = vec![Owned::new(folder.clone(), b"", false)];
    for mut entry in entries(document)? {
        if form == Form::Bundle && entry.name.starts_with("Index/") {
            index.push(entry);
            continue;
        }
        if deflate && entry.method == 0 {
            entry = Owned::new(entry.name, &entry.bytes, true);
        }
        entry.name = format!("{folder}{}", entry.name);
        out.push(entry);
    }
    if form == Form::Bundle {
        out.insert(
            1,
            Owned::new(format!("{folder}Index.zip"), &zip(&index)?, deflate),
        );
    }
    Ok(out)
}
pub fn wrap(document: &[u8], form: Form, name: &str, deflate: bool) -> Result<Vec<u8>> {
    let mut all = items(document, form, name, deflate)?;
    let folder = format!("{name}/");
    all.extend(junk(if form == Form::File { "" } else { &folder }));
    zip(&all)
}
