//! Read-only UTF-16 indexed text storages and conservative future editability.
use crate::{Document, DrawableKind, Unsupported, geometry::bytes, graph::Graph, style::Style};
use lc_container::{Error, Result};
use lc_schema as s;
use lc_wire::Value;
use std::cell::OnceCell;
use std::collections::BTreeSet;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Editability {
    SingleRun,
    Collapsible,
    LockedContent,
}
impl Editability {
    pub fn code(self) -> &'static str {
        match self {
            Self::SingleRun => "single-run",
            Self::Collapsible => "collapsible",
            Self::LockedContent => "locked-content",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::SingleRun => "단일 서식",
            Self::Collapsible => "서식 합치기 가능",
            Self::LockedContent => "내용 편집 불가",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexUnit {
    Utf16,
    Unknown,
}
#[derive(Debug, Clone, PartialEq)]
pub struct AttributeTable {
    pub field_number: u32,
    pub indices: Vec<usize>,
    pub index_unit: IndexUnit,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub start: usize,
    pub end: usize,
    pub style: Style,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Paragraph {
    pub start: usize,
    pub end: usize,
    pub style: Style,
    pub runs: Vec<Run>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct TextStorage {
    pub id: u64,
    pub text: String,
    pub paragraphs: Vec<Paragraph>,
    pub attributes: Vec<AttributeTable>,
    pub editability: Editability,
    pub utf16_len: usize,
}
impl TextStorage {
    pub fn slice(&self, start: usize, end: usize) -> Result<&str> {
        self.text
            .get(start..end)
            .ok_or(Error::Corrupt("글 구간 경계"))
    }
}
pub(crate) fn body<'a>(graph: &'a Graph<'_>, id: u64) -> Result<(u64, &'a [u8])> {
    let p = graph
        .objects
        .get(&id)
        .and_then(|o| o.records.first())
        .and_then(|i| graph.records.get(*i))
        .and_then(|r| r.parts.first())
        .ok_or(Error::Corrupt("글 객체 참조"))?;
    Ok((p.type_id, p.payload))
}
pub(crate) fn reference(data: &[u8], field: s::FieldSpec) -> Result<Option<u64>> {
    let Some(b) = bytes(data, field)? else {
        return Ok(None);
    };
    let m = lc_wire::decode(b).map_err(|_| Error::Corrupt("글 참조 와이어"))?;
    match s::reference::id(&m)
        .map_err(|_| Error::Corrupt("글 참조 ID"))?
        .as_slice()
    {
        [Value::Varint(id)] => Ok(Some(*id)),
        _ => Err(Error::Corrupt("글 참조 ID")),
    }
}
fn byte_list<'a>(
    message: &'a lc_wire::Message<'_>,
    field: s::FieldSpec,
) -> Result<impl Iterator<Item = Result<&'a [u8]>>> {
    let values = field.values(message).map_err(|_| Error::Corrupt("글 표"))?;
    Ok(values.into_iter().map(|value| match value {
        Value::Bytes(bytes) => Ok(bytes),
        _ => Err(Error::Corrupt("글 표 항목")),
    }))
}
fn index(message: &lc_wire::Message<'_>) -> Result<usize> {
    match s::text_entry::index(message)
        .map_err(|_| Error::Corrupt("글 색인"))?
        .as_slice()
    {
        [Value::Varint(n)] => usize::try_from(*n).map_err(|_| Error::Limit),
        _ => Err(Error::Corrupt("글 색인 누락")),
    }
}
struct Utf16Boundaries<'a> {
    text: &'a str,
    units: usize,
    offsets: OnceCell<Vec<u32>>,
}

