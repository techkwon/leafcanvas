use crate::{Error, Result, decode};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value<'a> {
    Varint(u64),
    Fixed64(u64),
    Bytes(&'a [u8]),
    Group(&'a [u8]),
    Fixed32(u32),
}
#[derive(Debug, Clone)]
pub struct Field<'a> {
    pub(crate) number: u32,
    pub(crate) wire: u8,
    pub(crate) raw: &'a [u8],
    pub(crate) key: &'a [u8],
    pub(crate) value: Value<'a>,
    pub(crate) replacement: Option<Vec<u8>>,
}
impl<'a> Field<'a> {
    pub fn number(&self) -> u32 {
        self.number
    }
    pub fn wire_type(&self) -> u8 {
        self.wire
    }
    pub fn original_bytes(&self) -> &'a [u8] {
        self.raw
    }
    pub fn value(&self) -> Result<Value<'_>> {
        match &self.replacement {
            None => Ok(self.value),
            Some(bytes) => {
                let message = decode(bytes)?;
                let field = message.fields.first().ok_or(Error::Invalid)?;
                Ok(field.value)
            }
        }
    }
    /// Explicit descent; arbitrary bytes and strings are never guessed to be messages.
    pub fn descend(&self) -> Result<Message<'_>> {
        match self.value()? {
            Value::Bytes(b) | Value::Group(b) => decode(b),
            _ => Err(Error::TypeMismatch),
        }
    }
}
#[derive(Debug, Clone)]
pub struct Message<'a> {
    pub(crate) fields: Vec<Field<'a>>,
}
impl<'a> Message<'a> {
    pub fn fields(&self) -> &[Field<'a>] {
        &self.fields
    }
    pub fn encode(&self) -> Vec<u8> {
        self.fields
            .iter()
            .flat_map(|f| f.replacement.as_deref().unwrap_or(f.raw).iter().copied())
            .collect()
    }
}
