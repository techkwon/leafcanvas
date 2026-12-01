#![allow(clippy::unwrap_used)]
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

#[cfg(feature = "codecs")]
use std::io::Cursor;

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("lc-cli-codecs-{}-{stamp}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// Original 2x1 uncompressed grayscale TIFF, with two distinct authored pixels.
fn tiff() -> Vec<u8> {
    let mut bytes = b"II\x2a\0\x08\0\0\0".to_vec();
    bytes.extend(9u16.to_le_bytes());
    for (tag, ty, value) in [
        (256u16, 4u16, 2u32),
        (257, 4, 1),
        (258, 3, 8),
        (259, 3, 1),
        (262, 3, 1),
        (273, 4, 122),
        (277, 3, 1),
        (278, 4, 1),
        (279, 4, 2),
    ] {
        bytes.extend(tag.to_le_bytes());
        bytes.extend(ty.to_le_bytes());
        bytes.extend(1u32.to_le_bytes());
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend(0u32.to_le_bytes());
    assert_eq!(bytes.len(), 122);
    bytes.extend([40, 180]);
    bytes
}
fn modern() -> Vec<u8> {
    let streams =
        lc_container::iwa::encode_chunks(&lc_fixtures::media::streams().unwrap()).unwrap();
    let mut assets = lc_fixtures::media::assets();
    assets[0].1 = tiff(); // A .png name with TIFF magic, referenced twice and masked once.
    assets[4].1 = tiff();
    let mut items = vec![lc_fixtures::Item::stored("Index/Document.iwa", &streams)];
    items.extend(
        assets
            .iter()
            .map(|(name, bytes)| lc_fixtures::Item::stored(name, bytes)),
    );
    lc_fixtures::package(&items).unwrap()
}
fn legacy(image: &[u8]) -> Vec<u8> {
    let xml = br#"<ls:document xmlns:ls="urn:sheet" xmlns:sf="urn:draw" xmlns:sfa="urn:attr"><ls:workspace><sf:media><sf:geometry><sf:naturalSize sfa:w="20" sfa:h="10"/><sf:size sfa:w="20" sfa:h="10"/><sf:position sfa:x="0" sfa:y="0"/></sf:geometry><sf:content><sf:image-media><sf:filtered-image><sf:unfiltered><sf:size sfa:w="2" sfa:h="1"/><sf:data sf:path="Data/PRIVATE-ENTRY.jp2"/></sf:unfiltered></sf:filtered-image></sf:image-media></sf:content></sf:media><sf:shape><sf:geometry><sf:naturalSize sfa:w="1" sfa:h="1"/><sf:size sfa:w="1" sfa:h="1"/><sf:position sfa:x="0" sfa:y="0"/></sf:geometry><sf:text><sf:text-storage><sf:text-body><sf:p>PRIVATE-BODY</sf:p></sf:text-body></sf:text-storage></sf:text></sf:shape></ls:workspace></ls:document>"#;
    let bytes = lc_fixtures::legacy::package_xml_entries(
        xml,
        lc_fixtures::legacy::Encoding::Deflate,
        &[("Data/PRIVATE-ENTRY.jp2", image)],
    )
    .unwrap();
    // An authored raw-deflate stored block also exercises compressed media.
    let len = u16::try_from(image.len()).unwrap();
    let mut deflated = vec![1];
    deflated.extend(len.to_le_bytes());
    deflated.extend((!len).to_le_bytes());
    deflated.extend(image);
    let package = lc_container::Package::open(&bytes).unwrap();
    let payloads: Vec<_> = package
        .entries
        .iter()
        .map(|entry| entry.read(&bytes).unwrap())
        .collect();
    let items: Vec<_> = package
        .entries
        .iter()
        .zip(&payloads)
        .map(|(entry, payload)| {
            let compressed_media = entry.name == "Data/PRIVATE-ENTRY.jp2";
            lc_fixtures::Item {
                name: &entry.name,
                bytes: if compressed_media { &deflated } else { payload },
                method: if compressed_media { 8 } else { entry.method },
                size: entry.uncompressed_size as u32,
                crc: entry.crc32,
            }
        })
        .collect();
    lc_fixtures::package(&items).unwrap()
}
fn invoke(command: &str, input: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_leafcanvas"))
        .arg(command)
        .arg(input)
        .args(args)
        .env_remove("LEAFCANVAS_SAMPLES")
        .output()
        .unwrap()
}
fn check(input: &Path) -> serde_json::Value {
    let result = invoke("media-check", input, &["--json"]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    for stream in [&result.stdout, &result.stderr] {
        let text = String::from_utf8_lossy(stream);
        assert!(!text.contains("PRIVATE") && !text.contains("Data/") && !text.contains(".jp2"));
    }
    serde_json::from_slice(&result.stdout).unwrap()
}
#[cfg(feature = "codecs")]
fn assert_png(bytes: &[u8]) {
    let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    assert_eq!((reader.info().width, reader.info().height), (2, 1));
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(&pixels[..frame.buffer_size()], &[40, 180]);
}
#[cfg(feature = "codecs")]
fn decode_base64(text: &str) -> Vec<u8> {
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let (mut value, mut bits) = (0u32, 0u32);
    for c in text.bytes().take_while(|c| *c != b'=') {
        value = (value << 6) | alphabet.iter().position(|v| *v == c).unwrap() as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((value >> bits) as u8);
        }
    }
    out
}
#[test]
fn authored_tiff_exports_convert_only_when_requested_and_keep_masks() {
    let temp = Temp::new();
    let input = temp.0.join("authored.numbers");
    fs::write(&input, modern()).unwrap();
    let report = check(&input);
    assert_eq!(report["종류"]["JPEG"]["direct"], 2); // .jp2 extension is irrelevant.
    assert_eq!(report["종류"]["HEIF"]["decoder-missing"], 1);
    assert_eq!(report["종류"]["JP2"]["decoder-missing"], 1);
    assert_eq!(report["PDF 앱 표시"], 1);
    #[cfg(feature = "codecs")]
    assert_eq!(report["종류"]["TIFF"]["converted"], 3);
    #[cfg(not(feature = "codecs"))]
    assert_eq!(report["종류"]["TIFF"]["decoder-missing"], 3);
    for mode in ["none", "embed", "link"] {
        let output = temp.0.join(mode);
        let result = invoke(
            "export",
            &input,
            &[
                "--sheet",
                "all",
                "--format",
                "svg",
                "--media",
                mode,
                "-o",
                output.to_str().unwrap(),
            ],
        );
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let xml = fs::read_to_string(output.join("sheet-0001.svg")).unwrap();
        assert!(xml.contains("clip-path=\"url(#lc-mask-100)\""));
        if mode == "none" {
            assert!(!xml.contains("data-lc-status=\"converted\""));
            assert!(!output.join("media").exists());
        } else {
            #[cfg(feature = "codecs")]
            {
                assert_eq!(xml.matches("data-lc-status=\"converted\"").count(), 3);
                assert!(xml.contains("data-lc-kind=\"TIFF\""));
                if mode == "link" {
                    assert_png(&fs::read(output.join("media/entry-00000001.png")).unwrap());
                    assert_png(&fs::read(output.join("media/entry-00000005.png")).unwrap());
                    assert!(!output.join("media/entry-00000005.tiff").exists());
                } else {
                    let prefix = "data:image/png;base64,";
                    let mut found = false;
                    for part in xml.split(prefix).skip(1) {
                        let encoded = part.split('"').next().unwrap();
                        let bytes = decode_base64(encoded);
                        if bytes.get(16..24) == Some(&[0, 0, 0, 2, 0, 0, 0, 1]) {
                            assert_png(&bytes);
                            found = true;
                        }
                    }
                    assert!(found);
                }
            }
            #[cfg(not(feature = "codecs"))]
            {
                assert!(!xml.contains("data-lc-status=\"converted\""));
                assert!(xml.contains("decoder-needed"));
            }
        }
    }
}
#[test]
fn legacy_tiff_counts_and_malformed_data_are_content_free() {
    let temp = Temp::new();
    let input = temp.0.join("legacy.numbers");
    fs::write(&input, legacy(&tiff())).unwrap();
    let report = check(&input);
    assert_eq!(report["이미지 참조"], 1);
    #[cfg(feature = "codecs")]
    assert_eq!(report["종류"]["TIFF"]["converted"], 1);
    #[cfg(not(feature = "codecs"))]
    assert_eq!(report["종류"]["TIFF"]["decoder-missing"], 1);
    let output = temp.0.join("legacy-link");
    let result = invoke(
        "export",
        &input,
        &[
            "--sheet",
            "all",
            "--format",
            "svg",
            "--media",
            "link",
            "-o",
            output.to_str().unwrap(),
        ],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    #[cfg(feature = "codecs")]
    {
        assert_png(&fs::read(output.join("media/entry-00000002.png")).unwrap());
        assert!(
            fs::read_to_string(output.join("sheet-0001.svg"))
                .unwrap()
                .contains("data-lc-status=\"converted\"")
        );
    }
    fs::write(&input, legacy(b"II\x2a\0PRIVATE-MALFORMED")).unwrap();
    let report = check(&input);
    #[cfg(feature = "codecs")]
    assert_eq!(report["종류"]["TIFF"]["invalid-data"], 1);
    #[cfg(not(feature = "codecs"))]
    assert_eq!(report["종류"]["TIFF"]["decoder-missing"], 1);
    fs::write(&input, b"PRIVATE-INVALID-PACKAGE").unwrap();
    let result = invoke("media-check", &input, &[]);
    assert_eq!(result.status.code(), Some(4));
    assert!(!String::from_utf8_lossy(&result.stderr).contains("PRIVATE"));
}

#[test]
fn missing_media_data_remains_in_reference_denominator() {
    let temp = Temp::new();
    let input = temp.0.join("missing.numbers");
    let bytes = modern();
    fs::write(&input, &bytes).unwrap();
    let before = check(&input);
    let package = lc_container::Package::open(&bytes).unwrap();
    let entries: Vec<_> = package
        .entries
        .iter()
        .filter(|entry| entry.name != "Data/scan.tiff")
        .map(|entry| (entry.name.as_str(), entry.read(&bytes).unwrap()))
        .collect();
    let items: Vec<_> = entries
        .iter()
        .map(|(name, body)| lc_fixtures::Item::stored(name, body))
        .collect();
    fs::write(&input, lc_fixtures::package(&items).unwrap()).unwrap();
    let after = check(&input);
    assert_eq!(after["이미지 참조"], before["이미지 참조"]);
    assert!(after["이미지 참조"].as_u64().unwrap() > 0);
    assert_eq!(
        after["종류"]["알 수 없음"]["decoder-missing"]
            .as_u64()
            .unwrap(),
        before["종류"]["알 수 없음"]["decoder-missing"]
            .as_u64()
            .unwrap()
            + 1
    );
}
