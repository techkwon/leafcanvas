//! Lossless object identities and archive parts; semantic models follow later.
pub mod graph;

mod canvas_guess;
pub mod document;
pub mod kind;
pub mod layout;
pub use kind::DocumentKind;
pub mod drawable;
pub mod sheet;
pub use document::Document;
pub use drawable::{Drawable, DrawableKind, Unsupported};
pub use sheet::Sheet;

pub mod geometry;

pub mod group;
pub mod image;
pub mod mask;
pub mod media;
pub mod shape;

pub mod style;
pub mod table;
pub mod text;
