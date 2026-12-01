use crate::{Error, Result};
use std::collections::HashSet;
use std::ops::Range;

pub const MAX_XML_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_DEPTH: usize = 128;
pub const MAX_TOKENS: usize = 1_000_000;

#[derive(Debug, Clone)]
pub struct Attribute {
    pub name: String,
    /// Original bytes inside the quotes, including entity references.
    pub value_range: Range<usize>,
}
#[derive(Debug, Clone)]
pub struct Element {
    /// Qualified name: prefixes are significant and are never stripped.
    pub name: String,
    pub attributes: Vec<Attribute>,
    pub range: Range<usize>,
    pub open_range: Range<usize>,
    pub content_range: Range<usize>,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
}
#[derive(Debug, Clone)]
pub struct TextNode {
    pub parent: usize,
    pub range: Range<usize>,
    pub cdata: bool,
}
#[derive(Debug, Clone)]
pub struct TokenIndex {
    pub bytes: Vec<u8>,
    pub elements: Vec<Element>,
    pub text_nodes: Vec<TextNode>,
    pub root: usize,
}
fn malformed() -> Error {
    Error::Corrupt("XML 문법 오류")
}
fn xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}
fn name_start(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphabetic() || matches!(c, ':' | '_');
    }
    matches!(c as u32, 0xC0..=0xD6 | 0xD8..=0xF6 | 0xF8..=0x2FF | 0x370..=0x37D | 0x37F..=0x1FFF | 0x200C..=0x200D | 0x2070..=0x218F | 0x2C00..=0x2FEF | 0x3001..=0xD7FF | 0xF900..=0xFDCF | 0xFDF0..=0xFFFD | 0x10000..=0xEFFFF)
}
fn name_end(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.');
    }
    name_start(c) || matches!(c, '\u{b7}' | '\u{300}'..='\u{36f}' | '\u{203f}'..='\u{2040}')
}
fn name_at<'a>(text: &'a str, cursor: &mut usize) -> Result<&'a str> {
    let rest = &text[*cursor..];
    let mut chars = rest.char_indices();
    if !chars.next().is_some_and(|(_, c)| name_start(c)) {
        return Err(malformed());
    }
    let length = match chars.find(|&(_, c)| !name_end(c)) {
        Some((end, c))
            if c.is_ascii_whitespace() || matches!(c, '/' | '>' | '=' | '?' | '\'' | '"' | '<') =>
        {
            end
        }
        Some(_) => return Err(malformed()),
        None => rest.len(),
    };
    *cursor += length;
    Ok(&rest[..length])
}
fn whitespace(bytes: &[u8], cursor: &mut usize) {
    while bytes
        .get(*cursor)
        .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
    {
        *cursor += 1;
    }
}
fn find_end(bytes: &[u8], cursor: usize, marker: &[u8]) -> Result<usize> {
    bytes[cursor..]
        .windows(marker.len())
        .position(|w| w == marker)
        .map(|n| cursor + n)
        .ok_or_else(malformed)
}
/// Decode only the five XML predefined entities and numeric character references.
/// DTD-defined entities are deliberately unsupported.
pub fn decode(bytes: &[u8]) -> Result<String> {
    let input = std::str::from_utf8(bytes).map_err(|_| malformed())?;
    if !input.chars().all(xml_char) {
        return Err(malformed());
    }
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('&') {
        output.push_str(&rest[..start]);
        rest = &rest[start + 1..];
        let end = rest.find(';').ok_or_else(malformed)?;
        let entity = &rest[..end];
        let c = match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "apos" => '\'',
            "quot" => '"',
            _ => {
                let value = if let Some(value) = entity.strip_prefix("#x") {
                    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err(malformed());
                    }
                    u32::from_str_radix(value, 16).map_err(|_| malformed())?
                } else if let Some(value) = entity.strip_prefix('#') {
                    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                        return Err(malformed());
                    }
                    value.parse::<u32>().map_err(|_| malformed())?
                } else {
                    return Err(malformed());
                };
                char::from_u32(value)
                    .filter(|c| xml_char(*c))
                    .ok_or_else(malformed)?
            }
        };
        output.push(c);
        rest = &rest[end + 1..];
    }
    output.push_str(rest);
    Ok(output)
}

