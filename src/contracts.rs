//! Cross-module contracts. Work packages code against these traits and test with the in-memory
//! implementations below; only the coordinator changes this file.
//!
//! * [`HologramView`] / [`HologramEdit`]: the runtime registry of classic holograms.
//! * [`EngineControl`]: what commands, actions and the API ask of the engine.
//! * [`PlayerDirectory`]: online players by name and position.
//! * [`Persist`]: saving and deleting hologram files.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, PoisonError, RwLock};

use crate::engine::visibility::PlayerSnapshot;
use crate::model::{Hologram, PlayerId};
use crate::store::StoreError;

/// Registry edit errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// A hologram with that name exists.
    AlreadyExists(String),
    /// No hologram with that name.
    NotFound(String),
    /// The name is not `[a-zA-Z0-9_-]+`.
    InvalidName(String),
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyExists(n) => write!(f, "hologram `{n}` already exists"),
            Self::NotFound(n) => write!(f, "hologram `{n}` does not exist"),
            Self::InvalidName(n) => write!(f, "`{n}` is not a valid hologram name"),
        }
    }
}

impl std::error::Error for EditError {}

/// Read access to the registry. Holograms are immutable snapshots (`Arc`): an edit replaces the
/// whole value, readers keep the old one until they ask again.
pub trait HologramView: Send + Sync {
    /// All names, sorted.
    fn names(&self) -> Vec<String>;
    /// One hologram.
    fn get(&self, name: &str) -> Option<Arc<Hologram>>;
    /// All holograms, sorted by name.
    fn all(&self) -> Vec<Arc<Hologram>>;
    /// Number of holograms.
    fn len(&self) -> usize {
        self.names().len()
    }
    /// Whether there are none.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Write access to the registry. Persistence is the caller's job (`store::repo::save_hologram`),
/// so the registry stays pure.
pub trait HologramEdit: HologramView {
    /// Adds a hologram.
    ///
    /// # Errors
    /// [`EditError::AlreadyExists`] or [`EditError::InvalidName`].
    fn insert(&self, hologram: Hologram) -> Result<Arc<Hologram>, EditError>;

    /// Edits a hologram in place (copy, change, swap) and returns the new snapshot.
    ///
    /// # Errors
    /// [`EditError::NotFound`].
    fn update(
        &self,
        name: &str,
        edit: &mut dyn FnMut(&mut Hologram),
    ) -> Result<Arc<Hologram>, EditError>;

    /// Removes a hologram.
    fn remove(&self, name: &str) -> Option<Arc<Hologram>>;

    /// Renames a hologram.
    ///
    /// # Errors
    /// [`EditError`] when the old name is missing, the new one exists or is invalid.
    fn rename(&self, old: &str, new: &str) -> Result<Arc<Hologram>, EditError>;

    /// Removes everything (reload).
    fn clear(&self);
}

/// The in-memory registry: the real runtime registry and the mock for tests.
#[derive(Debug, Default)]
pub struct MemoryRegistry {
    map: RwLock<BTreeMap<String, Arc<Hologram>>>,
}

impl HologramView for MemoryRegistry {
    fn names(&self) -> Vec<String> {
        self.map
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .cloned()
            .collect()
    }

    fn get(&self, name: &str) -> Option<Arc<Hologram>> {
        self.map
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .cloned()
    }

    fn all(&self) -> Vec<Arc<Hologram>> {
        self.map
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .cloned()
            .collect()
    }

    fn len(&self) -> usize {
        self.map
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
}

impl HologramEdit for MemoryRegistry {
    fn insert(&self, hologram: Hologram) -> Result<Arc<Hologram>, EditError> {
        if !crate::model::is_valid_name(&hologram.name) {
            return Err(EditError::InvalidName(hologram.name));
        }
        let mut m = self.map.write().unwrap_or_else(PoisonError::into_inner);
        if m.contains_key(&hologram.name) {
            return Err(EditError::AlreadyExists(hologram.name));
        }
        let arc = Arc::new(hologram);
        m.insert(arc.name.clone(), arc.clone());
        Ok(arc)
    }

