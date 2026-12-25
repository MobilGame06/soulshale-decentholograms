//! A fake host and tests of the editor's routes against it (no sockets: Soul2Web does the HTTP).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::http::{Method, Request, Response};
use super::service::{Editor, Tuning};
use super::{Backend, Job, Owner, TeleportFailure};
use crate::commands::cx::testing::{RecEngine, RecPersist};
use crate::config::Defaults;
use crate::contracts::{EngineControl, HologramEdit, HologramView, MemoryRegistry, Persist};
use crate::model::{Hologram, Location};
use crate::plugin::Core;

/// A fake server: real registry, recording persist and engine, a thread as "server thread".
pub struct FakeBackend {
    pub registry: Arc<MemoryRegistry>,
    pub persist: Arc<RecPersist>,
    pub engine: Arc<RecEngine>,
    pub core: Mutex<Arc<Core>>,
    /// Permission nodes by player name; a missing player is offline; `*` grants everything.
    pub players: Mutex<HashMap<String, Vec<String>>>,
    pub teleports: Mutex<Vec<(String, Location)>>,
    pub warnings: Mutex<Vec<String>>,
    /// When set, queued jobs are dropped (a hung server thread).
    pub hang: AtomicBool,
    /// The plugin folder (assets cache).
    pub data_dir: Mutex<Option<std::path::PathBuf>>,
}

impl FakeBackend {
    pub fn new() -> Arc<FakeBackend> {
        let registry = Arc::new(MemoryRegistry::default());
        let mut h = Hologram::new(
            "shop",
            Location::new("world", 1.5, 70.0, 2.5),
            &Defaults::default(),
        );
        h.pages[0].lines[0].content = "Welcome".to_owned();
        registry.insert(h).unwrap();
        let mut players = HashMap::new();
        players.insert("Steve".to_owned(), vec!["*".to_owned()]);
        Arc::new(FakeBackend {
            registry,
            persist: Arc::new(RecPersist::default()),
            engine: Arc::new(RecEngine::default()),
            core: Mutex::new(Arc::new(Core::in_memory())),
            players: Mutex::new(players),
            teleports: Mutex::new(Vec::new()),
            warnings: Mutex::new(Vec::new()),
            hang: AtomicBool::new(false),
            data_dir: Mutex::new(None),
        })
    }

    pub fn configure(&self, f: impl FnOnce(&mut crate::config::EditorConfig)) {
        let mut core = Core::in_memory();
        f(&mut core.config.editor);
        *self.core.lock().unwrap() = Arc::new(core);
    }
}

impl Backend for FakeBackend {
    fn registry(&self) -> Arc<dyn HologramEdit> {
        self.registry.clone()
    }
    fn persist(&self) -> Arc<dyn Persist> {
        self.persist.clone()
    }
    fn engine(&self) -> Arc<dyn EngineControl> {
        self.engine.clone()
    }
    fn core(&self) -> Arc<Core> {
        self.core
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
    fn custom_animations(&self) -> Vec<String> {
        vec!["mine".to_owned()]
    }
    fn entity_types(&self) -> Vec<String> {
        vec!["COW".to_owned(), "ZOMBIE".to_owned()]
    }
    fn run_on_server(&self, job: Job) -> Result<(), String> {
        if self.hang.load(Ordering::SeqCst) {
            return Ok(());
        }
        std::thread::spawn(job);
        Ok(())
    }
    fn world_exists(&self, world: &str) -> bool {
        world == "world" || world == "world_nether"
    }
    fn world_names(&self) -> Vec<String> {
        vec!["world".to_owned(), "world_nether".to_owned()]
    }
    fn has_permission(&self, player: &str, node: &str) -> Option<bool> {
        let p = self.players.lock().unwrap();
        let (_, nodes) = p.iter().find(|(n, _)| n.eq_ignore_ascii_case(player))?;
        Some(nodes.iter().any(|n| n == "*" || n == node))
    }
    fn teleport(&self, player: &str, to: &Location) -> Result<(), TeleportFailure> {
        if self.has_permission(player, "x").is_none() {
            return Err(TeleportFailure::Offline);
        }
        self.teleports
            .lock()
            .unwrap()
            .push((player.to_owned(), to.clone()));
        Ok(())
    }
    fn minecraft_version(&self) -> String {
        "26.4.1".to_owned()
    }
    fn data_dir(&self) -> Option<std::path::PathBuf> {
        self.data_dir.lock().unwrap().clone()
    }
    fn server_name(&self) -> String {
        "Testserver".to_owned()
    }
    fn warn(&self, message: &str) {
        self.warnings.lock().unwrap().push(message.to_owned());
    }
}

fn fast() -> Tuning {
    Tuning {
        job_timeout: Duration::from_millis(600),
    }
}

struct Rig {
    be: Arc<FakeBackend>,
    editor: Editor,
    owner: Owner,
}

impl Rig {
    fn new() -> Rig {
        Rig::with(FakeBackend::new(), Owner::Player("Steve".into()))
    }

