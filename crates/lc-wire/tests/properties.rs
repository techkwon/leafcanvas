#![allow(clippy::unwrap_used)]
use lc_wire::{Error, MAX_BYTES, MAX_DEPTH, MAX_FIELDS, Value, decode, path::Replacement};
struct Random(u64);
impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}
fn varint(mut n: u64, out: &mut Vec<u8>, overlong: bool) {
    while n >= 128 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    if overlong && n < 128 {
        out.push(n as u8 | 128);
        out.push(0);
    } else {
        out.push(n as u8);
    }
}
fn tree(r: &mut Random, depth: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..r.next() % 12 {
        let number = 1 + (r.next() % 0x1fff_ffff);
        let w = [0, 1, 2, 3, 5][r.next() as usize % 5];
        varint((number << 3) | w, &mut out, r.next().is_multiple_of(2));
        match w {
            0 => {
                let v = r.next();
                varint(v, &mut out, false);
            }
            1 => out.extend(r.next().to_le_bytes()),
            2 => {
                let b = if depth < 4 && r.next().is_multiple_of(2) {
                    tree(r, depth + 1)
                } else {
                    (0..r.next() % 64).map(|_| r.next() as u8).collect()
                };
                varint(b.len() as u64, &mut out, r.next().is_multiple_of(2));
                out.extend(b);
            }
            3 => {
                if depth < 4 {
                    out.extend(tree(r, depth + 1));
                }
                varint((number << 3) | 4, &mut out, r.next().is_multiple_of(2));
            }
            _ => out.extend((r.next() as u32).to_le_bytes()),
        }
    }
    out
}
#[test]
fn arbitrary_trees_roundtrip_exactly() {
    let mut r = Random(0x76a1_d213_935b);
    for _ in 0..4096 {
        let b = tree(&mut r, 0);
        let m = decode(&b).unwrap();
        assert_eq!(m.encode(), b);
        // Descent must never normalize a containing length prefix or siblings.
        for f in m.fields() {
            let _ = f.descend();
        }
        assert_eq!(m.encode(), b);
    }
}

#[test]
fn wire_scan_and_full_decode_agree_at_the_limits() {
    let check = |bytes: &[u8], expected| {
        assert_eq!(decode(bytes).map(drop), expected);
        assert_eq!(lc_wire::decode_single(bytes, 1024, 0).map(drop), expected);
        assert_eq!(lc_wire::validate(bytes), expected);
    };

    // A group counts itself and its children, but not its closing key.
    let mut fields = vec![11];
    fields.extend([8, 0].repeat(MAX_FIELDS - 1));
    fields.push(12);
    check(&fields, Ok(()));
    fields.splice(fields.len() - 1..fields.len() - 1, [8, 0]);
    check(&fields, Err(Error::Limit));

    let mut groups = vec![11; MAX_DEPTH];
    groups.extend([8, 0]);
    groups.extend(std::iter::repeat_n(12, MAX_DEPTH));
    check(&groups, Ok(()));
    groups.insert(0, 11);
    groups.push(12);
    check(&groups, Err(Error::Limit));

    let payload_len = MAX_BYTES - 5; // One key byte and four length bytes.
    let mut message = vec![10];
    varint(payload_len as u64, &mut message, false);
    message.resize(message.len() + payload_len, 0xff);
    assert_eq!(message.len(), MAX_BYTES);
    check(&message, Ok(()));
    message.push(0);
    check(&message, Err(Error::Limit));
}

#[test]
fn arbitrary_bytes_and_mutations_never_panic() {
    let mut r = Random(0x8ead_2371_5bc4);
    for n in 0..8192 {
        let b: Vec<u8> = (0..n % 1024).map(|_| r.next() as u8).collect();
        let decoded = decode(&b);
        assert_eq!(
            lc_wire::validate(&b),
            decoded.as_ref().map(|_| ()).map_err(|e| *e)
        );
        if let Ok(m) = decoded {
            assert_eq!(m.encode(), b);
            for f in m.fields() {
                let _ = f.descend();
            }
        }
    }
    for _ in 0..128 {
        let original = tree(&mut r, 0);
        for i in 0..original.len() {
            let mut b = original.clone();
            b[i] ^= 255;
            if let Ok(m) = decode(&b) {
                assert_eq!(m.encode(), b);
            }
        }
        for end in 0..original.len() {
            if let Ok(m) = decode(&original[..end]) {
                assert_eq!(m.encode(), original[..end]);
            }
        }
    }
}

