//! Per (hologram, viewer) state: the page the viewer sees and the entities spawned for them.

use std::collections::HashMap;

use super::backend::EntityId;
use super::shape::PageShape;
use crate::model::PlayerId;

/// One spawned line entity.
#[derive(Debug, Clone, PartialEq)]
pub struct LineEntity {
    /// Index of the line on the page.
    pub line: usize,
    /// Entity id (a content line may use more than one in later work packages).
    pub id: EntityId,
    /// The text last sent, to skip identical updates.
    pub last_text: Option<String>,
}

/// What one viewer has of one hologram.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ViewerSession {
    /// The page shown (0-based).
    pub page: usize,
    /// Spawned line entities.
    pub lines: Vec<LineEntity>,
    /// The hitbox entity of the page, if spawned.
    pub hitbox: Option<EntityId>,
    /// The geometry the entities were spawned with (set by [`super::compose::compose_page`]);
    /// compared with a fresh shape after an edit to decide between respawn and teleport.
    pub shape: Option<PageShape>,
}

impl ViewerSession {
    /// Every entity id the viewer has for this hologram.
    #[must_use]
    pub fn entity_ids(&self) -> Vec<EntityId> {
        self.lines.iter().map(|l| l.id).chain(self.hitbox).collect()
    }
}

/// The table of sessions. Owned by the engine behind one lock; pure and unit tested.
#[derive(Debug, Default)]
pub struct SessionTable {
    map: HashMap<(String, PlayerId), ViewerSession>,
}

impl SessionTable {
    /// The session of a viewer for a hologram.
    #[must_use]
    pub fn get(&self, hologram: &str, viewer: PlayerId) -> Option<&ViewerSession> {
        self.map.get(&(hologram.to_owned(), viewer))
    }

    /// The session, created empty when missing.
    pub fn ensure(&mut self, hologram: &str, viewer: PlayerId) -> &mut ViewerSession {
        self.map.entry((hologram.to_owned(), viewer)).or_default()
    }

    /// Removes and returns one session.
    pub fn remove(&mut self, hologram: &str, viewer: PlayerId) -> Option<ViewerSession> {
        self.map.remove(&(hologram.to_owned(), viewer))
    }

    /// Removes every session of a viewer (quit, world change); returns them with their hologram.
    pub fn remove_viewer(&mut self, viewer: PlayerId) -> Vec<(String, ViewerSession)> {
        let keys: Vec<_> = self
            .map
            .keys()
            .filter(|(_, v)| *v == viewer)
            .cloned()
            .collect();
        keys.into_iter()
            .filter_map(|k| self.map.remove(&k).map(|s| (k.0, s)))
            .collect()
    }

    /// Removes every session of a hologram (delete, reload); returns them with their viewer.
    pub fn remove_hologram(&mut self, hologram: &str) -> Vec<(PlayerId, ViewerSession)> {
        let keys: Vec<_> = self
            .map
            .keys()
            .filter(|(h, _)| h == hologram)
            .cloned()
            .collect();
        keys.into_iter()
            .filter_map(|k| self.map.remove(&k).map(|s| (k.1, s)))
            .collect()
    }

    /// Every (hologram, viewer) pair that has a session.
    #[must_use]
    pub fn keys(&self) -> Vec<(String, PlayerId)> {
        self.map.keys().cloned().collect()
    }

    /// Whether a viewer currently has the hologram spawned.
    #[must_use]
    pub fn is_shown(&self, hologram: &str, viewer: PlayerId) -> bool {
        self.get(hologram, viewer).is_some()
    }

    /// The owner of an entity id, if it belongs to a session.
    #[must_use]
    pub fn owner_of(&self, id: EntityId) -> Option<(&str, PlayerId)> {
        self.map
            .iter()
            .find(|(_, s)| s.entity_ids().contains(&id))
            .map(|((h, v), _)| (h.as_str(), *v))
    }

    /// Number of sessions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ensure_get_remove() {
        let mut t = SessionTable::default();
        let (a, b) = (PlayerId(1), PlayerId(2));
        t.ensure("h", a).page = 2;
        t.ensure("h", b);
        t.ensure("g", a);
        assert_eq!(t.get("h", a).map(|s| s.page), Some(2));
        assert!(t.is_shown("g", a) && !t.is_shown("g", b));
        assert_eq!(t.remove_viewer(a).len(), 2);
        assert_eq!(t.len(), 1);
        assert_eq!(t.remove_hologram("h").len(), 1);
        assert!(t.is_empty());
    }

    #[test]
    fn owner_lookup_covers_lines_and_hitbox() {
        let mut t = SessionTable::default();
        let s = t.ensure("h", PlayerId(9));
        s.lines.push(LineEntity {
            line: 0,
            id: 5,
            last_text: None,
        });
        s.hitbox = Some(6);
        assert_eq!(t.owner_of(5), Some(("h", PlayerId(9))));
        assert_eq!(t.owner_of(6), Some(("h", PlayerId(9))));
        assert_eq!(t.owner_of(7), None);
    }
}
