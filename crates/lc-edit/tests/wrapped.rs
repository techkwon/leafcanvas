#![allow(clippy::unwrap_used)]
//! A document delivered inside an ordinary ZIP is edited as its rebuilt
//! single-file package and saved as a plain document.
use lc_container::{ByteSource, Format, Opened, Package};
use lc_edit::EditOp;
use lc_fixtures::wrapped::{Form, wrap};
use lc_model::Document;

fn load(source: &dyn ByteSource, package: &Package) -> Document {
    match package.format() {
        Format::LegacyXml => lc_legacy::read::load(source, package).unwrap(),
        _ => lc_model::document::load(source, package).unwrap().unwrap(),
    }
}
fn counts(document: &Document) -> (usize, usize, usize, usize, usize) {
    (
        document.sheets.len(),
        document.drawables.len(),
        document.texts.len(),
        document.tables.len(),
        document.images.len(),
    )
}

#[test]
fn wrapped_documents_open_edit_and_save_as_plain_documents() {
    let documents = [
        ("글.numbers", lc_fixtures::text::build().unwrap()),
        ("표.numbers", lc_fixtures::table::build().unwrap()),
        ("그림.numbers", lc_fixtures::media::build().unwrap()),
        ("구형.numbers", lc_fixtures::legacy::build().unwrap()),
    ];
    let mut cases = 0;
    for (name, plain) in documents {
        let plain_package = Package::open(&plain).unwrap();
        let expected = load(&plain, &plain_package);
        for form in [Form::File, Form::Bundle, Form::Folder] {
            if form == Form::Bundle && plain_package.format() != Format::Iwa {
                continue;
            }
            for deflate in [false, true] {
                let wrapper = wrap(&plain, form, name, deflate).unwrap();
                let opened = Opened::new(Box::new(wrapper.clone()), false).unwrap();
                assert!(opened.wrapped());
                let (source, package) = (opened.source, opened.package);
                let document = load(&source, &package);
                assert_eq!(counts(&document), counts(&expected), "{name} {form:?}");
                assert_eq!(
                    document
                        .sheets
                        .iter()
                        .map(|s| s.drawables.len())
                        .collect::<Vec<_>>(),
                    expected
                        .sheets
                        .iter()
                        .map(|s| s.drawables.len())
                        .collect::<Vec<_>>()
                );
                let Some(&id) = document
                    .sheets
                    .iter()
                    .flat_map(|s| &s.drawables)
                    .find(|id| {
                        document
                            .text_owners
                            .get(id)
                            .and_then(|storage| document.texts.get(storage))
                            .is_some_and(|text| !text.text.is_empty())
                    })
                else {
                    continue;
                };
                let ops = [
                    EditOp::SetText {
                        id,
                        text: "감싼 문서 편집 😀".into(),
                        collapse_runs: true,
                    },
                    EditOp::Move {
                        id,
                        dx: 12.,
                        dy: -8.,
                    },
                ];
                let Ok(plan) = lc_edit::plan(&source, &package, &ops) else {
                    // The same refusal as for the plain document is fine.
                    assert!(lc_edit::plan(&plain, &plain_package, &ops).is_err());
                    continue;
                };
                let mut saved = Vec::new();
                plan.save.write(&source, &mut saved).unwrap();
                // The save is an ordinary document, not another wrapper.
                let reopened = Opened::new(Box::new(saved.clone()), false).unwrap();
                assert!(!reopened.wrapped());
                assert_eq!(reopened.package.format(), plain_package.format());
                let report = lc_edit::verify::verify(
                    &source,
                    &package,
                    &saved,
                    &reopened.package,
                    Some(&ops),
                )
                .unwrap();
                assert!(report.passed(), "{name} {form:?} {deflate}: {report:?}");
                let after = load(&saved, &reopened.package);
                assert_eq!(counts(&after), counts(&expected));
                assert!(after.texts.values().any(|t| t.text == "감싼 문서 편집 😀"));
                // Planning never touched the wrapper bytes it was given.
                assert_eq!(
                    wrapper,
                    wrap(&plain, form, name, deflate).unwrap(),
                    "wrapper is immutable"
                );
                cases += 1;
            }
        }
    }
    // Every form of the current and the legacy text document was edited.
    assert_eq!(cases, 10, "edited {cases} wrapped documents");
}
