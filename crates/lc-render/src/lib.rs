//! Deterministic, local-only SVG rendering. No archive I/O or media decoding.
mod media;
pub mod path;
pub mod scene;
pub mod svg;
pub use svg::{RenderedSheet, render, render_with_converted_media};

mod table;
mod text;
