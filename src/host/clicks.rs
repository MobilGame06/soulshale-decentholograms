//! `attack`/`interact` packet listeners, click events and the `ActionExecutor` over the SDK
//! (work package WP5).
//!
//! Flow (docs/ARCHITECTURE.md sections 3 to 5): the listeners run on the network thread and only
//! look the entity id up in the shared [`ClickIndex`](crate::engine::click::ClickIndex), cancel
//! the packet and schedule a task on the player's owner. The task validates the click
//! (cooldown, world, distance, page), fires the cancellable `decentholograms:click` event and
//! runs the actions. Actions never run inside a listener or an event handler.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use soulshale_plugin::abi::network::packet_state;
use soulshale_plugin::abi::players::{player_flag, sound_source};
use soulshale_plugin::nbt::{Compound, Nbt};
use soulshale_plugin::network::{self, Packet};
use soulshale_plugin::prelude::*;
use soulshale_plugin::{Sender, registry_entries, run_console};

use super::Registrar;
use crate::api::ApiEvent;
use crate::engine::click::exec::{ActionHost, ActionRunner};
use crate::engine::click::input::{Hand, PacketClick, Route, entity_id_from, route};
use crate::engine::click::{ClickPlan, ClickRequest, ClickTarget, Lookup, plan_click, run_chain};
use crate::model::{PlayerId, TeleportTarget};
use crate::runtime::Runtime;
use crate::sound::SoundTable;

/// Length of one game tick; the click cooldown is counted in ticks of wall time because the
/// listener side must not depend on the engine's tick task being installed.
const TICK: Duration = Duration::from_millis(50);

/// Shared state of the click listeners and tasks.
struct ClickState {
    rt: Arc<Runtime>,
    started: Instant,
}

impl ClickState {
    fn tick(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis() / TICK.as_millis()).unwrap_or(u64::MAX)
    }
}

/// The kinds of the custom events, registered in [`register`], in the order of
/// [`ApiEvent::NAMES`].
static EVENT_KINDS: OnceLock<[u32; 6]> = OnceLock::new();

fn uuid_of(id: PlayerId) -> Uuid {
    Uuid::from_u128(id.0)
}

fn player_id(uuid: Uuid) -> PlayerId {
    PlayerId::from_parts(uuid.hi, uuid.lo)
}

/// The payload of an API event as NBT strings; `extra` entries are added after the fields.
fn payload(event: &ApiEvent, extra: Vec<(&str, Nbt)>) -> Compound {
    let mut c = Compound::new();
    for (k, v) in event.fields() {
        c.insert(k, v);
    }
    for (k, v) in extra {
        c.insert(k, v);
    }
    c
}

/// Fires one of the `decentholograms:*` events with `Ctx::fire`; whether a handler cancelled it
/// (only `click` is meant to be cancelled).
///
/// Must be called from a scheduled task or a command, never from inside a handler of this
/// plugin's own events (docs/ARCHITECTURE.md section 4, rule 3). Before [`register`] ran it
/// does nothing and returns `false`.
///
/// # Errors
/// When the host refuses the event.
pub fn fire_api_event(ctx: &Ctx<'_>, event: &ApiEvent) -> Result<bool> {
    fire_with(ctx, event, Vec::new())
}

fn fire_with(ctx: &Ctx<'_>, event: &ApiEvent, extra: Vec<(&str, Nbt)>) -> Result<bool> {
    let Some(kinds) = EVENT_KINDS.get() else {
        return Ok(false);
    };
    let Some(i) = ApiEvent::NAMES.iter().position(|n| *n == event.name()) else {
        return Ok(false);
    };
    ctx.fire(kinds[i], &payload(event, extra).to_bytes())
}

/// The sound names of the host, filled on first use.
fn sound_table() -> Arc<SoundTable> {
    static TABLE: OnceLock<Arc<SoundTable>> = OnceLock::new();
    if let Some(t) = TABLE.get() {
        return t.clone();
    }
    match registry_entries("minecraft:sound_event") {
        Ok(ids) if !ids.is_empty() => TABLE
            .get_or_init(|| Arc::new(SoundTable::from_vanilla_ids(ids)))
            .clone(),
        // The registry is not readable yet: vanilla ids still work; try again next time.
        _ => Arc::new(SoundTable::default()),
    }
}

