//! Routing and the endpoints of `docs/EDITOR-API.md`.
//!
//! [`handle`] turns one parsed request into one answer. Anything that touches the server
//! (worlds, permissions, the registry edit, teleport) is handed to the server thread with
//! [`on_server`] and waited for with a timeout.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::apply::{self, ApplyEnv};
use super::http::{Method, Request, Response};
use super::json::{self as hjson, ACTION_TYPES, FLAG_HELP, FieldError};
use super::service::Shared;
use super::session::{Bucket, Owner, Touch, looks_like_token};
use super::{TeleportFailure, assets, pages};
use crate::commands::args::MAX_COORD;
use crate::commands::cx::MAX_NAME_LEN;
use crate::model::ClickType;
use crate::model::animation::BUILTINS;
use crate::perms;

/// Most changes of one apply request.
pub const MAX_CHANGES: usize = 500;

/// Runs `f` on the server thread and waits for the result. `None` when the job could not be
/// queued, panicked, or did not finish in time (it is then cancelled when it has not started).
pub fn on_server<T: Send + 'static>(
    shared: &Arc<Shared>,
    f: impl FnOnce(&Shared) -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = Arc::clone(&cancelled);
    let s = Arc::clone(shared);
    let job: super::Job = Box::new(move || {
        if flag.load(Ordering::SeqCst) {
            return;
        }
        let _ = tx.send(f(&s));
    });
    if let Err(e) = shared.backend.run_on_server(job) {
        shared
            .backend
            .warn(&format!("editor: could not queue a job: {e}"));
        return None;
    }
    match rx.recv_timeout(shared.tuning.job_timeout) {
        Ok(v) => Some(v),
        Err(_) => {
            cancelled.store(true, Ordering::SeqCst);
            None
        }
    }
}

fn internal() -> Response {
    Response::error(500, "internal", "internal error")
}

fn bad(message: &str) -> Response {
    Response::error(400, "bad_request", message)
}

fn parse_body(req: &Request) -> Result<Value, Response> {
    serde_json::from_slice::<Value>(&req.body)
        .map_err(|_| bad("the body is not valid JSON (UTF-8)"))
}

/// Answers one request.
pub fn handle(shared: &Arc<Shared>, req: &Request) -> Response {
    let segments: Vec<&str> = req.path.split('/').collect();
    // "" "e" <token> rest...
    let ["", "e", token, rest @ ..] = &segments[..] else {
        return Response::empty(404);
    };
    if !looks_like_token(token) {
        return Response::empty(404);
    }
    let bucket = if rest.first() == Some(&"assets") {
        Bucket::Assets
    } else {
        Bucket::Api
    };
    let touch = {
        let mut s = shared
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.touch_in(token, Instant::now(), bucket)
    };
    let owner = match touch {
        None => return Response::empty(404),
        Some(Touch::Limited(wait)) => {
            let mut r = Response::error(429, "rate_limited", "too many requests");
            r.retry_after = Some(wait);
            return r;
        }
        Some(Touch::Ok(owner)) => owner,
    };
    route(shared, req, token, &owner, rest)
}

fn route(
    shared: &Arc<Shared>,
    req: &Request,
    token: &str,
    owner: &Owner,
    rest: &[&str],
) -> Response {
    let get = req.method == Method::Get;
    let post = req.method == Method::Post;
    let wrong_method = || Response::error(405, "method_not_allowed", "wrong method for this path");
    match rest {
        [""] => {
            if get {
                Response::asset("text/html; charset=utf-8", pages::INDEX_HTML)
            } else {
                wrong_method()
            }
        }
        ["app.css"] => {
            if get {
                Response::asset("text/css; charset=utf-8", pages::APP_CSS)
            } else {
                wrong_method()
            }
        }
        ["app.js"] => {
            if get {
                Response::asset("text/javascript; charset=utf-8", pages::APP_JS)
            } else {
                wrong_method()
            }
        }
        [name @ ("mc-assets.js" | "mc3d.js" | "mobs.js" | "mcfont.js")] => {
            if get {
                let text = match *name {
                    "mc-assets.js" => pages::MC_ASSETS_JS,
                    "mc3d.js" => pages::MC3D_JS,
                    "mobs.js" => pages::MOBS_JS,
                    _ => pages::MCFONT_JS,
                };
                Response::asset("text/javascript; charset=utf-8", text)
            } else {
                wrong_method()
            }
        }
        ["assets", tail @ ..] => assets::route(&shared.assets, req, tail),
        ["api", "state"] if get => state(shared, owner),
        ["api", "poll"] if get => poll(shared, req, token),
        ["api", "hologram", name] if get => hologram(shared, name),
        ["api", "apply"] if post => apply_batch(shared, req, owner),
        ["api", "validate"] if post => validate(shared, req),
        ["api", "teleport"] if post => teleport(shared, req, owner),
        ["api", "close"] if post => {
            shared
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .close(token);
            Response::json(200, &json!({"ok": true}))
        }
        ["api", "state" | "poll" | "hologram", ..]
        | ["api", "apply" | "validate" | "teleport" | "close"] => wrong_method(),
        _ => Response::empty(404),
    }
}

