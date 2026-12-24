//! Text pipeline: content parsing and line formatting. Pure, no SDK.

pub mod cache;
pub mod color;
pub mod content;
pub mod format;
pub mod replace;

#[cfg(test)]
mod edge_b_content;
#[cfg(test)]
mod edge_b_text;
