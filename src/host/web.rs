//! The web editor on Soul2Web: the [`Backend`] over the runtime, the routes registered with
//! `load.web`, the 1-tick task that runs the jobs the web threads queue for the server thread,
//! and the live channel that tells the browsers when a hologram changed.
//!
//! Soul2Web does the login, the permission `dh.command.editor`, the limits and the HTTP. This
//! file and `host/commands.rs` (the `/dh editor` link) are the only places of the editor that
//! touch the SDK.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use soul2web_api::prelude::*;
use soulshale_plugin::prelude::*;
use soulshale_plugin::{Location as SdkLocation, Vec3 as SdkVec3};

use super::Registrar;
use super::players::uuid_of;
use crate::contracts::{EngineControl, HologramEdit, Persist};
use crate::editor::api::CHANNEL;
use crate::editor::http::{Method, Request as EditorRequest, Response as EditorResponse};
use crate::editor::{Backend, Editor, Job, Owner as EditorOwner, TeleportFailure, pages};
use crate::model::Location;
use crate::perms;
use crate::plugin::{Core, PLUGIN_ID};
use crate::runtime::Runtime;

/// Worlds that are tried even when no hologram names them.
const DEFAULT_WORLDS: [&str; 3] = ["world", "world_nether", "world_the_end"];
/// Most jobs one tick runs (the rest waits for the next tick).
const JOBS_PER_TICK: usize = 32;
/// Ticks between two looks at the revision (half a second).
const REVISION_PERIOD: u64 = 10;
/// The oldest Soul2Web this plugin works with.
const NEEDS_SOUL2WEB: &str = "0.2.1";
/// The most a request body may hold (500 changes of big holograms).
const MAX_BODY: u64 = 2 * 1024 * 1024;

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

/// The request of Soul2Web as the routes read it; `None` when nobody is logged in (the routes
/// are not public, so that does not happen).
fn request_of(request: &Request) -> Option<EditorRequest> {
    let user = request.user()?;
    let owner = if user.is_console() {
        EditorOwner::Console
    } else {
        EditorOwner::Player(user.name.clone())
    };
    let json = request.header("content-type").is_some_and(|kind| {
        let kind = kind.split(';').next().unwrap_or_default();
        kind.trim().eq_ignore_ascii_case("application/json")
    });
    Some(EditorRequest {
        method: Method::parse(request.method()),
        path: request.path().to_owned(),
        query: request.query_string().to_owned(),
        json,
        body: request.body().to_vec(),
        owner,
    })
}

/// The answer of Soul2Web for an answer of the routes. Nothing is cached except the
/// Minecraft files of the preview.
fn answer_of(answer: EditorResponse) -> Response {
    let cache = if answer.private_cache && answer.status == 200 {
        "private, max-age=3600"
    } else {
        "no-store"
    };
    let response = match answer.events {
        Some(channel) => Response::events(channel),
        None if answer.content_type.is_empty() => Response::new(answer.status),
        None => Response::bytes(answer.content_type, answer.body).status(answer.status),
    };
    let response = response.header("cache-control", cache);
    match answer.retry_after {
        Some(seconds) => response.header("retry-after", seconds.to_string()),
        None => response,
    }
}

/// Tells the browsers that the revision changed; the latest one is kept for newcomers.
fn announce(editor: &Editor) {
    let live = Live::channel(CHANNEL);
    // Nobody watches (or there is no Soul2Web): nothing is looked at, nothing is sent.
    if live.count().unwrap_or(0) == 0 {
        return;
    }
    if let Some(revision) = editor.changed()
        && let Err(e) = live.retain_event("revision", &format!("{{\"revision\":{revision}}}"))
    {
        soulshale_plugin::warn!("editor: the revision could not be sent: {e}");
        editor.forget();
    }
}

