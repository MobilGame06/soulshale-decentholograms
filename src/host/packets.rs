//! The packet-entity `ViewerBackend` (backend B of `docs/FEASIBILITY.md`), work package WP3.
//!
//! Entities are client-side only: `add_entity` + `set_entity_data` + `teleport_entity` +
//! `remove_entities` sent to single players. Entity ids come from the server's counter
//! (`soulshale_plugin::raw::server::next_entity_id`, ABI `soulshale-abi/src/server.rs:189`, "for
//! entities a plugin shows with its own packets"); the SDK has no safe wrapper for it in
//! `server.rs`, so the raw call is used.
//!
//! The metadata layout (indices, serializers) is decided by the pure table in
//! [`crate::render::indices`]; this file only turns a [`RawItem`] into an SDK
//! `EntityData::item` call. The `*_many` methods encode every packet once and send the same
//! bytes to each viewer (`OutPacket::encode` + `network::send`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use soulshale_plugin::nbt::Nbt;
use soulshale_plugin::packets::{
    self, EntityData, OutPacket, add_entity, item_value, remove_entities, teleport_entity,
};
use soulshale_plugin::prelude::*;
use soulshale_plugin::{ErrorCode, ItemStack, network, raw};

use super::Registrar;
use crate::features::profiler::{self, metrics};
use crate::model::{PlayerId, Vec3 as ModelVec3};
use crate::render::backend::{
    BackendError, EntityId, EntityKind, EntitySpawn, Meta, ViewerBackend,
};
use crate::render::indices::{self, RawItem, RawValue};
use crate::runtime::Runtime;

/// The id handed out when the host gave none; `spawn` refuses it (two entities with one id
/// would corrupt each other on the client).
const NO_ENTITY_ID: EntityId = i32::MAX;

fn uuid_of(p: PlayerId) -> Uuid {
    let (hi, lo) = p.to_parts();
    Uuid { hi, lo }
}

fn vec3_of(v: ModelVec3) -> Vec3 {
    Vec3 {
        x: v.x,
        y: v.y,
        z: v.z,
    }
}

fn host_error(e: &Error) -> BackendError {
    match e.code() {
        ErrorCode::NotFound => BackendError::ViewerGone,
        _ => BackendError::Host(e.to_string()),
    }
}

fn floats<const N: usize>(v: [f32; N]) -> Nbt {
    Nbt::List(v.iter().map(|f| Nbt::Float(*f)).collect())
}

/// The NBT of an item stack described by id and component pairs. Needs the host.
fn stack_value(id: &str, components: &[(String, String)]) -> Result<Nbt> {
    let stack = ItemStack::of(id, 1)?;
    for (name, snbt) in components {
        stack.set_component(name, snbt)?;
    }
    item_value(&stack)
}

/// The SDK value of a raw metadata value. Items need the host (`ItemStack`).
fn nbt_of(value: &RawValue) -> Result<Nbt> {
    Ok(match value {
        RawValue::Byte(b) => Nbt::Byte(*b),
        RawValue::Int(i) => Nbt::Int(*i),
        RawValue::Float(f) => Nbt::Float(*f),
        RawValue::Bool(b) => Nbt::from(*b),
        RawValue::Vec3(v) => floats(*v),
        RawValue::Quat(q) => floats(*q),
        RawValue::Text(t) => packets::text_value(&Text::legacy(t))?,
        RawValue::Item { id, components } => stack_value(id, components)?,
        RawValue::Block(s) => Nbt::String(s.clone()),
    })
}

/// Builds the `set_entity_data` packet for the items; `None` when there is nothing to send.
fn data_packet_from_items(id: EntityId, items: &[RawItem]) -> Result<Option<OutPacket>> {
    if items.is_empty() {
        return Ok(None);
    }
    let mut data: EntityData = packets::entity_data(id);
    for it in items {
        data = data.item(it.index, it.serializer, Some(nbt_of(&it.value)?));
    }
    Ok(Some(data.build()))
}

/// The `add_entity` packet of a spawn.
fn add_packet(spawn: &EntitySpawn) -> OutPacket {
    let (hi, lo) = indices::entity_uuid(spawn.id);
    add_entity(
        spawn.id,
        Uuid { hi, lo },
        &spawn.kind.id(),
        vec3_of(spawn.pos),
    )
    .rotation(spawn.yaw, spawn.pitch)
    .build()
}

