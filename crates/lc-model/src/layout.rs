//! Structurally supported document links, independent of guessed canvases.
use crate::{DocumentKind, graph::Graph};
use lc_schema::FieldSpec;
use lc_wire::Value;

mod presentation;
mod word;
pub use presentation::PrimaryPresentation;
pub use word::WordBody;

#[derive(Debug, PartialEq, Eq)]
pub enum VerifiedLayout {
    WordBody(WordBody),
    Presentation(PrimaryPresentation),
}

impl VerifiedLayout {
    pub(crate) fn read(graph: &Graph<'_>, kind: DocumentKind) -> Option<Self> {
        match kind {
            DocumentKind::WordProcessing => word::verified_word_body(graph).map(Self::WordBody),
            DocumentKind::Presentation => {
                presentation::verified_presentation(graph).map(Self::Presentation)
            }
            _ => None,
        }
    }

    pub(crate) fn root(&self) -> u64 {
        match self {
            Self::WordBody(body) => body.root,
            Self::Presentation(deck) => deck.root,
        }
    }
}

fn part<'a>(graph: &'a Graph<'_>, id: u64) -> Option<(u64, &'a [u8])> {
    let object = graph.objects.get(&id)?;
    if !object.editable {
        return None;
    }
    let [index] = object.records.as_slice() else {
        return None;
    };
    let record = graph.records.get(*index)?;
    let [part] = record.parts.as_slice() else {
        return None;
    };
    if record.identifier != Some(id) || record.should_merge || part.base_message_index.is_some() {
        return None;
    }
    Some((part.type_id, part.payload))
}

fn references(bytes: &[u8], field: FieldSpec) -> Option<Vec<u64>> {
    const LIMIT: usize = 131_072;
    let message = lc_wire::decode(bytes).ok()?;
    if message.fields().len() > LIMIT {
        return None;
    }
    field
        .values(&message)
        .ok()?
        .into_iter()
        .map(|value| {
            let Value::Bytes(bytes) = value else {
                return None;
            };
            let reference = lc_wire::decode(bytes).ok()?;
            let [id] = reference.fields() else {
                return None;
            };
            if id.number() != lc_schema::reference::ID.number {
                return None;
            }
            match id.value().ok()? {
                Value::Varint(value) if value != 0 => Some(value),
                _ => None,
            }
        })
        .collect()
}
