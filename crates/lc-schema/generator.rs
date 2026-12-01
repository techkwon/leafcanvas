use std::{collections::BTreeSet, fs, path::Path};
fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.as_bytes()[0].is_ascii_lowercase()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}
fn text<'a>(table: &'a toml::Table, key: &str) -> Result<&'a str, String> {
    table
        .get(key)
        .and_then(toml::Value::as_str)
        .ok_or_else(|| format!("필드 표 문자열 누락: {key}"))
}
pub fn generate(root: &Path) -> Result<String, String> {
    let mut output = String::new();
    let mut names = BTreeSet::new();
    let mut types = BTreeSet::new();
    for file in [
        "package", "document", "drawable", "shape", "image", "text", "table",
    ] {
        let path = root.join(format!("spec/fields/{file}.toml"));
        println!("cargo:rerun-if-changed={}", path.display());
        let table: toml::Table = fs::read_to_string(&path)
            .map_err(|_| "필드 표 읽기 실패")?
            .parse()
            .map_err(|_| "필드 표 TOML 오류")?;
        if let Some(constants) = table.get("constant") {
            output.push_str(&format!("pub mod {file}_constants {{\n"));
            let mut seen = BTreeSet::new();
            for constant in constants.as_array().ok_or("상수 목록 오류")? {
                let c = constant.as_table().ok_or("상수 오류")?;
                let name = text(c, "name")?;
                if !identifier(name) || !seen.insert(name) {
                    return Err("상수 이름 중복 또는 오류".into());
                }
                let value = c
                    .get("value")
                    .and_then(toml::Value::as_integer)
                    .filter(|n| *n >= 0)
                    .ok_or("상수 값 오류")?;
                text(c, "doc")?;
                let evidence = c
                    .get("evidence")
                    .and_then(toml::Value::as_array)
                    .filter(|e| !e.is_empty())
                    .ok_or("상수 근거 누락")?;
                for id in evidence {
                    let id = id.as_str().ok_or("근거 ID 오류")?;
                    if id.len() != 6
                        || !id.starts_with("E-")
                        || !id.as_bytes()[2..].iter().all(u8::is_ascii_digit)
                    {
                        return Err("근거 ID 오류".into());
                    }
                    let path = root.join(format!("docs/format/evidence/{id}.md"));
                    println!("cargo:rerun-if-changed={}", path.display());
                    if fs::read_to_string(path)
                        .map_err(|_| "근거 파일 누락")?
                        .trim()
                        .is_empty()
                    {
                        return Err("빈 근거 파일".into());
                    }
                }
                output.push_str(&format!(
                    "pub const {}: u64 = {value};\n",
                    name.to_uppercase()
                ));
            }
            output.push_str("}\n");
        }
        let messages = table
            .get("message")
            .and_then(toml::Value::as_array)
            .ok_or("메시지 누락")?;
        for message in messages {
            let m = message.as_table().ok_or("메시지 오류")?;
            let name = text(m, "name")?;
            if !identifier(name) || !names.insert(name.to_owned()) {
                return Err("메시지 이름 오류 또는 중복".into());
            }
            text(m, "doc")?;
            output.push_str(&format!("pub mod {name} {{\n"));
            if let Some(tid) = m.get("type_id") {
                let tid = tid.as_integer().filter(|n| *n > 0).ok_or("형식 ID 오류")?;
                if !types.insert(tid) {
                    return Err("형식 ID 중복".into());
                }
                output.push_str(&format!("pub const TYPE_ID: u64 = {tid};\n"));
            }
            let mut numbers = BTreeSet::new();
            let mut field_names = BTreeSet::new();
            if let Some(fields) = m.get("field") {
                for field in fields.as_array().ok_or("필드 배열 오류")? {
                    let f = field.as_table().ok_or("필드 오류")?;
                    let number = f
                        .get("number")
                        .and_then(toml::Value::as_integer)
                        .filter(|n| (1..=0x1fff_ffff).contains(n))
                        .ok_or("필드 번호 오류")?;
                    let fname = text(f, "name")?;
                    if !identifier(fname) || !numbers.insert(number) || !field_names.insert(fname) {
                        return Err("필드 중복 또는 이름 오류".into());
                    }
                    let wire = match text(f, "wire")? {
                        "varint" => 0,
                        "fixed64" => 1,
                        "len" => 2,
                        "fixed32" => 5,
                        _ => return Err("와이어 오류".into()),
                    };
                    let kind = text(f, "kind")?;
                    let valid = match kind {
                        "bool" | "u32" | "i64" => wire == 0,
                        "f32" | "bits32" => wire == 5,
                        "f64" => wire == 1,
                        "string" | "bytes" | "ref" => wire == 2,
                        _ => kind.strip_prefix("message:").is_some_and(identifier) && wire == 2,
                    };
                    if !valid {
                        return Err("필드 해석과 와이어 불일치".into());
                    }
                    text(f, "doc")?;
                    let repeated = f
                        .get("repeated")
                        .and_then(toml::Value::as_bool)
                        .ok_or("반복 여부 누락")?;
                    let evidence = f
                        .get("evidence")
                        .and_then(toml::Value::as_array)
                        .filter(|e| !e.is_empty())
                        .ok_or("필드 근거 누락")?;
                    for e in evidence {
                        let id = e.as_str().ok_or("근거 ID 오류")?;
                        if id.len() != 6
                            || !id.starts_with("E-")
                            || !id.as_bytes()[2..].iter().all(u8::is_ascii_digit)
                        {
                            return Err("근거 ID 오류".into());
                        }
                        let ep = root.join(format!("docs/format/evidence/{id}.md"));
                        println!("cargo:rerun-if-changed={}", ep.display());
                        if fs::read_to_string(ep)
                            .map_err(|_| "근거 파일 누락")?
                            .trim()
                            .is_empty()
                        {
                            return Err("빈 근거 파일".into());
                        }
                    }
                    output.push_str(&format!("pub const {}: crate::FieldSpec = crate::FieldSpec {{number:{number},wire:{wire},repeated:{repeated}}};\n",fname.to_uppercase()));
                    output.push_str(&format!("pub fn {fname}<'a>(m: &'a lc_wire::Message<'_>) -> lc_wire::Result<Vec<lc_wire::Value<'a>>> {{ {}.values(m) }}\n",fname.to_uppercase()));
                }
            }
            output.push_str("}\n");
        }
    }
    output.push_str(&fonts(root)?);
    Ok(output)
}

