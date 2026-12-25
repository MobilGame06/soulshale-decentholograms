//! `/dh reload` and the shutdown of the rendering (plugin integration).
//!
//! The engine's `reload` removes every entity, calls the hook installed here and then spawns
//! again. The hook re-reads what lives in files: `config.yml` and `lang.yml`, `holograms/`,
//! `displays/`, `animations/`, `heads.yml`, and refreshes the features. The `reload` API event
//! is fired by the 1-tick task (see `events.rs`), never from the hook.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use soulshale_plugin::data_dir;

use crate::features;
use crate::model::animation::{AnimationSet, load_custom_dir};
use crate::plugin::Core;
use crate::runtime::Runtime;
use crate::text::color::CachedColors;

static PENDING: AtomicBool = AtomicBool::new(false);

/// Whether a reload ran since the last call (the task fires the `reload` event for it).
#[must_use]
pub fn take_pending() -> bool {
    PENDING.swap(false, Ordering::SeqCst)
}

fn warn_all(lines: &[String]) {
    for l in lines {
        soulshale_plugin::warn!("{l}");
    }
}

/// Reads `animations/` into a new set and installs it. Returns how many custom animations loaded.
pub fn load_animations(rt: &Runtime, dir: &Path) -> usize {
    let (set, warnings) = load_custom_dir(&dir.join("animations"));
    warn_all(&warnings);
    let n = set.custom_count();
    rt.animations.set(Arc::new(set));
    n
}

/// The built-in animations only (no data folder).
pub fn builtin_animations(rt: &Runtime) {
    rt.animations.set(Arc::new(AnimationSet::new()));
}

/// Loads the animations at startup.
pub fn startup(rt: &Runtime) {
    match data_dir() {
        Ok(dir) => {
            let n = load_animations(rt, &dir);
            if n > 0 {
                soulshale_plugin::info!("loaded {n} custom animation(s)");
            }
        }
        Err(_) => builtin_animations(rt),
    }
}

/// The reload routine; see the module docs. Runs with the engine's operation lock held and every
/// entity already removed from the clients.
fn reload(rt: &Arc<Runtime>) -> Result<(), String> {
    let dir = data_dir().map_err(|e| format!("no data folder: {e}"))?;
    // The packet backend forgets its entity table: nothing is alive on any client now.
    super::packets::forget_all_entities();

    let fresh = Core::load_settings(&dir);
    warn_all(&fresh.warnings);
    let defaults = fresh.config.defaults.clone();
    let cache = fresh.config.defaults.lru_cache_size.max(5) as usize;
    rt.core.set(Arc::new(fresh));
    // The web editor may have been switched on or off; Soul2Web is told for its notice.
    soul2web_api::set_wanted(rt.core.get().config.editor.enabled);
    rt.colors.set(Arc::new(CachedColors::new(cache)));

    let r = super::world::reload_holograms(rt, &defaults)?;
    warn_all(&r.warnings);
    soulshale_plugin::info!(
        "reloaded {} hologram(s), {} waiting for their world",
        r.loaded,
        r.deferred
    );

    let heads = super::items::reload_heads();
    if heads > 0 {
        soulshale_plugin::info!("loaded {heads} head(s) from heads.yml");
    }
    load_animations(rt, &dir);
    warn_all(&rt.displays.reload());
    features::global().reload_all(&rt.core.get().config);
    PENDING.store(true, Ordering::SeqCst);
    Ok(())
}

/// Installs the reload routine into the engine. Call after the engine exists.
pub fn install(rt: &Arc<Runtime>) {
    let Some(engine) = super::events::engine() else {
        return;
    };
    let rt = rt.clone();
    engine.set_reload_hook(Arc::new(move || reload(&rt)));
}

/// Removes every entity the plugin spawned and writes queued saves (plugin disable).
pub fn shutdown(rt: &Runtime) {
    // The editor first: a running download ends before the rest is torn down.
    if let Some(editor) = rt.editor.get() {
        editor.shutdown();
    }
    if let Some(engine) = super::events::engine() {
        let report = engine.remove_all();
        for e in report.errors {
            soulshale_plugin::warn!("hologram engine: {e}");
        }
    }
    super::displays::remove_all_entities(rt);
    super::world::flush();
}
