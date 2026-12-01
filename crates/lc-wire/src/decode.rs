use crate::{Error, Field, MAX_BYTES, MAX_DEPTH, MAX_FIELDS, Message, Result, Value};
pub(crate) fn varint(data: &[u8], p: &mut usize) -> Result<u64> {
    let first = *data.get(*p).ok_or(Error::Truncated)?;
    *p += 1;
    if first < 128 {
        return Ok(u64::from(first));
    }
    let mut value = u64::from(first & 127);
    for i in 1..10 {
        let b = *data.get(*p).ok_or(Error::Truncated)?;
        *p += 1;
        if i == 9 && b > 1 {
            return Err(Error::Invalid);
        }
        value |= u64::from(b & 127) << (7 * i);
        if b & 128 == 0 {
            return Ok(value);
        }
    }
    Err(Error::Invalid)
}
fn take<'a>(data: &'a [u8], p: &mut usize, n: usize) -> Result<&'a [u8]> {
    let end = p.checked_add(n).ok_or(Error::Limit)?;
    let b = data.get(*p..end).ok_or(Error::Truncated)?;
    *p = end;
    Ok(b)
}
fn key(data: &[u8], p: &mut usize) -> Result<(u32, u8)> {
    let v = varint(data, p)?;
    let n = v >> 3;
    if !(1..=0x1fff_ffff).contains(&n) {
        return Err(Error::Invalid);
    }
    Ok((n as u32, (v & 7) as u8))
}
fn value<'a>(
    data: &'a [u8],
    p: &mut usize,
    n: u32,
    wire: u8,
    depth: usize,
    count: &mut usize,
) -> Result<Value<'a>> {
    Ok(match wire {
        0 => Value::Varint(varint(data, p)?),
        1 => {
            let b = take(data, p, 8)?;
            Value::Fixed64(u64::from_le_bytes(
                b.try_into().map_err(|_| Error::Invalid)?,
            ))
        }
        2 => {
            let len = usize::try_from(varint(data, p)?).map_err(|_| Error::Limit)?;
            Value::Bytes(take(data, p, len)?)
        }
        3 => {
            if depth >= MAX_DEPTH {
                return Err(Error::Limit);
            }
            let start = *p;
            loop {
                let end = *p;
                let (child, w) = key(data, p)?;
                if w == 4 {
                    if child != n {
                        return Err(Error::Invalid);
                    }
                    break Value::Group(&data[start..end]);
                }
                *count += 1;
                if *count > MAX_FIELDS {
                    return Err(Error::Limit);
                }
                value(data, p, child, w, depth + 1, count)?;
            }
        }
        5 => {
            let b = take(data, p, 4)?;
            Value::Fixed32(u32::from_le_bytes(
                b.try_into().map_err(|_| Error::Invalid)?,
            ))
        }
        _ => return Err(Error::Invalid),
    })
}
pub fn decode(data: &[u8]) -> Result<Message<'_>> {
    if data.len() > MAX_BYTES {
        return Err(Error::Limit);
    }
    let mut fields = Vec::new();
    let mut p = 0;
    let mut count = 0;
    while p < data.len() {
        count += 1;
        if count > MAX_FIELDS {
            return Err(Error::Limit);
        }
        let start = p;
        let (number, wire) = key(data, &mut p)?;
        let key_end = p;
        let value = value(data, &mut p, number, wire, 0, &mut count)?;
        fields.push(Field {
            number,
            wire,
            raw: &data[start..p],
            key: &data[start..key_end],
            value,
            replacement: None,
        });
    }
    Ok(Message { fields })
}

fn scan<'a>(data: &'a [u8], mut observe: impl FnMut(u32, u8, Value<'a>)) -> Result<()> {
    if data.len() > MAX_BYTES {
        return Err(Error::Limit);
    }
    let mut p = 0;
    let mut count = 0;
    while p < data.len() {
        count += 1;
        if count > MAX_FIELDS {
            return Err(Error::Limit);
        }
        let (n, w) = key(data, &mut p)?;
        observe(n, w, value(data, &mut p, n, w, 0, &mut count)?);
    }
    Ok(())
}

/// Validate wire framing and limits without allocating a field tree.
/// Groups are validated, and length-delimited payloads remain opaque.
pub fn validate(data: &[u8]) -> Result<()> {
    scan(data, |_, _, _| {})
}

/// Read one unambiguous field without allocating a mutable field tree.
/// Validate the entire message, including unknown fields after the match, using
/// the same parser and limits as `decode`. Nested bytes remain opaque.
pub fn decode_single(data: &[u8], number: u32, wire: u8) -> Result<Option<Value<'_>>> {
    let mut selected = Ok(None);
    scan(data, |field_number, field_wire, parsed| {
        if field_number == number && selected.is_ok() {
            selected = if field_wire != wire {
                Err(Error::TypeMismatch)
            } else if matches!(selected, Ok(Some(_))) {
                Err(Error::Ambiguous)
            } else {
                Ok(Some(parsed))
            };
        }
    })?;
    selected
}
