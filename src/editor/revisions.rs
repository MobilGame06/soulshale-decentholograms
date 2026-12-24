//! Revisions: a global counter and one counter per hologram, so the editor can see changes made
//! by commands, by other editors and by a reload.
//!
//! The registry swaps an `Arc` for every edit (see `contracts::MemoryRegistry`), so a change is
//! found by comparing the pointers of the current snapshots with the ones seen last. That catches
//! every writer without a hook in each of them: commands, the editor's own apply, a file reload.
//! [`Revisions::sync`] does the comparison; the apply path and the pollers call it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::contracts::HologramView;
use crate::model::Hologram;

/// Remembered revisions of holograms that are gone (so a re-created name keeps counting up).
const MAX_TOMBSTONES: usize = 4096;

#[derive(Debug)]
struct Entry {
    rev: u64,
    seen: Option<Arc<Hologram>>,
    /// Global revision of the last change (or removal).
    at: u64,
}

#[derive(Debug, Default)]
struct Inner {
    global: u64,
    entries: HashMap<String, Entry>,
    primed: bool,
}

/// The revision table.
#[derive(Debug, Default)]
pub struct Revisions {
    inner: Mutex<Inner>,
}

/// What changed after a revision.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Changes {
    /// The current global revision.
    pub revision: u64,
    /// Holograms created or changed, sorted.
    pub changed: Vec<String>,
    /// Holograms removed (and not back again), sorted.
    pub removed: Vec<String>,
}

