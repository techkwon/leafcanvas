//! A number-only path refuses repeated fields rather than silently selecting one.
use crate::{Error, MAX_BYTES, MAX_DEPTH, Message, Result, Value, encode};
pub enum Replacement<'a> {
    Varint(u64),
    Fixed64(u64),
    Bytes(&'a [u8]),
    Fixed32(u32),
}
impl Message<'_> {
    pub fn get(&self, path: &[u32]) -> Result<Value<'_>> {
        if path.len() > MAX_DEPTH {
            return Err(Error::Limit);
        }
        let (&first, rest) = path.split_first().ok_or(Error::Missing)?;
        let mut matches = self.fields.iter().filter(|f| f.number == first);
        let field = matches.next().ok_or(Error::Missing)?;
        if matches.next().is_some() {
            return Err(Error::Ambiguous);
        }
        if rest.is_empty() {
            return field.value();
        }
        let bytes = match field.value()? {
            Value::Bytes(b) | Value::Group(b) => b,
            _ => return Err(Error::TypeMismatch),
        };
        get_bytes(bytes, rest)
    }
    pub fn set(&mut self, path: &[u32], replacement: Replacement<'_>) -> Result<()> {
        if path.len() > MAX_DEPTH {
            return Err(Error::Limit);
        }
        let (&first, rest) = path.split_first().ok_or(Error::Missing)?;
        let indices: Vec<_> = self
            .fields
            .iter()
            .enumerate()
            .filter(|(_, f)| f.number == first)
            .map(|(i, _)| i)
            .collect();
        if indices.len() > 1 {
            return Err(Error::Ambiguous);
        }
        let index = *indices.first().ok_or(Error::Missing)?;
        let field = &self.fields[index];
        let mut encoded = field.key.to_vec();
        if rest.is_empty() {
            match (&replacement, field.wire) {
                (Replacement::Varint(v), 0) => encode::varint(*v, &mut encoded),
                (Replacement::Fixed64(v), 1) => encoded.extend(v.to_le_bytes()),
                (Replacement::Fixed32(v), 5) => encoded.extend(v.to_le_bytes()),
                (Replacement::Bytes(b), 2) => {
                    if b.len() > MAX_BYTES {
                        return Err(Error::Limit);
                    }
                    encode::varint(b.len() as u64, &mut encoded);
                    encoded.extend(*b);
                }
                _ => return Err(Error::TypeMismatch),
            }
        } else {
            if field.wire != 2 && field.wire != 3 {
                return Err(Error::TypeMismatch);
            }
            let mut child = field.descend()?;
            child.set(rest, replacement)?;
            let b = child.encode();
            if field.wire == 2 {
                encode::varint(b.len() as u64, &mut encoded);
                encoded.extend(b);
            } else {
                let Value::Group(original_body) = field.value else {
                    return Err(Error::TypeMismatch);
                };
                encoded.extend(b);
                encoded.extend_from_slice(&field.raw[field.key.len() + original_body.len()..]);
            }
        }
        let old_len = field.replacement.as_deref().unwrap_or(field.raw).len();
        let size = self
            .fields
            .iter()
            .map(|f| f.replacement.as_deref().unwrap_or(f.raw).len())
            .sum::<usize>();
        if size - old_len + encoded.len() > MAX_BYTES {
            return Err(Error::Limit);
        }
        self.fields[index].replacement = Some(encoded);
        Ok(())
    }
}
fn get_bytes<'a>(bytes: &'a [u8], path: &[u32]) -> Result<Value<'a>> {
    let message = crate::decode(bytes)?;
    let (&first, rest) = path.split_first().ok_or(Error::Missing)?;
    let mut fields = message.fields.iter().filter(|f| f.number == first);
    let field = fields.next().ok_or(Error::Missing)?;
    if fields.next().is_some() {
        return Err(Error::Ambiguous);
    }
    if rest.is_empty() {
        return Ok(field.value);
    }
    match field.value {
        Value::Bytes(b) | Value::Group(b) => get_bytes(b, rest),
        _ => Err(Error::TypeMismatch),
    }
}