/// XML normalizes literal line endings before resolving character references.
pub(crate) fn literal_lines(bytes: &[u8]) -> Result<std::borrow::Cow<'_, str>> {
    let value = std::str::from_utf8(bytes).map_err(|_| malformed())?;
    Ok(if value.contains('\r') {
        std::borrow::Cow::Owned(value.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        std::borrow::Cow::Borrowed(value)
    })
}
pub(crate) fn decode_text(bytes: &[u8]) -> Result<String> {
    decode(literal_lines(bytes)?.as_bytes())
}
pub(crate) fn decode_attribute(bytes: &[u8]) -> Result<String> {
    let lines = literal_lines(bytes)?;
    if lines.contains(['\n', '\t']) {
        decode(lines.replace(['\n', '\t'], " ").as_bytes())
    } else {
        decode(lines.as_bytes())
    }
}

fn declaration(text: &str) -> Result<()> {
    let bytes = text.as_bytes();
    let mut cursor = 0;
    let mut attributes = Vec::new();
    while cursor < bytes.len() {
        let before = cursor;
        whitespace(bytes, &mut cursor);
        if cursor == bytes.len() {
            break;
        }
        if before == cursor {
            return Err(malformed());
        }
        let name = name_at(text, &mut cursor)?;
        whitespace(bytes, &mut cursor);
        if bytes.get(cursor) != Some(&b'=') {
            return Err(malformed());
        }
        cursor += 1;
        whitespace(bytes, &mut cursor);
        let quote = *bytes
            .get(cursor)
            .filter(|b| matches!(b, b'\'' | b'"'))
            .ok_or_else(malformed)?;
        cursor += 1;
        let start = cursor;
        while bytes.get(cursor).is_some_and(|b| *b != quote) {
            cursor += 1;
        }
        if bytes.get(cursor) != Some(&quote) {
            return Err(malformed());
        }
        attributes.push((name, &bytes[start..cursor]));
        cursor += 1;
        if attributes.len() > 3 {
            return Err(malformed());
        }
    }
    if attributes.first().copied() != Some(("version", b"1.0")) {
        return Err(malformed());
    }
    let mut next = 1;
    if attributes
        .get(next)
        .is_some_and(|(name, _)| *name == "encoding")
    {
        if !attributes[next].1.eq_ignore_ascii_case(b"utf-8") {
            return Err(Error::Unsupported("XML 문자 인코딩"));
        }
        next += 1;
    }
    if attributes
        .get(next)
        .is_some_and(|(name, _)| *name == "standalone")
    {
        if !matches!(attributes[next].1, b"yes" | b"no") {
            return Err(malformed());
        }
        next += 1;
    }
    if next != attributes.len() {
        return Err(malformed());
    }
    Ok(())
}
impl TokenIndex {
    pub fn parse(bytes: Vec<u8>) -> Result<Self> {
        if bytes.len() > MAX_XML_BYTES {
            return Err(Error::Limit);
        }
        let utf8 = std::str::from_utf8(&bytes).map_err(|_| malformed())?;
        if !utf8.chars().all(xml_char) {
            return Err(malformed());
        }
        let mut elements: Vec<Element> = Vec::new();
        let mut text_nodes = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        let mut root = None;
        let mut cursor = if bytes.starts_with(b"\xef\xbb\xbf") {
            3
        } else {
            0
        };
        let mut tokens = 0;
        while cursor < bytes.len() {
            tokens += 1;
            if tokens > MAX_TOKENS {
                return Err(Error::Limit);
            }
            if bytes[cursor] != b'<' {
                let start = cursor;
                while cursor < bytes.len() && bytes[cursor] != b'<' {
                    cursor += 1;
                }
                let text = &bytes[start..cursor];
                if text.windows(3).any(|w| w == b"]]>") {
                    return Err(malformed());
                }
                // UTF-8 and XML characters were checked for the whole input.
                // Only entity references need further validation here; do not
                // allocate a decoded copy of every plain text/attribute value.
                if text.contains(&b'&') {
                    let _ = decode(text)?;
                }
                if let Some(&parent) = stack.last() {
                    text_nodes.push(TextNode {
                        parent,
                        range: start..cursor,
                        cdata: false,
                    });
                } else if !text
                    .iter()
                    .all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
                {
                    return Err(malformed());
                }
            } else if bytes[cursor..].starts_with(b"<!--") {
                let end = find_end(&bytes, cursor + 4, b"-->")?;
                if bytes[cursor + 4..end].windows(2).any(|w| w == b"--")
                    || bytes[cursor + 4..end].ends_with(b"-")
                {
                    return Err(malformed());
                }
                cursor = end + 3;
            } else if bytes[cursor..].starts_with(b"<![CDATA[") {
                let parent = *stack.last().ok_or_else(malformed)?;
                let end = find_end(&bytes, cursor + 9, b"]]>")?;
                text_nodes.push(TextNode {
                    parent,
                    range: cursor + 9..end,
                    cdata: true,
                });
                cursor = end + 3;
            } else if bytes[cursor..].starts_with(b"<?") {
                let start = cursor;
                let end = find_end(&bytes, cursor + 2, b"?>")?;
                cursor += 2;
                let target = name_at(utf8, &mut cursor)?;
                if target.eq_ignore_ascii_case("xml") {
                    let document_start = if bytes.starts_with(b"\xef\xbb\xbf") {
                        3
                    } else {
                        0
                    };
                    if target != "xml" || start != document_start {
                        return Err(malformed());
                    }
                    declaration(&utf8[cursor..end])?;
                }
                if cursor < end && !bytes[cursor].is_ascii_whitespace() {
                    return Err(malformed());
                }
                cursor = end + 2;
            } else if bytes[cursor..].starts_with(b"<!") {
                return Err(Error::Unsupported("XML DTD 또는 선언"));
            } else if bytes[cursor..].starts_with(b"</") {
                let start = cursor;
                cursor += 2;
                let index = stack.pop().ok_or_else(malformed)?;
                // The opener already validated the name. A suffix still fails the '>' check below.
                let name = elements[index].name.as_bytes();
                if !bytes[cursor..].starts_with(name) {
                    return Err(malformed());
                }
                cursor += name.len();
                whitespace(&bytes, &mut cursor);
                if bytes.get(cursor) != Some(&b'>') {
                    return Err(malformed());
                }
                cursor += 1;
                elements[index].range.end = cursor;
                elements[index].content_range.end = start;
            } else {
                if stack.len() >= MAX_DEPTH {
                    return Err(Error::Limit);
                }
                let start = cursor;
                cursor += 1;
                let name = name_at(utf8, &mut cursor)?;
                let mut attributes: Vec<Attribute> = Vec::new();
                // Most elements have only a few attributes. Allocate a set only
                // for larger lists, retaining linear work on hostile input.
                let mut attribute_names: Option<HashSet<String>> = None;
                loop {
                    let before = cursor;
                    whitespace(&bytes, &mut cursor);
                    if matches!(bytes.get(cursor), Some(b'/') | Some(b'>')) {
                        break;
                    }
                    if before == cursor {
                        return Err(malformed());
                    }
                    let name = name_at(utf8, &mut cursor)?;
                    if attributes.len() == 8 {
                        attribute_names = Some(attributes.iter().map(|a| a.name.clone()).collect());
                    }
                    let duplicate = if let Some(names) = &mut attribute_names {
                        !names.insert(name.to_owned())
                    } else {
                        attributes.iter().any(|attribute| attribute.name == name)
                    };
                    if duplicate {
                        return Err(malformed());
                    }
                    whitespace(&bytes, &mut cursor);
                    if bytes.get(cursor) != Some(&b'=') {
                        return Err(malformed());
                    }
                    cursor += 1;
                    whitespace(&bytes, &mut cursor);
                    let quote = *bytes
                        .get(cursor)
                        .filter(|b| matches!(b, b'\'' | b'"'))
                        .ok_or_else(malformed)?;
                    cursor += 1;
                    let value_start = cursor;
                    while bytes.get(cursor).is_some_and(|b| *b != quote && *b != b'<') {
                        cursor += 1;
                    }
                    if bytes.get(cursor) != Some(&quote) {
                        return Err(malformed());
                    }
                    let value = &bytes[value_start..cursor];
                    if value.contains(&b'&') {
                        let _ = decode(value)?;
                    }
                    attributes.push(Attribute {
                        name: name.to_owned(),
                        value_range: value_start..cursor,
                    });
                    tokens += 1;
                    if tokens > MAX_TOKENS {
                        return Err(Error::Limit);
                    }
                    cursor += 1;
                }
                let empty = bytes.get(cursor) == Some(&b'/');
                if empty {
                    cursor += 1;
                }
                if bytes.get(cursor) != Some(&b'>') {
                    return Err(malformed());
                }
                cursor += 1;
                let parent = stack.last().copied();
                let index = elements.len();
                if let Some(parent) = parent {
                    elements[parent].children.push(index);
                } else if root.replace(index).is_some() {
                    return Err(malformed());
                }
                elements.push(Element {
                    name: name.to_owned(),
                    attributes,
                    range: start..cursor,
                    open_range: start..cursor,
                    content_range: cursor..cursor,
                    parent,
                    children: Vec::new(),
                });
                if !empty {
                    stack.push(index);
                }
            }
        }
        if !stack.is_empty() {
            return Err(malformed());
        }
        Ok(Self {
            bytes,
            elements,
            text_nodes,
            root: root.ok_or_else(malformed)?,
        })
    }
    pub fn attr(&self, index: usize, name: &str) -> Result<Option<String>> {
        let element = self.elements.get(index).ok_or_else(malformed)?;
        element
            .attributes
            .iter()
            .find(|a| a.name == name)
            .map(|a| decode_attribute(&self.bytes[a.value_range.clone()]))
            .transpose()
    }
    /// Descendant text in original document order, excluding comments and PIs.
    pub fn text(&self, index: usize) -> Result<String> {
        let element = self.elements.get(index).ok_or_else(malformed)?;
        let mut output = String::new();
        let first = self
            .text_nodes
            .partition_point(|text| text.range.start < element.content_range.start);
        for text in self.text_nodes[first..]
            .iter()
            .take_while(|text| text.range.start <= element.content_range.end)
        {
            if text.range.start >= element.content_range.start
                && text.range.end <= element.content_range.end
            {
                if text.cdata {
                    output.push_str(&literal_lines(&self.bytes[text.range.clone()])?);
                } else {
                    output.push_str(&decode_text(&self.bytes[text.range.clone()])?);
                }
            }
        }
        Ok(output)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn offsets_retain_whitespace_attribute_order_unicode_and_unknown_tokens() {
        let bytes = "\u{feff}<?xml version='1.0' encoding='UTF-8'?>\r\n<q:root z = '한&#xAE00;' a=\"&amp;\">전<!-- 비공개 --><?custom hidden?><unknown/>후<![CDATA[😀<]]></q:root>\n".as_bytes().to_vec();
        let index = TokenIndex::parse(bytes.clone()).unwrap();
        assert_eq!(index.bytes, bytes);
        assert_eq!(index.elements[0].name, "q:root");
        assert_eq!(
            index.elements[0]
                .attributes
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>(),
            ["z", "a"]
        );
        assert_eq!(index.attr(0, "z").unwrap().as_deref(), Some("한글"));
        assert_eq!(index.text(0).unwrap(), "전후😀<");
        assert_eq!(&index.bytes[index.elements[1].range.clone()], b"<unknown/>");
        assert_eq!(index.elements[1].parent, Some(0));
        for element in &index.elements {
            assert_eq!(index.bytes[element.range.start], b'<');
            assert_eq!(index.bytes[element.range.end - 1], b'>');
        }
    }

    #[test]
    fn literal_line_endings_and_reference_characters_are_distinct() {
        let xml = "<r a='A\r\nB\tC&#13;D&#10;E'>A\r\nB&#13;\nC<![CDATA[D\rE]]></r>";
        let index = TokenIndex::parse(xml.as_bytes().to_vec()).unwrap();
        assert_eq!(index.attr(0, "a").unwrap().unwrap(), "A B C\rD\nE");
        assert_eq!(index.text(0).unwrap(), "A\nB\r\nCD\nE");
        assert_eq!(index.bytes, xml.as_bytes());
    }

    #[test]
    fn malformed_xml_declarations_entities_and_truncation_fail() {
        assert!(TokenIndex::parse(b"<!----><r/><!---->".to_vec()).is_ok());
        let qualified = "<q:한글 q:이름·2='값'></q:한글\t\n>";
        let index = TokenIndex::parse(qualified.as_bytes().to_vec()).unwrap();
        assert_eq!(index.elements[0].range, 0..qualified.len());
        assert_eq!(index.attr(0, "q:이름·2").unwrap().as_deref(), Some("값"));
        for xml in [
            "",
            "<r>",
            "<r></wrong>",
            "<r></root>",
            "<r></r한>",
            "<q:한글></q:한글x>",
            "<r$ 이름='값'/>",
            "<r/><r/>",
            "<r a='1' a='2'/>",
            "<r a='1'b='2'/>",
            "<r>&hidden;</r>",
            "<r>&#0;</r>",
            "<r>&#x110000;</r>",
            "<r a='<'>x</r>",
            "<r>]]></r>",
            "<r><!-- a--b --></r>",
            "<![CDATA[x]]><r/>",
            "<r/><!--x--->",
            "<?xml?><r/>",
            "<?XML version='1.0'?><r/>",
            " <?xml version='1.0'?><r/>",
            "<?xml version='1.0' bogus='x'?><r/>",
            "<?xml version='1.0' encoding='utf-16'?><r/>",
            "<?xml version='1.0' standalone='bad'?><r/>",
            "<r><?xml version='1.0'?></r>",
            "<!DOCTYPE r [<!ENTITY x 'hidden'>]><r>&x;</r>",
        ] {
            assert!(TokenIndex::parse(xml.as_bytes().to_vec()).is_err(), "{xml}");
        }
        let xml = "<r attr='한글 &amp; 😀'><child>abc</child></r>";
        for n in 0..xml.len() {
            assert!(TokenIndex::parse(xml.as_bytes()[..n].to_vec()).is_err());
        }
        assert!(TokenIndex::parse(vec![b'<', b'r', b'>', 0xff]).is_err());
    }

    #[test]
    fn plain_values_still_validate_characters_and_entity_values_still_validate_references() {
        for xml in [
            "<r a='plain\u{1}'/>",
            "<r>plain\u{1}</r>",
            "<r a='&#0;'/>",
            "<r>&#xD800;</r>",
            "<r a='&unknown;'/>",
            "<r>unfinished &amp</r>",
        ] {
            assert!(TokenIndex::parse(xml.as_bytes().to_vec()).is_err());
        }
        let xml = "<r a='plain 한😀'>plain 한😀<c a='&amp;&#13;'/>&lt;&#x1F600;</r>";
        let index = TokenIndex::parse(xml.as_bytes().to_vec()).unwrap();
        assert_eq!(index.attr(0, "a").unwrap().as_deref(), Some("plain 한😀"));
        assert_eq!(index.attr(1, "a").unwrap().as_deref(), Some("&\r"));
        assert_eq!(index.text(0).unwrap(), "plain 한😀<😀");
        assert_eq!(index.bytes, xml.as_bytes());
    }

    #[test]
    fn small_and_large_attribute_lists_reject_duplicates() {
        for count in [1, 8, 9, 128] {
            let attrs: String = (0..count).map(|n| format!(" a{n}='{n}'")).collect();
            let valid = format!("<r{attrs}/>");
            let index = TokenIndex::parse(valid.into_bytes()).unwrap();
            assert_eq!(index.elements[0].attributes.len(), count);
            for duplicate in [0, count - 1] {
                assert!(
                    TokenIndex::parse(format!("<r{attrs} a{duplicate}='x'/>").into_bytes())
                        .is_err()
                );
            }
        }
    }

    #[test]
    fn depth_and_size_limits_are_enforced() {
        let valid = format!("{}{}", "<r>".repeat(MAX_DEPTH), "</r>".repeat(MAX_DEPTH));
        assert!(TokenIndex::parse(valid.into_bytes()).is_ok());
        let deep = format!(
            "{}{}",
            "<r>".repeat(MAX_DEPTH + 1),
            "</r>".repeat(MAX_DEPTH + 1)
        );
        assert!(matches!(
            TokenIndex::parse(deep.into_bytes()),
            Err(Error::Limit)
        ));
        assert!(matches!(
            TokenIndex::parse(vec![b' '; MAX_XML_BYTES + 1]),
            Err(Error::Limit)
        ));
    }

    #[test]
    fn arbitrary_bytes_and_valid_prefixes_do_not_panic() {
        let mut seed = 0x1234_5678u32;
        for len in 0..512 {
            let mut bytes = Vec::with_capacity(len);
            for _ in 0..len {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                bytes.push(seed as u8);
            }
            let _ = TokenIndex::parse(bytes);
        }
    }
}
