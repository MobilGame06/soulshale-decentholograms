//! Display holograms over the SDK (work package WP9): installs the player and registry hooks of
//! the display hub, forwards join, leave, respawn and world change events to its queue, and runs
//! the display engine once per game tick. All decisions live in `model::display`.
//!
//! Handlers only queue; the tick task does the work, so no handler calls into another plugin.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use soulshale_plugin::abi::Uuid;
use soulshale_plugin::abi::worlds::WorldInfo;
use soulshale_plugin::prelude::*;
use soulshale_plugin::{data_dir, registry_entries};

use super::Registrar;
use crate::engine::visibility::PlayerSnapshot;
use crate::model::display::engine::{DisplayEngine, DisplayText, PassCtx, RenderedLine};
use crate::model::display::hub::{DisplayHost, ViewerEvent};
use crate::model::display::store::Spawner;
use crate::model::{FlagSet, Location, PlayerId, Vec3};
use crate::runtime::Runtime;
use crate::store::worlds::{looks_like_uuid, uuid_text};
use crate::text::format::{FormatContext, Formatter};

/// Item and block ids, read from the host once (they never change while it runs).
#[derive(Debug, Default)]
struct Ids {
    items: Vec<String>,
    blocks: Vec<String>,
}

static IDS: OnceLock<Ids> = OnceLock::new();

fn ids() -> &'static Ids {
    IDS.get_or_init(|| Ids {
        items: registry_entries("minecraft:item").unwrap_or_default(),
        blocks: registry_entries("minecraft:block").unwrap_or_default(),
    })
}

/// The key a world is known by: its UUID text (the same form the hologram files use). `None`
/// before the world was first loaded.
fn world_key(world: World) -> Option<String> {
    let mut key = None;
    let _ = world.info(|i: &WorldInfo| {
        if i.size >= soulshale_plugin::abi::size_of::<WorldInfo>() && !i.uid.is_nil() {
            key = Some(uuid_text(i.uid.to_u128()));
        }
    });
    key
}

/// The loaded world a location's world text names: a world name or a world UUID.
fn resolve_world(text: &str) -> Option<World> {
    if let Ok(w) = World::find(text) {
        return Some(w);
    }
    if looks_like_uuid(text) {
        return World::all()
            .ok()?
            .into_iter()
            .find(|w| world_key(*w).is_some_and(|k| k.eq_ignore_ascii_case(text)));
    }
    None
}

/// The key of a world text, or the text itself when no loaded world matches (it then matches no
/// viewer).
fn canonical(text: &str) -> String {
    resolve_world(text)
        .and_then(world_key)
        .unwrap_or_else(|| text.to_owned())
}

fn id_of(u: Uuid) -> PlayerId {
    PlayerId::from_parts(u.hi, u.lo)
}

fn uuid_of(p: PlayerId) -> Uuid {
    let (hi, lo) = p.to_parts();
    Uuid { hi, lo }
}

/// The hub's window onto the server.
struct SdkHost;

impl DisplayHost for SdkHost {
    fn player_location(&self, player: PlayerId, eye_level: bool) -> Option<Location> {
        let pos = Player::new(uuid_of(player)).position().ok()?;
        let name = World(pos.world);
        let name = world_key(name)?;
        let at = if eye_level { pos.eye } else { pos.pos };
        Some(Location {
            world: name,
            x: at.x,
            y: at.y,
            z: at.z,
            yaw: f64::from(pos.yaw),
            pitch: f64::from(pos.pitch),
        })
    }

    fn teleport(&self, player: PlayerId, to: &Location) -> Result<(), String> {
        let world = resolve_world(&to.world)
            .map(|w| w.0)
            .ok_or_else(|| format!("world {} is not loaded", to.world))?;
        let target = soulshale_plugin::abi::Location {
            world,
            pos: soulshale_plugin::abi::Vec3 {
                x: to.x,
                y: to.y,
                z: to.z,
            },
            yaw: to.yaw as f32,
            pitch: to.pitch as f32,
        };
        let uuid = uuid_of(player);
        scheduler::run_on(Owner::of_entity(uuid), 0, move |_| {
            Player::new(uuid).move_to(&target)
        })
        .map(drop)
        .map_err(|e| e.to_string())
    }

    fn world_exists(&self, world: &str) -> bool {
        resolve_world(world).is_some()
    }

    fn is_item(&self, id: &str) -> bool {
        let list = &ids().items;
        list.is_empty() || list.iter().any(|i| i == id)
    }

    fn is_block(&self, id: &str) -> bool {
        let list = &ids().blocks;
        list.is_empty() || list.iter().any(|i| i == id)
    }

    fn item_ids(&self) -> Vec<String> {
        ids().items.clone()
    }

    fn block_ids(&self) -> Vec<String> {
        ids().blocks.clone()
    }
}

/// The text pipeline of a display line: replacements, `{player}`, placeholders, animations and
/// colours, in the order every other hologram uses.
struct PipelineText {
    rt: Arc<Runtime>,
}