/// The packets of a spawn: `add_entity`, then the metadata (when there is any).
fn spawn_packets(spawn: &EntitySpawn) -> Result<Vec<OutPacket>> {
    let mut out = vec![add_packet(spawn)];
    let items = indices::raw_items_all(&spawn.kind, &spawn.meta);
    out.extend(data_packet_from_items(spawn.id, &items)?);
    Ok(out)
}

fn encode_all(packets: &[OutPacket]) -> Result<Vec<Vec<u8>>> {
    packets.iter().map(OutPacket::encode).collect()
}

/// Sends pre-encoded bodies to one viewer.
fn send_bodies(viewer: PlayerId, bodies: &[Vec<u8>]) -> Result<()> {
    let to = uuid_of(viewer);
    for b in bodies {
        network::send(to, b, 0)?;
    }
    Ok(())
}

fn fan_out(viewers: &[PlayerId], bodies: &[Vec<u8>]) -> Vec<(PlayerId, BackendError)> {
    viewers
        .iter()
        .filter_map(|v| send_bodies(*v, bodies).err().map(|e| (*v, host_error(&e))))
        .collect()
}

fn encode_failure(viewers: &[PlayerId], e: &Error) -> Vec<(PlayerId, BackendError)> {
    viewers
        .iter()
        .map(|v| (*v, BackendError::Host(e.to_string())))
        .collect()
}

/// The packet backend. Keeps one small table, entity id to kind (with a reference count because
/// the engine may give several viewers the same ids), because the index of a metadata item
/// depends on the kind (index 23 is a text, an item or a block).
#[derive(Debug, Default)]
pub struct PacketBackend {
    kinds: Mutex<HashMap<EntityId, (EntityKind, u32)>>,
}

impl PacketBackend {
    /// A new backend.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<EntityId, (EntityKind, u32)>> {
        self.kinds.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn track(&self, id: EntityId, kind: &EntityKind, count: u32) {
        let mut map = self.lock();
        let e = map.entry(id).or_insert_with(|| (kind.clone(), 0));
        e.0 = kind.clone();
        e.1 = e.1.saturating_add(count);
    }

    fn untrack(&self, ids: &[EntityId], count: u32) {
        let mut map = self.lock();
        for id in ids {
            if let Some(e) = map.get_mut(id) {
                e.1 = e.1.saturating_sub(count);
                if e.1 == 0 {
                    map.remove(id);
                }
            }
        }
    }

    fn kind_of(&self, id: EntityId, meta: &[Meta]) -> EntityKind {
        self.lock()
            .get(&id)
            .map_or_else(|| indices::guess_kind(meta), |e| e.0.clone())
    }

    /// Number of entities currently tracked (tests and diagnostics).
    #[must_use]
    pub fn tracked(&self) -> usize {
        self.lock().len()
    }

    /// Forgets every entity (reload: the engine removes them from the clients first).
    pub fn forget_all(&self) {
        self.lock().clear();
    }
}

impl ViewerBackend for PacketBackend {
    fn next_entity_id(&self) -> EntityId {
        // The server's counter never repeats; on failure (called before the host is ready) fall
        // back to an id in the upper range so a failure is visible but harmless.
        raw::server::next_entity_id().unwrap_or(NO_ENTITY_ID)
    }

    fn forget(&self, ids: &[EntityId]) {
        self.untrack(ids, 1);
    }

    fn spawn(&self, viewer: PlayerId, spawn: &EntitySpawn) -> Result<(), BackendError> {
        let _t = profiler::global().start_timer(metrics::RENDER_PLATFORM);
        if spawn.id == NO_ENTITY_ID {
            return Err(BackendError::Host(
                "the server gave no entity id; not spawning".to_owned(),
            ));
        }
        let packets = spawn_packets(spawn).map_err(|e| BackendError::Host(e.to_string()))?;
        let bodies = encode_all(&packets).map_err(|e| BackendError::Host(e.to_string()))?;
        if let Err(e) = send_bodies(viewer, &bodies) {
            let err = host_error(&e);
            if bodies.len() > 1 && err != BackendError::ViewerGone {
                // `add_entity` may have gone out before the metadata failed: do not leave a
                // half-made entity on the client (best effort).
                let _ = remove_entities(&[spawn.id]).send(uuid_of(viewer));
            }
            return Err(err);
        }
        self.track(spawn.id, &spawn.kind, 1);
        Ok(())
    }