    fn update(
        &self,
        name: &str,
        edit: &mut dyn FnMut(&mut Hologram),
    ) -> Result<Arc<Hologram>, EditError> {
        let mut m = self.map.write().unwrap_or_else(PoisonError::into_inner);
        let current = m
            .get(name)
            .ok_or_else(|| EditError::NotFound(name.to_owned()))?;
        let mut copy = (**current).clone();
        edit(&mut copy);
        copy.name = name.to_owned(); // an edit never renames; use `rename`
        let arc = Arc::new(copy);
        m.insert(name.to_owned(), arc.clone());
        Ok(arc)
    }

    fn remove(&self, name: &str) -> Option<Arc<Hologram>> {
        self.map
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(name)
    }

    fn rename(&self, old: &str, new: &str) -> Result<Arc<Hologram>, EditError> {
        if !crate::model::is_valid_name(new) {
            return Err(EditError::InvalidName(new.to_owned()));
        }
        let mut m = self.map.write().unwrap_or_else(PoisonError::into_inner);
        if m.contains_key(new) {
            return Err(EditError::AlreadyExists(new.to_owned()));
        }
        let current = m
            .remove(old)
            .ok_or_else(|| EditError::NotFound(old.to_owned()))?;
        let mut copy = (*current).clone();
        copy.name = new.to_owned();
        let arc = Arc::new(copy);
        m.insert(new.to_owned(), arc.clone());
        Ok(arc)
    }