/// Decodes the fields of an `attack` or `interact` packet.
fn decode(packet: &Packet<'_>, right: bool) -> Option<PacketClick> {
    let value = packet.value().ok()?;
    let entity_id = value
        .get("entity_id")
        .and_then(Nbt::as_i64)
        .and_then(entity_id_from)?;
    if !right {
        return Some(PacketClick::attack(entity_id));
    }
    let hand = value
        .get("hand")
        .and_then(Nbt::as_str)
        .map_or(Hand::Main, Hand::parse);
    let secondary = value
        .get("using_secondary_action")
        .and_then(Nbt::as_bool)
        .unwrap_or(false);
    Some(PacketClick::interact(entity_id, hand, secondary))
}

/// What the network thread does with one packet.
fn on_packet(state: &Arc<ClickState>, packet: &mut Packet<'_>, right: bool) -> Result<()> {
    let player = packet.player();
    if player.is_nil() || state.rt.clicks.is_idle() {
        return Ok(());
    }
    let Some(click) = decode(packet, right) else {
        return Ok(());
    };
    let lookup = state.rt.clicks.classify(click.entity_id);
    match route(&click, &lookup) {
        Route::Pass => Ok(()),
        Route::Cancel => {
            packet.cancel();
            Ok(())
        }
        Route::Handle => {
            packet.cancel();
            let Lookup::Live(target) = lookup else {
                return Ok(());
            };
            let state = state.clone();
            scheduler::run_on(Owner::of_entity(player), 0, move |ctx| {
                handle_click(&state, ctx, player, click, &target)
            })
            .map(drop)
        }
    }
}

fn sneaking(ctx: &Ctx<'_>, player: Uuid) -> bool {
    ctx.player(player)
        .state()
        .is_ok_and(|s| s.flags & player_flag::SNEAKING != 0)
}

/// Validates and runs one click on the player's owner.
fn handle_click(
    state: &ClickState,
    ctx: &Ctx<'_>,
    player: Uuid,
    packet: PacketClick,
    target: &ClickTarget,
) -> Result<()> {
    let rt = &state.rt;
    let viewer = player_id(player);
    let Some(hologram) = rt.registry.get(&target.hologram) else {
        return Ok(());
    };
    let Some(snapshot) = rt
        .players
        .get()
        .snapshots()
        .into_iter()
        .find(|s| s.id == viewer)
    else {
        return Ok(());
    };
    let click = packet.click_type(|| sneaking(ctx, player));
    let engine = rt.engine.get();
    let request = ClickRequest {
        viewer,
        entity_id: packet.entity_id,
        click,
        tick: state.tick(),
        world: snapshot.world,
        pos: snapshot.pos,
    };
    let plan = {
        let mut cooldown = rt
            .cooldown
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        plan_click(
            &request,
            target,
            &hologram,
            engine.page_of(viewer, &target.hologram),
            &mut cooldown,
            rt.core.get().config.click_cooldown,
        )
    };
    let ClickPlan::Accepted { actions } = plan else {
        return Ok(());
    };

    let event = ApiEvent::Click {
        hologram: target.hologram.clone(),
        page: target.page,
        click: click.name().to_owned(),
        entity_id: packet.entity_id,
    };
    let name = Player::new(player).name().unwrap_or_default();
    let extra = vec![
        ("player", Nbt::uuid(player)),
        ("player_name", Nbt::from(name)),
    ];
    match fire_with(ctx, &event, extra) {
        Ok(true) => return Ok(()),
        Ok(false) => {}
        Err(e) => soulshale_plugin::warn!("could not fire the click event: {e}"),
    }
    if actions.is_empty() {
        return Ok(());
    }

    let host = SdkHost { ctx };
    let (resolver, colors) = (rt.resolver.get(), rt.colors.get());
    let sounds = sound_table();
    let runner = ActionRunner {
        host: &host,
        resolver: &*resolver,
        colors: &*colors,
        sounds: &sounds,
        engine: &*engine,
        registry: &*rt.registry,
    };
    let (_, failures) = run_chain(&actions, viewer, &target.hologram, &runner);
    for f in failures {
        soulshale_plugin::warn!("hologram {}: {f}", target.hologram);
    }
    Ok(())
}

/// The actions over the SDK. Lives for one click task on the player's owner.
struct SdkHost<'a, 'c> {
    ctx: &'a Ctx<'c>,
}

fn err(e: &Error) -> String {
    e.to_string()
}

impl ActionHost for SdkHost<'_, '_> {
    fn player_name(&self, viewer: PlayerId) -> Option<String> {
        Player::new(uuid_of(viewer)).name().ok()
    }

