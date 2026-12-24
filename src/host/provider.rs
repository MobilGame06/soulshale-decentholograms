//! `%dh_*%` placeholder provider and the update checker (work package WP10).
//!
//! The update checker is opt-in: nothing touches the network unless `update-checker: true` is
//! set in `config.yml`. The check runs once at start on a background task, asks the GitHub
//! releases API through the system `curl` (the plugin has no TLS client of its own) and, when a
//! newer release exists, logs it and tells players with `dh.admin` when they join.

use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};

use soulshale_plugin::prelude::*;
use soulshale_plugin::scheduler;
use soulshale_plugin::services::{self, ServicePriority};

use super::{DecentHolograms, Registrar};
use crate::api::{self, HologramFacts, PlaceholderSource};
use crate::contracts::HologramEdit;
use crate::features::profiler::{self, metrics};
use crate::features::update;
use crate::model::PlayerId;
use crate::plugin::VERSION;
use crate::render::session::SessionTable;
use crate::runtime::Runtime;

/// The newer version found by the checker, if any.
static AVAILABLE: Mutex<Option<String>> = Mutex::new(None);

struct Source {
    registry: Arc<dyn HologramEdit>,
    sessions: Arc<Mutex<SessionTable>>,
}

impl Source {
    fn find(&self, name: &str) -> Option<Arc<crate::model::Hologram>> {
        self.registry.get(name).or_else(|| {
            self.registry
                .all()
                .into_iter()
                .find(|h| h.name.eq_ignore_ascii_case(name))
        })
    }
}

impl PlaceholderSource for Source {
    fn version(&self) -> String {
        VERSION.to_owned()
    }

    fn count(&self) -> usize {
        self.registry.len()
    }

    fn enabled_count(&self) -> usize {
        self.registry.all().iter().filter(|h| h.enabled).count()
    }

    fn hologram(&self, name: &str) -> Option<HologramFacts> {
        let h = self.find(name)?;
        Some(HologramFacts {
            enabled: h.enabled,
            pages: h.pages.len(),
            lines: h.pages.iter().map(|p| p.lines.len()).sum(),
            world: h.location.world.clone(),
        })
    }

    fn page_of(&self, viewer: PlayerId, name: &str) -> usize {
        let real = self
            .find(name)
            .map_or_else(|| name.to_owned(), |h| h.name.clone());
        self.sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&real, viewer)
            .map_or(0, |s| s.page)
    }
}

/// The most bytes of the answer that are read (`--max-filesize` does not apply to answers of
/// unknown length).
const MAX_ANSWER: u64 = 1_048_576;

/// Asks GitHub for the latest release with `curl` (https only, 10 s limit, 1 MiB answer cap).
fn fetch_latest() -> Option<String> {
    use std::io::Read;
    let mut child = Command::new("curl")
        .args([
            "--silent",
            "--fail",
            "--max-time",
            "10",
            "--proto",
            "=https",
            "--max-filesize",
            "1048576",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "User-Agent: soulshale-decentholograms",
        ])
        .arg(update::latest_release_url())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut body = Vec::new();
    if let Some(out) = child.stdout.take() {
        let _ = out.take(MAX_ANSWER + 1).read_to_end(&mut body);
    }
    if body.len() as u64 > MAX_ANSWER {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    let status = child.wait().ok()?;
    status
        .success()
        .then(|| String::from_utf8_lossy(&body).into_owned())
}

fn start_update_check() {
    let _ = scheduler::run_async(|| {
        let Some(answer) = fetch_latest() else {
            soulshale_plugin::info!("Update check: no answer from GitHub (is curl installed?)");
            return;
        };
        if let Some(v) = update::newer_release(VERSION, &answer) {
            soulshale_plugin::info!(
                "A new version is available: {v} ({})",
                update::releases_page()
            );
            *AVAILABLE.lock().unwrap_or_else(PoisonError::into_inner) = Some(v);
        }
    });
}

/// Registers the placeholder provider, records the data folder and, when the server opted in,
/// starts the update check.
///
/// # Errors
/// When the host refuses a registration.
pub fn register(load: &mut Registrar<'_>, rt: &Arc<Runtime>) -> Result<()> {
    if let Ok(dir) = soulshale_plugin::data_dir() {
        crate::features::set_data_dir(dir);
    }
    let source = Source {
        registry: Arc::clone(&rt.registry),
        sessions: Arc::clone(&rt.sessions),
    };
    services::register_placeholders(
        api::PLACEHOLDER_NAMESPACE,
        ServicePriority::Normal,
        move |player, params| {
            let _t = profiler::global().start_timer(metrics::PLACEHOLDER_RESOLVE);
            let viewer = player.map(|u| PlayerId::from_parts(u.hi, u.lo));
            api::resolve(params, &source, viewer)
        },
    )?;
    if rt.core.get().config.update_checker {
        start_update_check();
        let lang = rt.core.get().lang.clone();
        load.on::<event::PlayerJoin>()
            .handle(move |_: &DecentHolograms, _ctx, e| {
                let latest = AVAILABLE
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                if let Some(v) = latest {
                    let player = Player::new(e.player());
                    if player.has_permission(crate::perms::ADMIN).unwrap_or(false) {
                        let line = lang.format("new_version_available", &[&v]);
                        player.send(Text::legacy(&line))?;
                    }
                }
                Ok(())
            })?;
    }
    Ok(())
}