/// A closure that tells whether the owner has a node (server thread only).
fn node_check(shared: &Shared, owner: &Owner) -> impl Fn(&str) -> bool {
    let backend = Arc::clone(&shared.backend);
    let owner = owner.clone();
    move |node: &str| match &owner {
        Owner::Console => true,
        Owner::Player(name) => backend.has_permission(name, node).unwrap_or(false),
    }
}

fn can(check: &dyn Fn(&str) -> bool, node: &str) -> bool {
    perms::has(check, node)
}

fn state(shared: &Arc<Shared>, owner: &Owner) -> Response {
    let owner = owner.clone();
    let assets = shared.assets.status().summary();
    let built = on_server(shared, move |s| build_state(s, &owner, assets));
    built.map_or_else(internal, |v| Response::json(200, &v))
}

fn build_state(s: &Shared, owner: &Owner, assets: Value) -> Value {
    let core = s.backend.core();
    let cfg = &core.config;
    let registry = s.backend.registry();
    let revision = s.revisions.sync(&*registry);
    let check = node_check(s, owner);
    let h = "dh.command.holograms.";
    let any = |nodes: &[&str]| nodes.iter().any(|n| can(&check, n));
    let user_can = json!({
        "create": can(&check, &format!("{h}create")),
        "edit": any(&[
            "dh.command.lines.set", "dh.command.lines.add", "dh.command.pages.add",
            "dh.command.holograms.move", "dh.command.holograms.setfacing",
            "dh.command.holograms.enable",
        ]),
        "delete": cfg.editor.allow_delete && can(&check, &format!("{h}delete")),
        "rename": can(&check, &format!("{h}rename")),
        "clone": can(&check, &format!("{h}clone")),
        "convert": can(&check, "dh.command.convert"),
    });
    let d = &cfg.defaults;
    let mut animations: Vec<Value> = BUILTINS
        .iter()
        .map(|n| {
            let args = match *n {
                "colors" => "<color1>,<color2>,...",
                "wave" | "burn" => "<color1>,<color2>",
                _ => "",
            };
            json!({"name": n, "args": args, "builtin": true})
        })
        .collect();
    for n in s.backend.custom_animations() {
        animations.push(json!({"name": n, "args": "", "builtin": false}));
    }
    let mut replacements = Map::new();
    for (k, v) in &cfg.replacements {
        replacements.insert(k.clone(), json!(v));
    }
    let holograms: Vec<Value> = registry
        .all()
        .iter()
        .map(|h| hjson::hologram_to_json(h, s.revisions.of(&h.name).unwrap_or(1)))
        .collect();
    json!({
        "protocol": 1,
        "plugin": {"version": crate::plugin::VERSION},
        "server": {
            "name": s.backend.server_name(),
            "minecraft": s.backend.minecraft_version(),
            "worlds": s.backend.world_names(),
        },
        "user": {"name": owner.name(), "console": *owner == Owner::Console, "can": user_can},
        "assets": assets,
        "revision": revision,
        "limits": {
            "maxName": MAX_NAME_LEN,
            "coordinate": MAX_COORD,
            "displayRange": [hjson::RANGE.0, hjson::RANGE.1],
            "updateRange": [hjson::RANGE.0, hjson::RANGE.1],
            "updateInterval": [hjson::INTERVAL.0, hjson::INTERVAL.1],
            "lineHeight": [hjson::HEIGHT.0, hjson::HEIGHT.1],
            "lineOffset": [hjson::OFFSET.0, hjson::OFFSET.1],
            "clickCooldown": [1, 300],
            "maxPages": hjson::MAX_PAGES,
            "maxLines": hjson::MAX_LINES,
            "maxActions": hjson::MAX_ACTIONS,
            "maxContent": hjson::MAX_CONTENT,
            "maxChanges": MAX_CHANGES,
        },
        "defaults": {
            "displayRange": d.display_range,
            "updateRange": d.update_range,
            "updateInterval": d.update_interval,
            "downOrigin": d.down_origin,
            "text": d.text,
            "height": {"text": d.height_text, "icon": d.height_icon, "head": d.height_head, "smallhead": d.height_smallhead},
        },
        "catalog": {
            "clickTypes": ClickType::ALL.iter().map(|c| c.name()).collect::<Vec<_>>(),
            "actions": ACTION_TYPES.iter().map(|(t, a, help)| json!({"type": t, "arg": a, "help": help})).collect::<Vec<_>>(),
            "flags": FLAG_HELP.iter().map(|(n, help)| json!({"name": n, "help": help})).collect::<Vec<_>>(),
            "animations": animations,
            "replacements": replacements,
            "placeholders": ["player", "page", "pages"],
            "entityTypes": s.backend.entity_types(),
        },
        "holograms": holograms,
    })
}

fn hologram(shared: &Arc<Shared>, name: &str) -> Response {
    let registry = shared.backend.registry();
    let Some(h) = registry.get(name) else {
        return Response::empty(404);
    };
    let rev = shared.revisions.sync(&*registry);
    let _ = rev;
    let revision = shared.revisions.of(name).unwrap_or(1);
    Response::json(200, &hjson::hologram_to_json(&h, revision))
}

