//! `PlayerDirectory` over the SDK: names, lookup by name, positions (work package WP4).
//!
//! `Player::positions()` is one call for every online player and may run on any thread without
//! waiting for a world, so [`PlayerDirectory::snapshots`] is cheap enough for the 1-tick task.
//! The SDK reports the world of a player as a handle; [`WorldNames`] turns it back into the
//! world name the holograms use.

use std::sync::{Arc, Mutex, PoisonError};

use soulshale_plugin::prelude::*;

use super::Registrar;
use crate::contracts::{HologramView, PlayerDirectory};
use crate::engine::visibility::PlayerSnapshot;
use crate::engine::worlds::{WorldKey, WorldNames};
use crate::model::{PlayerId, Vec3 as ModelVec3};
use crate::runtime::Runtime;

/// Worlds that are tried even when no hologram names them.
const DEFAULT_WORLDS: [&str; 3] = ["world", "world_nether", "world_the_end"];

/// The player id of a host UUID.
#[must_use]
pub fn player_id(uuid: Uuid) -> PlayerId {
    PlayerId::from_parts(uuid.hi, uuid.lo)
}

/// The host UUID of a player id.
#[must_use]
pub fn uuid_of(id: PlayerId) -> Uuid {
    let (hi, lo) = id.to_parts();
    Uuid { hi, lo }
}

/// The key of a world handle.
fn key_of(handle: WorldHandle) -> WorldKey {
    (handle.index, handle.generation)
}

/// The directory installed into `rt.players`.
pub struct SdkPlayers {
    registry: Arc<dyn HologramView>,
    worlds: Mutex<WorldNames>,
}

impl SdkPlayers {
    /// A directory resolving world names against the worlds the holograms use.
    #[must_use]
    pub fn new(registry: Arc<dyn HologramView>) -> Self {
        Self {
            registry,
            worlds: Mutex::new(WorldNames::default()),
        }
    }

    fn candidates(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .registry
            .all()
            .iter()
            .map(|h| h.location.world.clone())
            .collect();
        names.extend(DEFAULT_WORLDS.iter().map(|s| (*s).to_owned()));
        names.sort();
        names.dedup();
        names
    }

    fn world_name(&self, handle: WorldHandle) -> String {
        // The candidates are gathered before the table is locked: no lock is held across the
        // registry or the SDK.
        let candidates = self.candidates();
        let find = |name: &str| World::find(name).ok().map(|w| key_of(w.0));
        let mut worlds = self.worlds.lock().unwrap_or_else(PoisonError::into_inner);
        worlds
            .resolve(key_of(handle), &|| candidates.clone(), &find)
            .unwrap_or_default()
    }
}

impl PlayerDirectory for SdkPlayers {
    fn name_of(&self, id: PlayerId) -> Option<String> {
        Player::new(uuid_of(id)).name().ok()
    }

    fn find(&self, name: &str) -> Option<PlayerId> {
        if let Ok(p) = Player::find(name) {
            return Some(player_id(p.uuid()));
        }
        Player::online()
            .ok()?
            .into_iter()
            .find(|p| p.name().is_ok_and(|n| n.eq_ignore_ascii_case(name)))
            .map(|p| player_id(p.uuid()))
    }

    fn online_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Player::online()
            .map(|all| all.iter().filter_map(|p| p.name().ok()).collect())
            .unwrap_or_default();
        names.sort_by_key(|n| n.to_ascii_lowercase());
        names
    }

    fn snapshots(&self) -> Vec<PlayerSnapshot> {
        let Ok(all) = Player::positions() else {
            return Vec::new();
        };
        all.into_iter()
            .map(|p| PlayerSnapshot {
                id: player_id(p.player),
                world: self.world_name(p.world),
                pos: ModelVec3::new(p.pos.x, p.pos.y, p.pos.z),
            })
            .collect()
    }
}

/// Installs the player directory.
///
/// # Errors
/// When the host refuses a registration.
pub fn register(_load: &mut Registrar<'_>, rt: &Arc<Runtime>) -> Result<()> {
    rt.players
        .set(Arc::new(SdkPlayers::new(rt.registry.clone())));
    Ok(())
}