impl DisplayText for PipelineText {
    fn render(&self, viewer: PlayerId, viewer_name: &str, line: &str, tick: u64) -> RenderedLine {
        let rt = &self.rt;
        let placeholders = rt.resolver.get();
        let animations = rt.animations.get();
        let colors = rt.colors.get();
        let config = &rt.core.get().config;
        let formatter = Formatter {
            replacements: &config.replacements,
            placeholders: &*placeholders,
            animations: &*animations,
            colors: &*colors,
            placeholders_in_animations: config.allow_placeholders_inside_animations,
        };
        let ctx = FormatContext {
            viewer: Some(viewer),
            player_name: viewer_name.to_owned(),
            page: 1,
            pages: 1,
            flags: FlagSet::empty(),
            tick,
        };
        let out = formatter.format(line, &ctx);
        RenderedLine {
            text: out.legacy,
            placeholders: out.dynamic_placeholders,
            animations: out.dynamic_animations,
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// One game tick of the engine.
fn tick(rt: &Arc<Runtime>, engine: &DisplayEngine, text: &PipelineText, counter: &Mutex<u64>) {
    let n = {
        let mut c = counter.lock().unwrap_or_else(PoisonError::into_inner);
        *c += 1;
        *c
    };
    if rt.displays.is_empty() && engine.spawned() == 0 {
        // Nothing to show or to clean up; still drain the queues so they stay small.
        let _ = rt.displays.take_events();
        let _ = rt.displays.take_changes();
        return;
    }
    let Ok(positions) = Player::positions() else {
        return;
    };
    let mut cache: std::collections::HashMap<u64, Option<String>> =
        std::collections::HashMap::new();
    let players: Vec<PlayerSnapshot> = positions
        .iter()
        .filter_map(|p| {
            let handle = (u64::from(p.world.index) << 32) | u64::from(p.world.generation);
            let world = cache
                .entry(handle)
                .or_insert_with(|| world_key(World(p.world)))
                .clone()?;
            Some(PlayerSnapshot {
                id: id_of(p.player),
                world,
                pos: Vec3 {
                    x: p.pos.x,
                    y: p.pos.y,
                    z: p.pos.z,
                },
            })
        })
        .collect();
    let backend = rt.backend.get();
    let memo: std::cell::RefCell<std::collections::HashMap<String, String>> =
        std::cell::RefCell::default();
    let canon = |w: &str| {
        if let Some(k) = memo.borrow().get(w) {
            return k.clone();
        }
        let k = canonical(w);
        memo.borrow_mut().insert(w.to_owned(), k.clone());
        k
    };
    let names = |p: PlayerId| Player::new(uuid_of(p)).name().unwrap_or_default();
    let ctx = PassCtx {
        hub: &rt.displays,
        backend: &*backend,
        text,
        names: &names,
        canon: &canon,
        tick: n,
        now_ms: now_ms(),
    };
    let report = engine.tick(&ctx, &players);
    for e in report.errors {
        soulshale_plugin::warn!("displays: {e}");
    }
}

static ENGINE: OnceLock<Arc<DisplayEngine>> = OnceLock::new();

/// Removes every display entity from every viewer (plugin disable). Safe to call twice.
pub fn remove_all_entities(rt: &Runtime) {
    if let Some(e) = ENGINE.get() {
        let report = e.remove_all(&*rt.backend.get());
        for err in report.errors {
            soulshale_plugin::warn!("displays: {err}");
        }
    }
}

/// Registers the display hub's host hooks, its player events and the engine task.
///
/// # Errors
/// When the host refuses a registration.
pub fn register(load: &mut Registrar<'_>, rt: &Arc<Runtime>) -> Result<()> {
    rt.displays.set_host(Arc::new(SdkHost));
    match data_dir() {
        Ok(dir) => {
            let spawn: Spawner = Arc::new(|job| {
                if let Err(e) = scheduler::run_async(job) {
                    soulshale_plugin::warn!("displays: could not queue a save: {e}");
                }
            });
            for w in rt.displays.attach_dir(&dir, spawn) {
                soulshale_plugin::warn!("displays: {w}");
            }
            soulshale_plugin::info!("loaded {} display hologram(s)", rt.displays.len());
        }
        Err(e) => soulshale_plugin::warn!("no data folder ({e}): displays are not saved"),
    }

    load.on::<event::PlayerJoin>().handle(|p, _, e| {
        p.runtime
            .displays
            .push_event(ViewerEvent::Join(id_of(e.player())));
        Ok(())
    })?;
    load.on::<event::PlayerLeave>().handle(|p, _, e| {
        p.runtime
            .displays
            .push_event(ViewerEvent::Leave(id_of(e.player())));
        Ok(())
    })?;
    load.on::<event::PlayerRespawn>().handle(|p, _, e| {
        p.runtime
            .displays
            .push_event(ViewerEvent::Respawn(id_of(e.player())));
        Ok(())
    })?;
    load.on::<event::PlayerChangeWorld>().handle(|p, _, e| {
        p.runtime
            .displays
            .push_event(ViewerEvent::WorldChange(id_of(e.player())));
        Ok(())
    })?;

    let engine = Arc::new(DisplayEngine::new());
    let _ = ENGINE.set(engine.clone());
    let text = Arc::new(PipelineText { rt: rt.clone() });
    let counter = Arc::new(Mutex::new(0_u64));
    let task_rt = rt.clone();
    scheduler::every(Owner::Global, 1, 1, move |_| {
        tick(&task_rt, &engine, &text, &counter);
        Ok(())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_round_trip() {
        for v in [
            0_u128,
            1,
            u128::MAX,
            0x1234_5678_9abc_def0_0fed_cba9_8765_4321,
        ] {
            assert_eq!(id_of(uuid_of(PlayerId(v))), PlayerId(v));
        }
    }
}
