//! Documents delivered inside an ordinary ZIP are rebuilt in memory as a
//! single-file package. Nothing is extracted to disk; names are data only.
use crate::{ByteSource, Entry, Error, Format, Package, Result};
use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::{DecompressorOxide, decompress, inflate_flags};
use std::collections::BTreeMap;
use unicode_normalization::UnicodeNormalization;

/// Upper bound for one rebuilt document held in memory.
#[cfg(target_pointer_width = "64")]
pub const MAX_UNWRAPPED: u64 = 512 * 1024 * 1024;
#[cfg(not(target_pointer_width = "64"))]
pub const MAX_UNWRAPPED: u64 = 256 * 1024 * 1024;
const MAX_ENTRIES: usize = u16::MAX as usize - 1;
const MAX_DEPTH: usize = 2;
const EXTENSIONS: [&str; 3] = ["numbers", "pages", "key"];

pub struct Unwrapped {
    pub bytes: Vec<u8>,
    /// Extension of the document name found inside the wrapper, when known.
    pub extension: Option<&'static str>,
}

/// A document source after any wrapper was removed.
pub struct Opened {
    pub source: Box<dyn ByteSource>,
    pub package: Package,
    wrapped: Option<Option<&'static str>>,
}
impl Opened {
    pub fn new(source: Box<dyn ByteSource>, media_probe: bool) -> Result<Self> {
        let open = |source: &dyn ByteSource| {
            if media_probe {
                Package::open_with_media_probe(source)
            } else {
                Package::open(source)
            }
        };
        let package = open(source.as_ref())?;
        match unwrap(source.as_ref(), &package)? {
            Some(unwrapped) => {
                let package = open(&unwrapped.bytes)?;
                Ok(Self {
                    source: Box::new(unwrapped.bytes),
                    package,
                    wrapped: Some(unwrapped.extension),
                })
            }
            None => Ok(Self {
                source,
                package,
                wrapped: None,
            }),
        }
    }
    pub fn path(path: impl AsRef<std::path::Path>, media_probe: bool) -> Result<Self> {
        Self::new(Box::new(crate::FileSource::open(path)?), media_probe)
    }
    pub fn wrapped(&self) -> bool {
        self.wrapped.is_some()
    }
    /// The picked path with the inner document's extension, for kind hints
    /// and suggested names. It is never opened or written by this crate.
    pub fn document_path(&self, path: &std::path::Path) -> std::path::PathBuf {
        document_path(path, self.wrapped.flatten())
    }
}

pub fn document_path(path: &std::path::Path, extension: Option<&str>) -> std::path::PathBuf {
    match extension {
        Some(extension)
            if !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(extension)) =>
        {
            let known = path.extension().is_some_and(|e| {
                e.eq_ignore_ascii_case("zip")
                    || EXTENSIONS.iter().any(|k| e.eq_ignore_ascii_case(k))
            });
            if known {
                path.with_extension(extension)
            } else {
                let mut name = path.as_os_str().to_owned();
                name.push(".");
                name.push(extension);
                name.into()
            }
        }
        _ => path.to_owned(),
    }
}

fn corrupt() -> Error {
    Error::Corrupt("zip 안 문서의 압축 데이터 오류")
}

fn grow(out: &mut Vec<u8>, additional: usize) -> Result<()> {
    out.try_reserve_exact(additional).map_err(|_| Error::Limit)
}

/// Append one entry's content to `out`, checking declared size and CRC-32.
fn append(source: &dyn ByteSource, entry: &Entry, out: &mut Vec<u8>) -> Result<()> {
    let size = usize::try_from(entry.uncompressed_size).map_err(|_| Error::Limit)?;
    let packed = usize::try_from(entry.compressed_size).map_err(|_| Error::Limit)?;
    if entry
        .data_offset
        .checked_add(entry.compressed_size)
        .ok_or(Error::Limit)?
        > source.len()?
    {
        return Err(corrupt());
    }
    let start = out.len();
    match entry.method {
        0 => {
            grow(out, size)?;
            out.resize(start + size, 0);
            source.read_at(entry.data_offset, &mut out[start..])?;
        }
        8 => {
            let mut input = Vec::new();
            grow(&mut input, packed)?;
            input.resize(packed, 0);
            source.read_at(entry.data_offset, &mut input)?;
            // One spare byte lets the decoder report output beyond the
            // declared size instead of stopping exactly at the boundary.
            grow(out, size.checked_add(1).ok_or(Error::Limit)?)?;
            out.resize(start + size + 1, 0);
            let mut decoder = DecompressorOxide::new();
            let (status, consumed, written) = decompress(
                &mut decoder,
                &input,
                &mut out[start..],
                0,
                inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
            );
            if status != TINFLStatus::Done || consumed != input.len() || written != size {
                return Err(corrupt());
            }
            out.truncate(start + size);
        }
        _ => return Err(Error::Unsupported("ZIP 압축 방식")),
    }
    if crc32fast::hash(&out[start..]) != entry.crc32 {
        return Err(Error::Corrupt("zip 안 문서의 CRC 불일치"));
    }
    Ok(())
}

