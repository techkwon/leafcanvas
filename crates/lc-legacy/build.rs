#![allow(clippy::expect_used)]
#[path = "tag_generator.rs"]
mod tag_generator;
fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let generated = tag_generator::generate(&root).expect("구형 XML 표와 근거 검증 실패");
    std::fs::write(
        std::path::Path::new(&std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("tags.rs"),
        generated,
    )
    .expect("구형 XML 상수 생성 실패");
}
