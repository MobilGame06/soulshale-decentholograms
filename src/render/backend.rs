//! The [`ViewerBackend`] trait: everything the engine needs from "send entities to one player".
//!
//! Backend B of FEASIBILITY (packet entities): the SDK implementation calls
//! `server::next_entity_id`, `packets::add_entity`, `entity_data`, `teleport_entity` and
//! `remove_entities` and sends them to one player. Backend A (host fakes) could implement the
//! same trait later. Implementations must be cheap and must not call back into the plugin.

use std::fmt;

use crate::model::{PlayerId, Vec3};

/// A client-side entity id.
pub type EntityId = i32;

/// The entity kinds the plugin spawns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntityKind {
    /// `minecraft:text_display`.
    TextDisplay,
    /// `minecraft:item_display`.
    ItemDisplay,
    /// `minecraft:block_display`.
    BlockDisplay,
    /// `minecraft:item` (the spinning `#ICON`).
    Item,
    /// `minecraft:interaction` (click hitbox).
    Interaction,
    /// A mob for `#ENTITY:` lines, by namespaced id.
    Mob(String),
}

impl EntityKind {
    /// The registry id.
    #[must_use]
    pub fn id(&self) -> String {
        match self {
            Self::TextDisplay => "minecraft:text_display".to_owned(),
            Self::ItemDisplay => "minecraft:item_display".to_owned(),
            Self::BlockDisplay => "minecraft:block_display".to_owned(),
            Self::Item => "minecraft:item".to_owned(),
            Self::Interaction => "minecraft:interaction".to_owned(),
            Self::Mob(id) => id.clone(),
        }
    }
}

/// One metadata change. The SDK adapter maps each to an `EntityData` setter.
#[derive(Debug, Clone, PartialEq)]
pub enum Meta {
    /// Text of a text display, in `&` colour syntax.
    Text(String),
    /// Billboard: 0 fixed, 1 vertical, 2 horizontal, 3 center.
    Billboard(u8),
    /// Background colour as ARGB.
    Background(i32),
    /// Text display flags (1 shadow, 2 see-through, 4 default background, 8 left, 16 right).
    TextFlags(u8),
    /// Line width in pixels.
    LineWidth(i32),
    /// Text opacity 0..=255.
    TextOpacity(u8),
    /// Scale.
    Scale([f32; 3]),
    /// Translation.
    Translation([f32; 3]),
    /// Brightness override (block light, sky light), `None` clears it.
    Brightness(Option<(u8, u8)>),
    /// View range multiplier.
    ViewRange(f32),
    /// Item shown, by id, with components as SNBT pairs.
    Item {
        /// Item id.
        id: String,
        /// Component name and SNBT value.
        components: Vec<(String, String)>,
    },
    /// Item display context (0 none ... 8 fixed).
    ItemContext(u8),
    /// Block id for a block display.
    Block(String),
    /// Hitbox size and response flag of an interaction entity.
    InteractionSize {
        /// Width.
        width: f32,
        /// Height.
        height: f32,
        /// Whether the client plays the swing response.
        response: bool,
    },
    /// No gravity.
    NoGravity(bool),
    /// Silent.
    Silent(bool),
    /// Glow colour override as ARGB.
    GlowColor(i32),
    /// Smooth movement duration in ticks.
    TeleportDuration(u8),
    /// Text shadow radius and strength of a display entity (display attributes).
    Shadow {
        /// Radius.
        radius: f32,
        /// Strength.
        strength: f32,
    },
    /// Left rotation quaternion `[x, y, z, w]` of a display entity.
    LeftRotation([f32; 4]),
    /// Right rotation quaternion `[x, y, z, w]` of a display entity.
    RightRotation([f32; 4]),
    /// Ticks until a display interpolation starts.
    InterpolationDelay(i32),
    /// Duration of a display transformation interpolation in ticks.
    InterpolationDuration(i32),
    /// Culling box (width, height) of a display entity.
    CullingSize {
        /// Width.
        width: f32,
        /// Height.
        height: f32,
    },
}

/// Everything needed to spawn one entity for one viewer.
#[derive(Debug, Clone, PartialEq)]
pub struct EntitySpawn {
    /// The id chosen by [`ViewerBackend::next_entity_id`].
    pub id: EntityId,
    /// Kind.
    pub kind: EntityKind,
    /// Position.
    pub pos: Vec3,
    /// Yaw.
    pub yaw: f32,
    /// Pitch.
    pub pitch: f32,
    /// Initial metadata, sent right after the spawn.
    pub meta: Vec<Meta>,
}