    fn update(&self, viewer: PlayerId, id: EntityId, meta: &[Meta]) -> Result<(), BackendError> {
        let _t = profiler::global().start_timer(metrics::RENDER_PLATFORM);
        let kind = self.kind_of(id, meta);
        let items = indices::raw_items_all(&kind, meta);
        let Some(p) =
            data_packet_from_items(id, &items).map_err(|e| BackendError::Host(e.to_string()))?
        else {
            return Ok(());
        };
        p.send(uuid_of(viewer)).map_err(|e| host_error(&e))
    }

    fn teleport(
        &self,
        viewer: PlayerId,
        id: EntityId,
        pos: ModelVec3,
        yaw: f32,
        pitch: f32,
    ) -> Result<(), BackendError> {
        let _t = profiler::global().start_timer(metrics::RENDER_PLATFORM);
        teleport_entity(id, vec3_of(pos), yaw, pitch, false)
            .send(uuid_of(viewer))
            .map_err(|e| host_error(&e))
    }

    fn remove(&self, viewer: PlayerId, ids: &[EntityId]) -> Result<(), BackendError> {
        if ids.is_empty() {
            return Ok(());
        }
        let _t = profiler::global().start_timer(metrics::RENDER_PLATFORM);
        let r = remove_entities(ids)
            .send(uuid_of(viewer))
            .map_err(|e| host_error(&e));
        // Forget the kinds even when the viewer is gone: the client dropped them anyway.
        self.untrack(ids, 1);
        r
    }

    fn spawn_many(
        &self,
        viewers: &[PlayerId],
        spawn: &EntitySpawn,
    ) -> Vec<(PlayerId, BackendError)> {
        let _t = profiler::global().start_timer(metrics::RENDER_PLATFORM);
        if spawn.id == NO_ENTITY_ID {
            let e = BackendError::Host("the server gave no entity id; not spawning".to_owned());
            return viewers.iter().map(|v| (*v, e.clone())).collect();
        }
        let encoded = spawn_packets(spawn).and_then(|p| encode_all(&p));
        match encoded {
            Ok(bodies) => {
                let failed = fan_out(viewers, &bodies);
                let ok = u32::try_from(viewers.len().saturating_sub(failed.len())).unwrap_or(0);
                if ok > 0 {
                    self.track(spawn.id, &spawn.kind, ok);
                }
                failed
            }
            Err(e) => encode_failure(viewers, &e),
        }
    }

    fn update_many(
        &self,
        viewers: &[PlayerId],
        id: EntityId,
        meta: &[Meta],
    ) -> Vec<(PlayerId, BackendError)> {
        let kind = self.kind_of(id, meta);
        let items = indices::raw_items_all(&kind, meta);
        match data_packet_from_items(id, &items).and_then(|p| p.map(|p| p.encode()).transpose()) {
            Ok(Some(body)) => fan_out(viewers, &[body]),
            Ok(None) => Vec::new(),
            Err(e) => encode_failure(viewers, &e),
        }
    }

    fn teleport_many(
        &self,
        viewers: &[PlayerId],
        id: EntityId,
        pos: ModelVec3,
        yaw: f32,
        pitch: f32,
    ) -> Vec<(PlayerId, BackendError)> {
        match teleport_entity(id, vec3_of(pos), yaw, pitch, false).encode() {
            Ok(body) => fan_out(viewers, &[body]),
            Err(e) => encode_failure(viewers, &e),
        }
    }

    fn remove_many(&self, viewers: &[PlayerId], ids: &[EntityId]) -> Vec<(PlayerId, BackendError)> {
        if ids.is_empty() || viewers.is_empty() {
            return Vec::new();
        }
        let out = match remove_entities(ids).encode() {
            Ok(body) => fan_out(viewers, &[body]),
            Err(e) => encode_failure(viewers, &e),
        };
        self.untrack(ids, u32::try_from(viewers.len()).unwrap_or(u32::MAX));
        out
    }
}

/// Installs the packet backend into the runtime slot.
///
/// # Errors
/// Never fails today; the signature is the adapter contract.
pub fn register(_load: &mut Registrar<'_>, rt: &Arc<Runtime>) -> Result<()> {
    let backend = Arc::new(PacketBackend::new());
    let _ = BACKEND.set(backend.clone());
    rt.backend.set(backend);
    Ok(())
}

/// The installed backend, for the reload: forgets every tracked entity (the engine removed them
/// from the clients first).
pub fn forget_all_entities() {
    if let Some(b) = BACKEND.get() {
        b.forget_all();
    }
}