    fn send_message(&self, viewer: PlayerId, legacy: &str) -> Result<(), String> {
        Player::new(uuid_of(viewer))
            .send(Text::legacy(legacy))
            .map_err(|e| err(&e))
    }

    fn player_command(&self, viewer: PlayerId, line: &str) -> Result<(), String> {
        let uuid = uuid_of(viewer);
        let world = Player::new(uuid).info().map_err(|e| err(&e))?.world;
        let result = self
            .ctx
            .world(world)
            .run_command(Sender::Player(uuid), line)
            .map_err(|e| err(&e))?;
        if result.parsed == 0 {
            return Err(format!("`{line}` is not a command the player may run"));
        }
        Ok(())
    }

    fn player_chat(&self, viewer: PlayerId, text: &str) -> Result<(), String> {
        // The SDK has no "chat as player". Live test: broadcasting a fake `<name> text` line shows
        // the line to everybody and skips chat rules, so `COMMAND:text` without a `/` is run as a
        // command instead (the documented deviation, FEATURES-PLAN section 9).
        self.player_command(viewer, text)
    }

    fn console_command(&self, line: &str) -> Result<(), String> {
        run_console(line).map_err(|e| err(&e))
    }

    fn plugin_message(&self, viewer: PlayerId, channel: &str, data: &[u8]) -> Result<(), String> {
        Player::new(uuid_of(viewer))
            .plugin_message(channel, data)
            .map_err(|e| err(&e))
    }

    fn teleport(&self, viewer: PlayerId, target: &TeleportTarget) -> Result<(), String> {
        let player = Player::new(uuid_of(viewer));
        let here = player.position().map_err(|e| err(&e))?;
        let world = match &target.world {
            Some(name) => {
                World::find(name)
                    .map_err(|_| format!("no world `{name}`"))?
                    .0
            }
            None => here.world,
        };
        #[allow(clippy::cast_possible_truncation)]
        let to = Location {
            world,
            pos: Vec3 {
                x: target.x,
                y: target.y,
                z: target.z,
            },
            yaw: target.yaw.map_or(here.yaw, |v| v as f32),
            pitch: target.pitch.map_or(here.pitch, |v| v as f32),
        };
        player.move_to(&to).map_err(|e| err(&e))
    }

    fn play_sound(
        &self,
        viewer: PlayerId,
        sound: &str,
        volume: f32,
        pitch: f32,
    ) -> Result<(), String> {
        let player = Player::new(uuid_of(viewer));
        let at = player.position().map_err(|e| err(&e))?.pos;
        player
            .sound(sound, sound_source::MASTER, at, volume, pitch)
            .map_err(|e| err(&e))
    }

    fn has_permission(&self, viewer: PlayerId, node: &str) -> bool {
        Player::new(uuid_of(viewer))
            .has_permission(node)
            .unwrap_or(false)
    }
}

/// Resolves a packet name with and without the namespace.
fn packet_named(name: &str) -> Result<i32> {
    let full = format!("minecraft:{name}");
    network::packet_id(packet_state::PLAY, false, &full)
        .or_else(|_| network::packet_id(packet_state::PLAY, false, name))
}

fn listen(state: &Arc<ClickState>, name: &str, right: bool) -> Result<()> {
    let id = packet_named(name)?;
    let state = state.clone();
    network::listen(false, packet_state::PLAY, id)
        .handle(move |packet| on_packet(&state, packet, right))
        .map(drop)
}

/// Registers the `decentholograms:*` event kinds and the two serverbound listeners. A failing
/// listener is logged and leaves holograms visible but not clickable.
///
/// # Errors
/// When the host refuses an event kind.
pub fn register(load: &mut Registrar<'_>, rt: &Arc<Runtime>) -> Result<()> {
    let mut kinds = [0u32; 6];
    for (slot, name) in kinds.iter_mut().zip(ApiEvent::NAMES) {
        *slot = load.event_kind(name)?;
    }
    let _ = EVENT_KINDS.set(kinds);

    let state = Arc::new(ClickState {
        rt: rt.clone(),
        started: Instant::now(),
    });
    for (name, right) in [("attack", false), ("interact", true)] {
        if let Err(e) = listen(&state, name, right) {
            soulshale_plugin::warn!("holograms are not clickable: no `{name}` listener ({e})");
        }
    }
    Ok(())
}