/// Backend errors. `NotImplemented` is what the 0.1.0 skeleton returns; callers log it once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendError {
    /// The operation is assigned to a later work package.
    NotImplemented(&'static str),
    /// The viewer is offline or not reachable.
    ViewerGone,
    /// The host refused the operation.
    Host(String),
}

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotImplemented(what) => write!(f, "not implemented yet: {what}"),
            Self::ViewerGone => f.write_str("the viewer is gone"),
            Self::Host(m) => write!(f, "host error: {m}"),
        }
    }
}

impl std::error::Error for BackendError {}

/// Sends hologram entities to single players.
///
/// Threading: all methods take `&self` and may be called from any plugin task; implementations
/// are `Send + Sync` and keep no per-hologram state (sessions live in [`super::session`]).
pub trait ViewerBackend: Send + Sync {
    /// A fresh entity id (never reused).
    fn next_entity_id(&self) -> EntityId;

    /// Spawns an entity for a viewer and sends its initial metadata.
    ///
    /// # Errors
    /// [`BackendError`].
    fn spawn(&self, viewer: PlayerId, spawn: &EntitySpawn) -> Result<(), BackendError>;

    /// Changes metadata of an entity the viewer has.
    ///
    /// # Errors
    /// [`BackendError`].
    fn update(&self, viewer: PlayerId, id: EntityId, meta: &[Meta]) -> Result<(), BackendError>;

    /// Moves an entity.
    ///
    /// # Errors
    /// [`BackendError`].
    fn teleport(
        &self,
        viewer: PlayerId,
        id: EntityId,
        pos: Vec3,
        yaw: f32,
        pitch: f32,
    ) -> Result<(), BackendError>;

    /// Removes entities from the viewer's client.
    ///
    /// # Errors
    /// [`BackendError`].
    fn remove(&self, viewer: PlayerId, ids: &[EntityId]) -> Result<(), BackendError>;

    /// Drops the backend's own bookkeeping of entities the client no longer has (the viewer quit,
    /// changed world or respawned), without sending anything. Backends that keep a table per
    /// entity id use it to stay bounded; the default does nothing.
    fn forget(&self, _ids: &[EntityId]) {}

    /// Spawns one entity for several viewers (the same entity id for all of them). The SDK
    /// backend encodes the packets once. Returns the viewers that failed; empty means success.
    fn spawn_many(
        &self,
        viewers: &[PlayerId],
        spawn: &EntitySpawn,
    ) -> Vec<(PlayerId, BackendError)> {
        collect_failures(viewers, |v| self.spawn(v, spawn))
    }

    /// [`ViewerBackend::update`] for several viewers with one encode.
    fn update_many(
        &self,
        viewers: &[PlayerId],
        id: EntityId,
        meta: &[Meta],
    ) -> Vec<(PlayerId, BackendError)> {
        collect_failures(viewers, |v| self.update(v, id, meta))
    }

    /// [`ViewerBackend::teleport`] for several viewers with one encode.
    fn teleport_many(
        &self,
        viewers: &[PlayerId],
        id: EntityId,
        pos: Vec3,
        yaw: f32,
        pitch: f32,
    ) -> Vec<(PlayerId, BackendError)> {
        collect_failures(viewers, |v| self.teleport(v, id, pos, yaw, pitch))
    }

    /// [`ViewerBackend::remove`] for several viewers with one encode.
    fn remove_many(&self, viewers: &[PlayerId], ids: &[EntityId]) -> Vec<(PlayerId, BackendError)> {
        collect_failures(viewers, |v| self.remove(v, ids))
    }
}

/// Runs `f` for each viewer and returns the failures (shared by the default `*_many` methods).
fn collect_failures(
    viewers: &[PlayerId],
    mut f: impl FnMut(PlayerId) -> Result<(), BackendError>,
) -> Vec<(PlayerId, BackendError)> {
    viewers
        .iter()
        .filter_map(|v| f(*v).err().map(|e| (*v, e)))
        .collect()
}

