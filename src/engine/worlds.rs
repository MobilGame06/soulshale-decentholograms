//! World handle -> world name.
//!
//! The SDK reports a player's world as a handle (`index`, `generation`) and can only turn a
//! name into a handle (`World::find`), never the reverse without unsafe string reads. Holograms
//! store world names, so the player directory keeps this table: it learns names from world load
//! events and by looking up the names the holograms use. Unknown handles are retried only every
//! [`RETRY_EVERY`] questions so a world nobody named does not cost a lookup per player per tick.

use std::collections::HashMap;

/// A world handle as the SDK reports it: `(index, generation)`.
pub type WorldKey = (u32, u32);

/// A miss is retried every this many questions about the same handle.
pub const RETRY_EVERY: u32 = 20;

/// The table.
#[derive(Debug, Default)]
pub struct WorldNames {
    names: HashMap<WorldKey, String>,
    misses: HashMap<WorldKey, u32>,
}

impl WorldNames {
    /// Records a name (a world load event, a successful lookup).
    pub fn learn(&mut self, key: WorldKey, name: &str) {
        self.names.insert(key, name.to_owned());
        self.misses.remove(&key);
    }

    /// Forgets a handle (a world unload event).
    pub fn forget(&mut self, key: WorldKey) {
        self.names.remove(&key);
        self.misses.remove(&key);
    }

    /// The name of a handle. On a miss `candidates` (names worth trying: the worlds of the
    /// holograms, the default worlds) are looked up with `find`; every handle found is learnt.
    pub fn resolve(
        &mut self,
        key: WorldKey,
        candidates: &dyn Fn() -> Vec<String>,
        find: &dyn Fn(&str) -> Option<WorldKey>,
    ) -> Option<String> {
        if let Some(n) = self.names.get(&key) {
            return Some(n.clone());
        }
        let misses = self.misses.entry(key).or_insert(0);
        let attempt = (*misses).is_multiple_of(RETRY_EVERY);
        *misses = misses.saturating_add(1);
        if !attempt {
            return None;
        }
        for name in candidates() {
            if let Some(found) = find(&name) {
                self.names.entry(found).or_insert_with(|| name.clone());
                self.misses.remove(&found);
            }
        }
        self.names.get(&key).cloned()
    }

    /// Number of known names.
    #[must_use]
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// Whether no name is known.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn find(name: &str) -> Option<WorldKey> {
        match name {
            "world" => Some((0, 1)),
            "nether" => Some((1, 1)),
            _ => None,
        }
    }

    #[test]
    fn learns_by_lookup_and_caches() {
        let mut w = WorldNames::default();
        let calls = Cell::new(0);
        let cands = || {
            calls.set(calls.get() + 1);
            vec!["world".to_owned(), "nether".to_owned(), "ghost".to_owned()]
        };
        assert_eq!(w.resolve((1, 1), &cands, &find).as_deref(), Some("nether"));
        // Both found worlds are known now; no more lookups.
        assert_eq!(w.resolve((0, 1), &cands, &find).as_deref(), Some("world"));
        assert_eq!(calls.get(), 1);
        assert_eq!(w.len(), 2);
    }

    #[test]
    fn misses_are_throttled_and_retried() {
        let mut w = WorldNames::default();
        let calls = Cell::new(0);
        let cands = || {
            calls.set(calls.get() + 1);
            vec!["ghost".to_owned()]
        };
        for _ in 0..RETRY_EVERY {
            assert_eq!(w.resolve((9, 9), &cands, &find), None);
        }
        assert_eq!(calls.get(), 1);
        assert_eq!(w.resolve((9, 9), &cands, &find), None);
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn events_teach_and_unload_forgets() {
        let mut w = WorldNames::default();
        w.learn((5, 2), "lobby");
        let none = || Vec::new();
        assert_eq!(w.resolve((5, 2), &none, &find).as_deref(), Some("lobby"));
        w.forget((5, 2));
        assert_eq!(w.resolve((5, 2), &none, &find), None);
        assert!(w.is_empty());
    }

    #[test]
    fn a_new_generation_is_a_different_world() {
        let mut w = WorldNames::default();
        w.learn((5, 2), "a");
        let none = || Vec::new();
        assert_eq!(w.resolve((5, 3), &none, &find), None);
    }
}