fn poll(shared: &Arc<Shared>, req: &Request, token: &str) -> Response {
    let since = match req.query_param("since") {
        None => 0,
        Some(v) => match v.parse::<u64>() {
            Ok(n) => n,
            Err(_) => return bad("since must be a whole number"),
        },
    };
    let deadline = Instant::now() + shared.tuning.poll_max;
    loop {
        let registry = shared.backend.registry();
        let revision = shared.revisions.sync(&*registry);
        if revision < since {
            // The plugin restarted since the editor loaded its state: it must load it again.
            return Response::json(
                200,
                &json!({"revision": revision, "changed": [], "removed": [], "reset": true}),
            );
        }
        let timed_out = Instant::now() >= deadline;
        let ended = shared.shutdown.load(Ordering::SeqCst)
            || !shared
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .contains(token, Instant::now());
        if revision > since || timed_out || ended {
            let c = shared.revisions.since(since);
            return Response::json(
                200,
                &json!({"revision": c.revision, "changed": c.changed, "removed": c.removed}),
            );
        }
        std::thread::sleep(shared.tuning.poll_step.min(Duration::from_millis(500)));
    }
}

fn apply_batch(shared: &Arc<Shared>, req: &Request, owner: &Owner) -> Response {
    let body = match parse_body(req) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Some(changes) = body.get("changes").and_then(Value::as_array) else {
        return bad("`changes` must be a list");
    };
    if changes.len() > MAX_CHANGES {
        return bad(&format!("at most {MAX_CHANGES} changes per request"));
    }
    let changes = changes.clone();
    let owner = owner.clone();
    let out = on_server(shared, move |s| {
        let core = s.backend.core();
        let registry = s.backend.registry();
        let persist = s.backend.persist();
        let engine = s.backend.engine();
        let check = node_check(s, &owner);
        let backend = Arc::clone(&s.backend);
        let world = move |w: &str| backend.world_exists(w);
        let env = ApplyEnv {
            registry: &*registry,
            persist: &*persist,
            engine: &*engine,
            defaults: &core.config.defaults,
            allow_delete: core.config.editor.allow_delete,
            world_exists: &world,
            has_node: &check,
            revisions: &s.revisions,
        };
        let results = apply::apply_all(&env, &changes);
        let revision = s.revisions.sync(&*registry);
        json!({"revision": revision, "results": results})
    });
    out.map_or_else(internal, |v| Response::json(200, &v))
}

fn validate(shared: &Arc<Shared>, req: &Request) -> Response {
    let body = match parse_body(req) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Some(h) = body.get("hologram").cloned() else {
        return bad("`hologram` is required");
    };
    let out = on_server(shared, move |s| {
        let core = s.backend.core();
        let registry = s.backend.registry();
        let Some(name) = h.get("name").and_then(Value::as_str).map(str::to_owned) else {
            return json!({"ok": false, "fields": [FieldError {
                path: "name".into(), message: "is required and must be text".into()
            }.to_json()]});
        };
        let existing = registry.get(&name);
        let backend = Arc::clone(&s.backend);
        let world = move |w: &str| backend.world_exists(w);
        match hjson::hologram_from_json(
            &h,
            &name,
            existing.as_deref(),
            &core.config.defaults,
            &world,
        ) {
            Ok(_) => json!({"ok": true}),
            Err(fields) => json!({
                "ok": false,
                "fields": fields.iter().map(FieldError::to_json).collect::<Vec<_>>()
            }),
        }
    });
    out.map_or_else(internal, |v| Response::json(200, &v))
}

fn teleport(shared: &Arc<Shared>, req: &Request, owner: &Owner) -> Response {
    let body = match parse_body(req) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Some(name) = body.get("name").and_then(Value::as_str).map(str::to_owned) else {
        return bad("`name` is required");
    };
    let owner = owner.clone();
    let out = on_server(shared, move |s| {
        let fail =
            |code: &str, message: &str| json!({"ok": false, "error": code, "message": message});
        let Owner::Player(player) = &owner else {
            return fail("forbidden", "Only players can be teleported.");
        };
        let check = node_check(s, &owner);
        if !can(&check, "dh.command.holograms.teleport") {
            return fail(
                "forbidden",
                "You need the permission dh.command.holograms.teleport.",
            );
        }
        let Some(h) = s.backend.registry().get(&name) else {
            return fail("missing", &format!("Hologram `{name}` does not exist."));
        };
        let mut target = h.location.clone();
        target.yaw = h.facing.0;
        target.pitch = 0.0;
        match s.backend.teleport(player, &target) {
            Ok(()) => json!({"ok": true}),
            Err(TeleportFailure::Offline) => fail("forbidden", "You are not online."),
            Err(TeleportFailure::NoWorld) => {
                fail("invalid", "The world of the hologram is not loaded.")
            }
            Err(TeleportFailure::Failed(m)) => fail("invalid", &m),
        }
    });
    out.map_or_else(internal, |v| Response::json(200, &v))
}
