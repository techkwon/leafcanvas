//! Object identities retain physical archive order and every base/patch byte.
use lc_container::{Error, Result, iwa};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Debug)]
pub struct Part<'a> {
    pub type_id: u64,
    pub base_message_index: Option<usize>,
    pub payload: &'a [u8],
}
#[derive(Debug)]
pub struct Record<'a> {
    pub entry: usize,
    pub identifier: Option<u64>,
    pub should_merge: bool,
    pub raw_header: &'a [u8],
    pub parts: Vec<Part<'a>>,
}
#[derive(Debug)]
pub struct Object {
    /// Indices into Graph.records, in physical encounter order; never overwritten.
    pub records: Vec<usize>,
    pub editable: bool,
}
#[derive(Debug, Default)]
pub struct Graph<'a> {
    pub objects: BTreeMap<u64, Object>,
    pub records: Vec<Record<'a>>,
}
impl<'a> Graph<'a> {
    pub fn insert_entry(&mut self, entry: usize, raw: &'a [u8]) -> Result<()> {
        self.insert_archives(entry, iwa::decode_archives(raw)?)
    }
    pub(crate) fn insert_archives(
        &mut self,
        entry: usize,
        archives: Vec<iwa::Archive<'a>>,
    ) -> Result<()> {
        // Validate the whole entry before mutating the graph.
        let mut records = Vec::new();
        for archive in archives {
            let mut parts = Vec::new();
            for (index, (info, payload)) in
                archive.messages.iter().zip(&archive.payloads).enumerate()
            {
                if let Some(base) = info.base_message_index
                    && (!archive.should_merge || base >= index)
                {
                    return Err(Error::Corrupt("패치 기준 인덱스"));
                }
                lc_wire::validate(payload).map_err(|_| Error::Corrupt("객체 와이어"))?;
                parts.push(Part {
                    type_id: info.type_id,
                    base_message_index: info.base_message_index,
                    payload,
                });
            }
            records.push(Record {
                entry,
                identifier: archive.identifier,
                should_merge: archive.should_merge,
                raw_header: archive.raw_header,
                parts,
            });
        }
        if self
            .records
            .len()
            .checked_add(records.len())
            .ok_or(Error::Limit)?
            > 131072
        {
            return Err(Error::Limit);
        }
        for record in records {
            if let Some(id) = record.identifier {
                let simple = !record.should_merge
                    && record.parts.len() == 1
                    && record.parts[0].base_message_index.is_none();
                let object = self.objects.entry(id).or_insert(Object {
                    records: Vec::new(),
                    editable: simple,
                });
                if !object.records.is_empty() {
                    object.editable = false;
                }
                object.editable &= simple;
                object.records.push(self.records.len());
            }
            self.records.push(record);
        }
        Ok(())
    }
    pub fn type_ids(&self) -> BTreeSet<u64> {
        self.records
            .iter()
            .flat_map(|r| r.parts.iter().map(|p| p.type_id))
            .collect()
    }
    pub fn payload_count(&self) -> usize {
        self.records.iter().map(|r| r.parts.len()).sum()
    }
    pub fn verify_payload_roundtrips(&self) -> Result<()> {
        for part in self.records.iter().flat_map(|r| &r.parts) {
            let message =
                lc_wire::decode(part.payload).map_err(|_| Error::Corrupt("객체 와이어"))?;
            if message.encode() != part.payload {
                return Err(Error::Corrupt("객체 와이어 왕복"));
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    #[test]
    fn base_and_appended_patches_are_preserved() {
        let raw = lc_fixtures::wire_archive(true, Some(0)).unwrap();
        let mut graph = Graph::default();
        graph.insert_entry(5, &raw).unwrap();
        let object = &graph.objects[&42];
        assert!(!object.editable);
        let r = &graph.records[object.records[0]];
        assert_eq!(r.entry, 5);
        assert!(r.should_merge);
        assert_eq!(r.parts.len(), 2);
        assert_eq!(r.parts[0].type_id, 777);
        assert_eq!(r.parts[1].type_id, 0);
        assert_eq!(r.parts[1].base_message_index, Some(0));
        graph.verify_payload_roundtrips().unwrap();
        graph.insert_entry(6, &raw).unwrap();
        assert_eq!(graph.objects[&42].records, [0, 1]);
        assert_eq!(graph.payload_count(), 4);
    }
    #[test]
    fn invalid_patch_base_is_rejected() {
        for index in [Some(1), Some(usize::MAX)] {
            let raw = lc_fixtures::wire_archive(true, index).unwrap();
            let mut g = Graph::default();
            assert!(g.insert_entry(0, &raw).is_err());
            assert!(g.objects.is_empty());
            assert!(g.records.is_empty());
        }
    }
    #[test]
    fn later_invalid_payload_does_not_commit_an_earlier_record_in_the_same_entry() {
        let original_payload = [0x88, 0, 0x81, 0];
        let original = lc_fixtures::archive(1, 777, &original_payload).unwrap();
        let mut invalid_entry = lc_fixtures::archive(1, 777, &[8, 2]).unwrap();
        invalid_entry.extend(lc_fixtures::archive(2, 777, &[8, 1, 0]).unwrap());
        let mut graph = Graph::default();
        graph.insert_entry(0, &original).unwrap();

        assert!(matches!(
            graph.insert_entry(1, &invalid_entry),
            Err(Error::Corrupt("객체 와이어"))
        ));
        assert_eq!(graph.records.len(), 1);
        assert_eq!(graph.objects.len(), 1);
        assert_eq!(graph.objects[&1].records, [0]);
        assert!(graph.objects[&1].editable);
        assert_eq!(graph.records[0].parts[0].payload, original_payload);
        graph.verify_payload_roundtrips().unwrap();
    }
    #[test]
    fn unknown_types_fields_and_anonymous_records_survive() {
        let raw = lc_fixtures::archive(3, u64::MAX, &[0x88, 0, 0x81, 0]).unwrap();
        let mut g = Graph::default();
        g.insert_entry(2, &raw).unwrap();
        assert!(g.objects[&3].editable);
        assert!(g.type_ids().contains(&u64::MAX));
        g.verify_payload_roundtrips().unwrap();
        let anonymous = [6, 18, 4, 8, 99, 24, 0];
        g.insert_entry(9, &anonymous).unwrap();
        assert_eq!(g.records[1].identifier, None);
        assert_eq!(g.payload_count(), 2);
    }
}

#[cfg(test)]
mod preservation_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    #[test]
    fn absent_optional_patch_metadata_is_preserved_without_guessing() {
        let raw = lc_fixtures::wire_archive(true, None).unwrap();
        let mut graph = Graph::default();
        graph.insert_entry(1, &raw).unwrap();
        assert!(!graph.objects[&42].editable);
        assert_eq!(graph.records[0].parts[1].base_message_index, None);
        graph.verify_payload_roundtrips().unwrap();
    }
}
