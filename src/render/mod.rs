//! Rendering: the per-viewer backend trait, sessions, layout and composition. Only [`backend`]
//! talks about packets, and only the SDK adapter (`host/packets.rs`) implements it.
//!
//! - [`backend`]: the `ViewerBackend` trait and the metadata vocabulary
//! - [`indices`]: metadata vocabulary to entity data indices (pure, cited from the SDK)
//! - [`options`]: text style and layout calibration parameters
//! - [`layout`], [`shape`]: line slots, placements and the hitbox
//! - [`compose`]: page composition, text diffing, realign plans
//! - [`apply`]: applying results through a backend
//! - [`session`]: per (hologram, viewer) bookkeeping

pub mod apply;
pub mod backend;
pub mod compose;
pub mod indices;
pub mod layout;
pub mod options;
pub mod session;
pub mod shape;

#[cfg(test)]
mod edge_c_render;