static BACKEND: std::sync::OnceLock<Arc<PacketBackend>> = std::sync::OnceLock::new();

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::backend::EntityKind as K;

    /// Compares the table-driven packet with the SDK's named setters: the strongest check that
    /// the indices in `render/indices.rs` are the ones the SDK uses.
    fn data(kind: &K, metas: &[Meta]) -> OutPacket {
        let items = indices::raw_items_all(kind, metas);
        data_packet_from_items(7, &items)
            .expect("builds")
            .expect("some items")
    }

    #[test]
    fn text_display_matches_the_named_setters() {
        let metas = [
            Meta::Text("&6Hi".into()),
            Meta::Billboard(3),
            Meta::Background(0x4000_0000),
            Meta::TextFlags(9),
            Meta::LineWidth(2048),
            Meta::TextOpacity(200),
            Meta::Scale([2.0, 2.0, 2.0]),
            Meta::Translation([0.0, 0.5, 0.0]),
            Meta::Brightness(Some((15, 10))),
            Meta::ViewRange(2.0),
            Meta::GlowColor(0x00ff_00ff),
            Meta::TeleportDuration(3),
        ];
        let want = packets::entity_data(7)
            .display_text(&Text::legacy("&6Hi"))
            .expect("text")
            .display_billboard(3)
            .display_background(0x4000_0000)
            .display_text_flags(9)
            .display_line_width(2048)
            .display_text_opacity(200)
            .display_scale([2.0, 2.0, 2.0])
            .display_translation([0.0, 0.5, 0.0])
            .display_brightness(15 << 4 | 10 << 20)
            .display_view_range(2.0)
            .display_glow_color(0x00ff_00ff)
            .display_teleport_duration(3)
            .build();
        assert_eq!(data(&K::TextDisplay, &metas), want);
    }

    #[test]
    fn extra_display_metas_match_the_named_setters() {
        let metas = [
            Meta::Shadow {
                radius: 1.5,
                strength: 0.5,
            },
            Meta::LeftRotation([0.0, 0.0, 0.0, 1.0]),
            Meta::RightRotation([0.0, 0.7, 0.0, 0.7]),
            Meta::InterpolationDelay(1),
            Meta::InterpolationDuration(5),
            Meta::CullingSize {
                width: 2.0,
                height: 3.0,
            },
        ];
        let want = packets::entity_data(7)
            .display_shadow(1.5, 0.5)
            .display_left_rotation([0.0, 0.0, 0.0, 1.0])
            .display_right_rotation([0.0, 0.7, 0.0, 0.7])
            .display_interpolation_delay(1)
            .display_interpolation_duration(5)
            .display_size(2.0, 3.0)
            .build();
        assert_eq!(data(&K::TextDisplay, &metas), want);
    }

    #[test]
    fn block_display_and_item_context_match() {
        let want = packets::entity_data(7)
            .display_block("minecraft:stone")
            .build();
        assert_eq!(
            data(&K::BlockDisplay, &[Meta::Block("minecraft:stone".into())]),
            want
        );
        let want = packets::entity_data(7).display_item_context(5).build();
        assert_eq!(data(&K::ItemDisplay, &[Meta::ItemContext(5)]), want);
    }

    #[test]
    fn generic_flags_match_the_named_setters() {
        let want = packets::entity_data(7)
            .silent(true)
            .no_gravity(true)
            .build();
        assert_eq!(
            data(&K::Item, &[Meta::Silent(true), Meta::NoGravity(true)]),
            want
        );
    }

    #[test]
    fn interaction_hitbox_uses_8_9_10() {
        let p = data(
            &K::Interaction,
            &[Meta::InteractionSize {
                width: 1.2,
                height: 0.9,
                response: true,
            }],
        );
        let want = packets::entity_data(7)
            .item(8, "float", Some(Nbt::Float(1.2)))
            .item(9, "float", Some(Nbt::Float(0.9)))
            .item(10, "boolean", Some(Nbt::from(true)))
            .build();
        assert_eq!(p, want);
    }

    #[test]
    fn nothing_to_send_is_none() {
        let items = indices::raw_items_all(&K::Interaction, &[Meta::Text("x".into())]);
        assert!(data_packet_from_items(1, &items).unwrap().is_none());
    }

    #[test]
    fn add_entity_packet_has_kind_position_and_rotation() {
        let s = EntitySpawn {
            id: 42,
            kind: K::TextDisplay,
            pos: ModelVec3::new(1.5, 64.0, -2.5),
            yaw: 90.0,
            pitch: 0.0,
            meta: vec![Meta::Text("x".into())],
        };
        let p = add_packet(&s);
        assert_eq!(p.name(), "minecraft:add_entity");
        let v = p.value();
        assert_eq!(v.get("entity_id"), Some(&Nbt::Int(42)));
        assert_eq!(
            v.get("entity_type"),
            Some(&Nbt::String("minecraft:text_display".into()))
        );
        assert_eq!(
            v.get("position"),
            Some(&Nbt::List(vec![
                Nbt::Double(1.5),
                Nbt::Double(64.0),
                Nbt::Double(-2.5)
            ]))
        );
        assert_eq!(v.get("y_rot"), Some(&Nbt::Byte(packets::angle(90.0))));
        let all = spawn_packets(&s).expect("packets");
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].name(), "minecraft:set_entity_data");
    }

    #[test]
    fn spawn_without_metadata_sends_only_add_entity() {
        let s = EntitySpawn {
            id: 1,
            kind: K::Mob("minecraft:cow".into()),
            pos: ModelVec3::default(),
            yaw: 0.0,
            pitch: 0.0,
            meta: vec![Meta::Text("ignored on a mob".into())],
        };
        assert_eq!(spawn_packets(&s).expect("packets").len(), 1);
    }

    #[test]
    fn teleport_and_remove_packets() {
        let t = teleport_entity(3, vec3_of(ModelVec3::new(1.0, 2.0, 3.0)), 10.0, 0.0, false);
        assert_eq!(t.name(), "minecraft:teleport_entity");
        let r = remove_entities(&[1, 2]);
        assert_eq!(r.name(), "minecraft:remove_entities");
    }

    #[test]
    fn player_ids_round_trip_into_uuids() {
        let id = PlayerId::from_parts(0x0123_4567_89ab_cdef, 0xfedc_ba98_7654_3210);
        let u = uuid_of(id);
        assert_eq!((u.hi, u.lo), (0x0123_4567_89ab_cdef, 0xfedc_ba98_7654_3210));
    }

    #[test]
    fn kind_tracking_is_reference_counted() {
        let b = PacketBackend::new();
        b.track(5, &K::TextDisplay, 2);
        assert_eq!(b.kind_of(5, &[]), K::TextDisplay);
        b.untrack(&[5], 1);
        assert_eq!(b.tracked(), 1);
        b.untrack(&[5], 1);
        assert_eq!(b.tracked(), 0);
        // Unknown ids are guessed from the metas.
        assert_eq!(
            b.kind_of(
                9,
                &[Meta::InteractionSize {
                    width: 1.0,
                    height: 1.0,
                    response: true
                }]
            ),
            K::Interaction
        );
        b.track(1, &K::Item, 1);
        b.forget_all();
        assert_eq!(b.tracked(), 0);
    }

    #[test]
    fn forgetting_ids_releases_the_kind_table_without_packets() {
        use crate::render::backend::ViewerBackend as _;
        let b = PacketBackend::new();
        for id in 0..1000 {
            b.track(id, &K::TextDisplay, 1);
        }
        let ids: Vec<i32> = (0..1000).collect();
        b.forget(&ids);
        assert_eq!(b.tracked(), 0);
        // Forgetting twice, or ids that were never tracked, is harmless.
        b.forget(&ids);
        b.forget(&[-1, i32::MAX]);
        assert_eq!(b.tracked(), 0);
        // A shared id stays until the last viewer lets go.
        b.track(7, &K::Item, 2);
        b.forget(&[7]);
        assert_eq!(b.tracked(), 1);
        b.forget(&[7]);
        assert_eq!(b.tracked(), 0);
    }

    #[test]
    fn the_fallback_entity_id_is_refused_before_anything_is_sent() {
        let b = PacketBackend::new();
        let s = EntitySpawn {
            id: NO_ENTITY_ID,
            kind: K::TextDisplay,
            pos: ModelVec3::default(),
            yaw: 0.0,
            pitch: 0.0,
            meta: vec![Meta::Text("x".into())],
        };
        assert!(matches!(
            b.spawn(PlayerId(1), &s),
            Err(BackendError::Host(_))
        ));
        let failed = b.spawn_many(&[PlayerId(1), PlayerId(2)], &s);
        assert_eq!(failed.len(), 2);
        assert_eq!(b.tracked(), 0);
    }

    #[test]
    fn host_errors_map_to_viewer_gone() {
        let gone = Error::from(ErrorCode::NotFound);
        assert_eq!(host_error(&gone), BackendError::ViewerGone);
        assert!(matches!(
            host_error(&Error::from(ErrorCode::Denied)),
            BackendError::Host(_)
        ));
    }
}