fn fonts(root: &Path) -> Result<String, String> {
    let path = root.join("spec/fonts.toml");
    println!("cargo:rerun-if-changed={}", path.display());
    let table: toml::Table = fs::read_to_string(path)
        .map_err(|_| "글꼴 표 읽기 실패")?
        .parse()
        .map_err(|_| "글꼴 표 오류")?;
    fn stack(value: Option<&toml::Value>) -> Result<String, String> {
        value
            .and_then(toml::Value::as_array)
            .filter(|a| !a.is_empty())
            .ok_or("글꼴 스택 누락")?
            .iter()
            .map(|v| {
                let name = v.as_str().ok_or("글꼴 이름 오류")?;
                if name.is_empty()
                    || !name
                        .chars()
                        .all(|c| c.is_alphanumeric() || " -_".contains(c))
                {
                    return Err("글꼴 이름 오류".into());
                }
                Ok(if ["sans-serif", "serif", "monospace"].contains(&name) {
                    name.to_owned()
                } else {
                    format!("\"{name}\"")
                })
            })
            .collect::<Result<Vec<_>, String>>()
            .map(|v| v.join(", "))
    }
    let default = stack(table.get("default"))?;
    let mut output = format!(
        "pub mod fonts {{ pub const DEFAULT: &str = {default:?}; pub fn fallback(name: Option<&str>) -> &'static str {{ match name {{\n"
    );
    let mut names = BTreeSet::new();
    for entry in table
        .get("font")
        .and_then(toml::Value::as_array)
        .ok_or("글꼴 목록 누락")?
    {
        let entry = entry.as_table().ok_or("글꼴 항목 오류")?;
        let name = text(entry, "name")?;
        if !names.insert(name) {
            return Err("글꼴 이름 중복".into());
        }
        let css = stack(entry.get("stack"))?;
        output.push_str(&format!("Some({name:?}) => {css:?},\n"));
    }
    output.push_str("_ => DEFAULT, } } }\n");
    Ok(output)
}
