#![allow(clippy::unwrap_used)]
use crate::wrapped::{Form, Owned, entries, items, junk, wrap, zip};
use lc_container::{ByteSource, Error, Format, MAX_UNWRAPPED, Opened, Package};
use std::collections::BTreeMap;
use std::path::Path;

const FORMS: [Form; 3] = [Form::File, Form::Bundle, Form::Folder];

fn open(bytes: Vec<u8>) -> lc_container::Result<Opened> {
    Opened::new(Box::new(bytes), true)
}
fn all(source: &dyn ByteSource) -> Vec<u8> {
    let mut bytes = vec![0; source.len().unwrap() as usize];
    source.read_at(0, &mut bytes).unwrap();
    bytes
}
/// Entry name -> uncompressed content.
fn contents(document: &[u8]) -> BTreeMap<String, Vec<u8>> {
    entries(document)
        .unwrap()
        .into_iter()
        .map(|entry| {
            let bytes = if entry.method == 8 {
                miniz_oxide::inflate::decompress_to_vec(&entry.bytes).unwrap()
            } else {
                entry.bytes
            };
            (entry.name, bytes)
        })
        .collect()
}
fn documents() -> Vec<(&'static str, Vec<u8>, Format)> {
    vec![
        ("글.numbers", crate::text::build().unwrap(), Format::Iwa),
        ("그림.numbers", crate::media::build().unwrap(), Format::Iwa),
        (
            "구형.numbers",
            crate::legacy::build().unwrap(),
            Format::LegacyXml,
        ),
        (
            "발표.key",
            crate::other_kinds::build().unwrap(),
            Format::Iwa,
        ),
    ]
}

#[test]
fn every_wrapped_form_rebuilds_the_same_document_and_ignores_junk() {
    for (name, document, format) in documents() {
        for form in FORMS {
            if form == Form::Bundle && format != Format::Iwa {
                continue;
            }
            for deflate in [false, true] {
                let wrapper = wrap(&document, form, name, deflate).unwrap();
                assert_eq!(
                    Package::open(&wrapper).unwrap().format(),
                    Format::Unknown,
                    "{name} {form:?}"
                );
                let opened = open(wrapper).unwrap();
                assert!(opened.wrapped());
                assert_eq!(opened.package.format(), format, "{name} {form:?}");
                let rebuilt = all(opened.source.as_ref());
                if form == Form::File {
                    assert_eq!(rebuilt, document);
                }
                assert_eq!(contents(&rebuilt), contents(&document), "{name} {form:?}");
                // The rebuilt package is plain: stored entries without flags.
                if form != Form::File {
                    assert!(
                        opened
                            .package
                            .entries
                            .iter()
                            .all(|e| e.method == 0 && e.flags == 0)
                    );
                }
                let extension = name.rsplit('.').next().unwrap();
                for (picked, expected) in [
                    ("받은 파일.zip", format!("받은 파일.{extension}")),
                    ("받은 파일.numbers", format!("받은 파일.{extension}")),
                    ("받은 파일", format!("받은 파일.{extension}")),
                    ("a.b", format!("a.b.{extension}")),
                ] {
                    assert_eq!(
                        opened.document_path(Path::new(picked)),
                        Path::new(&expected)
                    );
                }
            }
        }
    }
}

