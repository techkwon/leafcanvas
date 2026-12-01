//! Redacted comparison on authored synthetic fixtures only. No minimal package
//! is saved: the rejected construction exists only as in-memory wire payloads.
use lc_container::{Package, iwa};
use lc_edit::{EditOp, ImageSource};
use lc_schema as s;
use lc_wire::Value;
fn field(n: u32, v: Value<'_>) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut b = Vec::new();
    iwa::put_varint(
        (u64::from(n) << 3)
            | match v {
                Value::Varint(_) => 0,
                Value::Fixed32(_) => 5,
                Value::Bytes(_) => 2,
                _ => return Err("unsupported authored wire".into()),
            },
        &mut b,
    );
    match v {
        Value::Varint(v) => iwa::put_varint(v, &mut b),
        Value::Fixed32(v) => b.extend(v.to_le_bytes()),
        Value::Bytes(v) => {
            iwa::put_varint(v.len() as u64, &mut b);
            b.extend(v);
        }
        _ => {}
    }
    Ok(b)
}
fn topology(label: &str, b: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let fields = lc_wire::decode(b)?;
    let paths = fields
        .fields()
        .iter()
        .map(|f| f.number())
        .collect::<Vec<_>>();
    println!("{label} fields={paths:?} size={}", b.len());
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    for text in [true, false] {
        let original = if text {
            lc_fixtures::text::build()?
        } else {
            lc_fixtures::media::build()?
        };
        let p = Package::open(&original)?;
        let op = if text {
            EditOp::AddTextBox {
                sheet: 20,
                x: 1.,
                y: 2.,
                w: 30.,
                h: 20.,
                text: "합성".into(),
            }
        } else {
            EditOp::AddImage {
                sheet: 10,
                x: 1.,
                y: 2.,
                w: 30.,
                h: 20.,
                source: ImageSource::Bytes(lc_fixtures::media::png()),
            }
        };
        let plan = lc_edit::plan(&original, &p, &[op])?;
        let id = plan.creation_paths[0].id;
        let mut saved = Vec::new();
        plan.save.write(&original, &mut saved)?;
        let entries = lc_edit::read_entries(&Package::open(&saved)?, &saved)?;
        let g = lc_edit::graph(&entries)?;
        let payload = |id| {
            g.objects
                .get(&id)
                .and_then(|o| o.records.first())
                .and_then(|&i| g.records.get(i))
                .and_then(|r| r.parts.first())
                .map(|p| p.payload)
                .ok_or("missing authored object")
        };
        topology(
            if text { "clone-text" } else { "clone-image" },
            payload(id)?,
        )?;
        // Old minimum's outer field coverage: geometry, parent, refs, box marker.
        // These are not treated as sufficient for an editable document.
        let empty = field(s::other_outer::BASE.number, Value::Bytes(&[]))?;
        let mut minimum = if text {
            field(s::shape_outer::STYLED.number, Value::Bytes(&empty))?
        } else {
            empty
        };
        let reference = field(s::reference::ID.number, Value::Varint(id + 1))?;
        if text {
            for f in [s::text_shape::STORAGE, s::text_shape::DEPRECATED_STORAGE] {
                minimum.extend(field(f.number, Value::Bytes(&reference))?);
            }
            minimum.extend(field(s::text_shape::IS_BOX.number, Value::Varint(1))?);
            topology("clone-storage", payload(id + 1)?)?;
            topology(
                "minimum-storage",
                &field(
                    s::text_storage::CHUNKS.number,
                    Value::Bytes("합성".as_bytes()),
                )?,
            )?;
        } else {
            minimum.extend(field(
                s::image_source::DATA.number,
                Value::Bytes(&reference),
            )?);
        }
        topology(
            if text {
                "minimum-text-outer"
            } else {
                "minimum-image-outer"
            },
            &minimum,
        )?;
    }
    Ok(())
}