/// Registers the editor with Soul2Web and starts the task that runs its jobs.
///
/// The plugin works without Soul2Web: the editor is then off, the log says so once, and
/// `/dh editor` tells why.
///
/// # Errors
/// Never; a refusal is logged and the plugin runs without its editor.
pub fn register(load: &mut Registrar<'_>, rt: &Arc<Runtime>) -> Result<()> {
    let editor = Arc::new(Editor::new(Arc::new(HostBackend { rt: Arc::clone(rt) })));
    // `register` runs once per load; a second value would be a bug of the caller.
    let _ = rt.editor.set(Arc::clone(&editor));

    let ticks = AtomicU64::new(0);
    let tick_editor = Arc::clone(&editor);
    match scheduler::every(Owner::Global, 1, 1, move |_| {
        run_queued();
        if ticks
            .fetch_add(1, Ordering::Relaxed)
            .is_multiple_of(REVISION_PERIOD)
        {
            announce(&tick_editor);
        }
        Ok(())
    }) {
        Ok(_) => TICKING.store(true, Ordering::SeqCst),
        Err(e) => soulshale_plugin::warn!(
            "the web editor cannot run its jobs ({e}); /dh editor will not work"
        ),
    }

    let forget = Arc::clone(&editor);
    load.on::<event::PluginApiAdded>().handle(move |_, _, e| {
        // Soul2Web (re)started and lost what it kept: the next look sends the revision again.
        if e.name() == "soul2web" {
            forget.forget();
        }
        Ok(())
    })?;

    let wanted = rt.core.get().config.editor.enabled;
    let registered = load
        .web(PLUGIN_ID, "DecentHolograms")
        .description(
            Label::from("Edit holograms in the browser, with a live preview.")
                .de("Hologramme im Browser bearbeiten, mit Live-Vorschau."),
        )
        .permission(perms::EDITOR_NODE)
        .file("index.html", pages::INDEX_HTML.as_bytes())
        .file("app.css", pages::APP_CSS.as_bytes())
        .file("app.js", pages::APP_JS.as_bytes())
        .file("mc-assets.js", pages::MC_ASSETS_JS.as_bytes())
        .file("mc3d.js", pages::MC3D_JS.as_bytes())
        .file("mobs.js", pages::MOBS_JS.as_bytes())
        .file("mcfont.js", pages::MCFONT_JS.as_bytes())
        .http(|plugin, _, request| {
            let Some(editor) = plugin.runtime.editor.get() else {
                return Ok(Response::new(503));
            };
            let Some(request) = request_of(request) else {
                return Ok(Response::new(401));
            };
            Ok(answer_of(editor.handle(&request)))
        })
        .max_body(MAX_BODY)
        .concurrency(8)
        .needs_soul2web(NEEDS_SOUL2WEB)
        .text_without_soul2web(
            Label::from(
                "The web editor needs Soul2Web (https://github.com/megapanelcloud/soul2web). \
                 Everything else of DecentHolograms works without it.",
            )
            .de(
                "Der Web-Editor braucht Soul2Web (https://github.com/megapanelcloud/soul2web). \
                 Alles andere von DecentHolograms funktioniert auch ohne.",
            ),
        )
        .wanted(wanted)
        .register();
    if let Err(e) = registered {
        soulshale_plugin::warn!("the web editor is off: {e}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use soul2web_api::protocol::Head;

    fn request(user: Option<User>, content_type: Option<&str>) -> Request {
        let headers = content_type
            .map(|v| vec![("content-type".to_owned(), v.to_owned())])
            .unwrap_or_default();
        Request::new(
            Head {
                method: "POST".to_owned(),
                path: "/api/apply".to_owned(),
                query: "a=1".to_owned(),
                headers,
                user,
                ..Head::default()
            },
            b"{}".to_vec(),
        )
    }

    fn player(name: &str) -> User {
        User {
            uuid: Some(Uuid { hi: 1, lo: 2 }),
            name: name.to_owned(),
        }
    }

    #[test]
    fn the_login_becomes_the_owner() {
        let r = request_of(&request(Some(player("Steve")), Some("application/json"))).unwrap();
        assert_eq!(r.owner, EditorOwner::Player("Steve".to_owned()));
        assert_eq!(
            (r.method, r.path.as_str(), r.query.as_str()),
            (Method::Post, "/api/apply", "a=1")
        );
        assert_eq!(r.body, b"{}");
        let c = request_of(&request(Some(User::console()), None)).unwrap();
        assert_eq!(c.owner, EditorOwner::Console);
        assert!(
            request_of(&request(None, None)).is_none(),
            "no login, no request"
        );
    }

    #[test]
    fn only_application_json_counts_as_json() {
        for (value, json) in [
            ("application/json", true),
            ("Application/JSON; charset=utf-8", true),
            (" application/json ", true),
            ("text/plain", false),
            ("application/jsonx", false),
            ("multipart/form-data; boundary=application/json", false),
        ] {
            let r = request_of(&request(Some(User::console()), Some(value))).unwrap();
            assert_eq!(r.json, json, "{value}");
        }
        let none = request_of(&request(Some(User::console()), None)).unwrap();
        assert!(!none.json);
    }
}
