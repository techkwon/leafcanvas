//! Counts only: never emit names, addresses, decoded media or SVG from samples.
use lc_model::{Document, DrawableKind as K, media::MediaKind};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Default)]
pub struct Counts {
    pub extensions: BTreeMap<&'static str, usize>,
    pub magic: BTreeMap<&'static str, usize>,
    pub masks: usize,
    pub web: usize,
    pub jp2_jpeg: usize,
    pub jp2_entries: usize,
    pub heif_entries: usize,
    pub heif_refs: usize,
    pub heif_previews: usize,
}
impl Counts {
    pub fn add(&mut self, c: Self) {
        for (k, n) in c.extensions {
            *self.extensions.entry(k).or_default() += n
        }
        for (k, n) in c.magic {
            *self.magic.entry(k).or_default() += n
        }
        self.masks += c.masks;
        self.web += c.web;
        self.jp2_jpeg += c.jp2_jpeg;
        self.jp2_entries += c.jp2_entries;
        self.heif_entries += c.heif_entries;
        self.heif_refs += c.heif_refs;
        self.heif_previews += c.heif_previews;
    }
    pub fn verify(&self) -> Result<(), String> {
        for (key, n) in [("png", 277), ("heif", 108), ("pdf", 99), ("jp2", 6)] {
            if self.extensions.get(key).copied().unwrap_or(0) != n {
                return Err(format!("이미지 확장자 기대값 불일치 {key}"));
            }
        }
        if self.extensions.get("jpg").copied().unwrap_or(0)
            + self.extensions.get("jpeg").copied().unwrap_or(0)
            != 83
            || self.masks != 133
            || self.web != 16
            || self.jp2_jpeg != 6
            || self.jp2_entries != 3
            || self.heif_entries != 9
            || self.heif_refs != 108
        {
            return Err("미디어 합계 기대값 불일치".into());
        }
        Ok(())
    }
}
pub fn check(d: &Document, sha: &str, row: &toml::Value) -> Result<Counts, String> {
    let mut c = Counts::default();
    let mut jp2 = BTreeSet::new();
    let mut heif = BTreeSet::new();
    let mut reduced = BTreeSet::new();
    if d.images.len() != d.count(K::Image) + d.count(K::Media) {
        return Err(format!(
            "미디어 참조 해석 실패: 기대={} 실제={}",
            d.count(K::Image) + d.count(K::Media),
            d.images.len()
        ));
    }
    for draw in d.drawables.values().filter(|v| v.kind == K::Image) {
        let i = d.images.get(&draw.id).ok_or("이미지 해석 누락")?;
        let s = i.source.as_ref().ok_or("이미지 원본 참조 누락")?;
        let id = d
            .media
            .assets
            .iter()
            .find(|(_, a)| a.entry == s.entry)
            .map(|(id, _)| id)
            .ok_or("미디어 ID 누락")?;
        let ext = *d.media.extensions.get(id).ok_or("미디어 확장자 누락")?;
        *c.extensions.entry(ext).or_default() += 1;
        *c.magic.entry(s.kind.label()).or_default() += 1;
        c.masks += usize::from(i.mask.is_some());
        c.web += usize::from(i.web_url.is_some());
        if ext == "jp2" {
            if s.kind != MediaKind::Jpeg {
                return Err("JP2 이름의 데이터가 JPEG가 아님".into());
            }
            c.jp2_jpeg += 1;
            jp2.insert(s.entry);
        }
        if s.kind == MediaKind::Heif {
            heif.insert(s.entry);
            c.heif_refs += 1;
            if s.reduced.is_some() {
                reduced.insert(s.entry);
            }
        }
    }
    c.jp2_entries = jp2.len();
    c.heif_entries = heif.len();
    c.heif_previews = reduced.len();
    if sha == "sample-01" && (d.media.data_entries != 244 || d.media.resolved_entries != 244) {
        return Err("최대 파일 데이터 244개 연결 실패".into());
    }
    for (key, count) in [
        ("image_masks", c.masks),
        ("web_videos", c.web),
        ("media_png", c.extensions.get("png").copied().unwrap_or(0)),
        ("media_heif", c.extensions.get("heif").copied().unwrap_or(0)),
        ("media_pdf", c.extensions.get("pdf").copied().unwrap_or(0)),
        (
            "media_jpeg",
            c.extensions.get("jpg").copied().unwrap_or(0)
                + c.extensions.get("jpeg").copied().unwrap_or(0),
        ),
        ("media_jp2", c.extensions.get("jp2").copied().unwrap_or(0)),
    ] {
        if let Some(expected) = row.get(key)
            && expected.as_integer() != Some(count as i64)
        {
            return Err(format!("파일별 미디어 기대값 불일치: {key}"));
        }
    }
    let mut magic_entries = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for asset in d.media.assets.values() {
        if seen.insert(asset.entry) {
            *magic_entries.entry(asset.kind.label()).or_insert(0usize) += 1;
        }
    }
    println!(
        "SHA={sha} 데이터항목={} 연결항목={} 매직항목={:?} 확장자참조={:?} 매직참조={:?} 마스크={} 웹비디오={} JP2이름JPEG참조={} JP2이름JPEG항목={} HEIF항목={} HEIF참조={} HEIF축소연결항목={}",
        d.media.data_entries,
        d.media.resolved_entries,
        magic_entries,
        c.extensions,
        c.magic,
        c.masks,
        c.web,
        c.jp2_jpeg,
        c.jp2_entries,
        c.heif_entries,
        c.heif_refs,
        c.heif_previews
    );
    Ok(c)
}
