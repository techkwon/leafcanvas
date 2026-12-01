// Run the vendored upstream and in-house security tests in the shell lock graph.
#![allow(
    unexpected_cfgs,
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic
)]
mod assets {
    pub use tauri_utils::assets::{SCRIPT_NONCE_TOKEN, STYLE_NONCE_TOKEN};
}
mod config {
    pub use tauri_utils::config::DisabledCspModificationKind;
}
#[path = "../../vendor/tauri-utils/src/html2.rs"]
mod html;