#[test]
fn wire_varint_boundaries_preserve_values_bytes_and_errors() {
    for n in [0, 127, 128, 16_383, 16_384, u64::MAX] {
        let mut bytes = vec![8];
        varint(n, &mut bytes, false);
        let message = decode(&bytes).unwrap();
        assert_eq!(message.get(&[1]).unwrap(), Value::Varint(n));
        assert_eq!(message.encode(), bytes);
        assert_eq!(lc_wire::validate(&bytes), Ok(()));
    }

    let mut bytes = vec![8];
    bytes.extend([0xff; 9]);
    assert_eq!(decode(&bytes).unwrap_err(), Error::Truncated);
    assert_eq!(lc_wire::validate(&bytes), Err(Error::Truncated));
    bytes.push(2);
    assert_eq!(decode(&bytes).unwrap_err(), Error::Invalid);
    assert_eq!(lc_wire::validate(&bytes), Err(Error::Invalid));
}
#[test]
fn nested_edit_preserves_untouched_siblings_order_and_keys() {
    // Overlong parent key, length, child key/value and unknown sibling.
    let bytes = [
        0x92, 0, 0x87, 0, 0x88, 0, 0x81, 0, 0x18, 0x82, 0, 0x2d, 1, 2, 3, 4,
    ];
    let mut m = decode(&bytes).unwrap();
    assert_eq!(m.get(&[2, 1]).unwrap(), Value::Varint(1));
    assert_eq!(m.encode(), bytes);
    m.set(&[2, 1], Replacement::Varint(300)).unwrap();
    assert_eq!(m.get(&[2, 1]).unwrap(), Value::Varint(300));
    let encoded = m.encode();
    assert_eq!(&encoded[..2], &bytes[..2]);
    assert_eq!(&encoded[encoded.len() - 5..], &bytes[bytes.len() - 5..]);
    assert!(encoded.windows(3).any(|b| b == [0x18, 0x82, 0]));
    m.set(&[2, 1], Replacement::Varint(4)).unwrap();
    assert_eq!(m.get(&[2, 1]).unwrap(), Value::Varint(4));
}
#[test]
fn path_errors_are_transactional_and_lazy() {
    let bytes = [8, 1, 8, 2, 18, 3, 0xff, 0xff, 0xff];
    let mut m = decode(&bytes).unwrap();
    assert_eq!(m.get(&[1]), Err(Error::Ambiguous));
    assert_eq!(m.set(&[1], Replacement::Varint(4)), Err(Error::Ambiguous));
    assert!(m.set(&[2, 1], Replacement::Varint(4)).is_err());
    assert_eq!(
        m.set(&[2], Replacement::Varint(4)),
        Err(Error::TypeMismatch)
    );
    assert_eq!(m.get(&[9]), Err(Error::Missing));
    assert_eq!(m.encode(), bytes);
    m.set(&[2], Replacement::Bytes("한글🙂".as_bytes()))
        .unwrap();
    assert_eq!(m.get(&[2]).unwrap(), Value::Bytes("한글🙂".as_bytes()));
}
#[test]
fn fixed_and_empty_values_and_depth_limits() {
    let bytes = [9, 0, 0, 0, 0, 0, 0, 0, 0, 21, 0, 0, 0, 0, 26, 0];
    let mut m = decode(&bytes).unwrap();
    m.set(&[1], Replacement::Fixed64(u64::MAX)).unwrap();
    m.set(&[2], Replacement::Fixed32(u32::MAX)).unwrap();
    m.set(&[3], Replacement::Bytes(&[])).unwrap();
    assert_eq!(m.get(&[1]).unwrap(), Value::Fixed64(u64::MAX));
    assert_eq!(m.get(&[2]).unwrap(), Value::Fixed32(u32::MAX));
    assert_eq!(m.get(&[3]).unwrap(), Value::Bytes(&[]));
    assert_eq!(m.get(&vec![1; MAX_DEPTH + 1]), Err(Error::Limit));
    let mut groups = vec![11; MAX_DEPTH + 1];
    groups.extend(vec![12; MAX_DEPTH + 1]);
    assert!(matches!(decode(&groups), Err(Error::Limit)));
    assert!(decode(&[11, 20]).is_err());
    assert!(decode(&[12]).is_err());
    assert!(decode(&[0]).is_err());
    assert!(decode(&[14]).is_err());
    assert!(decode(&[8, 255, 255, 255, 255, 255, 255, 255, 255, 255, 2]).is_err());
    assert!(decode(&[18, 255, 255, 255, 255, 255, 255, 255, 255, 255, 1]).is_err());
    assert!(matches!(decode(&vec![0; MAX_BYTES + 1]), Err(Error::Limit)));
    let mut too_many = Vec::new();
    for _ in 0..MAX_FIELDS + 1 {
        too_many.extend([8, 0]);
    }
    assert!(matches!(decode(&too_many), Err(Error::Limit)));
}

#[test]
fn group_edit_preserves_original_end_key_and_other_fields() {
    let bytes = [0x8b, 0, 8, 1, 0x8c, 0, 16, 0x81, 0];
    let mut m = decode(&bytes).unwrap();
    assert_eq!(m.get(&[1, 1]).unwrap(), Value::Varint(1));
    m.set(&[1, 1], Replacement::Varint(200)).unwrap();
    assert_eq!(m.get(&[1, 1]).unwrap(), Value::Varint(200));
    let encoded = m.encode();
    assert_eq!(&encoded[..2], &bytes[..2]);
    assert_eq!(&encoded[5..], &bytes[4..]);
    assert_eq!(decode(&encoded).unwrap().encode(), encoded);
    m.set(&[1, 1], Replacement::Varint(3)).unwrap();
    assert_eq!(m.get(&[1, 1]).unwrap(), Value::Varint(3));
}
