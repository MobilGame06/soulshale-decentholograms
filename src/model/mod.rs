//! Pure data model of the plugin: no SDK types, no I/O.
//!
//! Everything here is plain data with parse/serialize functions and is unit tested. The model is
//! shared by the store (files), the engine (visibility, ticks, clicks), the renderer and the
//! commands. See `docs/ARCHITECTURE.md` for who may change what.

pub mod action;
pub mod animation;
pub mod display;
pub mod facing;
pub mod flags;
pub mod hologram;
pub mod location;

pub use action::{Action, ActionError, ClickType, TeleportTarget};
pub use facing::{Facing, FacingError};
pub use flags::{Flag, FlagSet};
pub use hologram::{HAND_TOKEN, Hologram, Line, LineKind, Page, is_valid_name};
pub use location::{Location, LocationError};

/// A player identity. The SDK adapter converts to and from the host's UUID; the rest of the
/// plugin only compares and hashes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct PlayerId(pub u128);

impl PlayerId {
    /// Builds an id from the host's UUID halves (`Uuid { hi, lo }`).
    #[must_use]
    pub const fn from_parts(hi: u64, lo: u64) -> PlayerId {
        PlayerId(((hi as u128) << 64) | lo as u128)
    }

    /// The UUID halves `(hi, lo)`.
    #[must_use]
    pub const fn to_parts(self) -> (u64, u64) {
        ((self.0 >> 64) as u64, self.0 as u64)
    }
}

/// A point in a world without a world name (the world is carried separately).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    /// X.
    pub x: f64,
    /// Y.
    pub y: f64,
    /// Z.
    pub z: f64,
}

impl Vec3 {
    /// Builds a point.
    #[must_use]
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// Squared euclidean distance.
    #[must_use]
    pub fn distance_squared(&self, other: &Vec3) -> f64 {
        let (dx, dy, dz) = (self.x - other.x, self.y - other.y, self.z - other.z);
        dx * dx + dy * dy + dz * dz
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_id_parts_round_trip() {
        let id = PlayerId::from_parts(0x0123_4567_89ab_cdef, 0xfedc_ba98_7654_3210);
        assert_eq!(
            id.to_parts(),
            (0x0123_4567_89ab_cdef, 0xfedc_ba98_7654_3210)
        );
        assert_eq!(PlayerId::from_parts(0, 5), PlayerId(5));
    }

    #[test]
    fn distance() {
        assert!(
            (Vec3::new(0.0, 0.0, 0.0).distance_squared(&Vec3::new(1.0, 2.0, 2.0)) - 9.0).abs()
                < 1e-12
        );
    }
}
