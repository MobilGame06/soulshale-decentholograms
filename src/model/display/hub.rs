//! The display registry shared by the commands, the engine and the adapter: the displays, the
//! attribute defaults, persistence, host hooks (player position, teleport, item and block
//! names) and the change queues the engine drains.
//!
//! All state sits behind locks that are never held across a call out of this module, so a
//! command handler, a scheduled task and an event handler can use one hub at the same time.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use super::DisplayHologram;
use super::defaults::AttributeDefaults;
use super::store::{self, FileDisplayStore, Spawner};
use crate::model::{Location, PlayerId, is_valid_name};

/// Saves and deletes display files.
pub trait DisplayStore: Send + Sync {
    /// Saves a display (serialising on the caller, writing wherever the store likes).
    ///
    /// # Errors
    /// A message for the user or the log.
    fn save(&self, display: &DisplayHologram) -> Result<(), String>;

    /// Deletes a display file; returns whether one existed.
    ///
    /// # Errors
    /// A message for the user or the log.
    fn delete(&self, name: &str) -> Result<bool, String>;
}

/// A store that keeps nothing (memory-only runtime and tests).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoStore;

impl DisplayStore for NoStore {
    fn save(&self, _: &DisplayHologram) -> Result<(), String> {
        Ok(())
    }

    fn delete(&self, _: &str) -> Result<bool, String> {
        Ok(false)
    }
}

/// What the commands need from the server: where a player is, moving a player, and which worlds,
/// items and blocks exist. The SDK adapter implements it; the defaults accept everything that is
/// shaped like an id and know no positions.
pub trait DisplayHost: Send + Sync {
    /// Where a player stands (or looks from, with `eye_level`), with yaw and pitch.
    fn player_location(&self, player: PlayerId, eye_level: bool) -> Option<Location>;

    /// Moves a player.
    ///
    /// # Errors
    /// A message when the player or the world is gone.
    fn teleport(&self, player: PlayerId, to: &Location) -> Result<(), String>;

    /// Whether a world is loaded.
    fn world_exists(&self, world: &str) -> bool;

    /// Whether `id` (`minecraft:stone`) is an item.
    fn is_item(&self, id: &str) -> bool;

    /// Whether `id` (without a block state) is a block.
    fn is_block(&self, id: &str) -> bool;

    /// Item ids for tab completion (may be empty).
    fn item_ids(&self) -> Vec<String>;

    /// Block ids for tab completion (may be empty).
    fn block_ids(&self) -> Vec<String>;
}

/// The default host: no positions, every well-formed id is valid.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoHost;

impl DisplayHost for NoHost {
    fn player_location(&self, _: PlayerId, _: bool) -> Option<Location> {
        None
    }

    fn teleport(&self, _: PlayerId, _: &Location) -> Result<(), String> {
        Err("teleporting is not available".to_owned())
    }

    fn world_exists(&self, _: &str) -> bool {
        true
    }

    fn is_item(&self, _: &str) -> bool {
        true
    }

    fn is_block(&self, _: &str) -> bool {
        true
    }

    fn item_ids(&self) -> Vec<String> {
        Vec::new()
    }

    fn block_ids(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Registry errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HubError {
    /// A display with that name exists.
    AlreadyExists(String),
    /// No display with that name.
    NotFound(String),
    /// The name is not `[a-zA-Z0-9_-]+`.
    InvalidName(String),
    /// The change was made in memory but the file could not be written.
    Store(String),
}

impl fmt::Display for HubError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyExists(n) => write!(f, "display `{n}` already exists"),
            Self::NotFound(n) => write!(f, "display `{n}` does not exist"),
            Self::InvalidName(n) => write!(f, "`{n}` is not a valid display name"),
            Self::Store(e) => write!(f, "could not save: {e}"),
        }
    }
}

impl std::error::Error for HubError {}

/// A player event the engine must react to (queued by event handlers, drained by the tick task).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewerEvent {
    /// The player joined: send them the displays in range.
    Join(PlayerId),
    /// The player left: forget their entities.
    Leave(PlayerId),
    /// The player respawned: the client lost its entities.
    Respawn(PlayerId),
    /// The player changed world: the client lost its entities.
    WorldChange(PlayerId),
}

