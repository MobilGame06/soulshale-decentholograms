//! World aware loading: files of worlds that are not loaded yet wait in a deferral table and are
//! loaded when their world loads; holograms of an unloading world are disabled (cause
//! `WORLD_UNLOAD`) and enabled again when it loads. Pure over the registry, the engine and a
//! [`WorldProbe`]; `host/world.rs` feeds it the SDK events.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::reload::{self, Reloaded};
use super::repo::{self, Deferred, WorldProbe};
use super::service::FilePersist;
use crate::config::Defaults;
use crate::contracts::{EditError, EngineControl, HologramEdit};

/// What a world load did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct WorldLoaded {
    /// Holograms loaded from deferred files.
    pub loaded: Vec<String>,
    /// Holograms enabled again.
    pub enabled: Vec<String>,
    /// Problems to log.
    pub warnings: Vec<String>,
}

/// A world UUID in the usual text form (`123e4567-e89b-12d3-a456-426614174000`).
#[must_use]
pub fn uuid_text(v: u128) -> String {
    let h = format!("{v:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

/// Whether a location's world text is a world UUID (36 characters, 4 dashes).
#[must_use]
pub fn looks_like_uuid(text: &str) -> bool {
    text.len() == 36 && text.bytes().filter(|b| *b == b'-').count() == 4
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The deferral table plus the world rules.
pub struct WorldSync {
    dir: PathBuf,
    persist: Arc<FilePersist>,
    deferred: Mutex<BTreeMap<String, Vec<Deferred>>>,
    defaults: Mutex<Defaults>,
}

impl std::fmt::Debug for WorldSync {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorldSync")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

impl WorldSync {
    /// A table starting with the files the first scan deferred.
    #[must_use]
    pub fn new(
        persist: Arc<FilePersist>,
        defaults: Defaults,
        deferred: BTreeMap<String, Vec<Deferred>>,
    ) -> WorldSync {
        WorldSync {
            dir: persist.dir().to_owned(),
            persist,
            deferred: Mutex::new(deferred),
            defaults: Mutex::new(defaults),
        }
    }

    /// Number of files waiting for a world.
    #[must_use]
    pub fn deferred_count(&self) -> usize {
        lock(&self.deferred).values().map(Vec::len).sum()
    }

    /// Whether no hologram is waiting for a world to load again after an unload.
    #[must_use]
    pub fn persist_world_disabled_is_empty(&self) -> bool {
        self.persist.world_disabled().is_empty()
    }

    /// Writes the queued saves now (shutdown).
    pub fn flush(&self) {
        self.persist.flush();
    }

    /// The worlds files are waiting for.
    #[must_use]
    pub fn waiting_worlds(&self) -> Vec<String> {
        lock(&self.deferred).keys().cloned().collect()
    }

    /// A world was loaded: loads the deferred files of every world `probe` now knows and
    /// enables the holograms an unload had disabled. Reads files, so call it off the game thread.
    pub fn world_loaded(
        &self,
        probe: &dyn WorldProbe,
        registry: &dyn HologramEdit,
        engine: &dyn EngineControl,
    ) -> WorldLoaded {
        let mut out = WorldLoaded::default();
        let ready: Vec<Deferred> = {
            let mut table = lock(&self.deferred);
            let keys: Vec<String> = table
                .keys()
                .filter(|w| probe.is_loaded(w))
                .cloned()
                .collect();
            keys.into_iter()
                .filter_map(|k| table.remove(&k))
                .flatten()
                .collect()
        };
        if !ready.is_empty() {
            let defaults = lock(&self.defaults).clone();
            let (holograms, warnings) = repo::load_deferred(&ready, &defaults);
            out.warnings = warnings;
            for h in holograms {
                let name = h.name.clone();
                match registry.insert(h) {
                    Ok(_) => {
                        engine.refresh(&name);
                        out.loaded.push(name);
                    }
                    Err(e) => out.warnings.push(format!("{name}: not registered: {e}")),
                }
            }
        }
        for name in self.persist.world_disabled() {
            let Some(h) = registry.get(&name) else {
                self.persist.clear_world_disabled(&name);
                continue;
            };
            if !probe.is_loaded(&h.location.world) {
                continue;
            }
            self.persist.clear_world_disabled(&name);
            if h.enabled {
                continue;
            }
            match registry.update(&name, &mut |x| x.enabled = true) {
                Ok(_) => {
                    engine.refresh(&name);
                    out.enabled.push(name);
                }
                Err(EditError::NotFound(_)) => {}
                Err(e) => out.warnings.push(format!("{name}: {e}")),
            }
        }
        out
    }

    /// A world is about to unload: every enabled hologram whose location `belongs` to it is
    /// disabled (in memory only; the file keeps `enabled: true`) and removed from the viewers.
    /// Returns the names.
    pub fn world_unloading(
        &self,
        belongs: &dyn Fn(&str) -> bool,
        registry: &dyn HologramEdit,
        engine: &dyn EngineControl,
    ) -> Vec<String> {
        let mut names = Vec::new();
        for h in registry.all() {
            if !h.enabled || !belongs(&h.location.world) {
                continue;
            }
            // Mark first: a save racing with the disable must already write `enabled: true`.
            self.persist.mark_world_disabled(&h.name);
            if registry.update(&h.name, &mut |x| x.enabled = false).is_ok() {
                engine.hide_everywhere(&h.name);
                names.push(h.name.clone());
            } else {
                self.persist.clear_world_disabled(&h.name);
            }
        }
        names
    }

    /// `/dh reload` for the holograms: writes queued saves, scans the folder again with the new
    /// defaults, swaps the registry content and rebuilds the deferral table. The caller removes
    /// `removed` and re-renders `present` through the engine.
    pub fn reload(
        &self,
        defaults: &Defaults,
        probe: &dyn WorldProbe,
        registry: &dyn HologramEdit,
    ) -> Reloaded {
        self.persist.flush();
        let scan = repo::scan(&self.dir, defaults, probe);
        *lock(&self.deferred) = scan.deferred.clone();
        *lock(&self.defaults) = defaults.clone();
        self.persist.reindex();
        self.persist.clear_all_world_disabled();
        reload::apply(registry, scan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contracts::{HologramView, MemoryRegistry, Persist};
    use crate::model::{Hologram, Location, PlayerId};
    use crate::store::service::{InlineExecutor, LogSink};
    use std::fs;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[derive(Default)]
    struct SpyEngine {
        calls: Mutex<Vec<String>>,
    }

    impl EngineControl for SpyEngine {
        fn show_page(
            &self,
            _: PlayerId,
            _: &str,
            _: usize,
        ) -> Result<(), crate::contracts::EngineError> {
            Ok(())
        }
        fn page_of(&self, _: PlayerId, _: &str) -> usize {
            0
        }
        fn refresh(&self, h: &str) {
            lock(&self.calls).push(format!("refresh {h}"));
        }
        fn hide_everywhere(&self, h: &str) {
            lock(&self.calls).push(format!("hide {h}"));
        }
        fn reload(&self) -> Result<(), crate::contracts::EngineError> {
            Ok(())
        }
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dh-ws-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("holograms")).unwrap();
        dir
    }

    fn quiet() -> LogSink {
        Arc::new(|_| {})
    }

    fn setup(tag: &str) -> (PathBuf, Arc<FilePersist>) {
        let dir = scratch(tag);
        let p = FilePersist::new(&dir, Arc::new(InlineExecutor), quiet());
        (dir, p)
    }

    fn put(dir: &std::path::Path, name: &str, world: &str) {
        fs::write(
            dir.join(format!("holograms/{name}.yml")),
            format!("location: {world}:1:2:3\npages:\n- lines:\n  - content: {name}\n"),
        )
        .unwrap();
    }

    #[test]
    fn uuid_text_and_detection() {
        let t = uuid_text(0x123e_4567_e89b_12d3_a456_4266_1417_4000);
        assert_eq!(t, "123e4567-e89b-12d3-a456-426614174000");
        assert!(looks_like_uuid(&t));
        assert!(!looks_like_uuid("world"));
        assert!(!looks_like_uuid(&"a".repeat(36)));
        assert_eq!(uuid_text(0), "00000000-0000-0000-0000-000000000000");
    }

    #[test]
    fn deferred_files_load_when_their_world_appears() {
        let (dir, persist) = setup("defer");
        put(&dir, "a", "end");
        put(&dir, "b", "world");
        let d = Defaults::default();
        let loaded_end = AtomicBool::new(false);
        let probe = |w: &str| w == "world" || (w == "end" && loaded_end.load(Ordering::SeqCst));
        let scan = repo::scan(&dir, &d, &probe);
        assert_eq!(scan.holograms.len(), 1);
        let sync = WorldSync::new(persist, d, scan.deferred);
        assert_eq!(sync.deferred_count(), 1);
        assert_eq!(sync.waiting_worlds(), vec!["end"]);
        let reg = MemoryRegistry::default();
        let engine = SpyEngine::default();
        // The wrong world loads: nothing happens.
        assert_eq!(
            sync.world_loaded(&probe, &reg, &engine),
            WorldLoaded::default()
        );
        loaded_end.store(true, Ordering::SeqCst);
        let r = sync.world_loaded(&probe, &reg, &engine);
        assert_eq!(r.loaded, vec!["a"]);
        assert_eq!(reg.names(), vec!["a"]);
        assert_eq!(*lock(&engine.calls), vec!["refresh a"]);
        assert_eq!(sync.deferred_count(), 0);
        // A second event finds nothing more.
        assert!(sync.world_loaded(&probe, &reg, &engine).loaded.is_empty());
    }

    #[test]
    fn a_deferred_file_that_turned_bad_is_a_warning() {
        let (dir, persist) = setup("badlate");
        put(&dir, "a", "end");
        let d = Defaults::default();
        let scan = repo::scan(&dir, &d, &|_: &str| false);
        let sync = WorldSync::new(persist, d, scan.deferred);
        fs::write(dir.join("holograms/a.yml"), "location: [").unwrap();
        let reg = MemoryRegistry::default();
        let r = sync.world_loaded(&|_: &str| true, &reg, &SpyEngine::default());
        assert!(r.loaded.is_empty());
        assert_eq!(r.warnings.len(), 1);
    }

    #[test]
    fn unload_disables_in_memory_and_load_enables_again() {
        let (dir, persist) = setup("unload");
        let d = Defaults::default();
        let sync = WorldSync::new(persist.clone(), d.clone(), BTreeMap::new());
        let reg = MemoryRegistry::default();
        let engine = SpyEngine::default();
        reg.insert(Hologram::new(
            "n",
            Location::new("nether", 0.0, 0.0, 0.0),
            &d,
        ))
        .unwrap();
        reg.insert(Hologram::new(
            "o",
            Location::new("world", 0.0, 0.0, 0.0),
            &d,
        ))
        .unwrap();
        let mut off = Hologram::new("off", Location::new("nether", 0.0, 0.0, 0.0), &d);
        off.enabled = false;
        reg.insert(off).unwrap();

        let names = sync.world_unloading(&|w: &str| w == "nether", &reg, &engine);
        assert_eq!(names, vec!["n"]);
        assert!(!reg.get("n").unwrap().enabled);
        assert!(reg.get("o").unwrap().enabled);
        assert_eq!(*lock(&engine.calls), vec!["hide n"]);
        assert_eq!(persist.world_disabled(), vec!["n"]);

        // An edit saved meanwhile keeps `enabled: true` on disk.
        persist.save(&reg.get("n").unwrap()).unwrap();
        let text = fs::read_to_string(dir.join("holograms/n.yml")).unwrap();
        assert!(text.contains("enabled: true"), "{text}");

        let r = sync.world_loaded(&|_: &str| true, &reg, &engine);
        assert_eq!(r.enabled, vec!["n"]);
        assert!(reg.get("n").unwrap().enabled);
        assert!(
            !reg.get("off").unwrap().enabled,
            "disabled by the owner stays off"
        );
        assert!(persist.world_disabled().is_empty());
        assert_eq!(lock(&engine.calls).last().unwrap(), "refresh n");
    }

    #[test]
    fn enabling_waits_until_the_holograms_own_world_is_loaded() {
        let (_dir, persist) = setup("partial");
        let d = Defaults::default();
        let sync = WorldSync::new(persist.clone(), d.clone(), BTreeMap::new());
        let reg = MemoryRegistry::default();
        let engine = SpyEngine::default();
        reg.insert(Hologram::new(
            "n",
            Location::new("nether", 0.0, 0.0, 0.0),
            &d,
        ))
        .unwrap();
        sync.world_unloading(&|w: &str| w == "nether", &reg, &engine);
        let r = sync.world_loaded(&|w: &str| w == "world", &reg, &engine);
        assert!(r.enabled.is_empty());
        assert_eq!(persist.world_disabled(), vec!["n"]);
        let r = sync.world_loaded(&|_: &str| true, &reg, &engine);
        assert_eq!(r.enabled, vec!["n"]);
    }

    #[test]
    fn a_removed_hologram_loses_its_mark() {
        let (_dir, persist) = setup("removed");
        let d = Defaults::default();
        let sync = WorldSync::new(persist.clone(), d.clone(), BTreeMap::new());
        let reg = MemoryRegistry::default();
        let engine = SpyEngine::default();
        reg.insert(Hologram::new("n", Location::new("x", 0.0, 0.0, 0.0), &d))
            .unwrap();
        sync.world_unloading(&|_: &str| true, &reg, &engine);
        reg.remove("n");
        let r = sync.world_loaded(&|_: &str| true, &reg, &engine);
        assert!(r.enabled.is_empty());
        assert!(persist.world_disabled().is_empty());
    }

    #[test]
    fn reload_rescans_flushes_and_rebuilds_the_table() {
        let (dir, persist) = setup("reload");
        let d = Defaults::default();
        put(&dir, "a", "world");
        put(&dir, "far", "end");
        let probe = |w: &str| w == "world";
        let scan = repo::scan(&dir, &d, &probe);
        let sync = WorldSync::new(persist.clone(), d.clone(), scan.deferred.clone());
        let reg = MemoryRegistry::default();
        reload::apply(&reg, scan);
        assert_eq!(reg.names(), vec!["a"]);

        // An edit that was queued only (not yet on disk) must survive the reload.
        let mut edited = (*reg.get("a").unwrap()).clone();
        edited.pages[0].lines[0].content = "edited".to_owned();
        persist.save(&edited).unwrap();
        // A new file appears by hand, an old one disappears.
        put(&dir, "b", "world");
        fs::remove_file(dir.join("holograms/far.yml")).unwrap();
        let rep = sync.reload(&d, &probe, &reg);
        assert_eq!(rep.present, vec!["a", "b"]);
        assert_eq!(rep.deferred, 0);
        assert_eq!(reg.get("a").unwrap().pages[0].lines[0].content, "edited");
        assert_eq!(sync.deferred_count(), 0);
        // The new file is known to the persistence (delete finds it).
        assert!(persist.delete("b").unwrap());
    }
}