    fn with(be: Arc<FakeBackend>, owner: Owner) -> Rig {
        let editor = Editor::new(be.clone());
        Rig::over(be, owner, editor)
    }

    fn over(be: Arc<FakeBackend>, owner: Owner, editor: Editor) -> Rig {
        Rig { be, editor, owner }
    }

    fn request(&self, method: Method, path: &str, json: bool, body: Vec<u8>) -> Request {
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        Request {
            method,
            path: format!("/{path}"),
            query: query.to_owned(),
            json,
            body,
            owner: self.owner.clone(),
        }
    }

    fn get(&self, rest: &str) -> Response {
        self.editor
            .handle(&self.request(Method::Get, rest, false, Vec::new()))
    }

    fn post(&self, rest: &str, body: &Value) -> Response {
        self.editor
            .handle(&self.request(Method::Post, rest, true, body.to_string().into_bytes()))
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.editor.shutdown();
    }
}

impl Response {
    fn value(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|e| panic!("{e}: {:?}", self.status))
    }
}

#[test]
fn the_state_matches_the_contract() {
    let rig = Rig::new();
    let r = rig.get("api/state");
    assert_eq!(r.status, 200);
    let v = r.value();
    assert_eq!(v["protocol"], json!(1));
    assert_eq!(v["live"], json!(true));
    assert_eq!(v["plugin"]["version"], json!(crate::plugin::VERSION));
    assert_eq!(v["server"]["name"], json!("Testserver"));
    assert_eq!(v["server"]["worlds"], json!(["world", "world_nether"]));
    assert_eq!(v["user"]["name"], json!("Steve"));
    assert_eq!(v["user"]["console"], json!(false));
    for k in ["create", "edit", "delete", "rename", "clone", "convert"] {
        assert_eq!(v["user"]["can"][k], json!(true), "{k}");
    }
    assert_eq!(v["limits"]["coordinate"], json!(30_000_000.0));
    assert_eq!(v["limits"]["lineHeight"], json!([0.0, 2.5]));
    assert_eq!(v["defaults"]["text"], json!("Blank Line"));
    assert_eq!(
        v["catalog"]["clickTypes"],
        json!(["LEFT", "RIGHT", "SHIFT_LEFT", "SHIFT_RIGHT"])
    );
    assert!(v["catalog"]["actions"].as_array().unwrap().len() >= 10);
    assert_eq!(v["catalog"]["flags"].as_array().unwrap().len(), 4);
    let anims = v["catalog"]["animations"].as_array().unwrap();
    assert!(
        anims
            .iter()
            .any(|a| a["name"] == json!("wave") && a["builtin"] == json!(true))
    );
    assert!(
        anims
            .iter()
            .any(|a| a["name"] == json!("mine") && a["builtin"] == json!(false))
    );
    assert_eq!(v["catalog"]["replacements"]["[x]"], json!("\u{2588}"));
    assert_eq!(v["catalog"]["entityTypes"], json!(["COW", "ZOMBIE"]));
    let h = &v["holograms"][0];
    assert_eq!(h["name"], json!("shop"));
    assert_eq!(h["revision"], json!(1));
    assert_eq!(h["pages"][0]["lines"][0]["content"], json!("Welcome"));
    assert_eq!(h["pages"][0]["actions"]["LEFT"], json!([]));
    assert!(!r.private_cache, "API answers are not cached");
}

