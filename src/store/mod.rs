//! Persistence: DecentHolograms-compatible YAML files.
//!
//! * [`yaml`]: pure text <-> [`Hologram`](crate::model::Hologram) conversion.
//! * [`repo`]: the folder layout, scanning, atomic writes and deferred loading by world.
//! * [`service`]: [`FilePersist`](service::FilePersist), the queued, coalescing, atomic writer that
//!   keeps unknown keys of the files.
//! * [`reload`]: swapping the registry content for a fresh scan.
//! * [`worlds`]: the deferral table and the world load/unload rules.
//!
//! Crate choice: `serde_yaml_ng` (maintained fork of `serde_yaml`; YAML 1.2 subset the original
//! files use, preserves mapping order, derives with serde). Its libyaml port is a Rust
//! translation, no C code is compiled. `yaml-rust2` is the alternative if a pure safe-Rust
//! parser is ever required; the DTO layer in [`yaml`] isolates that decision.

pub mod reload;
pub mod repo;
pub mod service;
pub mod worlds;
pub mod yaml;

#[cfg(test)]
mod edge_a_tests;
#[cfg(test)]
mod edge_tests;

use std::fmt;

/// Store errors.
#[derive(Debug)]
pub enum StoreError {
    /// File system error with the path text.
    Io(String, std::io::Error),
    /// The file is not valid YAML or does not have the expected shape.
    Parse(String),
    /// A value is invalid (location, name).
    Invalid(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(path, e) => write!(f, "{path}: {e}"),
            Self::Parse(m) | Self::Invalid(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for StoreError {}