#[derive(Debug, Default)]
struct Queues {
    changed: BTreeSet<String>,
    all_changed: bool,
    events: Vec<ViewerEvent>,
}

/// What the engine drains each tick.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// Displays that were created, edited, renamed or removed.
    pub names: BTreeSet<String>,
    /// Everything changed (reload): treat every display as edited.
    pub everything: bool,
}

/// The registry. Share it as `Arc<DisplayHub>`.
pub struct DisplayHub {
    displays: RwLock<BTreeMap<String, Arc<DisplayHologram>>>,
    defaults: RwLock<Arc<AttributeDefaults>>,
    store: RwLock<Arc<dyn DisplayStore>>,
    host: RwLock<Arc<dyn DisplayHost>>,
    queues: Mutex<Queues>,
    dir: RwLock<Option<PathBuf>>,
}

impl fmt::Debug for DisplayHub {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DisplayHub")
            .field("displays", &self.len())
            .finish()
    }
}

impl Default for DisplayHub {
    fn default() -> Self {
        Self {
            displays: RwLock::default(),
            defaults: RwLock::new(Arc::new(AttributeDefaults::builtin_only())),
            store: RwLock::new(Arc::new(NoStore)),
            host: RwLock::new(Arc::new(NoHost)),
            queues: Mutex::default(),
            dir: RwLock::new(None),
        }
    }
}

impl DisplayHub {
    /// An empty in-memory hub.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Points the hub at the data folder: loads `attribute-defaults.yml` (writing it first when
    /// missing) and `displays/`, and installs the file store. Returns what is worth logging.
    pub fn attach_dir(&self, dir: &Path, spawn: Spawner) -> Vec<String> {
        *self.dir.write().unwrap_or_else(PoisonError::into_inner) = Some(dir.to_path_buf());
        self.set_store(Arc::new(FileDisplayStore::new(dir, spawn)));
        self.reload()
    }

    /// Re-reads the defaults and the display files (`/dh reload`); every display counts as
    /// changed afterwards. Without a data folder only the change flag is set.
    pub fn reload(&self) -> Vec<String> {
        let dir = self
            .dir
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let mut warnings = Vec::new();
        if let Some(dir) = dir {
            let (defaults, w) = store::load_defaults(&dir);
            warnings.extend(w);
            self.set_defaults(Arc::new(defaults));
            let scan = store::scan(&dir);
            warnings.extend(scan.warnings);
            let map = scan
                .displays
                .into_iter()
                .map(|d| (d.name.clone(), Arc::new(d)))
                .collect();
            *self
                .displays
                .write()
                .unwrap_or_else(PoisonError::into_inner) = map;
        }
        self.queues
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .all_changed = true;
        warnings
    }

    /// Installs the persistence.
    pub fn set_store(&self, store: Arc<dyn DisplayStore>) {
        *self.store.write().unwrap_or_else(PoisonError::into_inner) = store;
    }

    /// Installs the server hooks.
    pub fn set_host(&self, host: Arc<dyn DisplayHost>) {
        *self.host.write().unwrap_or_else(PoisonError::into_inner) = host;
    }