/// The skeleton backend: allocates ids but sends nothing and says so.
#[derive(Debug, Default)]
pub struct NotImplementedBackend {
    next: std::sync::atomic::AtomicI32,
}

impl ViewerBackend for NotImplementedBackend {
    fn next_entity_id(&self) -> EntityId {
        self.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    fn spawn(&self, _: PlayerId, _: &EntitySpawn) -> Result<(), BackendError> {
        Err(BackendError::NotImplemented("render backend (WP3)"))
    }

    fn update(&self, _: PlayerId, _: EntityId, _: &[Meta]) -> Result<(), BackendError> {
        Err(BackendError::NotImplemented("render backend (WP3)"))
    }

    fn teleport(
        &self,
        _: PlayerId,
        _: EntityId,
        _: Vec3,
        _: f32,
        _: f32,
    ) -> Result<(), BackendError> {
        Err(BackendError::NotImplemented("render backend (WP3)"))
    }

    fn remove(&self, _: PlayerId, _: &[EntityId]) -> Result<(), BackendError> {
        Err(BackendError::NotImplemented("render backend (WP3)"))
    }
}

/// A recording backend for tests of the engine and renderer (public so every work package can
/// use it in its own tests).
#[derive(Debug, Default)]
pub struct RecordingBackend {
    next: std::sync::atomic::AtomicI32,
    /// Every call in order.
    pub calls: std::sync::Mutex<Vec<BackendCall>>,
}

/// One recorded backend call.
#[derive(Debug, Clone, PartialEq)]
pub enum BackendCall {
    /// `spawn`.
    Spawn(PlayerId, EntitySpawn),
    /// `update`.
    Update(PlayerId, EntityId, Vec<Meta>),
    /// `teleport`.
    Teleport(PlayerId, EntityId, Vec3),
    /// `remove`.
    Remove(PlayerId, Vec<EntityId>),
}

impl RecordingBackend {
    fn push(&self, c: BackendCall) {
        self.calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(c);
    }

    /// A copy of the calls so far.
    #[must_use]
    pub fn take(&self) -> Vec<BackendCall> {
        std::mem::take(
            &mut *self
                .calls
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }
}

impl ViewerBackend for RecordingBackend {
    fn next_entity_id(&self) -> EntityId {
        self.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1000
    }

    fn spawn(&self, v: PlayerId, s: &EntitySpawn) -> Result<(), BackendError> {
        self.push(BackendCall::Spawn(v, s.clone()));
        Ok(())
    }

    fn update(&self, v: PlayerId, id: EntityId, m: &[Meta]) -> Result<(), BackendError> {
        self.push(BackendCall::Update(v, id, m.to_vec()));
        Ok(())
    }

    fn teleport(
        &self,
        v: PlayerId,
        id: EntityId,
        pos: Vec3,
        _: f32,
        _: f32,
    ) -> Result<(), BackendError> {
        self.push(BackendCall::Teleport(v, id, pos));
        Ok(())
    }

    fn remove(&self, v: PlayerId, ids: &[EntityId]) -> Result<(), BackendError> {
        self.push(BackendCall::Remove(v, ids.to_vec()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skeleton_backend_reports_not_implemented_and_hands_out_distinct_ids() {
        let b = NotImplementedBackend::default();
        assert_ne!(b.next_entity_id(), b.next_entity_id());
        assert!(matches!(
            b.remove(PlayerId(1), &[1]),
            Err(BackendError::NotImplemented(_))
        ));
    }

    #[test]
    fn recording_backend_records_in_order() {
        let b = RecordingBackend::default();
        let id = b.next_entity_id();
        b.spawn(
            PlayerId(7),
            &EntitySpawn {
                id,
                kind: EntityKind::TextDisplay,
                pos: Vec3::default(),
                yaw: 0.0,
                pitch: 0.0,
                meta: vec![],
            },
        )
        .unwrap();
        b.remove(PlayerId(7), &[id]).unwrap();
        let calls = b.take();
        assert_eq!(calls.len(), 2);
        assert!(matches!(calls[1], BackendCall::Remove(PlayerId(7), _)));
        assert!(b.take().is_empty());
    }

    #[test]
    fn kind_ids() {
        assert_eq!(EntityKind::Interaction.id(), "minecraft:interaction");
        assert_eq!(
            EntityKind::Mob("minecraft:cow".into()).id(),
            "minecraft:cow"
        );
    }
}
