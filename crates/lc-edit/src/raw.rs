//! Indexed, bounded wire splices. Unknown fields keep their exact original bytes.
use crate::{Error, Result, refused};
use lc_container::iwa::put_varint;
use lc_schema::FieldSpec;
use lc_wire::Value;
pub(crate) fn values(data: &[u8], spec: FieldSpec) -> Result<Vec<Value<'_>>> {
    let message = lc_wire::decode(data)?;
    let mut out = Vec::new();
    for field in message
        .fields()
        .iter()
        .filter(|f| f.number() == spec.number)
    {
        if field.wire_type() != spec.wire || (!spec.repeated && !out.is_empty()) {
            return Err(refused("no-evidence"));
        }
        // The unmodified field's value borrows data, rather than message.
        let single = lc_wire::decode(field.original_bytes())?;
        let f = single
            .fields()
            .first()
            .ok_or_else(|| refused("no-evidence"))?;
        match f.value()? {
            Value::Varint(v) => out.push(Value::Varint(v)),
            Value::Fixed32(v) => out.push(Value::Fixed32(v)),
            Value::Fixed64(v) => out.push(Value::Fixed64(v)),
            Value::Bytes(_) => {
                let raw = field.original_bytes();
                let mut at = 0;
                lc_container::iwa::varint(raw, &mut at)?;
                let len = usize::try_from(lc_container::iwa::varint(raw, &mut at)?)
                    .map_err(|_| Error::Container(lc_container::Error::Limit))?;
                out.push(Value::Bytes(
                    raw.get(at..at + len)
                        .ok_or_else(|| refused("no-evidence"))?,
                ));
            }
            Value::Group(_) => return Err(refused("no-evidence")),
        }
    }
    Ok(out)
}
pub(crate) fn bytes(data: &[u8], spec: FieldSpec) -> Result<Option<&[u8]>> {
    match values(data, spec)?.as_slice() {
        [] => Ok(None),
        [Value::Bytes(v)] => Ok(Some(*v)),
        _ => Err(refused("no-evidence")),
    }
}
pub(crate) fn list(data: &[u8], spec: FieldSpec) -> Result<Vec<&[u8]>> {
    values(data, spec)?
        .into_iter()
        .map(|v| match v {
            Value::Bytes(b) => Ok(b),
            _ => Err(refused("no-evidence")),
        })
        .collect()
}
pub(crate) fn uint(data: &[u8], spec: FieldSpec, default: u64) -> Result<u64> {
    match values(data, spec)?.as_slice() {
        [] => Ok(default),
        [Value::Varint(v)] => Ok(*v),
        _ => Err(refused("no-evidence")),
    }
}
pub(crate) fn reference(data: &[u8], spec: FieldSpec) -> Result<Option<u64>> {
    bytes(data, spec)?
        .map(|b| uint(b, lc_schema::reference::ID, u64::MAX))
        .transpose()
}
pub(crate) fn encode(number: u32, value: Value<'_>) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let wire = match value {
        Value::Varint(_) => 0,
        Value::Fixed64(_) => 1,
        Value::Bytes(_) => 2,
        Value::Fixed32(_) => 5,
        _ => return Err(refused("no-evidence")),
    };
    put_varint(u64::from(number) * 8 + wire, &mut out);
    match value {
        Value::Varint(n) => put_varint(n, &mut out),
        Value::Fixed32(n) => out.extend(n.to_le_bytes()),
        Value::Fixed64(n) => out.extend(n.to_le_bytes()),
        Value::Bytes(b) => {
            put_varint(b.len() as u64, &mut out);
            out.extend(b);
        }
        _ => return Err(refused("no-evidence")),
    }
    Ok(out)
}
pub(crate) fn replace(data: &[u8], path: &[(u32, usize)], value: Value<'_>) -> Result<Vec<u8>> {
    if path.len() > 64 {
        return Err(Error::Container(lc_container::Error::Limit));
    }
    let (&(number, occurrence), rest) = path.split_first().ok_or_else(|| refused("no-evidence"))?;
    let message = lc_wire::decode(data)?;
    let mut found = false;
    let mut index = 0;
    let mut out = Vec::new();
    for field in message.fields() {
        if field.number() == number {
            if index == occurrence {
                if rest.is_empty() {
                    let mut encoded = encode(number, value)?;
                    // Retain noncanonical keys for the targeted field too.
                    let mut key_at = 0;
                    lc_container::iwa::varint(field.original_bytes(), &mut key_at)?;
                    let mut new_key_at = 0;
                    lc_container::iwa::varint(&encoded, &mut new_key_at)?;
                    if field.wire_type() != (encoded[0] & 7) {
                        return Err(refused("no-evidence"));
                    }
                    out.extend(&field.original_bytes()[..key_at]);
                    out.extend(encoded.drain(new_key_at..));
                } else {
                    let Value::Bytes(child) = field.value()? else {
                        return Err(refused("no-evidence"));
                    };
                    let child = replace(child, rest, value)?;
                    let encoded = encode(number, Value::Bytes(&child))?;
                    let mut old_key_at = 0;
                    lc_container::iwa::varint(field.original_bytes(), &mut old_key_at)?;
                    let mut new_key_at = 0;
                    lc_container::iwa::varint(&encoded, &mut new_key_at)?;
                    out.extend(&field.original_bytes()[..old_key_at]);
                    out.extend(&encoded[new_key_at..]);
                }
                found = true;
            } else {
                out.extend(field.original_bytes());
            }
            index += 1;
        } else {
            out.extend(field.original_bytes());
        }
    }
    if !found {
        return Err(refused("no-evidence"));
    }
    if out.len() > lc_wire::MAX_BYTES {
        return Err(Error::Container(lc_container::Error::Limit));
    }
    Ok(out)
}
/// Replace all occurrences in-place at the first occurrence, or append when absent.
pub(crate) fn replace_list(data: &[u8], spec: FieldSpec, entries: &[Vec<u8>]) -> Result<Vec<u8>> {
    let message = lc_wire::decode(data)?;
    let mut out = Vec::new();
    let mut seen = false;
    for f in message.fields() {
        if f.number() == spec.number {
            if !seen {
                for entry in entries {
                    out.extend(encode(spec.number, Value::Bytes(entry))?);
                }
            }
            seen = true;
        } else {
            out.extend(f.original_bytes());
        }
    }
    if !seen {
        for entry in entries {
            out.extend(encode(spec.number, Value::Bytes(entry))?);
        }
    }
    if out.len() > lc_wire::MAX_BYTES {
        return Err(Error::Container(lc_container::Error::Limit));
    }
    Ok(out)
}
pub(crate) fn set(data: &[u8], spec: FieldSpec, value: Value<'_>) -> Result<Vec<u8>> {
    let existing = values(data, spec)?;
    if existing.is_empty() {
        let mut out = data.to_vec();
        out.extend(encode(spec.number, value)?);
        if out.len() > lc_wire::MAX_BYTES {
            return Err(Error::Container(lc_container::Error::Limit));
        }
        Ok(out)
    } else {
        replace(data, &[(spec.number, 0)], value)
    }
}
