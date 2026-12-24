//! Applying composed pages, updates and moves through a [`ViewerBackend`].
//!
//! These helpers take the backend and plain data and hold no lock, so the engine can call them
//! after it has copied what it needs out of the session table (lock rule of
//! `docs/ARCHITECTURE.md` section 4).

use super::backend::{BackendError, EntityId, ViewerBackend};
use super::compose::{Adjust, Composed, Move, TextUpdate};
use super::session::ViewerSession;
use crate::model::PlayerId;

/// Spawns a composed page for one viewer. When a spawn fails, the entities spawned so far are
/// removed again (best effort) and the error is returned, so the client never keeps half a page.
///
/// # Errors
/// The first [`BackendError`].
pub fn spawn_composed(
    backend: &dyn ViewerBackend,
    viewer: PlayerId,
    composed: &Composed,
) -> Result<(), BackendError> {
    for (i, s) in composed.spawns.iter().enumerate() {
        if let Err(e) = backend.spawn(viewer, s) {
            let done: Vec<EntityId> = composed.spawns[..i].iter().map(|s| s.id).collect();
            if !done.is_empty() {
                let _ = backend.remove(viewer, &done);
            }
            return Err(e);
        }
    }
    Ok(())
}

/// Spawns a composed page for several viewers that share the same entity ids and content (one
/// encode per entity in the SDK backend). Returns the viewers that failed.
pub fn spawn_composed_many(
    backend: &dyn ViewerBackend,
    viewers: &[PlayerId],
    composed: &Composed,
) -> Vec<(PlayerId, BackendError)> {
    let mut failed: Vec<(PlayerId, BackendError)> = Vec::new();
    for s in &composed.spawns {
        let alive: Vec<PlayerId> = viewers
            .iter()
            .copied()
            .filter(|v| failed.iter().all(|(f, _)| f != v))
            .collect();
        if alive.is_empty() {
            break;
        }
        failed.extend(backend.spawn_many(&alive, s));
    }
    if !failed.is_empty() {
        let ids: Vec<EntityId> = composed.spawns.iter().map(|s| s.id).collect();
        let bad: Vec<PlayerId> = failed.iter().map(|(v, _)| *v).collect();
        let _ = backend.remove_many(&bad, &ids);
    }
    failed
}

/// Sends text updates to one viewer.
///
/// # Errors
/// The first [`BackendError`]; later updates are still attempted.
pub fn apply_text_updates(
    backend: &dyn ViewerBackend,
    viewer: PlayerId,
    updates: &[TextUpdate],
) -> Result<(), BackendError> {
    let mut first = None;
    for u in updates {
        if let Err(e) = backend.update(viewer, u.id, &u.meta) {
            first.get_or_insert(e);
        }
    }
    first.map_or(Ok(()), Err)
}

/// Sends the same text update to several viewers (identical text, identical entity id).
pub fn apply_text_update_many(
    backend: &dyn ViewerBackend,
    viewers: &[PlayerId],
    update: &TextUpdate,
) -> Vec<(PlayerId, BackendError)> {
    backend.update_many(viewers, update.id, &update.meta)
}

/// Teleports entities of one viewer.
///
/// # Errors
/// The first [`BackendError`]; later moves are still attempted.
pub fn apply_moves(
    backend: &dyn ViewerBackend,
    viewer: PlayerId,
    moves: &[Move],
) -> Result<(), BackendError> {
    let mut first = None;
    for m in moves {
        if let Err(e) = backend.teleport(viewer, m.id, m.pos, m.yaw, m.pitch) {
            first.get_or_insert(e);
        }
    }
    first.map_or(Ok(()), Err)
}

/// Applies an [`Adjust`] (moves and metadata changes) for one viewer.
///
/// # Errors
/// The first [`BackendError`].
pub fn apply_adjust(
    backend: &dyn ViewerBackend,
    viewer: PlayerId,
    adjust: &Adjust,
) -> Result<(), BackendError> {
    let mut first = apply_moves(backend, viewer, &adjust.moves).err();
    for (id, meta) in &adjust.updates {
        if let Err(e) = backend.update(viewer, *id, meta) {
            first.get_or_insert(e);
        }
    }
    first.map_or(Ok(()), Err)
}

/// Removes every entity of a session from the viewer's client.
///
/// # Errors
/// [`BackendError`] from the backend.
pub fn despawn(
    backend: &dyn ViewerBackend,
    viewer: PlayerId,
    session: &ViewerSession,
) -> Result<(), BackendError> {
    let ids = session.entity_ids();
    if ids.is_empty() {
        return Ok(());
    }
    backend.remove(viewer, &ids)
}