#[test]
fn stored_block_streams_data_descriptors_and_decomposed_names_are_read() {
    let document = crate::text::build().unwrap();
    let wrapper = zip(&[Owned::stored_blocks("doc.numbers", &document)]).unwrap();
    assert_eq!(all(open(wrapper).unwrap().source.as_ref()), document);
    let empty = zip(&[
        Owned::stored_blocks("d.numbers/Index/Document.iwa", b""),
        Owned::stored_blocks("d.numbers/Data/empty.bin", b""),
    ])
    .unwrap();
    let opened = open(empty).unwrap();
    assert_eq!(opened.package.entries.len(), 2);

    // Decomposed Hangul in the folder name, as one desktop archiver writes it.
    let folder = "\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af}.numbers";
    let wrapper = wrap(&document, Form::Folder, folder, true).unwrap();
    let opened = open(wrapper).unwrap();
    assert_eq!(contents(&all(opened.source.as_ref())), contents(&document));
    assert_eq!(
        opened.document_path(Path::new("x.zip")),
        Path::new("x.numbers")
    );

    // Sizes that live only in the central directory (streamed archives).
    let mut wrapper = wrap(&document, Form::File, "doc.numbers", true).unwrap();
    let directory = wrapper.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    wrapper[6] |= 8;
    wrapper[14..26].fill(0);
    wrapper[directory + 8] |= 8;
    assert_eq!(all(open(wrapper).unwrap().source.as_ref()), document);
}

#[test]
fn a_wrapper_inside_a_wrapper_is_followed_once_more_only() {
    let document = crate::text::build().unwrap();
    let inner = wrap(&document, Form::Folder, "안.numbers", true).unwrap();
    let outer = zip(&[Owned::new("밖.numbers", &inner, true)]).unwrap();
    let opened = open(outer.clone()).unwrap();
    assert_eq!(opened.package.format(), Format::Iwa);
    assert_eq!(contents(&all(opened.source.as_ref())), contents(&document));
    let deeper = zip(&[Owned::new("더 밖.numbers", &outer, false)]).unwrap();
    let opened = open(deeper).unwrap();
    assert!(opened.wrapped());
    assert_eq!(opened.package.format(), Format::Unknown);
}

#[test]
fn unrelated_archives_and_root_level_nested_indexes_keep_their_diagnosis() {
    let document = crate::text::build().unwrap();
    let plain = zip(&[
        Owned::new("읽어 주세요.txt", b"hello", true),
        Owned::new("folder/picture.png", b"\x89PNG", false),
    ])
    .unwrap();
    let opened = open(plain).unwrap();
    assert!(!opened.wrapped());
    assert_eq!(opened.package.format(), Format::Unknown);

    let not_a_package = zip(&[Owned::new("secret.key", b"not a zip at all", true)]).unwrap();
    let opened = open(not_a_package).unwrap();
    assert!(!opened.wrapped());
    assert_eq!(opened.package.format(), Format::Unknown);

    let mut root = items(&document, Form::Bundle, "x.numbers", false).unwrap();
    root.remove(0);
    for item in &mut root {
        item.name = item.name["x.numbers/".len()..].to_owned();
    }
    let opened = open(zip(&root).unwrap()).unwrap();
    assert!(!opened.wrapped());
    assert_eq!(opened.package.format(), Format::LegacyBundle);

    let opened = open(document.clone()).unwrap();
    assert!(!opened.wrapped());
    assert_eq!(all(opened.source.as_ref()), document);
    assert_eq!(
        opened.document_path(Path::new("그대로.zip")),
        Path::new("그대로.zip")
    );
}

#[test]
fn several_documents_in_one_archive_are_refused() {
    let document = crate::text::build().unwrap();
    for (first, second) in [
        (Form::File, Form::File),
        (Form::File, Form::Folder),
        (Form::Folder, Form::Bundle),
        (Form::Folder, Form::Folder),
    ] {
        let mut all = items(&document, first, "하나.numbers", true).unwrap();
        all.extend(items(&document, second, "둘.numbers", true).unwrap());
        all.extend(junk(""));
        assert!(
            matches!(
                open(zip(&all).unwrap()),
                Err(Error::Unsupported(reason)) if reason.contains("여러 개")
            ),
            "{first:?} {second:?}"
        );
    }
}

