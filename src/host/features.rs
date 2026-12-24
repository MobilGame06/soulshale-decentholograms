//! Damage and healing display handlers (work package WP10).
//!
//! Both handlers observe the events after everything else (`MONITOR`, cancelled events are
//! skipped), read the entity state with a few property calls and hand plain values to the pure
//! decisions in `crate::features`. The floating text is a temporary, unsaved one-line hologram:
//! it goes through the registry and the engine like any hologram (so colours, placeholders and
//! animations work) and is removed after `duration` ticks.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use soulshale_plugin::prelude::*;
use soulshale_plugin::{BlockPos, Owner, WorldHandle, scheduler};

use super::{DecentHolograms, Registrar};
use crate::config::DisplayFeature;
use crate::features::profiler::{self, metrics};
use crate::features::{
    self, CritState, DamageInput, Feature, Jitter, Subject, display_position, temp_hologram,
};
use crate::model::Vec3;
use crate::runtime::Runtime;

static WORLD_NAMES: Mutex<Option<HashMap<(u32, u32), String>>> = Mutex::new(None);

/// The name of a world handle: looked up among the default world names and the worlds the
/// holograms use (the SDK has no handle-to-name query for plugins).
fn world_name(rt: &Runtime, world: WorldHandle) -> Option<String> {
    let key = (world.index, world.generation);
    {
        let guard = WORLD_NAMES.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(n) = guard.as_ref().and_then(|m| m.get(&key)) {
            return Some(n.clone());
        }
    }
    let mut candidates: Vec<String> = ["world", "world_nether", "world_the_end"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    candidates.extend(rt.registry.all().iter().map(|h| h.location.world.clone()));
    candidates.sort();
    candidates.dedup();
    let mut found = None;
    let mut guard = WORLD_NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    let map = guard.get_or_insert_with(HashMap::new);
    for name in candidates {
        if let Ok(w) = World::find(&name) {
            map.insert((w.0.index, w.0.generation), name.clone());
            if (w.0.index, w.0.generation) == key {
                found = Some(name);
            }
        }
    }
    found
}

fn seed() -> u64 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    t ^ features::next_temp_name().len() as u64
}

/// Shows `text` at `pos` for `duration` ticks.
fn show(plugin: &DecentHolograms, world: &str, pos: Vec3, text: &str, duration: u32, height: f64) {
    let rt = &plugin.runtime;
    let budget = features::temp_budget();
    if !budget.try_acquire() {
        return;
    }
    let mut jitter = Jitter::new(seed() ^ pos.x.to_bits() ^ pos.z.to_bits().rotate_left(17));
    let at = display_position(pos, height, &mut jitter);
    let name = features::next_temp_name();
    let h = temp_hologram(
        name.clone(),
        world,
        at,
        text,
        &rt.core.get().config.defaults,
    );
    if rt.registry.insert(h).is_err() {
        budget.release();
        return;
    }
    rt.engine.get().refresh(&name);
    let rt = Arc::clone(&plugin.runtime);
    // Removal runs from a scheduled task, never inside the event handler.
    let (rt2, name2) = (Arc::clone(&rt), name.clone());
    let scheduled = scheduler::run_on(Owner::Global, u64::from(duration), move |_| {
        rt.registry.remove(&name);
        rt.engine.get().hide_everywhere(&name);
        budget.release();
        Ok(())
    });
    if scheduled.is_err() {
        // Nothing will remove it later: remove it now so that it cannot stay forever.
        rt2.registry.remove(&name2);
        rt2.engine.get().hide_everywhere(&name2);
        budget.release();
    }
}

fn subject(ctx: &Ctx<'_>, entity: Uuid, kind: &str) -> Subject {
    Subject {
        is_player: kind == "minecraft:player",
        is_living: ctx.entity(entity).health().is_ok(),
        is_armor_stand: kind == "minecraft:armor_stand",
    }
}

