use lc_model::{Document, DrawableKind as K, layout::VerifiedLayout};
use serde_json::json;
use std::io::Write;
/// Stream large unsupported lists instead of building a second document-sized tree.
pub fn print_json(
    package: &lc_container::Package,
    media: &std::collections::BTreeMap<&str, usize>,
    document: Option<&Document>,
    legacy: Option<&(lc_legacy::read::DocumentKind, lc_legacy::read::Counts)>,
    wrapped: bool,
) -> std::io::Result<()> {
    let stdout = std::io::stdout();
    let mut output = std::io::BufWriter::new(stdout.lock());
    let mut header = json!({"형식":package.format().label(), "항목수":package.entries.len(), "IWA수":package.iwa_count(), "미디어":media});
    if wrapped {
        header["감싼 형태"] = json!("zip 안의 문서");
    }
    if let Some((kind, counts)) = legacy {
        header["문서종류"] = json!(format!("{kind:?}"));
        header["구형개수"] = json!({"시트":counts.sheets,"표":counts.tables,"도형":counts.shapes,"베지어":counts.beziers,"글저장소":counts.text_storages,"그룹":counts.groups,"이미지":counts.images,"포스트잇":counts.sticky_notes});
    }
    if let Some(document) = document {
        header["문서종류"] = json!(format!("{:?}", document.kind));
        header["추정 보기"] = json!(document.estimated_view);
        match &document.verified_layout {
            Some(VerifiedLayout::WordBody(_)) => header["본문 연결 확인"] = json!(true),
            Some(VerifiedLayout::Presentation(deck)) => {
                header["확인된 주 슬라이드 참조 수"] = json!(deck.slides.len());
            }
            None => {}
        }
        header["미리보기"] = json!(
            document
                .preview
                .as_ref()
                .map(|p| json!({"항목번호":p.entry,"종류":p.kind.label(),"크기":p.size}))
        );
    }
    let mut header = header.to_string();
    header.pop();
    output.write_all(header.as_bytes())?;
    if let Some(d) = document {
        output.write_all(",\"문서\":".as_bytes())?;
        let mut model = json!({"객체ID":d.id,"시트수":d.sheets.len(),"표수":d.count(K::Table),"그룹수":d.count(K::Group),"이미지수":d.count(K::Image),
            "도형수":d.count(K::Shape),"동영상·소리수":d.count(K::Media),"차트수":d.count(K::Chart),
            "시트":d.sheets.iter().map(|s|json!({"객체ID":s.id,"그리기목록":s.drawables})).collect::<Vec<_>>(),
            "미해석형식ID":d.unknown_type_ids.iter().map(|(id,n)|json!({"형식ID":id,"개수":n})).collect::<Vec<_>>()}).to_string();
        model.pop();
        output.write_all(model.as_bytes())?;
        output.write_all(",\"미지원\":[".as_bytes())?;
        for (index, u) in d.unsupported.iter().enumerate() {
            if index != 0 {
                output.write_all(b",")?;
            }
            write_unsupported(&mut output, u, unsupported_kind(d, u))?;
        }
        output.write_all(b"]}")?;
    }
    output.write_all(b"}\n")?;
    output.flush()
}

fn write_unsupported(
    output: &mut impl Write,
    item: &lc_model::Unsupported,
    kind: &str,
) -> std::io::Result<()> {
    // Match the key order of the previous JSON map without allocating its keys or values.
    write!(output, "{{\"객체ID\":{},\"경계\":", item.object_id)?;
    serde_json::to_writer(&mut *output, &item.bbox)?;
    output.write_all(",\"시트\":".as_bytes())?;
    serde_json::to_writer(&mut *output, &item.sheet)?;
    output.write_all(",\"이유\":".as_bytes())?;
    serde_json::to_writer(&mut *output, item.reason)?;
    output.write_all(",\"종류\":".as_bytes())?;
    serde_json::to_writer(&mut *output, kind)?;
    output.write_all(b"}")
}

pub fn unsupported_kind(d: &Document, u: &lc_model::Unsupported) -> &'static str {
    d.images
        .get(&u.object_id)
        .and_then(|i| i.source.as_ref())
        .map(|s| s.kind.label())
        .unwrap_or(u.kind.label())
}
pub fn reason_label(reason: &str) -> &'static str {
    match reason {
        "decoder-needed" => "이미지 디코더 필요",
        "render-in-ui" => "앱에서 표시",
        "playable-in-ui" => "앱에서 재생",
        "not-in-v1" => "이번 버전에서 미지원",
        "unknown-type" => "알 수 없는 종류",
        "unknown-z-order" => "쌓임 순서 미해석",
        "unsupported-shape" => "도형 표현 미지원",
        "media-parse-error" => "미디어 해석 오류",
        "unsupported-text" => "글 표현 미지원",
        "unsupported-table" => "표 표현 미지원",
        "unsupported-cell" => "셀 표현 미지원",
        "parse-error" => "해석 오류",
        _ => "해석하지 않은 요소",
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn streamed_unsupported_rows_keep_the_json_map_bytes() {
        for (sheet, bbox) in [
            (None, None),
            (Some(u64::MAX), Some([-0.0, -12.25, 1.0, 2.375])),
            (Some(0), Some([f64::INFINITY, f64::NAN, 0.0, 1.0])),
        ] {
            let item = lc_model::Unsupported {
                object_id: u64::MAX,
                sheet,
                kind: K::Unknown,
                reason: "합성 \"문구\"\n사유",
                bbox,
            };
            let kind = "합성\\종류";
            let expected = json!({"객체ID":item.object_id,"시트":item.sheet,"종류":kind,"이유":item.reason,"경계":item.bbox});
            let mut actual = Vec::new();
            write_unsupported(&mut actual, &item, kind).unwrap();
            assert_eq!(actual, expected.to_string().as_bytes());
        }
    }
}
