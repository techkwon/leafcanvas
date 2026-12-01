#![allow(clippy::expect_used)]
mod generator;
fn main() {
    let root = std::path::PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"),
    )
    .join("../..");
    let output = generator::generate(&root).expect("필드 표와 근거 검증 실패");
    std::fs::write(
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("fields.rs"),
        output,
    )
    .expect("필드 생성 실패");
}
