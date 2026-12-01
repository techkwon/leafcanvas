//! Bounded legacy XML access with original byte ranges retained for later edits.
pub mod inflate;
pub mod redacted;
pub mod tokens;
pub use lc_container::{Error, Result};
pub use tokens::TokenIndex;
pub mod read;
pub mod tags;

#[cfg(test)]
#[path = "../tag_generator.rs"]
mod tag_generator;

mod read_fields;

pub mod ids;
pub mod splice;
pub mod write;