#[test]
fn unknown_paths_are_empty_404s() {
    let rig = Rig::new();
    for path in [
        "",
        "nothing",
        "api",
        "api/nothing",
        "api/hologram/missing",
        "api/hologram/bad name",
        "api/hologram",
        "assets",
        "assets/nothing",
        "e/abc/api/state",
    ] {
        let r = rig.get(path);
        assert_eq!(r.status, 404, "{path}");
        assert!(r.body.is_empty(), "{path}");
    }
}

#[test]
fn the_route_table_refuses_the_wrong_method() {
    let rig = Rig::new();
    for path in ["api/state", "api/events", "api/poll", "api/hologram/shop"] {
        let r = rig.post(path, &json!({}));
        assert_eq!(r.status, 405, "POST {path}");
        assert_eq!(r.value()["error"], json!("method_not_allowed"));
    }
    for path in ["api/apply", "api/validate", "api/teleport"] {
        assert_eq!(rig.get(path).status, 405, "GET {path}");
    }
    assert_eq!(rig.get("assets/prepare").status, 405);
    let r = rig
        .editor
        .handle(&rig.request(Method::Other, "api/state", false, Vec::new()));
    assert_eq!(r.status, 405, "a method none of the routes takes");
    // The removed endpoint is gone.
    assert_eq!(rig.post("api/close", &json!({})).status, 404);
}

#[test]
fn a_body_without_the_json_header_gets_415() {
    let rig = Rig::new();
    let body = json!({"changes": [{"op": "delete", "name": "shop"}]})
        .to_string()
        .into_bytes();
    for path in [
        "api/apply",
        "api/validate",
        "api/teleport",
        "assets/prepare",
    ] {
        let r = rig
            .editor
            .handle(&rig.request(Method::Post, path, false, body.clone()));
        assert_eq!(r.status, 415, "{path}");
        assert_eq!(r.value()["error"], json!("unsupported_media_type"));
    }
    // Nothing was changed by the refused requests.
    assert!(rig.be.registry.get("shop").is_some());
    assert!(rig.be.persist.deleted.lock().unwrap().is_empty());
}

#[test]
fn bad_bodies_are_400() {
    let rig = Rig::new();
    let r = rig.editor.handle(&rig.request(
        Method::Post,
        "api/apply",
        true,
        b"{\"changes\": \xff}".to_vec(),
    ));
    assert_eq!(r.status, 400);
    assert_eq!(r.value()["error"], json!("bad_request"));
    assert_eq!(rig.post("api/apply", &json!({"nope": 1})).status, 400);
    assert_eq!(rig.post("api/apply", &json!({"changes": "x"})).status, 400);
    assert_eq!(rig.post("api/validate", &json!({})).status, 400);
    assert_eq!(rig.post("api/teleport", &json!({})).status, 400);
}

#[test]
fn the_events_route_opens_the_live_channel() {
    let rig = Rig::new();
    let r = rig.get("api/events");
    assert_eq!(r.status, 200);
    assert_eq!(r.events, Some("dh"));
    assert_eq!(super::api::CHANNEL, "dh");
}

