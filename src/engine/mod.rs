//! The engine: when holograms are shown, refreshed and clicked. Pure decisions over snapshots;
//! the SDK adapter feeds snapshots in and executes the resulting plans.
//!
//! * [`visibility`]: who should see which hologram (the 20-tick pass and the event reactions).
//! * [`tick`]: the 1-tick task: animation clock and the due queue of placeholder updates.
//! * [`resync`]: the delayed per-player resyncs requested by the event handlers.
//! * [`diff`]: in-place change versus respawn of a page the viewer already has.
//! * [`compose`]: page -> entities for one viewer ([`compose::PageComposer`], built-in composer).
//! * [`control`]: [`control::Engine`], the [`crate::contracts::EngineControl`] implementation.
//! * [`worlds`]: the world handle -> world name table of the player directory.
//! * [`click`]: click index, cooldown, validation and the action chain.

pub mod changes;
pub mod click;
pub mod compose;
pub mod control;
pub mod diff;
pub mod render_composer;
pub mod resync;
pub mod tick;
pub mod visibility;
pub mod worlds;

#[cfg(test)]
mod control_tests;
#[cfg(test)]
mod edge_c_engine;
#[cfg(test)]
mod edge_c_perf;