fn junk(name: &str) -> bool {
    let base = name.rsplit('/').next().unwrap_or(name);
    name.ends_with('/')
        || name.split('/').any(|part| part == "__MACOSX")
        || base == ".DS_Store"
        || base.starts_with("._")
        || base.eq_ignore_ascii_case("Thumbs.db")
        || base.eq_ignore_ascii_case("desktop.ini")
}

fn extension(name: &str) -> Option<&'static str> {
    let (_, tail) = name.trim_end_matches('/').rsplit_once('.')?;
    EXTENSIONS
        .into_iter()
        .find(|known| tail.eq_ignore_ascii_case(known))
}

struct Member<'a> {
    name: Vec<u8>,
    entry: &'a Entry,
    source: &'a dyn ByteSource,
}

/// Write stored, flag-0 entries the way the project's own writer does.
fn rebuild(members: &[Member<'_>]) -> Result<Vec<u8>> {
    if members.len() > MAX_ENTRIES {
        return Err(Error::Limit);
    }
    let mut total = 22u64;
    for member in members {
        if member.name.len() > u16::MAX as usize {
            return Err(Error::Limit);
        }
        total = total
            .checked_add(76 + 2 * member.name.len() as u64)
            .and_then(|n| n.checked_add(member.entry.uncompressed_size))
            .filter(|&n| n <= MAX_UNWRAPPED)
            .ok_or(Error::Limit)?;
    }
    let mut out = Vec::new();
    grow(&mut out, total as usize + 1)?;
    let mut central = Vec::new();
    for member in members {
        let offset = out.len() as u32;
        let size = member.entry.uncompressed_size as u32;
        let name_len = member.name.len() as u16;
        out.extend(b"PK\x03\x04\x14\0\0\0\0\0\0\0\x21\0");
        let fields = out.len();
        out.extend([0; 12]);
        out.extend(name_len.to_le_bytes());
        out.extend([0; 2]);
        out.extend(&member.name);
        append(member.source, member.entry, &mut out)?;
        let mut sizes = [0; 12];
        sizes[..4].copy_from_slice(&member.entry.crc32.to_le_bytes());
        sizes[4..8].copy_from_slice(&size.to_le_bytes());
        sizes[8..].copy_from_slice(&size.to_le_bytes());
        out[fields..fields + 12].copy_from_slice(&sizes);
        central.extend(b"PK\x01\x02\x14\0\x14\0\0\0\0\0\0\0\x21\0");
        central.extend(sizes);
        central.extend(name_len.to_le_bytes());
        central.extend([0; 12]);
        central.extend(offset.to_le_bytes());
        central.extend(&member.name);
    }
    let offset = out.len() as u32;
    let count = members.len() as u16;
    out.extend(&central);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(offset.to_le_bytes());
    out.extend([0; 2]);
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Root {
    Entries,
    Bundle,
}

fn once(source: &dyn ByteSource, package: &Package) -> Result<Option<Unwrapped>> {
    // A root-level nested index keeps its existing diagnosis.
    if package.format() != Format::Unknown {
        return Ok(None);
    }
    let names: Vec<String> = package
        .entries
        .iter()
        .map(|e| e.name.nfc().collect())
        .collect();
    let mut roots: BTreeMap<&str, Root> = BTreeMap::new();
    for name in names.iter().filter(|name| !junk(name)) {
        for (suffix, kind) in [
            ("/Index/Document.iwa", Root::Entries),
            ("/index.xml", Root::Entries),
            ("/Index.zip", Root::Bundle),
        ] {
            if let Some(folder) = name.strip_suffix(suffix) {
                let root = &name[..folder.len() + 1];
                let kind = roots.get(root).map_or(kind, |&known| known.min(kind));
                roots.insert(root, kind);
            }
        }
    }
    // Content below a document folder belongs to that document.
    let outer: Vec<(&str, Root)> = roots
        .iter()
        .filter(|(root, _)| {
            !roots
                .keys()
                .any(|other| other.len() < root.len() && root.starts_with(other))
        })
        .map(|(&root, &kind)| (root, kind))
        .collect();
    let files: Vec<usize> = names
        .iter()
        .enumerate()
        .filter(|(_, name)| {
            !junk(name)
                && extension(name).is_some()
                && !outer.iter().any(|(root, _)| name.starts_with(root))
        })
        .map(|(index, _)| index)
        .collect();
    if outer.len() + files.len() > 1 {
        return Err(Error::Unsupported("zip 안에 문서가 여러 개 있습니다"));
    }
    if let [index] = files[..] {
        let entry = &package.entries[index];
        if entry.uncompressed_size > MAX_UNWRAPPED {
            return Err(Error::Limit);
        }
        let mut bytes = Vec::new();
        append(source, entry, &mut bytes)?;
        if !bytes.starts_with(b"PK\x03\x04") {
            return Ok(None);
        }
        return Ok(Some(Unwrapped {
            bytes,
            extension: extension(&names[index]),
        }));
    }
    let Some(&(root, kind)) = outer.first() else {
        return Ok(None);
    };
    let depth = root.matches('/').count();
    let inside = |index: usize| -> Option<Vec<u8>> {
        let name = &names[index];
        if junk(name) || !name.starts_with(root) {
            return None;
        }
        // Names were compared composed; the rest keeps its original bytes.
        let raw = &package.entries[index].raw_name;
        let folder = raw.iter().enumerate().filter(|(_, b)| **b == b'/');
        let (end, _) = folder.clone().nth(depth.checked_sub(1)?)?;
        Some(raw[end + 1..].to_vec())
    };
    let mut nested = Vec::new();
    let nested_package;
    let mut members = Vec::new();
    if kind == Root::Bundle {
        let index: Vec<usize> = (0..names.len())
            .filter(|&n| inside(n).is_some_and(|name| name == b"Index.zip"))
            .collect();
        let [index] = index[..] else {
            return Err(Error::Corrupt("zip 안 문서의 색인 중복"));
        };
        let entry = &package.entries[index];
        if entry.uncompressed_size > MAX_UNWRAPPED {
            return Err(Error::Limit);
        }
        append(source, entry, &mut nested)?;
        nested_package = Package::open(&nested)?;
        if nested_package.format() != Format::Iwa {
            return Err(Error::Unsupported("zip 안 문서의 구조 변형"));
        }
        members.extend(
            nested_package
                .entries
                .iter()
                .filter(|e| !junk(&e.name))
                .map(|entry| Member {
                    name: entry.raw_name.clone(),
                    entry,
                    source: &nested,
                }),
        );
        members.extend((0..names.len()).filter(|&n| n != index).filter_map(|n| {
            Some(Member {
                name: inside(n)?,
                entry: &package.entries[n],
                source,
            })
        }));
    } else {
        members.extend((0..names.len()).filter_map(|n| {
            Some(Member {
                name: inside(n)?,
                entry: &package.entries[n],
                source,
            })
        }));
    }
    Ok(Some(Unwrapped {
        bytes: rebuild(&members)?,
        extension: extension(root),
    }))
}

/// Detect a wrapped document and return it as a single-file package.
/// `None` means the source is not a recognized wrapper.
pub fn unwrap(source: &dyn ByteSource, package: &Package) -> Result<Option<Unwrapped>> {
    let Some(mut current) = once(source, package)? else {
        return Ok(None);
    };
    for _ in 1..MAX_DEPTH {
        let inner = Package::open(&current.bytes)?;
        match once(&current.bytes, &inner)? {
            Some(next) => {
                current = Unwrapped {
                    extension: next.extension.or(current.extension),
                    bytes: next.bytes,
                }
            }
            None => break,
        }
    }
    Ok(Some(current))
}
