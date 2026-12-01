//! Original legacy XML fixtures, never derived from local sample bytes or text.
use crate::{Item, package};
use lc_container::Result;

#[derive(Clone, Copy)]
pub enum Encoding {
    Stored,
    Deflate,
    Gzip,
}

/// Wrap arbitrary authored XML for parser regressions. Gzip wraps the payload
/// inside a stored ZIP entry; Deflate uses ZIP compression method eight.
pub fn package_xml(xml: &[u8], encoding: Encoding) -> Result<Vec<u8>> {
    package_xml_entries(xml, encoding, &[])
}
/// Original opaque entries for ZIP-preservation regressions.
pub fn package_xml_entries(
    xml: &[u8],
    encoding: Encoding,
    extra: &[(&str, &[u8])],
) -> Result<Vec<u8>> {
    let mut compressed;
    let (payload, method) = match encoding {
        Encoding::Stored => (xml, 0),
        Encoding::Deflate => {
            compressed = miniz_oxide::deflate::compress_to_vec(xml, 6);
            (compressed.as_slice(), 8)
        }
        Encoding::Gzip => {
            compressed = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255];
            compressed.extend(miniz_oxide::deflate::compress_to_vec(xml, 6));
            compressed.extend(crc32fast::hash(xml).to_le_bytes());
            compressed.extend((xml.len() as u32).to_le_bytes());
            (compressed.as_slice(), 0)
        }
    };
    let png = crate::media::png();
    let mut entries = vec![
        Item {
            name: "index.xml",
            bytes: payload,
            method,
            size: if method == 8 {
                xml.len() as u32
            } else {
                payload.len() as u32
            },
            crc: crc32fast::hash(if method == 8 { xml } else { payload }),
        },
        Item::stored("Data/fixture.png", &png),
    ];
    entries.extend(extra.iter().map(|(name, bytes)| Item::stored(name, bytes)));
    package(&entries)
}