    /// The server hooks.
    #[must_use]
    pub fn host(&self) -> Arc<dyn DisplayHost> {
        self.host
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Replaces the attribute defaults.
    pub fn set_defaults(&self, defaults: Arc<AttributeDefaults>) {
        *self
            .defaults
            .write()
            .unwrap_or_else(PoisonError::into_inner) = defaults;
    }

    /// The attribute defaults.
    #[must_use]
    pub fn defaults(&self) -> Arc<AttributeDefaults> {
        self.defaults
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn store(&self) -> Arc<dyn DisplayStore> {
        self.store
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn mark(&self, name: &str) {
        self.queues
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .changed
            .insert(name.to_owned());
    }

    /// All display names, sorted.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.displays
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .cloned()
            .collect()
    }

    /// One display (case sensitive, like the original).
    #[must_use]
    pub fn get(&self, name: &str) -> Option<Arc<DisplayHologram>> {
        self.displays
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .cloned()
    }

    /// All displays, sorted by name.
    #[must_use]
    pub fn all(&self) -> Vec<Arc<DisplayHologram>> {
        self.displays
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .cloned()
            .collect()
    }

    /// Number of displays.
    #[must_use]
    pub fn len(&self) -> usize {
        self.displays
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Adds a display, gives it the attribute defaults it lacks when `with_defaults`, saves it.
    ///
    /// # Errors
    /// [`HubError`]; [`HubError::Store`] means the display exists in memory anyway.
    pub fn insert(
        &self,
        mut display: DisplayHologram,
        with_defaults: bool,
    ) -> Result<Arc<DisplayHologram>, HubError> {
        if !is_valid_name(&display.name) {
            return Err(HubError::InvalidName(display.name));
        }
        if with_defaults {
            self.defaults().apply_new(&mut display);
        }
        let arc = {
            let mut m = self
                .displays
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            if m.contains_key(&display.name) {
                return Err(HubError::AlreadyExists(display.name));
            }
            let arc = Arc::new(display);
            m.insert(arc.name.clone(), arc.clone());
            arc
        };
        self.mark(&arc.name);
        self.store().save(&arc).map_err(HubError::Store)?;
        Ok(arc)
    }

    /// Edits a display (copy, change, swap), saves it and marks it changed.
    ///
    /// # Errors
    /// [`HubError::NotFound`], or [`HubError::Store`] when only the file write failed.
    pub fn update(
        &self,
        name: &str,
        edit: &mut dyn FnMut(&mut DisplayHologram),
    ) -> Result<Arc<DisplayHologram>, HubError> {
        let arc = {
            let mut m = self
                .displays
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            let current = m
                .get(name)
                .ok_or_else(|| HubError::NotFound(name.to_owned()))?;
            let mut copy = (**current).clone();
            edit(&mut copy);
            copy.name = name.to_owned();
            let arc = Arc::new(copy);
            m.insert(name.to_owned(), arc.clone());
            arc
        };
        self.mark(name);
        self.store().save(&arc).map_err(HubError::Store)?;
        Ok(arc)
    }

    /// Removes a display and its file; returns whether it existed.
    ///
    /// # Errors
    /// [`HubError::Store`] when the file could not be removed (the display is gone anyway).
    pub fn remove(&self, name: &str) -> Result<bool, HubError> {
        let existed = self
            .displays
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(name)
            .is_some();
        if existed {
            self.mark(name);
        }
        let file = self.store().delete(name).map_err(HubError::Store)?;
        Ok(existed || file)
    }

    /// Renames a display: the new file is written, the old one deleted.
    ///
    /// # Errors
    /// [`HubError`].
    pub fn rename(&self, old: &str, new: &str) -> Result<Arc<DisplayHologram>, HubError> {
        if !is_valid_name(new) {
            return Err(HubError::InvalidName(new.to_owned()));
        }
        let arc = {
            let mut m = self
                .displays
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            if m.contains_key(new) {
                return Err(HubError::AlreadyExists(new.to_owned()));
            }
            let current = m
                .remove(old)
                .ok_or_else(|| HubError::NotFound(old.to_owned()))?;
            let mut copy = (*current).clone();
            copy.name = new.to_owned();
            let arc = Arc::new(copy);
            m.insert(new.to_owned(), arc.clone());
            arc
        };
        self.mark(old);
        self.mark(new);
        let store = self.store();
        store.save(&arc).map_err(HubError::Store)?;
        store.delete(old).map_err(HubError::Store)?;
        Ok(arc)
    }

    /// Takes the queued changes.
    #[must_use]
    pub fn take_changes(&self) -> Changes {
        let mut q = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        Changes {
            names: std::mem::take(&mut q.changed),
            everything: std::mem::take(&mut q.all_changed),
        }
    }

    /// Queues a player event for the engine.
    pub fn push_event(&self, event: ViewerEvent) {
        let mut q = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        if q.events.len() < 10_000 {
            q.events.push(event);
        }
    }

    /// Takes the queued player events, oldest first.
    #[must_use]
    pub fn take_events(&self) -> Vec<ViewerEvent> {
        std::mem::take(
            &mut self
                .queues
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .events,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::{AttributeValue, DisplayKind};
    use super::*;

    fn block(name: &str) -> DisplayHologram {
        let mut d =
            DisplayHologram::new(name, DisplayKind::Block, Location::new("w", 0.0, 0.0, 0.0));
        d.block = Some("minecraft:stone".into());
        d
    }

    #[derive(Default)]
    struct Recording(Mutex<Vec<String>>);

    impl DisplayStore for Recording {
        fn save(&self, d: &DisplayHologram) -> Result<(), String> {
            self.0.lock().unwrap().push(format!("save {}", d.name));
            Ok(())
        }

        fn delete(&self, name: &str) -> Result<bool, String> {
            self.0.lock().unwrap().push(format!("delete {name}"));
            Ok(true)
        }
    }

    struct Failing;

    impl DisplayStore for Failing {
        fn save(&self, _: &DisplayHologram) -> Result<(), String> {
            Err("disk full".into())
        }

        fn delete(&self, _: &str) -> Result<bool, String> {
            Err("disk full".into())
        }
    }

    #[test]
    fn insert_applies_defaults_and_saves() {
        let hub = DisplayHub::new();
        let rec = Arc::new(Recording::default());
        hub.set_store(rec.clone());
        let d = hub.insert(block("a"), true).unwrap();
        assert!(d.attr("billboard").is_some() && d.attr("scale").is_some());
        let raw = hub.insert(block("b"), false).unwrap();
        assert!(raw.attributes.is_empty());
        assert_eq!(*rec.0.lock().unwrap(), vec!["save a", "save b"]);
        assert_eq!(hub.names(), vec!["a", "b"]);
        assert_eq!(hub.len(), 2);
    }

    #[test]
    fn insert_validates_names_and_duplicates() {
        let hub = DisplayHub::new();
        assert_eq!(
            hub.insert(block("a b"), false),
            Err(HubError::InvalidName("a b".into()))
        );
        assert_eq!(
            hub.insert(block(""), false),
            Err(HubError::InvalidName(String::new()))
        );
        hub.insert(block("a"), false).unwrap();
        assert_eq!(
            hub.insert(block("a"), false),
            Err(HubError::AlreadyExists("a".into()))
        );
        assert!(hub.get("A").is_none(), "names are case sensitive");
    }

    #[test]
    fn update_replaces_the_snapshot_and_keeps_the_name() {
        let hub = DisplayHub::new();
        let rec = Arc::new(Recording::default());
        hub.set_store(rec.clone());
        let before = hub.insert(block("a"), false).unwrap();
        let after = hub
            .update("a", &mut |d| {
                d.name = "other".into();
                d.set_attr("yaw", AttributeValue::Float(5.0));
            })
            .unwrap();
        assert_eq!(after.name, "a");
        assert!(
            before.attributes.is_empty(),
            "old snapshots stay as they were"
        );
        assert_eq!(
            hub.get("a").unwrap().attr("yaw"),
            Some(&AttributeValue::Float(5.0))
        );
        assert_eq!(
            hub.update("zz", &mut |_| {}),
            Err(HubError::NotFound("zz".into()))
        );
        assert_eq!(rec.0.lock().unwrap().len(), 2);
    }

    #[test]
    fn rename_and_remove_touch_both_files() {
        let hub = DisplayHub::new();
        let rec = Arc::new(Recording::default());
        hub.set_store(rec.clone());
        hub.insert(block("a"), false).unwrap();
        hub.insert(block("b"), false).unwrap();
        rec.0.lock().unwrap().clear();
        assert_eq!(
            hub.rename("a", "b"),
            Err(HubError::AlreadyExists("b".into()))
        );
        assert_eq!(
            hub.rename("a", "x y"),
            Err(HubError::InvalidName("x y".into()))
        );
        assert_eq!(hub.rename("q", "r"), Err(HubError::NotFound("q".into())));
        let r = hub.rename("a", "c").unwrap();
        assert_eq!(r.name, "c");
        assert_eq!(hub.names(), vec!["b", "c"]);
        assert_eq!(*rec.0.lock().unwrap(), vec!["save c", "delete a"]);
        assert_eq!(hub.remove("c"), Ok(true));
        assert_eq!(hub.names(), vec!["b"]);
        assert_eq!(hub.remove("nope"), Ok(true)); // the recording store claims a file existed
        assert_eq!(DisplayHub::new().remove("nope"), Ok(false));
    }

    #[test]
    fn a_failing_store_keeps_the_change_in_memory() {
        let hub = DisplayHub::new();
        hub.set_store(Arc::new(Failing));
        assert_eq!(
            hub.insert(block("a"), false),
            Err(HubError::Store("disk full".into()))
        );
        assert!(hub.get("a").is_some());
        assert_eq!(
            hub.update("a", &mut |_| {}),
            Err(HubError::Store("disk full".into()))
        );
        assert_eq!(hub.remove("a"), Err(HubError::Store("disk full".into())));
        assert!(hub.get("a").is_none());
    }

    #[test]
    fn changes_are_queued_and_drained_once() {
        let hub = DisplayHub::new();
        hub.insert(block("a"), false).unwrap();
        hub.update("a", &mut |_| {}).unwrap();
        hub.rename("a", "b").unwrap();
        let c = hub.take_changes();
        assert_eq!(c.names.iter().cloned().collect::<Vec<_>>(), vec!["a", "b"]);
        assert!(!c.everything);
        assert_eq!(hub.take_changes(), Changes::default());
    }

    #[test]
    fn viewer_events_keep_their_order() {
        let hub = DisplayHub::new();
        hub.push_event(ViewerEvent::Join(PlayerId(1)));
        hub.push_event(ViewerEvent::Leave(PlayerId(1)));
        assert_eq!(
            hub.take_events(),
            vec![
                ViewerEvent::Join(PlayerId(1)),
                ViewerEvent::Leave(PlayerId(1))
            ]
        );
        assert!(hub.take_events().is_empty());
        for i in 0..20_000 {
            hub.push_event(ViewerEvent::Join(PlayerId(i)));
        }
        assert_eq!(hub.take_events().len(), 10_000);
    }

    #[test]
    fn attach_dir_loads_files_defaults_and_reloads() {
        let dir = std::env::temp_dir().join(format!("dh-wp9-hub-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("displays")).unwrap();
        std::fs::write(
            dir.join("displays").join("pre.yml"),
            "type: BLOCK\nlocation: {world: w, x: 0, y: 0, z: 0}\nblock: minecraft:stone\n",
        )
        .unwrap();
        let hub = DisplayHub::new();
        let w = hub.attach_dir(&dir, store::inline_spawner());
        assert!(w.is_empty(), "{w:?}");
        assert!(dir.join("attribute-defaults.yml").exists());
        assert_eq!(hub.names(), vec!["pre"]);
        assert!(hub.take_changes().everything);
        hub.insert(block("made"), true).unwrap();
        assert!(dir.join("displays").join("made.yml").exists());
        std::fs::write(
            dir.join("displays").join("pre.yml"),
            "type: BLOCK\nlocation: {world: w, x: 5, y: 0, z: 0}\nblock: minecraft:dirt\n",
        )
        .unwrap();
        hub.reload();
        assert_eq!(
            hub.get("pre").unwrap().block.as_deref(),
            Some("minecraft:dirt")
        );
        assert_eq!(hub.names(), vec!["made", "pre"]);
        assert!(hub.take_changes().everything);
        hub.remove("made").unwrap();
        assert!(!dir.join("displays").join("made.yml").exists());
    }

    #[test]
    fn the_default_host_knows_nothing_but_accepts_ids() {
        let h = NoHost;
        assert!(h.player_location(PlayerId(1), false).is_none());
        assert!(
            h.teleport(PlayerId(1), &Location::new("w", 0.0, 0.0, 0.0))
                .is_err()
        );
        assert!(h.is_item("minecraft:x") && h.is_block("minecraft:x") && h.world_exists("w"));
    }
}
