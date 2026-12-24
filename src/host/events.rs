//! Join, leave, respawn, teleport, world-change handlers and the 1-tick scheduler task (work
//! package WP4).
//!
//! Re-entrancy rules (docs/ARCHITECTURE.md section 4): the handlers here only call the
//! `on_*` methods of the engine, which update plain state under short locks. They never send a
//! packet, never fire an event, never call another plugin and never move a player, so none of
//! them needs the `nested` flag and none can trigger one of our own handlers. The packets of a
//! resync go out from the 1-tick task, a few ticks later (see `engine::resync` for the delays).

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use soulshale_plugin::prelude::*;

use super::Registrar;
use super::players::{player_id, uuid_of};
use crate::api::ApiEvent;
use crate::engine::changes::{CHECK_PERIOD, RegistryEvents};
use crate::engine::control::{Engine, EngineDeps};
use crate::engine::render_composer::RenderComposer;
use crate::runtime::Runtime;

static ENGINE: OnceLock<Arc<Engine>> = OnceLock::new();
static TICKER_STARTED: AtomicBool = AtomicBool::new(false);

/// The concrete engine of this plugin build, for adapters that need more than
/// `EngineControl` (the viewer-list API, the reload hook, `respawn`). `None` before `register`.
#[must_use]
pub fn engine() -> Option<Arc<Engine>> {
    ENGINE.get().cloned()
}

fn fire(ctx: &Ctx<'_>, event: &ApiEvent) {
    if let Err(e) = super::clicks::fire_api_event(ctx, event) {
        soulshale_plugin::warn!("could not fire {}: {e}", event.name());
    }
}

/// Starts the 1-tick task once; later calls do nothing. `register` calls it; the join handler
/// calls it again as a fallback when the host refused the task during `load`.
///
/// # Errors
/// When the host refuses the task.
pub fn start_ticker(engine: &Arc<Engine>) -> Result<()> {
    if TICKER_STARTED.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let engine = engine.clone();
    let logged: Mutex<HashSet<String>> = Mutex::new(HashSet::new());
    let tracker: Mutex<RegistryEvents> = Mutex::new(RegistryEvents::default());
    let counter = AtomicU64::new(0);
    let started = scheduler::every(Owner::Global, 1, 1, move |ctx| {
        let report = engine.tick();
        // API events (`reload`, `register`, `unregister`, `enable`, `disable`) go out from this
        // task, never from inside one of our own event handlers.
        let n = counter.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        if super::reload::take_pending() {
            fire(ctx, &ApiEvent::Reload);
        }
        if n.is_multiple_of(CHECK_PERIOD) {
            let events = tracker
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .diff(&engine.registry_state());
            for e in &events {
                fire(ctx, e);
            }
        }
        for e in report.errors {
            let first = {
                let mut seen = logged.lock().unwrap_or_else(PoisonError::into_inner);
                // Bounded: a flapping message with ever-changing text cannot grow the set.
                seen.len() < 64 && seen.insert(e.clone())
            };
            if first {
                soulshale_plugin::warn!("hologram engine: {e}");
            }
        }
        Ok(())
    });
    if let Err(e) = started {
        TICKER_STARTED.store(false, Ordering::SeqCst);
        return Err(e);
    }
    Ok(())
}

/// Registers this adapter's events, listeners or services.
///
/// # Errors
/// When the host refuses a registration.
pub fn register(load: &mut Registrar<'_>, rt: &Arc<Runtime>) -> Result<()> {
    let engine = Arc::new(Engine::new(EngineDeps::from_runtime(rt)));
    engine.set_permissions(Arc::new(|viewer, node| {
        Player::new(uuid_of(viewer))
            .has_permission(node)
            .unwrap_or(false)
    }));
    engine.set_composer(Arc::new(RenderComposer::new(
        rt.core.clone(),
        rt.resolver.clone(),
        rt.colors.clone(),
        rt.animations.clone(),
        rt.items.clone(),
        Arc::new(|m| soulshale_plugin::warn!("{m}")),
    )));
    rt.engine.set(engine.clone());
    let _ = ENGINE.set(engine.clone());

    let e = engine.clone();
    load.on::<event::PlayerJoin>()
        .priority(Priority::MONITOR)
        .handle(move |_, _ctx, ev| {
            e.on_join(player_id(ev.player()), ev.name());
            // Fallback when `load` could not start the task.
            if let Err(err) = start_ticker(&e) {
                soulshale_plugin::warn!("cannot start the hologram tick task: {err}");
            }
            Ok(())
        })?;

    let e = engine.clone();
    load.on::<event::PlayerLeave>()
        .priority(Priority::MONITOR)
        .handle(move |_, _ctx, ev| {
            e.on_quit(player_id(ev.player()));
            Ok(())
        })?;

    let e = engine.clone();
    load.on::<event::PlayerRespawn>()
        .priority(Priority::MONITOR)
        .handle(move |_, _ctx, ev| {
            e.on_respawn(player_id(ev.player()));
            Ok(())
        })?;

    let e = engine.clone();
    load.on::<event::PlayerChangeWorld>()
        .priority(Priority::MONITOR)
        .handle(move |_, _ctx, ev| {
            e.on_change_world(player_id(ev.player()));
            Ok(())
        })?;

    let e = engine.clone();
    load.on::<event::PlayerTeleport>()
        .priority(Priority::MONITOR)
        .ignore_cancelled()
        .handle(move |_, _ctx, ev| {
            e.on_teleport(player_id(ev.player()));
            Ok(())
        })?;

    if let Err(err) = start_ticker(&engine) {
        soulshale_plugin::warn!(
            "the hologram tick task could not start during load ({err}); it starts on the first join"
        );
    }
    Ok(())
}
