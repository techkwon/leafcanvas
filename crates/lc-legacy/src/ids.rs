//! Fresh opaque IDs and local IDREF rewrites, without exposing document values.
use crate::{
    Error, Result, TokenIndex,
    splice::{Replacement, apply, escape},
    tags as t,
};
use std::collections::{BTreeMap, BTreeSet};

pub fn clone_element(index: &TokenIndex, node: usize, serial: &mut u64) -> Result<Vec<u8>> {
    let element = index
        .elements
        .get(node)
        .ok_or(Error::Corrupt("XML 복제 범위"))?;
    let mut used = BTreeSet::new();
    for i in 0..index.elements.len() {
        for name in [t::ATTR_ID, t::ATTR_IDREF] {
            if let Some(id) = index.attr(i, name)? {
                used.insert(id);
            }
        }
    }
    let nodes: Vec<_> = (node..index.elements.len())
        .take_while(|i| index.elements[*i].range.start < element.range.end)
        .collect();
    let mut mapping = BTreeMap::new();
    for &i in &nodes {
        if let Some(id) = index.attr(i, t::ATTR_ID)? {
            if mapping.contains_key(&id) {
                return Err(Error::Corrupt("XML 복제 식별자 중복"));
            }
            let fresh = loop {
                *serial = serial.checked_add(1).ok_or(Error::Limit)?;
                let fresh = format!("lc-{}", serial);
                if used.insert(fresh.clone()) {
                    break fresh;
                }
            };
            mapping.insert(id, fresh);
        }
    }
    let mut replacements = Vec::new();
    for i in nodes {
        for a in &index.elements[i].attributes {
            if [t::ATTR_ID, t::ATTR_IDREF].contains(&a.name.as_str()) {
                let old = index
                    .attr(i, &a.name)?
                    .ok_or(Error::Corrupt("XML 식별자 누락"))?;
                if let Some(new) = mapping.get(&old) {
                    replacements.push(Replacement {
                        range: a.value_range.start - element.range.start
                            ..a.value_range.end - element.range.start,
                        bytes: escape(new)?.into_bytes(),
                    });
                }
            }
        }
    }
    if index.attr(node, t::ATTR_ID)?.is_none() {
        let fresh = loop {
            *serial = serial.checked_add(1).ok_or(Error::Limit)?;
            let value = format!("lc-{}", serial);
            if used.insert(value.clone()) {
                break value;
            }
        };
        let close = if index.bytes[element.open_range.clone()].ends_with(b"/>") {
            2
        } else {
            1
        };
        let at = element.open_range.end - close;
        replacements.push(Replacement {
            range: at - element.range.start..at - element.range.start,
            bytes: format!(" {}=\"{}\"", t::ATTR_ID, escape(&fresh)?).into_bytes(),
        });
    }
    replacements.sort_by_key(|r| r.range.start);
    apply(&index.bytes[element.range.clone()], &replacements)
}
