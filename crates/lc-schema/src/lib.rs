//! Independently named, evidence-gated field facts; wire data stays in lc-wire.
#[derive(Debug, Clone, Copy)]
pub struct FieldSpec {
    pub number: u32,
    pub wire: u8,
    pub repeated: bool,
}
impl FieldSpec {
    pub fn values<'a>(
        &self,
        message: &'a lc_wire::Message<'_>,
    ) -> lc_wire::Result<Vec<lc_wire::Value<'a>>> {
        let mut out = Vec::new();
        for f in message
            .fields()
            .iter()
            .filter(|f| f.number() == self.number)
        {
            if f.wire_type() != self.wire {
                return Err(lc_wire::Error::TypeMismatch);
            }
            if !self.repeated && !out.is_empty() {
                return Err(lc_wire::Error::Ambiguous);
            }
            out.push(f.value()?);
        }
        Ok(out)
    }
}
include!(concat!(env!("OUT_DIR"), "/fields.rs"));
