// All rights reserved. Independent HTML hooks; upstream tests retained below.
//! HTML injection for Tauri, using html5ever and our minimal DOM adapter.
use crate::{
    assets::{SCRIPT_NONCE_TOKEN, STYLE_NONCE_TOKEN},
    config::DisabledCspModificationKind,
};
#[path = "html_dom.rs"]
mod dom;
pub use dom::Document;
/// Serializes the document with HTML5 escaping and raw-text rules.
pub fn serialize_doc(document: &Document) -> Vec<u8> {
    document.serialize()
}
/// Parses using the HTML5 tree construction algorithm.
pub fn parse_doc(html: String) -> Document {
    Document::parse(html)
}
/// Injects nonce placeholders, preserving explicit nonce attributes.
pub fn inject_nonce_token(document: &Document, disabled: &DisabledCspModificationKind) {
    if disabled.can_modify("script-src") {
        for node in document.elements("script") {
            if node.attr("src").is_some_and(|src| src.starts_with("http"))
                && node.attr("nonce").is_none()
            {
                node.set_attr("nonce", SCRIPT_NONCE_TOKEN);
            }
        }
    }
    if disabled.can_modify("style-src") {
        for node in document.elements("style") {
            if node.attr("nonce").is_none() {
                node.set_attr("nonce", STYLE_NONCE_TOKEN);
            }
        }
    }
}
/// Appends an escaped CSP meta element in the document head.
pub fn inject_csp(document: &Document, csp: &str) {
    let meta = dom::Node::element("meta");
    meta.set_attr("http-equiv", "Content-Security-Policy");
    meta.set_attr("content", csp);
    document.head().append(meta);
}
/// Prepends a raw-text script before the head's existing children.
pub fn append_script_to_head(document: &Document, script: &str) {
    let node = dom::Node::element("script");
    node.set_text(script);
    document.head().prepend(node);
}
/// Injects the isolation bootstrap with its script nonce.
#[cfg(feature = "isolation")]
pub fn inject_codegen_isolation_script(document: &Document) {
    use crate::pattern::isolation::IsolationJavascriptCodegen;
    use serialize_to_javascript::DefaultTemplate;
    let text = IsolationJavascriptCodegen {}
        .render_default(&Default::default())
        .expect("isolation template failed")
        .into_string();
    let node = dom::Node::element("script");
    node.set_attr("nonce", SCRIPT_NONCE_TOKEN);
    node.set_text(&text);
    document.head().prepend(node);
}
/// Inlines the trusted isolation application's local scripts.
#[cfg(feature = "isolation")]
pub fn inline_isolation(document: &Document, dir: &std::path::Path) {
    for node in document.elements("script") {
        if let Some(src) = node.attr("src") {
            let relative = src.strip_prefix('/').unwrap_or(&src);
            let text =
                std::fs::read_to_string(dir.join(relative)).expect("isolation script missing");
            node.set_text(&text);
            node.remove_attr("src");
        }
    }
}
/// Matches HTML input newline normalization before the caller computes CSP hashes.
pub fn normalize_script_for_csp(input: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(input.len());
    let mut previous_cr = false;
    for &byte in input {
        if byte != b'\n' || !previous_cr {
            bytes.push(if byte == b'\r' { b'\n' } else { byte });
        }
        previous_cr = byte == b'\r';
    }
    bytes
}

// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0 OR MIT
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        assets::{SCRIPT_NONCE_TOKEN, STYLE_NONCE_TOKEN},
        config,
    };

    #[test]
    fn csp() {
        let htmls = vec![
            "<html><head></head></html>".to_string(),
            "<html></html>".to_string(),
        ];

        for html in htmls {
            let document = parse_doc(html);
            let csp = "csp-string";
            inject_csp(&document, csp);

            assert_eq!(
                String::from_utf8(serialize_doc(&document)).unwrap(),
                format!(
                    r#"<html><head><meta http-equiv="Content-Security-Policy" content="{csp}"></head><body></body></html>"#
                )
            );
        }
    }

    #[test]
    fn normalize_script_for_csp_test() {
        let js = "// Copyright 2019-2024 Tauri Programme within The Commons Conservancy\r// SPDX-License-Identifier: Apache-2.0\n// SPDX-License-Identifier: MIT\r\n\r\nwindow.__TAURI_ISOLATION_HOOK__ = (payload, options) => {\r\n  return payload\r\n}\r\n";
        let expected = "// Copyright 2019-2024 Tauri Programme within The Commons Conservancy\n// SPDX-License-Identifier: Apache-2.0\n// SPDX-License-Identifier: MIT\n\nwindow.__TAURI_ISOLATION_HOOK__ = (payload, options) => {\n  return payload\n}\n";

        assert_eq!(normalize_script_for_csp(js.as_bytes()), expected.as_bytes())
    }

    #[test]
    fn parse_and_serialize_roundtrips() {
        let htmls = [
            "<html><head><title>Test</title></head><body><h1>Hello</h1></body></html>",
            "<!DOCTYPE html><html><head></head><body></body></html>",
        ];

        for html in htmls {
            let parsed = parse_doc(html.to_string());
            let serialized = serialize_doc(&parsed);
            let result = String::from_utf8(serialized).unwrap();

            assert_eq!(result, html);
        }
    }

    #[test]
    fn inject_nonce_to_scripts() {
        let html = r#"<html><head><script src="http://example.com/script.js"></script></head><body></body></html>"#;

        let document = parse_doc(html.to_string());
        inject_nonce_token(&document, &config::DisabledCspModificationKind::Flag(false));

        assert_eq!(
            String::from_utf8(serialize_doc(&document)).unwrap(),
            format!(
                r#"<html><head><script src="http://example.com/script.js" nonce="{SCRIPT_NONCE_TOKEN}"></script></head><body></body></html>"#
            )
        );
    }

    #[test]
    fn inject_nonce_to_styles() {
        let html = r#"<html><head><style>body { color: red; }</style></head><body></body></html>"#;

        let document = parse_doc(html.to_string());
        inject_nonce_token(&document, &config::DisabledCspModificationKind::Flag(false));

        assert_eq!(
            String::from_utf8(serialize_doc(&document)).unwrap(),
            format!(
                r#"<html><head><style nonce="{STYLE_NONCE_TOKEN}">body {{ color: red; }}</style></head><body></body></html>"#
            )
        );
    }

    #[test]
    fn append_script_to_head_test() {
        let html = r#"<html><head></head><body></body></html>"#;

        let document = parse_doc(html.to_string());
        append_script_to_head(&document, r#"console.log('Test')"#);

        assert_eq!(
            String::from_utf8(serialize_doc(&document)).unwrap(),
            r#"<html><head><script>console.log('Test')</script></head><body></body></html>"#
        );
    }

    #[test]
    fn inject_nonce_skips_existing() {
        let html = r#"<html><head><script src="http://example.com/script.js" nonce="existing"></script></head><body></body></html>"#;

        let document = parse_doc(html.to_string());
        inject_nonce_token(&document, &config::DisabledCspModificationKind::Flag(false));

        assert_eq!(String::from_utf8(serialize_doc(&document)).unwrap(), html);
    }

    #[test]
    fn inject_nonce_respects_disabled_modification() {
        let html = r#"<html><head><script src="http://example.com/script.js"></script></head><body></body></html>"#;

        let document = parse_doc(html.to_string());
        inject_nonce_token(&document, &config::DisabledCspModificationKind::Flag(true));

        assert_eq!(
            String::from_utf8(serialize_doc(&document)).unwrap(),
            r#"<html><head><script src="http://example.com/script.js"></script></head><body></body></html>"#
        );
    }

    #[test]
    #[cfg(feature = "isolation")]
    fn inline_isolation_replaces_src_with_content() {
        use std::io::Write;

        let temp_dir = tempfile::tempdir().unwrap();
        let mut file = tempfile::NamedTempFile::with_suffix_in(".js", &temp_dir).unwrap();
        file.write_all(b"console.log('test');").unwrap();
        let file_name = file.path().file_name().unwrap().to_str().unwrap();

        let html = format!(
            r#"<html><head><script src="/{file_name}"></script></head><body></body></html>"#
        );
        let document = parse_doc(html);
        inline_isolation(&document, temp_dir.path());

        assert_eq!(
            String::from_utf8(serialize_doc(&document)).unwrap(),
            r#"<html><head><script>console.log('test');</script></head><body></body></html>"#
        );
    }
}

