//! Diff of two renderings of one page: decides whether the entities a viewer already has can be
//! changed in place (teleport + metadata updates) or must be respawned.
//!
//! Editing a line, moving a hologram or switching to a page of the same shape should not make
//! the hologram flicker, so the engine first tries [`plan`]. A respawn is needed when the entity
//! count or kinds differ, or when a metadata kind that the old entity had is missing in the new
//! one (a metadata value cannot be "unset" over the wire).

use std::mem::discriminant;

use crate::render::backend::{EntitySpawn, Meta};

/// The in-place change of one entity.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EntityChange {
    /// Move the entity to the new position and rotation.
    pub teleport: bool,
    /// Metadata that differs from the old one.
    pub meta: Vec<Meta>,
}

impl EntityChange {
    /// Whether nothing changed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.teleport && self.meta.is_empty()
    }
}

/// The result of comparing old and new entities.
#[derive(Debug, Clone, PartialEq)]
pub enum DiffPlan {
    /// Change the old entities in place; one entry per entity, in order.
    InPlace(Vec<EntityChange>),
    /// Remove the old entities and spawn the new ones.
    Respawn,
}

fn same_place(a: &EntitySpawn, b: &EntitySpawn) -> bool {
    a.pos == b.pos && a.yaw.to_bits() == b.yaw.to_bits() && a.pitch.to_bits() == b.pitch.to_bits()
}

/// Compares the entities a viewer has with the ones the page renders now.
#[must_use]
pub fn plan(old: &[EntitySpawn], new: &[EntitySpawn]) -> DiffPlan {
    if old.len() != new.len() {
        return DiffPlan::Respawn;
    }
    let mut changes = Vec::with_capacity(old.len());
    for (o, n) in old.iter().zip(new) {
        if o.kind != n.kind {
            return DiffPlan::Respawn;
        }
        // A kind of metadata the old entity carries must be sent again by the new one.
        if o.meta
            .iter()
            .any(|m| !n.meta.iter().any(|x| discriminant(x) == discriminant(m)))
        {
            return DiffPlan::Respawn;
        }
        changes.push(EntityChange {
            teleport: !same_place(o, n),
            meta: n
                .meta
                .iter()
                .filter(|m| !o.meta.contains(m))
                .cloned()
                .collect(),
        });
    }
    DiffPlan::InPlace(changes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Vec3;
    use crate::render::backend::EntityKind;

    fn text(y: f64, t: &str) -> EntitySpawn {
        EntitySpawn {
            id: 0,
            kind: EntityKind::TextDisplay,
            pos: Vec3::new(0.0, y, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            meta: vec![Meta::Text(t.to_owned()), Meta::Billboard(3)],
        }
    }

    #[test]
    fn identical_pages_change_nothing() {
        let a = vec![text(1.0, "a"), text(0.7, "b")];
        match plan(&a, &a.clone()) {
            DiffPlan::InPlace(c) => assert!(c.iter().all(EntityChange::is_empty) && c.len() == 2),
            DiffPlan::Respawn => panic!("expected in place"),
        }
    }

    #[test]
    fn a_text_edit_sends_only_that_text() {
        let old = vec![text(1.0, "a"), text(0.7, "b")];
        let new = vec![text(1.0, "a"), text(0.7, "c")];
        let DiffPlan::InPlace(c) = plan(&old, &new) else {
            panic!("expected in place")
        };
        assert!(c[0].is_empty());
        assert_eq!(c[1].meta, vec![Meta::Text("c".into())]);
        assert!(!c[1].teleport);
    }

    #[test]
    fn a_move_teleports() {
        let old = vec![text(1.0, "a")];
        let new = vec![text(2.0, "a")];
        let DiffPlan::InPlace(c) = plan(&old, &new) else {
            panic!("expected in place")
        };
        assert!(c[0].teleport && c[0].meta.is_empty());
    }

    #[test]
    fn count_kind_and_dropped_meta_force_a_respawn() {
        let one = vec![text(1.0, "a")];
        let two = vec![text(1.0, "a"), text(0.7, "b")];
        assert_eq!(plan(&one, &two), DiffPlan::Respawn);
        assert_eq!(plan(&two, &one), DiffPlan::Respawn);
        let mut item = text(1.0, "a");
        item.kind = EntityKind::Item;
        assert_eq!(plan(&one, &[item]), DiffPlan::Respawn);
        let mut bare = text(1.0, "a");
        bare.meta.pop();
        assert_eq!(plan(&one, &[bare]), DiffPlan::Respawn);
        // Gaining a metadata kind is fine.
        let mut more = text(1.0, "a");
        more.meta.push(Meta::LineWidth(200));
        let DiffPlan::InPlace(c) = plan(&one, &[more]) else {
            panic!("expected in place")
        };
        assert_eq!(c[0].meta, vec![Meta::LineWidth(200)]);
    }

    #[test]
    fn empty_pages_diff_to_nothing() {
        assert_eq!(plan(&[], &[]), DiffPlan::InPlace(Vec::new()));
    }
}