fn lock(m: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Revisions {
    /// Compares the registry with what was seen last; returns the global revision.
    pub fn sync(&self, registry: &dyn HologramView) -> u64 {
        let all = registry.all();
        let mut g = lock(&self.inner);
        let first = !g.primed;
        g.primed = true;
        let mut present: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut bumps = 0u64;
        for h in &all {
            present.insert(h.name.as_str());
            let changed = match g.entries.get(&h.name) {
                Some(Entry { seen: Some(s), .. }) => !Arc::ptr_eq(s, h),
                _ => true,
            };
            if !changed {
                continue;
            }
            if !first {
                bumps += 1;
            }
            let at = g.global + bumps;
            let e = g.entries.entry(h.name.clone()).or_insert(Entry {
                rev: 0,
                seen: None,
                at,
            });
            e.rev += 1;
            e.seen = Some(Arc::clone(h));
            e.at = at;
        }
        let gone: Vec<String> = g
            .entries
            .iter()
            .filter(|(n, e)| e.seen.is_some() && !present.contains(n.as_str()))
            .map(|(n, _)| n.clone())
            .collect();
        for n in gone {
            bumps += 1;
            let at = g.global + bumps;
            if let Some(e) = g.entries.get_mut(&n) {
                e.seen = None;
                e.at = at;
            }
        }
        g.global += bumps;
        if g.entries.len() > MAX_TOMBSTONES {
            let mut dead: Vec<(u64, String)> = g
                .entries
                .iter()
                .filter(|(_, e)| e.seen.is_none())
                .map(|(n, e)| (e.at, n.clone()))
                .collect();
            dead.sort();
            let excess = g.entries.len() - MAX_TOMBSTONES;
            for (_, n) in dead.into_iter().take(excess) {
                g.entries.remove(&n);
            }
        }
        g.global
    }

    /// The current global revision (without a comparison).
    #[must_use]
    pub fn global(&self) -> u64 {
        lock(&self.inner).global
    }

    /// The revision of a hologram that exists.
    #[must_use]
    pub fn of(&self, name: &str) -> Option<u64> {
        lock(&self.inner)
            .entries
            .get(name)
            .filter(|e| e.seen.is_some())
            .map(|e| e.rev)
    }

    /// The last revision a name had, also after the hologram was removed.
    #[must_use]
    pub fn last_known(&self, name: &str) -> Option<u64> {
        lock(&self.inner).entries.get(name).map(|e| e.rev)
    }

    /// What changed after `since`.
    #[must_use]
    pub fn since(&self, since: u64) -> Changes {
        let g = lock(&self.inner);
        let mut changed = Vec::new();
        let mut removed = Vec::new();
        for (n, e) in &g.entries {
            if e.at <= since {
                continue;
            }
            if e.seen.is_some() {
                changed.push(n.clone());
            } else {
                removed.push(n.clone());
            }
        }
        changed.sort();
        removed.sort();
        Changes {
            revision: g.global,
            changed,
            removed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Defaults;
    use crate::contracts::{HologramEdit, MemoryRegistry};
    use crate::model::Location;

    fn h(name: &str) -> Hologram {
        Hologram::new(
            name,
            Location::new("w", 0.0, 0.0, 0.0),
            &Defaults::default(),
        )
    }

    #[test]
    fn the_first_sync_primes_without_counting() {
        let reg = MemoryRegistry::default();
        reg.insert(h("a")).unwrap();
        reg.insert(h("b")).unwrap();
        let r = Revisions::default();
        assert_eq!(r.sync(&reg), 0);
        assert_eq!(r.of("a"), Some(1));
        assert_eq!(r.since(0), Changes::default());
        assert_eq!(r.sync(&reg), 0, "no change, no bump");
    }

    #[test]
    fn edits_bump_the_hologram_and_the_global_counter() {
        let reg = MemoryRegistry::default();
        reg.insert(h("a")).unwrap();
        let r = Revisions::default();
        r.sync(&reg);
        reg.update("a", &mut |x| x.enabled = false).unwrap();
        assert_eq!(r.sync(&reg), 1);
        assert_eq!(r.of("a"), Some(2));
        reg.update("a", &mut |x| x.enabled = true).unwrap();
        r.sync(&reg);
        assert_eq!(r.of("a"), Some(3));
        let c = r.since(1);
        assert_eq!(c.changed, vec!["a"]);
        assert_eq!(c.revision, 2);
        assert!(r.since(2).changed.is_empty());
    }

    #[test]
    fn create_remove_and_rename_are_seen() {
        let reg = MemoryRegistry::default();
        let r = Revisions::default();
        r.sync(&reg);
        reg.insert(h("a")).unwrap();
        reg.insert(h("b")).unwrap();
        r.sync(&reg);
        assert_eq!(r.since(0).changed, vec!["a", "b"]);
        reg.rename("a", "c").unwrap();
        reg.remove("b");
        r.sync(&reg);
        let c = r.since(2);
        assert_eq!(c.changed, vec!["c"]);
        assert_eq!(c.removed, vec!["a", "b"]);
        assert_eq!(r.of("a"), None);
    }

    #[test]
    fn a_recreated_name_keeps_counting_and_is_not_reported_removed() {
        let reg = MemoryRegistry::default();
        reg.insert(h("a")).unwrap();
        let r = Revisions::default();
        r.sync(&reg);
        reg.remove("a");
        r.sync(&reg);
        let before = r.global();
        reg.insert(h("a")).unwrap();
        r.sync(&reg);
        assert_eq!(r.of("a"), Some(2));
        let c = r.since(before - 1);
        assert_eq!(c.changed, vec!["a"]);
        assert!(c.removed.is_empty());
    }

    #[test]
    fn a_reload_that_swaps_every_snapshot_bumps_every_hologram() {
        let reg = MemoryRegistry::default();
        reg.insert(h("a")).unwrap();
        reg.insert(h("b")).unwrap();
        let r = Revisions::default();
        r.sync(&reg);
        reg.clear();
        reg.insert(h("a")).unwrap();
        reg.insert(h("b")).unwrap();
        assert_eq!(r.sync(&reg), 2);
        assert_eq!(r.since(0).changed, vec!["a", "b"]);
    }

    #[test]
    fn tombstones_are_bounded() {
        let reg = MemoryRegistry::default();
        let r = Revisions::default();
        r.sync(&reg);
        for i in 0..(MAX_TOMBSTONES + 50) {
            let name = format!("h{i}");
            reg.insert(h(&name)).unwrap();
            r.sync(&reg);
            reg.remove(&name);
            r.sync(&reg);
        }
        assert!(lock(&r.inner).entries.len() <= MAX_TOMBSTONES + 1);
    }
}