#[cfg(test)]
mod leafcanvas_tests {
    use super::*;
    fn output(doc: &Document) -> String {
        String::from_utf8(serialize_doc(doc)).unwrap()
    }
    #[test]
    fn real_frontend_keeps_policy_and_module_script() {
        let source = include_str!("../../../../ui/index.html");
        let doc = parse_doc(source.into());
        inject_nonce_token(&doc, &DisabledCspModificationKind::Flag(false));
        let before = output(&doc);
        assert!(before.contains("default-src 'none'"));
        assert!(before.contains(r#"<script type="module" src="/src/main.tsx"></script>"#));
        assert!(doc.select("script:not(:empty)").is_empty());
        let policy = "default-src 'none'; script-src 'self'";
        inject_csp(&doc, policy);
        let meta = format!(r#"<meta http-equiv="Content-Security-Policy" content="{policy}">"#);
        assert_eq!(
            output(&doc),
            before.replace("</head>", &format!("{meta}</head>"))
        );
        let again = parse_doc(output(&doc));
        assert_eq!(output(&again), output(&doc));
    }
    #[test]
    fn hash_input_matches_browser_raw_text_and_newlines() {
        let doc = parse_doc("<!-- <script>fake</script> --><script>const s = '<&';\r\nrun();\rfinish();</script><script src='/local.js'></script><style>a>b{color:red}</style>".into());
        let scripts = doc.select("script:not(:empty)");
        assert_eq!(scripts.len(), 1);
        assert_eq!(scripts[0].text(), "const s = '<&';\nrun();\nfinish();");
        assert_eq!(
            normalize_script_for_csp(scripts[0].text().as_bytes()),
            scripts[0].text().as_bytes()
        );
        inject_nonce_token(&doc, &DisabledCspModificationKind::Flag(false));
        let round = parse_doc(output(&doc));
        assert_eq!(
            round.select("script:not(:empty)")[0].text(),
            scripts[0].text()
        );
        assert_eq!(
            round.elements("style")[0].attr("nonce").as_deref(),
            Some(STYLE_NONCE_TOKEN)
        );
    }
    #[test]
    fn remote_nonce_existing_nonce_and_directive_opt_out() {
        let input = r#"<script src="https://example.invalid/a.js"></script><script src="local.js"></script><style nonce="kept">x{}</style><style>y{}</style>"#;
        let doc = parse_doc(input.into());
        inject_nonce_token(
            &doc,
            &DisabledCspModificationKind::List(vec!["style-src".into()]),
        );
        let scripts = doc.elements("script");
        assert_eq!(
            scripts[0].attr("nonce").as_deref(),
            Some(SCRIPT_NONCE_TOKEN)
        );
        assert_eq!(scripts[1].attr("nonce"), None);
        assert_eq!(
            doc.elements("style")[0].attr("nonce").as_deref(),
            Some("kept")
        );
        assert_eq!(doc.elements("style")[1].attr("nonce"), None);
    }
    #[test]
    fn csp_attribute_cannot_create_markup() {
        let doc = parse_doc("<html><body>safe</body></html>".into());
        let policy = "default-src 'none'; report-uri \"/><script>bad()</script>&";
        inject_csp(&doc, policy);
        let reparsed = parse_doc(output(&doc));
        assert_eq!(reparsed.elements("script").len(), 0);
        assert_eq!(
            reparsed.elements("meta")[0].attr("content").as_deref(),
            Some(policy)
        );
    }
    #[test]
    fn template_scripts_remain_inert_and_malformed_html_recovers() {
        let doc = parse_doc("<template><script>inert()</script></template><table>outside<tr><td><b>cell</table><script>active()</script>".into());
        let scripts = doc.select("script:not(:empty)");
        assert_eq!(scripts.len(), 1);
        assert_eq!(scripts[0].text(), "active()");
        assert!(output(&doc).contains("<template><script>inert()</script></template>"));
        let reparsed = parse_doc(output(&doc));
        assert_eq!(reparsed.select("script:not(:empty)")[0].text(), "active()");
    }
}