#[test]
fn apply_changes_the_server_and_reports_per_change_results() {
    let rig = Rig::new();
    let state = rig.get("api/state").value();
    let mut shop = state["holograms"][0].clone();
    shop["pages"][0]["lines"][0]["content"] = json!("&aEdited");
    let r = rig.post(
        "api/apply",
        &json!({"baseRevision": state["revision"], "changes": [
            {"op": "update", "name": "shop", "baseRevision": 1, "hologram": shop},
            {"op": "create", "hologram": {"name": "new", "location": {"world": "world", "x": 1, "y": 2, "z": 3},
                "pages": [{"lines": [{"content": "hi"}]}]}},
            {"op": "clone", "name": "shop", "newName": "shop2"},
            {"op": "rename", "name": "shop2", "newName": "store"},
            {"op": "setEnabled", "name": "store", "enabled": false},
            {"op": "delete", "name": "new", "baseRevision": 1},
            {"op": "delete", "name": "ghost"},
            {"op": "update", "name": "shop", "baseRevision": 1, "hologram": shop},
        ]}),
    );
    assert_eq!(r.status, 200);
    let v = r.value();
    let results = v["results"].as_array().unwrap();
    let codes: Vec<String> = results
        .iter()
        .map(|r| r["error"].as_str().unwrap_or("ok").to_owned())
        .collect();
    assert_eq!(
        codes,
        ["ok", "ok", "ok", "ok", "ok", "ok", "missing", "conflict"],
        "{v}"
    );
    assert_eq!(results[0]["revision"], json!(2));
    let reg = &rig.be.registry;
    assert_eq!(
        reg.get("shop").unwrap().pages[0].lines[0].content,
        "&aEdited"
    );
    assert!(reg.get("new").is_none());
    assert!(reg.get("shop2").is_none());
    assert!(!reg.get("store").unwrap().enabled);
    assert!(
        rig.be
            .persist
            .saved
            .lock()
            .unwrap()
            .contains(&"store".to_owned())
    );
    assert!(
        rig.be
            .persist
            .deleted
            .lock()
            .unwrap()
            .contains(&"new".to_owned())
    );
    let calls = rig.be.engine.calls.lock().unwrap().clone();
    assert!(calls.contains(&"refresh shop".to_owned()) && calls.contains(&"hide store".to_owned()));
    assert!(v["revision"].as_u64().unwrap() > state["revision"].as_u64().unwrap());
    // The single hologram endpoint agrees.
    let h = rig.get("api/hologram/store").value();
    assert_eq!(h["enabled"], json!(false));
    assert_eq!(h["revision"], results[4]["revision"]);
}

#[test]
fn a_player_without_nodes_is_forbidden_per_change() {
    let be = FakeBackend::new();
    be.players.lock().unwrap().insert(
        "Alex".to_owned(),
        vec!["dh.command.holograms.create".to_owned()],
    );
    let rig = Rig::with(be, Owner::Player("Alex".into()));
    let v = rig.get("api/state").value();
    assert_eq!(v["user"]["can"]["create"], json!(true));
    assert_eq!(v["user"]["can"]["delete"], json!(false));
    let r = rig
        .post(
            "api/apply",
            &json!({"changes": [
                {"op": "delete", "name": "shop"},
                {"op": "create", "hologram": {"name": "mine", "location": {"world": "world", "x": 0, "y": 0, "z": 0},
                    "pages": [{"lines": []}]}},
            ]}),
        )
        .value();
    assert_eq!(r["results"][0]["error"], json!("forbidden"));
    assert_eq!(r["results"][1]["ok"], json!(true));
    assert!(rig.be.registry.get("shop").is_some());
}