impl<'a> Utf16Boundaries<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            units: text.encode_utf16().count(),
            offsets: OnceCell::new(),
        }
    }

    fn byte_offset(&self, unit: usize) -> Option<usize> {
        if unit > self.units {
            return None;
        }
        // ASCII indices and the common start/end rows need no table.
        if unit == 0 || self.units == self.text.len() {
            return Some(unit);
        }
        if unit == self.units {
            return Some(self.text.len());
        }
        let offsets = self.offsets.get_or_init(|| {
            // Text storage is capped at 16 MiB. u32::MAX marks the interior
            // of a surrogate pair and can never be a source byte offset.
            let mut offsets = Vec::with_capacity(self.units);
            for (byte, ch) in self.text.char_indices() {
                offsets.push(byte as u32);
                if ch.len_utf16() == 2 {
                    offsets.push(u32::MAX);
                }
            }
            offsets
        });
        offsets
            .get(unit)
            .copied()
            .filter(|&offset| offset != u32::MAX)
            .map(|offset| offset as usize)
    }
}
#[derive(Default)]
struct Tables {
    attributes: Vec<AttributeTable>,
    paragraphs: Vec<(usize, Option<u64>)>,
    characters: Vec<(usize, Option<u64>)>,
    locked: bool,
    multi: bool,
}

// E-0017. These tables retain opaque, position-zero references in the
// observed Pages body. They are never interpreted as visible formatting.
const WORD_BODY_REFERENCE_TABLES: [(u32, u64); 2] = [(12, 2024), (17, 10011)];

fn word_body_table_reference(data: &[u8], number: u32) -> Option<u64> {
    let Value::Bytes(table) = lc_wire::decode_single(data, number, 2).ok()?? else {
        return None;
    };
    let table = lc_wire::decode(table).ok()?;
    let [entry] = table.fields() else { return None };
    if entry.number() != s::text_table::ENTRIES.number {
        return None;
    }
    let Value::Bytes(entry) = entry.value().ok()? else {
        return None;
    };
    let row = lc_wire::decode(entry).ok()?;
    if row.fields().len() != 2 || index(&row).ok()? != 0 {
        return None;
    }
    let envelope = bytes(entry, s::text_entry::REFERENCE).ok()??;
    let envelope = lc_wire::decode(envelope).ok()?;
    let [field] = envelope.fields() else {
        return None;
    };
    match field.value().ok()? {
        Value::Varint(id) if field.number() == s::reference::ID.number && id != 0 => Some(id),
        _ => None,
    }
}

/// Check the opaque tables for the experimental, fixed-width Pages body edit.
/// Ordinary text readers and editors continue to classify this content as locked.
pub fn word_body_reference_editable(graph: &Graph<'_>, model: &TextStorage) -> bool {
    let [paragraph] = model.paragraphs.as_slice() else {
        return false;
    };
    if paragraph.runs.len() != 1 || graph.objects.get(&model.id).is_none_or(|o| !o.editable) {
        return false;
    }
    // The verified body already has one flow. An additional physical flow
    // could share the storage through a different owner.
    if graph
        .records
        .iter()
        .flat_map(|record| &record.parts)
        .filter(|part| part.type_id == s::view_word_flow::TYPE_ID)
        .nth(1)
        .is_some()
    {
        return false;
    }
    let Ok((s::text_storage::TYPE_ID, data)) = body(graph, model.id) else {
        return false;
    };
    let Ok(message) = lc_wire::decode(data) else {
        return false;
    };
    if message
        .fields()
        .iter()
        .filter(|field| field.number() == s::text_storage::CHUNKS.number)
        .count()
        != 1
    {
        return false;
    }
    WORD_BODY_REFERENCE_TABLES.iter().all(|&(number, kind)| {
        word_body_table_reference(data, number).is_some_and(|id| {
            graph.objects.get(&id).is_some_and(|o| o.editable)
                && body(graph, id).is_ok_and(|(actual, _)| actual == kind)
        })
    }) && tables(&message, &Utf16Boundaries::new(&model.text), true).is_ok_and(|t| !t.locked)
}

