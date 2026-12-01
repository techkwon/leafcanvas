use std::{collections::BTreeSet, fs, path::Path};
pub fn generate(root: &Path) -> Result<String, String> {
    let mut output = String::new();
    let mut names = BTreeSet::new();
    let directory = root.join("spec/legacy");
    println!("cargo:rerun-if-changed={}", directory.display());
    let mut paths = fs::read_dir(directory)
        .map_err(|_| "구형 표 폴더 누락")?
        .map(|p| p.map(|p| p.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "구형 표 목록 오류")?;
    paths.sort();
    for path in paths
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
    {
        let table: toml::Table = fs::read_to_string(&path)
            .map_err(|_| "구형 표 읽기 오류")?
            .parse()
            .map_err(|_| "구형 표 TOML 오류")?;
        for category in ["tag", "attribute", "enum_attribute"] {
            let Some(entries) = table.get(category) else {
                continue;
            };
            for entry in entries.as_array().ok_or("구형 표 배열 오류")? {
                let entry = entry.as_table().ok_or("구형 표 항목 오류")?;
                let name = entry
                    .get("name")
                    .and_then(toml::Value::as_str)
                    .ok_or("구형 표 이름 누락")?;
                let xml = entry
                    .get("xml")
                    .and_then(toml::Value::as_str)
                    .ok_or("XML 이름 누락")?;
                if name.is_empty()
                    || !name
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
                    || !names.insert(name.to_owned())
                {
                    return Err("구형 표 이름 오류 또는 중복".into());
                }
                if category == "enum_attribute"
                    && ["string", "name", "title", "path", "url", "href", "author"]
                        .iter()
                        .any(|s| xml.to_ascii_lowercase().contains(s))
                {
                    return Err("열거 허용 금지 속성".into());
                }
                let ids = entry
                    .get("evidence")
                    .and_then(toml::Value::as_array)
                    .filter(|e| !e.is_empty())
                    .ok_or("구형 표 근거 누락")?;
                for id in ids {
                    let id = id.as_str().ok_or("근거 ID 오류")?;
                    if id.len() != 6
                        || !id.starts_with("E-")
                        || !id.as_bytes()[2..].iter().all(u8::is_ascii_digit)
                    {
                        return Err("근거 ID 오류".into());
                    }
                    let evidence = root.join(format!("docs/format/evidence/{id}.md"));
                    println!("cargo:rerun-if-changed={}", evidence.display());
                    if fs::read_to_string(evidence)
                        .map_err(|_| "근거 파일 누락")?
                        .trim()
                        .is_empty()
                    {
                        return Err("빈 근거 파일".into());
                    }
                }
                if category != "enum_attribute" {
                    output.push_str(&format!(
                        "pub const {}: &str = {:?};\n",
                        name.to_uppercase(),
                        xml
                    ));
                }
            }
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct Tree(std::path::PathBuf);
    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn tree(table: &str, evidence: Option<&str>) -> Tree {
        let path = std::env::temp_dir().join(format!(
            "lc-legacy-tags-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(path.join("spec/legacy")).unwrap();
        fs::create_dir_all(path.join("docs/format/evidence")).unwrap();
        fs::write(path.join("spec/legacy/test.toml"), table).unwrap();
        if let Some(evidence) = evidence {
            fs::write(path.join("docs/format/evidence/E-1234.md"), evidence).unwrap();
        }
        Tree(path)
    }
    #[test]
    fn evidence_is_mandatory_and_must_resolve_to_nonempty_file() {
        for table in [
            "[[tag]]\nname='root'\nxml='x:root'",
            "[[tag]]\nname='root'\nxml='x:root'\nevidence=[]",
        ] {
            assert!(generate(&tree(table, Some("original evidence")).0).is_err());
        }
        let table = "[[tag]]\nname='root'\nxml='x:root'\nevidence=['E-1234']";
        assert!(generate(&tree(table, None).0).is_err());
        assert!(generate(&tree(table, Some("  \n")).0).is_err());
        assert!(
            generate(&tree(table, Some("original evidence")).0)
                .unwrap()
                .contains("pub const ROOT: &str = \"x:root\"")
        );
    }
    #[test]
    fn private_enum_attribute_names_are_always_rejected() {
        for name in ["string", "Name", "TITLE", "path", "url", "href", "author"] {
            let table =
                format!("[[enum_attribute]]\nname='allowed'\nxml='sf:{name}'\nevidence=['E-1234']");
            assert!(generate(&tree(&table, Some("original evidence")).0).is_err());
        }
    }
}