#[test]
fn damaged_wrappers_fail_without_panicking() {
    let document = crate::media::build().unwrap();
    for form in FORMS {
        for deflate in [false, true] {
            let wrapper = wrap(&document, form, "doc.numbers", deflate).unwrap();
            let directory = wrapper.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
            // Any damaged content byte is caught by a size, stream or CRC check.
            for position in (0..directory).step_by(directory / 97 + 1) {
                let mut damaged = wrapper.clone();
                damaged[position] ^= 0x55;
                if let Ok(opened) = open(damaged)
                    && opened.wrapped()
                {
                    assert_eq!(
                        contents(&all(opened.source.as_ref())),
                        contents(&document),
                        "{form:?} {deflate} {position}"
                    );
                }
            }
            for cut in [1, 7, 22, 23, wrapper.len() / 2] {
                assert!(open(wrapper[..wrapper.len() - cut].to_vec()).is_err());
            }
        }
    }
    // A wrong CRC with intact data, stored and deflated.
    for deflate in [false, true] {
        let mut item = Owned::new("doc.numbers", &document, deflate);
        item.crc ^= 1;
        assert!(matches!(
            open(zip(&[item]).unwrap()),
            Err(Error::Corrupt(_))
        ));
        let mut all = items(&document, Form::Folder, "doc.numbers", deflate).unwrap();
        all.last_mut().unwrap().crc ^= 1;
        assert!(matches!(open(zip(&all).unwrap()), Err(Error::Corrupt(_))));
    }
    // The inner document or its nested index is cut short.
    for cut in [1, 30, document.len() / 2] {
        let short = &document[..document.len() - cut];
        for deflate in [false, true] {
            let wrapper = zip(&[Owned::new("doc.numbers", short, deflate)]).unwrap();
            assert!(open(wrapper).is_err());
        }
    }
    let mut bundle = items(&document, Form::Bundle, "doc.numbers", false).unwrap();
    let index = bundle
        .iter()
        .position(|item| item.name.ends_with("/Index.zip"))
        .unwrap();
    let short = bundle[index].bytes[..bundle[index].bytes.len() - 9].to_vec();
    bundle[index] = Owned::new(bundle[index].name.clone(), &short, true);
    assert!(open(zip(&bundle).unwrap()).is_err());
    // A nested index that holds no document.
    bundle[index] = Owned::new(
        bundle[index].name.clone(),
        &zip(&[Owned::new("Index/Other.iwa", b"", false)]).unwrap(),
        false,
    );
    assert!(matches!(
        open(zip(&bundle).unwrap()),
        Err(Error::Unsupported(_))
    ));
}

#[test]
fn declared_sizes_are_checked_before_anything_is_allocated() {
    let document = crate::text::build().unwrap();
    assert!(MAX_UNWRAPPED < u32::MAX as u64);
    for form in [Form::File, Form::Folder] {
        let mut all = items(&document, form, "doc.numbers", true).unwrap();
        all.last_mut().unwrap().size = u32::MAX - 1;
        assert!(matches!(open(zip(&all).unwrap()), Err(Error::Limit)));
        // Many entries that each fit, but not together.
        let mut all = items(&document, form, "doc.numbers", true).unwrap();
        if form == Form::Folder {
            for n in 0..3 {
                let mut bomb = Owned::new(format!("doc.numbers/Data/{n}.bin"), b"x", true);
                bomb.size = (MAX_UNWRAPPED / 2) as u32;
                all.push(bomb);
            }
            assert!(matches!(open(zip(&all).unwrap()), Err(Error::Limit)));
        }
    }
    // A stream longer or shorter than its declared size.
    for declared in [document.len() as u32 - 1, document.len() as u32 + 1] {
        let mut item = Owned::new("doc.numbers", &document, true);
        item.size = declared;
        assert!(matches!(
            open(zip(&[item]).unwrap()),
            Err(Error::Corrupt(_))
        ));
    }
    // Bytes after the end of the compressed stream.
    let mut item = Owned::new("doc.numbers", &document, true);
    item.bytes.extend(b"tail");
    assert!(matches!(
        open(zip(&[item]).unwrap()),
        Err(Error::Corrupt(_))
    ));
}
