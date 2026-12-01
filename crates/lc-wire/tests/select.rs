#![allow(clippy::unwrap_used)]
use lc_wire::{Error, Value, decode, decode_single};

#[test]
fn single_read_validates_the_whole_message_and_keeps_borrowed_bytes() {
    let data = [0x88, 0, 0x81, 0, 18, 3, 255, 0, 1, 27, 8, 3, 28];
    assert_eq!(decode_single(&data, 1, 0), Ok(Some(Value::Varint(1))));
    let Some(Value::Bytes(bytes)) = decode_single(&data, 2, 2).unwrap() else {
        unreachable!()
    };
    assert!(std::ptr::eq(bytes.as_ptr(), data[6..].as_ptr()));
    assert_eq!(decode_single(&data, 3, 3), Ok(Some(Value::Group(&[8, 3]))));
    assert_eq!(decode_single(&data, 4, 0), Ok(None));
    assert_eq!(decode_single(&data, 1, 2), Err(Error::TypeMismatch));
    assert_eq!(decode_single(&[8, 1, 8, 2], 1, 0), Err(Error::Ambiguous));
    assert_eq!(
        decode_single(&[8, 1, 10, 0], 1, 0),
        Err(Error::TypeMismatch)
    );
    for tail in [vec![0], vec![18, 255], vec![27, 36]] {
        let mut invalid = vec![8, 1];
        invalid.extend(tail);
        assert!(decode_single(&invalid, 1, 0).is_err());
        assert!(decode_single(&invalid, 9, 0).is_err());
    }
    let mut deep = vec![27; lc_wire::MAX_DEPTH + 1];
    deep.extend(vec![28; lc_wire::MAX_DEPTH + 1]);
    assert_eq!(decode_single(&deep, 3, 3), Err(Error::Limit));
    assert_eq!(
        decode_single(&vec![0; lc_wire::MAX_BYTES + 1], 1, 0),
        Err(Error::Limit)
    );
    assert_eq!(
        decode_single(&[8, 0].repeat(lc_wire::MAX_FIELDS + 1), 9, 0),
        Err(Error::Limit)
    );
}

#[test]
fn single_read_matches_tree_selection_for_generated_and_mutated_messages() {
    let mut seed = 914_227_u64;
    for iteration in 0..6000 {
        let mut data = Vec::new();
        for n in 1..=12 {
            data.extend([n << 3, n]);
            data.extend([(n << 3) | 2, 3, 255, 0, n]);
        }
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        if iteration % 3 == 0 {
            data.truncate((seed as usize) % data.len());
        } else {
            let index = (seed as usize) % data.len();
            data[index] = (seed >> 32) as u8;
        }
        for number in [1, 5, 12, 99] {
            for wire in [0, 2] {
                let message = decode(&data);
                let expected = match &message {
                    Err(e) => Err(*e),
                    Ok(m) => {
                        let mut selected = Ok(None);
                        for field in m.fields().iter().filter(|f| f.number() == number) {
                            selected = if field.wire_type() != wire {
                                Err(Error::TypeMismatch)
                            } else if selected.unwrap().is_some() {
                                Err(Error::Ambiguous)
                            } else {
                                field.value().map(Some)
                            };
                            if selected.is_err() {
                                break;
                            }
                        }
                        selected
                    }
                };
                assert_eq!(decode_single(&data, number, wire), expected);
            }
        }
    }
}