#[test]
fn an_owner_who_went_offline_is_denied_and_the_console_may_do_all() {
    let be = FakeBackend::new();
    let rig = Rig::with(be.clone(), Owner::Player("Steve".into()));
    be.players.lock().unwrap().clear();
    let r = rig.post(
        "api/apply",
        &json!({"changes": [{"op": "setEnabled", "name": "shop", "enabled": false}]}),
    );
    assert_eq!(r.value()["results"][0]["error"], json!("forbidden"));
    assert!(be.registry.get("shop").unwrap().enabled);
    drop(rig);

    let be = FakeBackend::new();
    be.players.lock().unwrap().clear();
    let rig = Rig::with(be.clone(), Owner::Console);
    let v = rig.get("api/state").value();
    assert_eq!(v["user"]["console"], json!(true));
    assert_eq!(v["user"]["name"], json!("console"));
    let r = rig.post(
        "api/apply",
        &json!({"changes": [{"op": "delete", "name": "shop"}]}),
    );
    assert_eq!(r.value()["results"][0]["ok"], json!(true));
}

#[test]
fn deleting_can_be_switched_off_in_the_config() {
    let be = FakeBackend::new();
    be.configure(|c| c.allow_delete = false);
    let rig = Rig::with(be, Owner::Player("Steve".into()));
    assert_eq!(
        rig.get("api/state").value()["user"]["can"]["delete"],
        json!(false)
    );
    let r = rig.post(
        "api/apply",
        &json!({"changes": [{"op": "delete", "name": "shop"}]}),
    );
    assert_eq!(r.value()["results"][0]["error"], json!("forbidden"));
}

#[test]
fn a_switched_off_editor_answers_nothing() {
    let be = FakeBackend::new();
    be.configure(|c| c.enabled = false);
    let rig = Rig::with(be, Owner::Console);
    let r = rig.get("api/state");
    assert_eq!(r.status, 503);
    assert_eq!(r.value()["error"], json!("disabled"));
}

#[test]
fn validate_reports_field_paths_and_changes_nothing() {
    let rig = Rig::new();
    let mut h = rig.get("api/hologram/shop").value();
    assert_eq!(
        rig.post("api/validate", &json!({"hologram": h})).value(),
        json!({"ok": true})
    );
    h["pages"][0]["lines"][0]["height"] = json!(5);
    let v = rig.post("api/validate", &json!({"hologram": h})).value();
    assert_eq!(v["ok"], json!(false));
    assert_eq!(v["fields"][0]["path"], json!("pages[0].lines[0].height"));
    assert_eq!(
        rig.be.registry.get("shop").unwrap().pages[0].lines[0].height,
        0.3
    );
    let v = rig
        .post("api/validate", &json!({"hologram": {"pages": []}}))
        .value();
    assert_eq!(v["fields"][0]["path"], json!("name"));
}

#[test]
fn teleport_needs_a_player_and_the_node() {
    let rig = Rig::new();
    assert_eq!(
        rig.post("api/teleport", &json!({"name": "shop"})).value(),
        json!({"ok": true})
    );
    let (who, loc) = rig.be.teleports.lock().unwrap()[0].clone();
    assert_eq!(who, "Steve");
    assert!((loc.x - 1.5).abs() < 1e-9 && loc.world == "world");
    let r = rig.post("api/teleport", &json!({"name": "ghost"})).value();
    assert_eq!(r["error"], json!("missing"));
    drop(rig);
    let rig = Rig::with(FakeBackend::new(), Owner::Console);
    assert_eq!(
        rig.post("api/teleport", &json!({"name": "shop"})).value()["error"],
        json!("forbidden")
    );
    drop(rig);
    let be = FakeBackend::new();
    be.players.lock().unwrap().insert("Bob".into(), vec![]);
    let rig = Rig::with(be, Owner::Player("Bob".into()));
    assert_eq!(
        rig.post("api/teleport", &json!({"name": "shop"})).value()["error"],
        json!("forbidden")
    );
}