    fn clear(&self) {
        self.map
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

/// Engine errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    /// No such hologram.
    NoSuchHologram(String),
    /// The page does not exist (0-based index given).
    NoSuchPage(usize),
    /// The viewer is not online.
    ViewerGone,
    /// Assigned to a later work package.
    NotImplemented(&'static str),
}

/// What the rest of the plugin asks of the engine. All methods only queue or update state; they
/// never call into other plugins and are safe to call from command handlers and click tasks.
pub trait EngineControl: Send + Sync {
    /// Switches the page a viewer sees (0-based) and respawns the page for them.
    ///
    /// # Errors
    /// [`EngineError`].
    fn show_page(&self, viewer: PlayerId, hologram: &str, page: usize) -> Result<(), EngineError>;

    /// The page a viewer currently sees (0 when they have no session).
    fn page_of(&self, viewer: PlayerId, hologram: &str) -> usize;

    /// Re-renders one hologram for all its viewers (after an edit): layout, text, hitbox.
    fn refresh(&self, hologram: &str);

    /// Removes a hologram from all viewers (delete, disable, rename old name).
    fn hide_everywhere(&self, hologram: &str);

    /// Re-reads config, lang, animations and holograms (`/dh reload`).
    ///
    /// # Errors
    /// [`EngineError`].
    fn reload(&self) -> Result<(), EngineError>;
}

/// An [`EngineControl`] that does nothing (0.1.0 runtime, and a base for tests).
#[derive(Debug, Default, Clone, Copy)]
pub struct IdleEngine;

impl EngineControl for IdleEngine {
    fn show_page(&self, _: PlayerId, _: &str, _: usize) -> Result<(), EngineError> {
        Err(EngineError::NotImplemented("engine (WP4)"))
    }

    fn page_of(&self, _: PlayerId, _: &str) -> usize {
        0
    }

    fn refresh(&self, _: &str) {}

    fn hide_everywhere(&self, _: &str) {}

    fn reload(&self) -> Result<(), EngineError> {
        Err(EngineError::NotImplemented("reload (WP1/WP4)"))
    }
}

/// Online players. The SDK adapter implements it with `Player::positions()` and name lookups.
pub trait PlayerDirectory: Send + Sync {
    /// Name of a player.
    fn name_of(&self, id: PlayerId) -> Option<String>;
    /// Player by exact name, ignoring case.
    fn find(&self, name: &str) -> Option<PlayerId>;
    /// Names of all online players (tab completion).
    fn online_names(&self) -> Vec<String>;
    /// World and position of every online player, one call.
    fn snapshots(&self) -> Vec<PlayerSnapshot>;
}

/// Saving holograms. Commands call it after every edit (the real one writes the file on an async
/// task; it must not block the caller for long).
pub trait Persist: Send + Sync {
    /// Saves a hologram (temporary ones are skipped by the implementation).
    ///
    /// # Errors
    /// [`StoreError`].
    fn save(&self, hologram: &Hologram) -> Result<(), StoreError>;

    /// Deletes the file of a hologram; returns whether one existed.
    ///
    /// # Errors
    /// [`StoreError`].
    fn delete(&self, name: &str) -> Result<bool, StoreError>;
}

/// Persistence that keeps nothing (memory-only runtime and tests).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoPersist;

impl Persist for NoPersist {
    fn save(&self, _: &Hologram) -> Result<(), StoreError> {
        Ok(())
    }

    fn delete(&self, _: &str) -> Result<bool, StoreError> {
        Ok(false)
    }
}

/// A directory with nobody online (the 0.1.0 runtime and a base for tests).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoPlayers;

impl PlayerDirectory for NoPlayers {
    fn name_of(&self, _: PlayerId) -> Option<String> {
        None
    }

    fn find(&self, _: &str) -> Option<PlayerId> {
        None
    }

    fn online_names(&self) -> Vec<String> {
        Vec::new()
    }

    fn snapshots(&self) -> Vec<PlayerSnapshot> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Defaults;
    use crate::model::Location;

    fn h(name: &str) -> Hologram {
        Hologram::new(
            name,
            Location::new("w", 0.0, 0.0, 0.0),
            &Defaults::default(),
        )
    }

    #[test]
    fn insert_get_remove() {
        let r = MemoryRegistry::default();
        r.insert(h("b")).unwrap();
        r.insert(h("a")).unwrap();
        assert_eq!(r.names(), vec!["a", "b"]);
        assert_eq!(r.insert(h("a")), Err(EditError::AlreadyExists("a".into())));
        assert!(matches!(
            r.insert(h("bad name")),
            Err(EditError::InvalidName(_))
        ));
        assert_eq!(r.len(), 2);
        assert!(r.remove("a").is_some());
        assert!(r.get("a").is_none());
    }

    #[test]
    fn update_swaps_the_snapshot_and_keeps_old_readers_intact() {
        let r = MemoryRegistry::default();
        r.insert(h("a")).unwrap();
        let before = r.get("a").unwrap();
        r.update("a", &mut |x| {
            x.enabled = false;
            x.name = "hijack".into();
        })
        .unwrap();
        assert!(before.enabled);
        let after = r.get("a").unwrap();
        assert!(!after.enabled);
        assert_eq!(after.name, "a");
        assert_eq!(
            r.update("zz", &mut |_| {}),
            Err(EditError::NotFound("zz".into()))
        );
    }

    #[test]
    fn rename_rules() {
        let r = MemoryRegistry::default();
        r.insert(h("a")).unwrap();
        r.insert(h("b")).unwrap();
        assert_eq!(
            r.rename("a", "b"),
            Err(EditError::AlreadyExists("b".into()))
        );
        assert_eq!(r.rename("zz", "c"), Err(EditError::NotFound("zz".into())));
        assert!(matches!(
            r.rename("a", "x y"),
            Err(EditError::InvalidName(_))
        ));
        assert_eq!(r.rename("a", "c").unwrap().name, "c");
        assert_eq!(r.names(), vec!["b", "c"]);
        r.clear();
        assert!(r.is_empty());
    }

    #[test]
    fn idle_engine_reports_not_implemented() {
        assert!(matches!(
            IdleEngine.show_page(PlayerId(1), "h", 0),
            Err(EngineError::NotImplemented(_))
        ));
        assert_eq!(IdleEngine.page_of(PlayerId(1), "h"), 0);
    }
}