/// Original authored values in the structural forms observed through redacted XML.
/// Namespace URIs and IDs are fixture-only; no source strings or bytes are reused.
pub fn build() -> Result<Vec<u8>> {
    package_xml(r#"<?xml version="1.0" encoding="UTF-8"?>
<ls:document xmlns:ls="urn:fixture:sheet" xmlns:sf="urn:fixture:draw" xmlns:sfa="urn:fixture:attribute" xmlns:lc="urn:leafcanvas:fixture">
 <sf:graphic-style sfa:ID="fixture-curve"><sf:property-map><sf:fill><sf:color sfa:r=".5" sfa:g="0" sfa:b="1" sfa:a=".25"/></sf:fill><sf:stroke><sf:stroke sf:width="2"><sf:color sfa:r=".2" sfa:g=".3" sfa:b=".4" sfa:a="1"/></sf:stroke></sf:stroke></sf:property-map></sf:graphic-style>
 <ls:workspace>
  <sf:shape>
   <sf:geometry><sf:naturalSize sfa:w="180" sfa:h="50"/><sf:size sfa:w="180" sfa:h="50"/><sf:position sfa:x="-25" sfa:y="10"/></sf:geometry>
   <sf:text><sf:text-storage><sf:text-body><sf:p>한글 &amp; English 😀</sf:p></sf:text-body></sf:text-storage></sf:text>
  </sf:shape>
  <sf:shape>
   <sf:geometry><sf:naturalSize sfa:w="100" sfa:h="40"/><sf:size sfa:w="100" sfa:h="40"/><sf:position sfa:x="20" sfa:y="80"/></sf:geometry>
   <sf:style><sf:graphic-style-ref sfa:IDREF="fixture-curve"/></sf:style>
   <sf:path><sf:bezier-path><sf:bezier sfa:path="M 0 0 C 20 0 70 40 100 40"/></sf:bezier-path></sf:path>
  </sf:shape>
  <sf:tabular-info>
   <sf:geometry><sf:naturalSize sfa:w="180" sfa:h="60"/><sf:size sfa:w="180" sfa:h="60"/><sf:position sfa:x="20" sfa:y="160"/></sf:geometry>
   <sf:tabular-model><sf:grid sf:numcols="2" sf:numrows="2">
    <sf:columns><sf:grid-column sf:width="90"/><sf:grid-column sf:width="90"/></sf:columns>
    <sf:rows><sf:grid-row sf:height="30"/><sf:grid-row sf:height="30"/></sf:rows>
    <sf:datasource><sf:t sf:ct="0"><sf:ct sfa:s="가 &lt; 나"/></sf:t><sf:t sf:ct="257"><sf:ct sfa:s="42"/></sf:t></sf:datasource>
   </sf:grid></sf:tabular-model>
  </sf:tabular-info>
  <sf:media>
   <sf:geometry><sf:naturalSize sfa:w="40" sfa:h="40"/><sf:size sfa:w="40" sfa:h="40"/><sf:position sfa:x="220" sfa:y="10"/></sf:geometry>
   <sf:content><sf:image-media><sf:filtered-image><sf:unfiltered><sf:size sfa:w="1" sfa:h="1"/><sf:data sf:path="Data/fixture.png"/></sf:unfiltered></sf:filtered-image></sf:image-media></sf:content>
  </sf:media>
  <sf:group>
   <sf:geometry><sf:naturalSize sfa:w="120" sfa:h="60"/><sf:size sfa:w="120" sfa:h="60"/><sf:position sfa:x="240" sfa:y="100"/></sf:geometry>
   <sf:shape>
    <sf:geometry><sf:naturalSize sfa:w="100" sfa:h="40"/><sf:size sfa:w="100" sfa:h="40"/><sf:position sfa:x="0" sfa:y="0"/></sf:geometry>
    <sf:text><sf:text-storage><sf:text-body><sf:p>그룹 안</sf:p></sf:text-body></sf:text-storage></sf:text>
   </sf:shape>
  </sf:group>
  <lc:future lc:value="preserve &amp; do not interpret"/>
 </ls:workspace>
 <ls:workspace>
  <sf:sticky-note>
   <sf:geometry><sf:naturalSize sfa:w="140" sfa:h="60"/><sf:size sfa:w="140" sfa:h="60"/><sf:position sfa:x="15" sfa:y="20"/></sf:geometry>
   <sf:text><sf:text-storage><sf:text-body><sf:p>둘째 줄<sf:br/>Second</sf:p></sf:text-body></sf:text-storage></sf:text>
  </sf:sticky-note>
 </ls:workspace>
</ls:document>"#.as_bytes(), Encoding::Deflate)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use lc_container::{Format, Package};

    #[test]
    fn authored_xml_container_encoding_and_checksums() {
        let xml = "<ls:document xmlns:ls=\"urn:fixture\">한글😀&amp;</ls:document>";
        for encoding in [Encoding::Stored, Encoding::Deflate, Encoding::Gzip] {
            let bytes = package_xml(xml.as_bytes(), encoding).unwrap();
            let package = Package::open(&bytes).unwrap();
            assert_eq!(package.format(), Format::LegacyXml);
            let entry = package.find("index.xml").unwrap();
            let stored = entry.read(&bytes).unwrap();
            match encoding {
                Encoding::Stored => assert_eq!(stored, xml.as_bytes()),
                Encoding::Deflate => assert_eq!(
                    miniz_oxide::inflate::decompress_to_vec(&stored).unwrap(),
                    xml.as_bytes()
                ),
                Encoding::Gzip => {
                    assert_eq!(&stored[..10], &[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255]);
                    let end = stored.len() - 8;
                    assert_eq!(
                        miniz_oxide::inflate::decompress_to_vec(&stored[10..end]).unwrap(),
                        xml.as_bytes()
                    );
                    assert_eq!(
                        &stored[end..end + 4],
                        &crc32fast::hash(xml.as_bytes()).to_le_bytes()
                    );
                    assert_eq!(&stored[end + 4..], &(xml.len() as u32).to_le_bytes());
                }
            }
        }
    }
}