#[test]
fn poll_answers_at_once_with_what_changed() {
    let rig = Rig::new();
    let rev = rig.get("api/state").value()["revision"].as_u64().unwrap();
    // Nothing changed: it answers at once and repeats the state (it never waits).
    let t = Instant::now();
    let v = rig.get(&format!("api/poll?since={rev}")).value();
    assert!(
        t.elapsed() < Duration::from_millis(200),
        "{:?}",
        t.elapsed()
    );
    assert_eq!(v["revision"], json!(rev));
    assert_eq!(v["changed"], json!([]));
    assert!(v.get("reset").is_none());
    // A command changes the hologram.
    rig.be
        .registry
        .update("shop", &mut |h| h.enabled = false)
        .unwrap();
    let v = rig.get(&format!("api/poll?since={rev}")).value();
    assert_eq!(v["changed"], json!(["shop"]));
    assert!(v["revision"].as_u64().unwrap() > rev);
    // Removal and a client that is ahead of the plugin.
    rig.be.registry.remove("shop");
    let v = rig.get(&format!("api/poll?since={}", rev + 1)).value();
    assert_eq!(v["removed"], json!(["shop"]));
    let v = rig.get("api/poll?since=999999").value();
    assert_eq!(v["reset"], json!(true));
    assert_eq!(rig.get("api/poll?since=abc").status, 400);
    // No `since`: everything.
    assert_eq!(rig.get("api/poll").status, 200);
}

#[test]
fn the_revision_is_announced_once_per_change() {
    let rig = Rig::new();
    let first = rig
        .editor
        .changed()
        .expect("the first call tells the revision");
    assert_eq!(rig.editor.changed(), None, "nothing changed since");
    // A command (not the editor) changes a hologram.
    rig.be
        .registry
        .update("shop", &mut |h| h.enabled = false)
        .unwrap();
    let second = rig.editor.changed().expect("a command's change is noticed");
    assert!(second > first);
    assert_eq!(rig.editor.changed(), None);
    // A change through the editor is announced too.
    rig.post(
        "api/apply",
        &json!({"changes": [{"op": "setEnabled", "name": "shop", "enabled": true}]}),
    );
    // The apply request synced the revisions already; the channel still has to be told.
    let third = rig.editor.changed().expect("an editor change is announced");
    assert!(third > second);
    // Soul2Web forgot what was kept: the same revision is told again.
    rig.editor.forget();
    assert_eq!(rig.editor.changed(), Some(third));
    assert_eq!(rig.editor.changed(), None);
}

#[test]
fn a_hung_server_thread_gives_a_500_and_cancels_the_job() {
    let be = FakeBackend::new();
    let editor = Editor::with(
        be.clone(),
        fast(),
        Arc::new(super::assets::AssetService::real(Box::new(|_| {}))),
    );
    let rig = Rig::over(be.clone(), Owner::Player("Steve".into()), editor);
    be.hang.store(true, Ordering::SeqCst);
    let t = Instant::now();
    let r = rig.post(
        "api/apply",
        &json!({"changes": [{"op": "delete", "name": "shop"}]}),
    );
    assert_eq!(r.status, 500);
    assert_eq!(
        r.value(),
        json!({"error": "internal", "message": "internal error"})
    );
    assert!(t.elapsed() < Duration::from_secs(3));
    assert!(be.registry.get("shop").is_some());
}

#[test]
fn more_than_500_changes_are_refused() {
    let rig = Rig::new();
    let many: Vec<Value> = (0..501)
        .map(|_| json!({"op": "delete", "name": "x"}))
        .collect();
    assert_eq!(rig.post("api/apply", &json!({"changes": many})).status, 400);
    let ok: Vec<Value> = (0..500)
        .map(|_| json!({"op": "delete", "name": "x"}))
        .collect();
    let r = rig.post("api/apply", &json!({"changes": ok}));
    assert_eq!(r.status, 200);
    assert_eq!(r.value()["results"].as_array().unwrap().len(), 500);
}

#[test]
fn nothing_is_answered_after_the_shutdown() {
    let rig = Rig::new();
    assert_eq!(rig.get("api/state").status, 200);
    rig.editor.shutdown();
    let r = rig.get("api/state");
    assert_eq!(r.status, 503);
    assert_eq!(r.value()["error"], json!("closed"));
}

