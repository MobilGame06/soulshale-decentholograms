//! The web editor on the SDK: the [`Backend`] over the runtime, and the 1-tick task that runs the
//! jobs the HTTP threads queue for the server thread.
//!
//! This file and `host/commands.rs` (the click event of the link) are the only places of the
//! editor that touch the SDK.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use soulshale_plugin::prelude::*;
use soulshale_plugin::{Location as SdkLocation, Vec3 as SdkVec3};

use super::Registrar;
use super::players::uuid_of;
use crate::contracts::{EngineControl, HologramEdit, Persist};
use crate::editor::service::EditorService;
use crate::editor::{Backend, Job, TeleportFailure};
use crate::model::Location;
use crate::plugin::Core;
use crate::runtime::Runtime;

/// Worlds that are tried even when no hologram names them.
const DEFAULT_WORLDS: [&str; 3] = ["world", "world_nether", "world_the_end"];
/// Most jobs one tick runs (the rest waits for the next tick).
const JOBS_PER_TICK: usize = 32;

static QUEUE: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());
static TICKING: AtomicBool = AtomicBool::new(false);

fn run_queued() {
    for _ in 0..JOBS_PER_TICK {
        let job = QUEUE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front();
        let Some(job) = job else { return };
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).is_err() {
            soulshale_plugin::warn!("editor: a job panicked");
        }
    }
}

struct HostBackend {
    rt: Arc<Runtime>,
}

impl Backend for HostBackend {
    fn registry(&self) -> Arc<dyn HologramEdit> {
        self.rt.registry.clone()
    }

    fn persist(&self) -> Arc<dyn Persist> {
        self.rt.persist.get()
    }

    fn engine(&self) -> Arc<dyn EngineControl> {
        self.rt.engine.get()
    }

    fn core(&self) -> Arc<Core> {
        self.rt.core.get()
    }

    fn custom_animations(&self) -> Vec<String> {
        self.rt.animations.get().custom_names()
    }

    fn entity_types(&self) -> Vec<String> {
        crate::text::content::allowed_entity_names()
    }

    fn run_on_server(&self, job: Job) -> Result<(), String> {
        if !TICKING.load(Ordering::SeqCst) {
            return Err("the server task of the editor is not running".to_owned());
        }
        QUEUE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(job);
        Ok(())
    }

    fn world_exists(&self, world: &str) -> bool {
        World::find(world).is_ok()
    }

    fn world_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .rt
            .registry
            .all()
            .iter()
            .map(|h| h.location.world.clone())
            .collect();
        names.extend(DEFAULT_WORLDS.iter().map(|s| (*s).to_owned()));
        names.sort();
        names.dedup();
        names.retain(|n| World::find(n).is_ok());
        names
    }

    fn has_permission(&self, player: &str, node: &str) -> Option<bool> {
        let id = self.rt.players.get().find(player)?;
        Some(
            Player::new(uuid_of(id))
                .has_permission(node)
                .unwrap_or(false),
        )
    }

    fn teleport(&self, player: &str, to: &Location) -> Result<(), TeleportFailure> {
        let id = self
            .rt
            .players
            .get()
            .find(player)
            .ok_or(TeleportFailure::Offline)?;
        let world = World::find(&to.world).map_err(|_| TeleportFailure::NoWorld)?;
        let target = SdkLocation {
            world: world.0,
            pos: SdkVec3 {
                x: to.x,
                y: to.y,
                z: to.z,
            },
            yaw: to.yaw as f32,
            pitch: to.pitch as f32,
        };
        Player::new(uuid_of(id))
            .move_to(&target)
            .map_err(|e| TeleportFailure::Failed(e.to_string()))
    }

    fn minecraft_version(&self) -> String {
        soulshale_plugin::server::version()
            .map(|v| v.game)
            .unwrap_or_else(|_| "unknown".to_owned())
    }

    fn data_dir(&self) -> Option<std::path::PathBuf> {
        soulshale_plugin::data_dir().ok()
    }

    fn server_name(&self) -> String {
        soulshale_plugin::server::version()
            .map(|v| v.software)
            .unwrap_or_else(|_| "Soulshale".to_owned())
    }

    fn warn(&self, message: &str) {
        soulshale_plugin::warn!("{message}");
    }
}

/// Installs the editor service and starts the task that runs its jobs.
///
/// # Errors
/// Never; a refused task is logged and the editor then answers 500 to anything that needs the
/// server thread.
pub fn register(_load: &mut Registrar<'_>, rt: &Arc<Runtime>) -> Result<()> {
    rt.editor
        .set(Arc::new(EditorService::new(Arc::new(HostBackend {
            rt: Arc::clone(rt),
        }))));
    match scheduler::every(Owner::Global, 1, 1, |_| {
        run_queued();
        Ok(())
    }) {
        Ok(_) => TICKING.store(true, Ordering::SeqCst),
        Err(e) => soulshale_plugin::warn!(
            "the web editor cannot run its jobs ({e}); /dh editor will not work"
        ),
    }
    Ok(())
}