/// Removes the entities of a session from several viewers that share its ids.
pub fn despawn_many(
    backend: &dyn ViewerBackend,
    viewers: &[PlayerId],
    session: &ViewerSession,
) -> Vec<(PlayerId, BackendError)> {
    let ids = session.entity_ids();
    if ids.is_empty() {
        return Vec::new();
    }
    backend.remove_many(viewers, &ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Vec3;
    use crate::render::backend::{BackendCall, EntityKind, EntitySpawn, Meta, RecordingBackend};
    use std::sync::Mutex;

    fn spawn(id: i32) -> EntitySpawn {
        EntitySpawn {
            id,
            kind: EntityKind::TextDisplay,
            pos: Vec3::default(),
            yaw: 0.0,
            pitch: 0.0,
            meta: vec![Meta::Text("x".into())],
        }
    }

    fn composed(ids: &[i32]) -> Composed {
        Composed {
            spawns: ids.iter().map(|i| spawn(*i)).collect(),
            session: ViewerSession::default(),
            info: vec![],
            warnings: vec![],
        }
    }

    /// Fails the n-th spawn.
    struct Flaky {
        inner: RecordingBackend,
        fail_at: Mutex<i32>,
    }

    impl ViewerBackend for Flaky {
        fn next_entity_id(&self) -> EntityId {
            self.inner.next_entity_id()
        }
        fn spawn(&self, v: PlayerId, s: &EntitySpawn) -> Result<(), BackendError> {
            let mut n = self.fail_at.lock().unwrap();
            *n -= 1;
            if *n < 0 {
                return Err(BackendError::ViewerGone);
            }
            drop(n);
            self.inner.spawn(v, s)
        }
        fn update(&self, v: PlayerId, id: EntityId, m: &[Meta]) -> Result<(), BackendError> {
            self.inner.update(v, id, m)
        }
        fn teleport(
            &self,
            v: PlayerId,
            id: EntityId,
            p: Vec3,
            y: f32,
            pi: f32,
        ) -> Result<(), BackendError> {
            self.inner.teleport(v, id, p, y, pi)
        }
        fn remove(&self, v: PlayerId, ids: &[EntityId]) -> Result<(), BackendError> {
            self.inner.remove(v, ids)
        }
    }

    #[test]
    fn spawn_records_in_order() {
        let b = RecordingBackend::default();
        spawn_composed(&b, PlayerId(1), &composed(&[5, 6, 7])).unwrap();
        let calls = b.take();
        assert_eq!(calls.len(), 3);
        assert!(matches!(&calls[2], BackendCall::Spawn(PlayerId(1), s) if s.id == 7));
    }

    #[test]
    fn failed_spawn_rolls_back() {
        let b = Flaky {
            inner: RecordingBackend::default(),
            fail_at: Mutex::new(2),
        };
        let err = spawn_composed(&b, PlayerId(1), &composed(&[5, 6, 7]));
        assert_eq!(err, Err(BackendError::ViewerGone));
        let calls = b.inner.take();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[2], BackendCall::Remove(PlayerId(1), vec![5, 6]));
    }

    #[test]
    fn failed_first_spawn_removes_nothing() {
        let b = Flaky {
            inner: RecordingBackend::default(),
            fail_at: Mutex::new(0),
        };
        assert!(spawn_composed(&b, PlayerId(1), &composed(&[5])).is_err());
        assert!(b.inner.take().is_empty());
    }

    #[test]
    fn many_viewers_get_the_same_spawns() {
        let b = RecordingBackend::default();
        let failed = spawn_composed_many(&b, &[PlayerId(1), PlayerId(2)], &composed(&[5, 6]));
        assert!(failed.is_empty());
        assert_eq!(b.take().len(), 4);
    }

    #[test]
    fn updates_moves_and_despawn() {
        let b = RecordingBackend::default();
        let ups = vec![
            TextUpdate {
                id: 5,
                line: 0,
                meta: vec![Meta::Text("a".into())],
            },
            TextUpdate {
                id: 6,
                line: 1,
                meta: vec![Meta::Text("b".into())],
            },
        ];
        apply_text_updates(&b, PlayerId(1), &ups).unwrap();
        apply_moves(
            &b,
            PlayerId(1),
            &[Move {
                id: 5,
                pos: Vec3::new(1.0, 2.0, 3.0),
                yaw: 0.0,
                pitch: 0.0,
            }],
        )
        .unwrap();
        let mut s = ViewerSession::default();
        s.lines.push(crate::render::session::LineEntity {
            line: 0,
            id: 5,
            last_text: None,
        });
        s.hitbox = Some(9);
        despawn(&b, PlayerId(1), &s).unwrap();
        despawn(&b, PlayerId(1), &ViewerSession::default()).unwrap();
        let calls = b.take();
        assert_eq!(calls.len(), 4);
        assert_eq!(
            calls[2],
            BackendCall::Teleport(PlayerId(1), 5, Vec3::new(1.0, 2.0, 3.0))
        );
        assert_eq!(calls[3], BackendCall::Remove(PlayerId(1), vec![5, 9]));
    }

    #[test]
    fn adjust_applies_moves_then_updates() {
        let b = RecordingBackend::default();
        let adj = Adjust {
            moves: vec![Move {
                id: 1,
                pos: Vec3::default(),
                yaw: 0.0,
                pitch: 0.0,
            }],
            updates: vec![(2, vec![Meta::Silent(true)])],
        };
        apply_adjust(&b, PlayerId(3), &adj).unwrap();
        let calls = b.take();
        assert!(matches!(calls[0], BackendCall::Teleport(..)));
        assert!(matches!(calls[1], BackendCall::Update(..)));
    }

    #[test]
    fn shared_update_goes_to_every_viewer() {
        let b = RecordingBackend::default();
        let u = TextUpdate {
            id: 4,
            line: 0,
            meta: vec![Meta::Text("z".into())],
        };
        assert!(apply_text_update_many(&b, &[PlayerId(1), PlayerId(2)], &u).is_empty());
        assert_eq!(b.take().len(), 2);
        assert!(despawn_many(&b, &[PlayerId(1)], &ViewerSession::default()).is_empty());
        assert!(b.take().is_empty());
    }
}
