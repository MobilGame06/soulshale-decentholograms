//! The runtime: the shared objects every adapter gets. Built once in `load`; adapters clone the
//! `Arc`s they need into their closures. Only the coordinator adds fields; a work package that
//! needs another shared object asks for it (see `docs/ARCHITECTURE.md`).

use std::sync::{Arc, Mutex, PoisonError, RwLock};

use crate::contracts::{
    EngineControl, HologramEdit, IdleEngine, MemoryRegistry, NoPersist, NoPlayers, Persist,
    PlayerDirectory,
};
use crate::editor::{EditorControl, NoEditor};
use crate::engine::click::{ClickCooldown, ClickIndex};
use crate::engine::tick::TickState;
use crate::model::animation::{FrameSource, NoAnimations};
use crate::model::display::hub::DisplayHub;
use crate::plugin::Core;
use crate::render::backend::{NotImplementedBackend, ViewerBackend};
use crate::render::session::SessionTable;
use crate::text::content::{ItemResolver, NoItems};
use crate::text::format::{ColorPass, HexColors, NoPlaceholders, PlaceholderResolver};

/// A replaceable shared service: the engine holds the slot, the owning adapter fills it in its
/// `register`. `get` clones the current `Arc`, so a caller never holds the lock.
pub struct Slot<T: ?Sized> {
    inner: RwLock<Arc<T>>,
}

impl<T: ?Sized> Slot<T> {
    /// A slot holding `value`.
    #[must_use]
    pub fn new(value: Arc<T>) -> Self {
        Self {
            inner: RwLock::new(value),
        }
    }

    /// Installs the real implementation.
    pub fn set(&self, value: Arc<T>) {
        *self.inner.write().unwrap_or_else(PoisonError::into_inner) = value;
    }

    /// The current implementation.
    #[must_use]
    pub fn get(&self) -> Arc<T> {
        self.inner
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl<T: ?Sized> std::fmt::Debug for Slot<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Slot")
    }
}

/// Shared runtime objects.
#[derive(Debug)]
pub struct Runtime {
    /// Loaded configuration and phrases; `/dh reload` installs a new one with `core.set(..)`.
    pub core: Arc<Slot<Core>>,
    /// The hologram registry.
    pub registry: Arc<dyn HologramEdit>,
    /// The render backend (WP3 installs the packet backend).
    pub backend: Arc<Slot<dyn ViewerBackend>>,
    /// What commands ask of the engine (WP4 installs the engine).
    pub engine: Slot<dyn EngineControl>,
    /// File persistence (WP1 installs the file-backed one).
    pub persist: Slot<dyn Persist>,
    /// The web editor (`/dh editor`); the host adapter installs the real service.
    pub editor: Arc<Slot<dyn EditorControl>>,
    /// Online players (WP4 installs the SDK directory).
    pub players: Arc<Slot<dyn PlayerDirectory>>,
    /// Host placeholder resolution (WP2).
    pub resolver: Arc<Slot<dyn PlaceholderResolver>>,
    /// The colour pass (WP2 installs the full one).
    pub colors: Arc<Slot<dyn ColorPass>>,
    /// Animation frames (WP8).
    pub animations: Arc<Slot<dyn FrameSource>>,
    /// Item resolution for content lines (WP7).
    pub items: Arc<Slot<dyn ItemResolver>>,
    /// The display holograms (`displays/*.yml`).
    pub displays: Arc<DisplayHub>,
    /// Per (hologram, viewer) sessions. Lock order: `sessions`, then `cooldown`, then `tick`;
    /// never hold a lock across a backend call.
    pub sessions: Arc<Mutex<SessionTable>>,
    /// Entity ids the click listeners recognise.
    pub clicks: ClickIndex,
    /// Click cooldowns.
    pub cooldown: Arc<Mutex<ClickCooldown>>,
    /// The tick clock and due queue.
    pub tick: Arc<Mutex<TickState>>,
}

impl std::fmt::Debug for dyn HologramEdit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HologramEdit")
    }
}

impl Runtime {
    /// Builds the runtime from the loaded core; the loaded holograms go into the registry.
    #[must_use]
    pub fn new(core: Arc<Core>) -> Runtime {
        let registry = MemoryRegistry::default();
        for h in &core.holograms {
            // A duplicate name cannot come from the scan; ignore the impossible error.
            let _ = registry.insert(h.clone());
        }
        Runtime {
            core: Arc::new(Slot::new(core)),
            registry: Arc::new(registry),
            backend: Arc::new(Slot::new(Arc::new(NotImplementedBackend::default()))),
            engine: Slot::new(Arc::new(IdleEngine)),
            persist: Slot::new(Arc::new(NoPersist)),
            editor: Arc::new(Slot::new(Arc::new(NoEditor))),
            players: Arc::new(Slot::new(Arc::new(NoPlayers))),
            resolver: Arc::new(Slot::new(Arc::new(NoPlaceholders))),
            colors: Arc::new(Slot::new(Arc::new(HexColors))),
            animations: Arc::new(Slot::new(Arc::new(NoAnimations))),
            items: Arc::new(Slot::new(Arc::new(NoItems))),
            displays: Arc::new(DisplayHub::new()),
            sessions: Arc::new(Mutex::new(SessionTable::default())),
            clicks: ClickIndex::default(),
            cooldown: Arc::new(Mutex::new(ClickCooldown::default())),
            tick: Arc::new(Mutex::new(TickState::default())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Defaults;
    use crate::model::{Hologram, Location, PlayerId};
    use crate::render::backend::RecordingBackend;

    #[test]
    fn runtime_registers_the_loaded_holograms() {
        let mut core = Core::in_memory();
        core.holograms.push(Hologram::new(
            "a",
            Location::new("w", 0.0, 0.0, 0.0),
            &Defaults::default(),
        ));
        let rt = Runtime::new(Arc::new(core));
        assert_eq!(rt.registry.names(), vec!["a"]);
    }

    #[test]
    fn the_backend_slot_can_be_replaced() {
        let rt = Runtime::new(Arc::new(Core::in_memory()));
        assert!(rt.backend.get().remove(PlayerId(1), &[1]).is_err());
        let rec = Arc::new(RecordingBackend::default());
        rt.backend.set(rec.clone());
        rt.backend.get().remove(PlayerId(1), &[1]).unwrap();
        assert_eq!(rec.take().len(), 1);
    }

    #[test]
    fn engine_and_players_start_idle() {
        let rt = Runtime::new(Arc::new(Core::in_memory()));
        assert!(rt.engine.get().reload().is_err());
        assert!(rt.players.get().online_names().is_empty());
    }
}