fn crit_state(ctx: &Ctx<'_>, attacker: Uuid, world: WorldHandle) -> Option<CritState> {
    let e = ctx.entity(attacker);
    if e.kind().ok()?.name().ok()? != "minecraft:player" {
        return None;
    }
    let fall_distance = e.fall_distance().ok()?;
    let on_ground = e.on_ground().unwrap_or(true);
    if fall_distance <= 0.0 || on_ground {
        return Some(CritState {
            fall_distance,
            on_ground,
            in_vehicle: false,
            blind: false,
            on_climbable: false,
            slow_falling: false,
        });
    }
    let snbt = e.nbt().unwrap_or_default();
    let loc = e.location().ok()?;
    let pos = BlockPos {
        x: loc.pos.x.floor() as i32,
        y: loc.pos.y.floor() as i32,
        z: loc.pos.z.floor() as i32,
    };
    let block = ctx
        .world(world)
        .block(pos)
        .ok()
        .and_then(|b| b.kind().ok())
        .and_then(|k| k.name().ok())
        .unwrap_or_default();
    Some(CritState {
        fall_distance,
        on_ground,
        in_vehicle: matches!(e.vehicle(), Ok(Some(_))),
        blind: features::snbt_has_effect(&snbt, "minecraft:blindness"),
        on_climbable: block == "minecraft:ladder" || block == "minecraft:vine",
        slow_falling: features::snbt_has_effect(&snbt, "minecraft:slow_falling"),
    })
}

fn on_damage(
    plugin: &DecentHolograms,
    ctx: &Ctx<'_>,
    e: &mut event::EntityDamageEvent<'_>,
) -> Result<()> {
    let set = features::global();
    if !set.damage.enabled() || e.is_cancelled() {
        return Ok(());
    }
    let _t = profiler::global().start_timer(metrics::FEATURE_DISPLAY);
    let cfg: DisplayFeature = set.damage.settings();
    let kind = Key::from_raw(e.kind()).name().unwrap_or_default();
    let who = subject(ctx, e.entity(), &kind);
    let damage_type = Key::from_raw(e.damage_type()).name().unwrap_or_default();
    let damage = features::final_damage(
        &DamageInput {
            amount: e.amount(),
            protection: e.protection(),
            armor: e.armor(),
            toughness: e.toughness(),
            resistance: e.resistance(),
            absorption: e.absorption(),
        },
        &damage_type,
    );
    let attacker = e.attacker();
    let critical = (attacker.hi, attacker.lo) != (0, 0)
        && crit_state(ctx, attacker, e.world()).is_some_and(|s| features::is_critical(&s));
    let Some(text) = features::damage_text(&cfg, damage, &who, critical) else {
        return Ok(());
    };
    let Ok(loc) = ctx.entity(e.entity()).location() else {
        return Ok(());
    };
    let Some(world) = world_name(&plugin.runtime, e.world()) else {
        return Ok(());
    };
    show(
        plugin,
        &world,
        Vec3::new(loc.pos.x, loc.pos.y, loc.pos.z),
        &text,
        cfg.duration,
        cfg.height,
    );
    Ok(())
}

fn on_heal(
    plugin: &DecentHolograms,
    ctx: &Ctx<'_>,
    e: &mut event::RegainHealthEvent<'_>,
) -> Result<()> {
    let set = features::global();
    if !set.healing.enabled() || e.is_cancelled() {
        return Ok(());
    }
    let _t = profiler::global().start_timer(metrics::FEATURE_DISPLAY);
    let cfg = set.healing.settings();
    let entity = ctx.entity(e.entity());
    let kind = Key::from_raw(e.kind()).name().unwrap_or_default();
    let who = subject(ctx, e.entity(), &kind);
    let full = match (entity.health(), entity.max_health()) {
        (Ok(h), Ok(m)) => h >= m,
        _ => false,
    };
    let Some(text) = features::heal_text(&cfg, f64::from(e.amount()), &who, full) else {
        return Ok(());
    };
    let Ok(loc) = entity.location() else {
        return Ok(());
    };
    let Some(world) = world_name(&plugin.runtime, loc.world) else {
        return Ok(());
    };
    show(
        plugin,
        &world,
        Vec3::new(loc.pos.x, loc.pos.y, loc.pos.z),
        &text,
        cfg.duration,
        cfg.height,
    );
    Ok(())
}

/// Registers the damage and healing handlers. They stay registered; the feature switch decides
/// whether they do anything, so `/dh features enable` works at runtime.
///
/// # Errors
/// When the host refuses a registration.
pub fn register(load: &mut Registrar<'_>, rt: &Arc<Runtime>) -> Result<()> {
    features::global().reload_all(&rt.core.get().config);
    load.on::<event::EntityDamage>()
        .priority(Priority::MONITOR)
        .ignore_cancelled()
        .handle(on_damage)?;
    load.on::<event::EntityRegainHealth>()
        .priority(Priority::MONITOR)
        .ignore_cancelled()
        .handle(on_heal)?;
    Ok(())
}
