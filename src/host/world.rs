//! World load/unload events, the SDK [`WorldProbe`] and the file persistence install (work
//! package WP1).
//!
//! * `register` creates the [`FilePersist`] over the data folder, installs it in `rt.persist`
//!   and subscribes to `WorldLoad` / `WorldUnload` (and `PlayerJoin` as a safety net).
//! * A world load loads the deferred hologram files of every world the host now knows (on a
//!   background task: files are read) and enables holograms an unload had disabled.
//! * A world unload disables the holograms of that world in memory (never in the file).
//! * [`reload_holograms`] is what `/dh reload` calls; [`flush`] must run at shutdown.

use std::sync::{Arc, OnceLock};

use soulshale_plugin::abi::worlds::WorldInfo;
use soulshale_plugin::prelude::*;
use soulshale_plugin::{Priority, data_dir};

use super::Registrar;
use crate::config::Defaults;
use crate::runtime::Runtime;
use crate::store::reload::Reloaded;
use crate::store::repo::WorldProbe;
use crate::store::service::{Executor, FilePersist, LogSink};
use crate::store::worlds::{WorldSync, looks_like_uuid, uuid_text};

/// The deferral table and world rules, set by [`register`].
static SYNC: OnceLock<Arc<WorldSync>> = OnceLock::new();

/// Runs persistence drains on the scheduler's background owner.
struct SdkExecutor;

impl Executor for SdkExecutor {
    fn spawn(&self, job: Box<dyn FnOnce() + Send>) -> std::result::Result<(), String> {
        scheduler::run_async(job)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

/// The UUID text of a world (`None` before the world was first loaded).
fn uid_of(world: World) -> Option<String> {
    let mut uid = None;
    let _ = world.info(|i: &WorldInfo| {
        if i.size >= soulshale_plugin::abi::size_of::<WorldInfo>() && !i.uid.is_nil() {
            uid = Some(uuid_text(i.uid.to_u128()));
        }
    });
    uid
}

/// The loaded world a location's world text names: a world name, or a world UUID.
fn find_world(text: &str) -> Option<World> {
    if let Ok(w) = World::find(text) {
        return Some(w);
    }
    if looks_like_uuid(text) {
        return World::all()
            .ok()?
            .into_iter()
            .find(|w| uid_of(*w).is_some_and(|u| u.eq_ignore_ascii_case(text)));
    }
    None
}

/// [`WorldProbe`] over the SDK. While the host reports no world at all (the plugin loads before
/// the worlds exist) it cannot tell and answers `true`, so nothing is deferred by mistake.
#[derive(Debug, Clone, Copy, Default)]
pub struct SdkWorlds;

impl WorldProbe for SdkWorlds {
    fn is_loaded(&self, world: &str) -> bool {
        match World::all() {
            Ok(all) if !all.is_empty() => find_world(world).is_some(),
            _ => true,
        }
    }
}

fn log_all(lines: &[String]) {
    for l in lines {
        soulshale_plugin::warn!("{l}");
    }
}

/// Starts a background pass that loads files of worlds that exist now.
fn start_load_pass(rt: Arc<Runtime>) {
    let Some(sync) = SYNC.get().cloned() else {
        return;
    };
    if sync.deferred_count() == 0 && sync_has_no_disabled() {
        return;
    }
    let result = scheduler::run_async(move || {
        let engine = rt.engine.get();
        let r = sync.world_loaded(&SdkWorlds, &*rt.registry, &*engine);
        log_all(&r.warnings);
        if !r.loaded.is_empty() {
            soulshale_plugin::info!(
                "loaded {} hologram(s) of worlds that are available now",
                r.loaded.len()
            );
        }
    });
    if let Err(e) = result {
        soulshale_plugin::warn!("could not start the world pass: {e}");
    }
}

fn sync_has_no_disabled() -> bool {
    SYNC.get()
        .is_none_or(|s| s.persist_world_disabled_is_empty())
}

/// Registers the file persistence and the world events.
///
/// # Errors
/// When the host refuses a registration.
pub fn register(load: &mut Registrar<'_>, rt: &Arc<Runtime>) -> Result<()> {
    match data_dir() {
        Ok(dir) => {
            let log: LogSink = Arc::new(|m: &str| soulshale_plugin::warn!("{m}"));
            let persist = FilePersist::new(&dir, Arc::new(SdkExecutor), log);
            rt.persist.set(persist.clone());
            let sync = Arc::new(WorldSync::new(
                persist,
                rt.core.get().config.defaults.clone(),
                rt.core.get().deferred.clone(),
            ));
            let _ = SYNC.set(sync);
        }
        Err(e) => {
            soulshale_plugin::warn!("no data folder ({e}): holograms are not saved");
        }
    }

    load.on::<event::WorldLoad>().handle(|p, _, _| {
        start_load_pass(Arc::clone(&p.runtime));
        Ok(())
    })?;

    load.on::<event::WorldUnload>()
        .priority(Priority::MONITOR)
        .ignore_cancelled()
        .handle(|p, _, e| {
            let Some(sync) = SYNC.get() else {
                return Ok(());
            };
            let target = World(e.world());
            let belongs = move |w: &str| find_world(w).is_some_and(|x| x == target);
            let rt = &p.runtime;
            let engine = rt.engine.get();
            let names = sync.world_unloading(&belongs, &*rt.registry, &*engine);
            if !names.is_empty() {
                soulshale_plugin::info!(
                    "disabled {} hologram(s) of an unloading world",
                    names.len()
                );
            }
            Ok(())
        })?;

    // Safety net: the plugin loads before the worlds exist, so the first join (and every later
    // one while files still wait) re-checks which deferred worlds are there.
    load.on::<event::PlayerJoin>().handle(|p, _, _| {
        start_load_pass(Arc::clone(&p.runtime));
        Ok(())
    })?;
    Ok(())
}

/// `/dh reload` for the holograms: writes queued saves, re-reads `holograms/`, swaps the registry
/// content. The caller (the engine's `reload`) then removes `removed` from the viewers and
/// refreshes `present`.
///
/// # Errors
/// When the plugin has no data folder.
pub fn reload_holograms(
    rt: &Runtime,
    defaults: &Defaults,
) -> std::result::Result<Reloaded, String> {
    let sync = SYNC
        .get()
        .ok_or_else(|| "the plugin has no data folder".to_owned())?;
    Ok(sync.reload(defaults, &SdkWorlds, &*rt.registry))
}

/// Writes every queued save now. Call it when the plugin is disabled.
pub fn flush() {
    if let Some(sync) = SYNC.get() {
        sync.flush();
    }
}