mod assets_integration {
    use super::*;
    use crate::editor::assets::testkit::{FakeClock, FakeFetcher, make_jar, temp_dir, tiny_png};
    use crate::editor::assets::{AssetService, hosts::MANIFEST_URL};
    use sha1::{Digest, Sha1};

    const META: &str = "https://piston-meta.mojang.com/v1/packages/b/26.4.1.json";
    const JAR_URL: &str = "https://piston-data.mojang.com/v1/objects/c/client.jar";

    struct Assets {
        rig: Rig,
        fetcher: Arc<FakeFetcher>,
        dir: std::path::PathBuf,
    }

    impl Drop for Assets {
        fn drop(&mut self) {
            self.rig.editor.shutdown();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn setup(tag: &str) -> Assets {
        let be = FakeBackend::new();
        let dir = temp_dir(tag);
        *be.data_dir.lock().unwrap() = Some(dir.clone());
        let fetcher = Arc::new(FakeFetcher::default());
        let jar = make_jar(&[
            (
                "assets/minecraft/textures/item/stick.png",
                &tiny_png(16, 16),
            ),
            ("assets/minecraft/models/item/stick.json", b"{}"),
            ("net/minecraft/Main.class", b"x"),
        ]);
        let sha: String = Sha1::digest(&jar)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        fetcher.on(
            MANIFEST_URL,
            Ok(json!({"latest": {"release": "26.4.1"}, "versions": [{"id": "26.4.1", "url": META}]})
                .to_string()
                .into_bytes()),
        );
        fetcher.on(
            META,
            Ok(
                json!({"downloads": {"client": {"url": JAR_URL, "sha1": sha, "size": jar.len()}}})
                    .to_string()
                    .into_bytes(),
            ),
        );
        fetcher.on(JAR_URL, Ok(jar));
        let b = be.clone();
        let assets = Arc::new(AssetService::new(
            fetcher.clone(),
            Arc::new(FakeClock::default()),
            Box::new(move |m| b.warnings.lock().unwrap().push(m.to_owned())),
        ));
        let editor = Editor::with(be.clone(), fast(), assets);
        let rig = Rig::over(be, Owner::Player("Steve".into()), editor);
        Assets { rig, fetcher, dir }
    }

    fn wait_ready(a: &Assets) {
        let t = Instant::now();
        loop {
            if a.rig.get("assets/status").value()["state"] == json!("ready") {
                return;
            }
            assert!(t.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn state_status_prepare_and_files() {
        let a = setup("flow");
        let st = a.rig.get("api/state").value();
        assert_eq!(
            st["assets"],
            json!({"state": "missing", "version": "26.4.1"})
        );
        let r = a.rig.get("assets/status");
        assert_eq!(r.status, 200);
        assert_eq!(r.value()["state"], json!("missing"));
        assert_eq!(a.rig.get("assets/f/textures/item/stick.png").status, 503);
        let r = a.rig.post("assets/prepare", &json!({}));
        assert_eq!(r.status, 200);
        wait_ready(&a);
        assert_eq!(
            a.rig.get("api/state").value()["assets"]["state"],
            json!("ready")
        );

        let r = a.rig.get("assets/f/textures/item/stick.png");
        assert_eq!(r.status, 200);
        assert_eq!(r.body, tiny_png(16, 16));
        assert_eq!(r.content_type, "image/png");
        assert!(r.private_cache);

        // Other answers are not cached.
        assert!(!a.rig.get("api/state").private_cache);
        assert!(!a.rig.get("assets/status").private_cache);
        let r = a.rig.get("assets/f/textures/item/none.png");
        assert_eq!(r.status, 404);
        assert!(r.body.is_empty() && !r.private_cache);

        let r = a.rig.get("assets/index?prefix=models/");
        assert_eq!(r.value(), json!(["models/item/stick.json"]));
        assert_eq!(a.rig.get("assets/index?prefix=..").status, 400);
        assert_eq!(a.rig.get("assets/index?prefix=models%2F").status, 200);
        // Soul2Web decodes the path and refuses `..`; a decoded one still gets nothing.
        assert_eq!(a.rig.get("assets/f/textures/../x").status, 404);
        assert_eq!(a.rig.get("assets/f/textures/%2e%2e%2fx").status, 404);
        assert_eq!(a.fetcher.downloads(), 1);
    }

    #[test]
    fn a_running_download_does_not_block_other_requests() {
        let a = setup("noblock");
        a.fetcher.set_delay(Duration::from_millis(1200));
        let r = a.rig.post("assets/prepare", &json!({}));
        assert_eq!(r.value()["state"], json!("downloading"));
        let t = Instant::now();
        assert_eq!(a.rig.get("api/state").status, 200);
        let st = a.rig.get("assets/status");
        assert_eq!(st.value()["state"], json!("downloading"));
        assert!(
            t.elapsed() < Duration::from_millis(500),
            "{:?}",
            t.elapsed()
        );
        wait_ready(&a);
    }

    #[test]
    fn nothing_is_downloaded_without_a_request() {
        let a = setup("lazy");
        // Creating the editor and asking for the state does not start a download.
        let _ = a.rig.get("api/state");
        assert_eq!(a.fetcher.downloads(), 0);
        assert!(a.fetcher.calls().is_empty());
    }

    #[test]
    fn the_preview_scripts_are_pages_of_soul2web() {
        // Soul2Web serves these; the routes of the plugin do not answer them.
        let a = setup("js");
        for f in [
            "",
            "app.js",
            "app.css",
            "mc-assets.js",
            "mc3d.js",
            "mobs.js",
            "mcfont.js",
        ] {
            assert_eq!(a.rig.get(f).status, 404, "{f}");
        }
        for text in [
            super::super::pages::INDEX_HTML,
            super::super::pages::APP_JS,
            super::super::pages::APP_CSS,
            super::super::pages::MC_ASSETS_JS,
            super::super::pages::MC3D_JS,
            super::super::pages::MOBS_JS,
            super::super::pages::MCFONT_JS,
        ] {
            assert!(!text.is_empty());
        }
    }

    #[test]
    fn skins_use_only_allowed_urls() {
        let a = setup("skin");
        let hash = "ab".repeat(32);
        a.fetcher.on(
            &format!("https://textures.minecraft.net/texture/{hash}"),
            Ok(tiny_png(64, 64)),
        );
        let r = a.rig.get(&format!("assets/skin/{hash}"));
        assert_eq!(r.status, 200);
        assert_eq!(r.content_type, "image/png");
        assert!(r.private_cache);
        let evil = base64_url(r#"{"textures":{"SKIN":{"url":"https://evil.example/x"}}}"#);
        assert_eq!(a.rig.get(&format!("assets/skin/{evil}")).status, 400);
        assert!(
            a.fetcher
                .calls()
                .iter()
                .all(|u| u.contains("textures.minecraft.net"))
        );
    }

    fn base64_url(s: &str) -> String {
        use base64::Engine as _;
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s)
    }
}

/// Legacy 64x32 skins (e.g. Notch) have an opaque black hat layer; the preview must apply the
/// client's transparency hack before drawing the head, and use the fixed texture for the skull.
#[test]
fn preview_fixes_legacy_skins_before_drawing_heads() {
    let js = super::pages::MC3D_JS;
    assert!(js.contains("function legacySkin("));
    assert!(js.contains("bmp.height !== 32"));
    assert!(js.contains("x.clearRect(32, 0, 32, 16)"));
    assert!(js.contains("new Tex('skin', legacySkin(skinBmp)"));
}