fn tables(
    m: &lc_wire::Message<'_>,
    boundaries: &Utf16Boundaries<'_>,
    preserve_word_body_references: bool,
) -> Result<Tables> {
    let mut out = Tables::default();
    let known_metadata = [
        s::text_storage::FLAGS.number,
        s::text_storage::CONTEXT.number,
        s::text_storage::CHUNKS.number,
        s::text_storage::HAS_TEXT.number,
        s::text_storage::PRESERVED_FLAG.number,
    ];
    let mut seen = BTreeSet::new();
    for field in m.fields() {
        let n = field.number();
        if known_metadata.contains(&n) {
            continue;
        }
        if !seen.insert(n) {
            return Err(Error::Corrupt("중복 글 속성 표"));
        }
        let Value::Bytes(b) = field.value().map_err(|_| Error::Corrupt("글 속성"))? else {
            out.locked = true;
            continue;
        };
        // Only evidenced index tables are interpreted. Unknown content stays locked.
        let indexed = [
            s::text_storage::PARAGRAPHS.number,
            s::text_storage::PARAGRAPH_NUMBERS.number,
            s::text_storage::LISTS.number,
            s::text_storage::CHARACTERS.number,
            s::text_storage::ATTACHMENTS.number,
            s::text_storage::FIELDS.number,
            s::text_storage::PARAGRAPH_FLAGS.number,
            s::text_storage::SMART_FIELDS.number,
            s::text_storage::LANGUAGES.number,
            s::text_storage::BIDI.number,
            s::text_extra_attributes::STYLES.number,
        ];
        if !indexed.contains(&n) {
            out.locked |= !preserve_word_body_references
                || !WORD_BODY_REFERENCE_TABLES
                    .iter()
                    .any(|&(field, _)| field == n);
            out.attributes.push(AttributeTable {
                field_number: n,
                indices: Vec::new(),
                index_unit: IndexUnit::Unknown,
            });
            continue;
        }
        let table = lc_wire::decode(b).map_err(|_| Error::Corrupt("글 표 와이어"))?;
        let entries = byte_list(&table, s::text_table::ENTRIES)?;
        let mut indices = Vec::new();
        let mut previous = None;
        for row in entries {
            let row = row?;
            let row_message = lc_wire::decode(row).map_err(|_| Error::Corrupt("글 색인 와이어"))?;
            let at = index(&row_message)?;
            let start = boundaries
                .byte_offset(at)
                .filter(|_| previous.is_none_or(|p| p < at))
                .ok_or(Error::Corrupt("글 색인 범위 또는 순서"))?;
            let numeric = [
                s::text_storage::PARAGRAPH_NUMBERS.number,
                s::text_storage::PARAGRAPH_FLAGS.number,
                s::text_storage::BIDI.number,
            ]
            .contains(&n);
            let columns: &[u32] = if numeric {
                &[
                    s::text_entry::INDEX.number,
                    s::text_numeric_entry::VALUE.number,
                    s::text_numeric_entry::AUXILIARY.number,
                ]
            } else {
                &[s::text_entry::INDEX.number, s::text_entry::REFERENCE.number]
            };
            out.locked |= row_message
                .fields()
                .iter()
                .any(|f| !columns.contains(&f.number()));
            let id = if numeric {
                s::text_numeric_entry::value(&row_message)
                    .map_err(|_| Error::Corrupt("글 숫자 속성"))?;
                s::text_numeric_entry::auxiliary(&row_message)
                    .map_err(|_| Error::Corrupt("글 숫자 속성"))?;
                None
            } else if n == s::text_storage::LANGUAGES.number {
                crate::style::string(row, s::text_string_entry::VALUE)?;
                None
            } else {
                reference(row, s::text_entry::REFERENCE)?
            };
            previous = Some(at);
            indices.push(at);
            if [
                s::text_storage::PARAGRAPHS.number,
                s::text_storage::CHARACTERS.number,
            ]
            .contains(&n)
            {
                if n == s::text_storage::PARAGRAPHS.number {
                    // A paragraph row without a style keeps the style of the
                    // row before it (E-0007, reference-app comparison).
                    let id = id.or_else(|| out.paragraphs.last().and_then(|(_, id)| *id));
                    out.paragraphs.push((start, id));
                } else {
                    out.characters.push((start, id));
                }
            } else if [
                s::text_storage::ATTACHMENTS.number,
                s::text_storage::FIELDS.number,
                s::text_storage::SMART_FIELDS.number,
                s::text_extra_attributes::STYLES.number,
            ]
            .contains(&n)
            {
                out.locked |= id.is_some();
            } else if n == s::text_storage::LISTS.number {
                // Existing list formatting is rendered as plain paragraphs, never rewritten as plain runs.
                out.locked |= indices.len() > 1;
            }
        }
        out.multi |= [
            s::text_storage::PARAGRAPHS.number,
            s::text_storage::CHARACTERS.number,
        ]
        .contains(&n)
            && indices.iter().filter(|i| **i < boundaries.units).count() > 1;
        out.attributes.push(AttributeTable {
            field_number: n,
            indices,
            index_unit: IndexUnit::Utf16,
        });
    }
    Ok(out)
}
/// Expanded model memory allowed for one storage (text, paragraphs, runs, fonts).
const MAX_STORAGE_MODEL_BYTES: usize = 64 * 1024 * 1024;
/// Expanded text model memory allowed for one document, as in the legacy reader.
const MAX_DOCUMENT_MODEL_BYTES: usize = 128 * 1024 * 1024;
fn model_bytes(storage: &TextStorage) -> usize {
    let style = |s: &Style| std::mem::size_of::<Run>() + s.font.as_ref().map_or(0, String::len);
    storage
        .paragraphs
        .iter()
        .fold(storage.text.len(), |sum, p| {
            p.runs
                .iter()
                .fold(sum.saturating_add(style(&p.style)), |sum, r| {
                    sum.saturating_add(style(&r.style))
                })
        })
}
fn at(rows: &[(usize, Option<u64>)], position: usize) -> Option<u64> {
    rows.partition_point(|(start, _)| *start <= position)
        .checked_sub(1)
        .and_then(|i| rows.get(i))
        .and_then(|(_, id)| *id)
}
pub fn read(graph: &Graph<'_>, id: u64) -> Result<TextStorage> {
    let (tid, data) = body(graph, id)?;
    if tid != s::text_storage::TYPE_ID {
        return Err(Error::Corrupt("글 저장소 형식"));
    }
    let message = lc_wire::decode(data).map_err(|_| Error::Corrupt("글 표 와이어"))?;
    let mut text = String::new();
    for bytes in byte_list(&message, s::text_storage::CHUNKS)? {
        let chunk = std::str::from_utf8(bytes?).map_err(|_| Error::Corrupt("글 UTF-8"))?;
        if text
            .len()
            .checked_add(chunk.len())
            .is_none_or(|n| n > 16 * 1024 * 1024)
        {
            return Err(Error::Limit);
        }
        text.push_str(chunk);
    }
    let boundaries = Utf16Boundaries::new(&text);
    let utf16_len = boundaries.units;
    let mut tables = tables(&message, &boundaries, false)?;
    drop(message);
    drop(boundaries);
    tables.locked |= graph.objects.get(&id).is_none_or(|o| !o.editable);
    let mut paragraphs = Vec::new();
    let mut start = 0;
    // Every paragraph and run holds a copy of its style; bound the expanded
    // model before allocating it (text alone is already capped above).
    let mut model_bytes = text.len();
    // Each paragraph costs at least one style copy: refuse early without building.
    let lines = text.bytes().filter(|b| *b == b'\n').count() + 1;
    if lines
        .checked_mul(std::mem::size_of::<Run>())
        .and_then(|n| n.checked_add(model_bytes))
        .is_none_or(|n| n > MAX_STORAGE_MODEL_BYTES)
    {
        return Err(Error::Limit);
    }
    let mut charge = |style: &Style| -> Result<()> {
        model_bytes = model_bytes
            .checked_add(std::mem::size_of::<Run>() + style.font.as_ref().map_or(0, String::len))
            .filter(|n| *n <= MAX_STORAGE_MODEL_BYTES)
            .ok_or(Error::Limit)?;
        Ok(())
    };
    // Table rows are sorted by start; only those strictly inside a paragraph cut it.
    let inside = |rows: &[(usize, Option<u64>)], start: usize, end: usize| {
        let from = rows.partition_point(|(i, _)| *i <= start);
        let to = rows.partition_point(|(i, _)| *i < end);
        rows[from..to.max(from)]
            .iter()
            .map(|(i, _)| *i)
            .collect::<Vec<_>>()
    };
    for part in text.split('\n') {
        let end = start + part.len();
        let mut style = Style::default();
        if let Some(id) = at(&tables.paragraphs, start) {
            crate::style::apply(graph, id, &mut style)?;
        }
        charge(&style)?;
        let mut cuts = BTreeSet::from([start, end]);
        cuts.extend(inside(&tables.paragraphs, start, end));
        cuts.extend(inside(&tables.characters, start, end));
        let cuts: Vec<_> = cuts.into_iter().collect();
        let mut runs = Vec::new();
        for window in cuts.windows(2) {
            let mut run_style = style.clone();
            if let Some(id) = at(&tables.paragraphs, window[0]) {
                crate::style::apply(graph, id, &mut run_style)?;
            }
            if let Some(id) = at(&tables.characters, window[0]) {
                crate::style::apply(graph, id, &mut run_style)?;
            }
            charge(&run_style)?;
            runs.push(Run {
                start: window[0],
                end: window[1],
                style: run_style,
            });
        }
        if runs.is_empty() {
            let mut empty = style.clone();
            if let Some(id) = at(&tables.characters, start) {
                crate::style::apply(graph, id, &mut empty)?;
            }
            charge(&empty)?;
            runs.push(Run {
                start,
                end,
                style: empty,
            });
        }
        paragraphs.push(Paragraph {
            start,
            end,
            style,
            runs,
        });
        start = end + 1;
    }
    Ok(TextStorage {
        id,
        utf16_len,
        text,
        paragraphs,
        attributes: tables.attributes,
        editability: if tables.locked {
            Editability::LockedContent
        } else if tables.multi {
            Editability::Collapsible
        } else {
            Editability::SingleRun
        },
    })
}
impl Document {
    pub fn resolve_text(&mut self, graph: &Graph<'_>) -> Result<()> {
        let mut total = 0usize;
        for &id in graph.objects.keys() {
            if body(graph, id)?.0 == s::text_storage::TYPE_ID {
                match read(graph, id) {
                    Ok(storage) => {
                        total = total.saturating_add(model_bytes(&storage));
                        if total > MAX_DOCUMENT_MODEL_BYTES {
                            return Err(Error::Limit);
                        }
                        self.texts.insert(id, storage);
                    }
                    Err(_) => self.unsupported.push(Unsupported {
                        object_id: id,
                        sheet: None,
                        kind: DrawableKind::Shape,
                        reason: "unsupported-text",
                        bbox: None,
                    }),
                }
            }
        }
        let ids: Vec<_> = self
            .drawables
            .values()
            .filter(|d| d.kind == DrawableKind::Shape)
            .map(|d| d.id)
            .collect();
        for id in ids {
            let (_, b) = body(graph, id)?;
            match reference(b, s::text_shape::STORAGE) {
                Ok(Some(storage)) => {
                    self.text_owners.insert(id, storage);
                    if !self.texts.contains_key(&storage) {
                        self.unsupported.push(Unsupported {
                            object_id: id,
                            sheet: None,
                            kind: DrawableKind::Shape,
                            reason: "unsupported-text",
                            bbox: None,
                        });
                    }
                }
                Ok(None) => {}
                Err(_) => self.unsupported.push(Unsupported {
                    object_id: id,
                    sheet: None,
                    kind: DrawableKind::Shape,
                    reason: "unsupported-text",
                    bbox: None,
                }),
            }
            match crate::geometry::number(b, s::text_shape::IS_BOX, 0.) {
                Ok(1.) => {
                    self.text_boxes.insert(id);
                }
                Ok(0.) => {}
                _ => self.unsupported.push(Unsupported {
                    object_id: id,
                    sheet: None,
                    kind: DrawableKind::Shape,
                    reason: "unsupported-text",
                    bbox: None,
                }),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod boundary_tests {
    use super::Utf16Boundaries;

    #[test]
    fn ascii_and_endpoints_use_no_index_and_surrogate_interiors_are_rejected() {
        let ascii = Utf16Boundaries::new("abc");
        assert_eq!(ascii.byte_offset(2), Some(2));
        assert_eq!(ascii.byte_offset(4), None);
        assert!(ascii.offsets.get().is_none());

        let mixed = Utf16Boundaries::new("가😀B");
        assert_eq!(mixed.byte_offset(0), Some(0));
        assert_eq!(mixed.byte_offset(4), Some(8));
        assert!(mixed.offsets.get().is_none());
        assert_eq!(mixed.byte_offset(1), Some(3));
        assert_eq!(mixed.byte_offset(2), None);
        assert_eq!(mixed.byte_offset(3), Some(7));
    }
}
