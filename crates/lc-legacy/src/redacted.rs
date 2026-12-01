//! Rule 25: every text node and unapproved attribute is length + hash only.
use crate::TokenIndex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn hidden(bytes: &[u8]) -> Value {
    let hash = Sha256::digest(bytes);
    json!({"길이": bytes.len(), "해시": format!("{:02x}{:02x}{:02x}{:02x}", hash[0], hash[1], hash[2], hash[3])})
}

fn numeric(value: &str) -> bool {
    // Do not accept Rust-only spellings (NaN/inf) or strings with no digit.
    value.bytes().any(|b| b.is_ascii_digit())
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || b"eE.+-".contains(&b))
        && value.parse::<f64>().is_ok_and(f64::is_finite)
}

fn public(value: &str) -> bool {
    if numeric(value) {
        return true;
    }
    let mut values = value
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .peekable();
    if values.peek().is_some() && values.all(numeric) {
        return true;
    }
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b"MLCQZmlcqz0123456789eE .,+-".contains(&b))
}

pub fn dump(index: &TokenIndex) -> Value {
    let elements: Vec<Value> = index.elements.iter().enumerate().map(|(id, element)| {
        let attributes: Vec<Value> = element.attributes.iter().map(|attribute| {
            let bytes = &index.bytes[attribute.value_range.clone()];
            let value = crate::tokens::decode_attribute(bytes).ok().filter(|value| public(value))
                .map(Value::String).unwrap_or_else(|| hidden(bytes));
            json!({"이름": attribute.name, "값": value})
        }).collect();
        json!({"번호": id, "이름": element.name, "부모": element.parent, "범위": [element.range.start, element.range.end], "속성": attributes})
    }).collect();
    let text: Vec<Value> = index
        .text_nodes
        .iter()
        .map(|node| json!({"부모": node.parent, "값": hidden(&index.bytes[node.range.clone()])}))
        .collect();
    json!({"요소": elements, "텍스트": text})
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn attributes_follow_exact_character_policy_and_text_is_always_hidden() {
        let xml = br#"<r title="PRIVATE_TITLE" name="PRIVATE_NAME" href="https://PRIVATE_URL" a="PRIVATE_ENUM" b="1, -2 3e4" c="M0 1 L2 3 Z" d="NaN" e="inf" f="1&#x32;">PRIVATE_TEXT<![CDATA[PRIVATE_CDATA]]><n>123 M0 1</n></r>"#;
        let output = dump(&TokenIndex::parse(xml.to_vec()).unwrap()).to_string();
        for marker in [
            "PRIVATE_TITLE",
            "PRIVATE_NAME",
            "PRIVATE_URL",
            "PRIVATE_ENUM",
            "PRIVATE_TEXT",
            "PRIVATE_CDATA",
            "NaN",
            "inf",
            "123 M0 1",
        ] {
            assert!(!output.contains(marker), "{marker}");
        }
        assert!(output.contains("1, -2 3e4"));
        assert!(output.contains("M0 1 L2 3 Z"));
        assert!(output.contains("12"));
    }
}
