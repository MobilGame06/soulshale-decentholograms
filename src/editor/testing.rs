//! A fake host and loopback integration tests of the editor against the real listener.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::service::{EditorService, Tuning};
use super::session::testing::Counting;
use super::{Backend, EditorControl, Job, OpenOutcome, Owner, TeleportFailure};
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
        let mut core = Core::in_memory();
        core.config.editor.bind = "127.0.0.1".to_owned();
        core.config.editor.port = 0;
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
            core: Mutex::new(Arc::new(core)),
            players: Mutex::new(players),
            teleports: Mutex::new(Vec::new()),
            warnings: Mutex::new(Vec::new()),
            hang: AtomicBool::new(false),
            data_dir: Mutex::new(None),
        })
    }

    pub fn configure(&self, f: impl FnOnce(&mut crate::config::EditorConfig)) {
        let mut core = Core::in_memory();
        core.config.editor.bind = "127.0.0.1".to_owned();
        core.config.editor.port = 0;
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
        poll_max: Duration::from_millis(1500),
        poll_step: Duration::from_millis(20),
        read_timeout: Duration::from_millis(600),
        job_timeout: Duration::from_millis(600),
        max_connections: 16,
        stop_wait: Duration::from_secs(2),
    }
}

struct Rig {
    be: Arc<FakeBackend>,
    svc: Arc<EditorService>,
    addr: SocketAddr,
    token: String,
}

impl Rig {
    fn new() -> Rig {
        Rig::with(FakeBackend::new(), Owner::Player("Steve".into()))
    }

    fn with(be: Arc<FakeBackend>, owner: Owner) -> Rig {
        let svc = Arc::new(EditorService::with(
            be.clone(),
            Arc::new(Counting::default()),
            fast(),
        ));
        Rig::open(be, owner, svc)
    }

    fn open(be: Arc<FakeBackend>, owner: Owner, svc: Arc<EditorService>) -> Rig {
        let OpenOutcome::Link(link) = svc.open(&owner) else {
            panic!("no link");
        };
        let addr = svc.local_addr().unwrap();
        let token = link.rsplit('/').nth(1).unwrap().to_owned();
        assert!(link.starts_with("http://127.0.0.1:"));
        Rig {
            be,
            svc,
            addr,
            token,
        }
    }

    fn path(&self, rest: &str) -> String {
        format!("/e/{}/{rest}", self.token)
    }

    fn get(&self, rest: &str) -> Reply {
        raw(
            self.addr,
            format!("GET {} HTTP/1.1\r\nHost: x\r\n\r\n", self.path(rest)).as_bytes(),
        )
    }

    fn post(&self, rest: &str, body: &Value) -> Reply {
        let b = body.to_string();
        raw(
            self.addr,
            format!(
                "POST {} HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{b}",
                self.path(rest),
                b.len()
            )
            .as_bytes(),
        )
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.svc.shutdown();
    }
}

#[derive(Debug)]
struct Reply {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|e| panic!("{e}: {:?}", self.head))
    }
}

fn raw(addr: SocketAddr, bytes: &[u8]) -> Reply {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(bytes).unwrap();
    read_reply(&mut s)
}

fn read_reply(s: &mut TcpStream) -> Reply {
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let end = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or_else(|| panic!("no head in {:?}", String::from_utf8_lossy(&buf)));
    let head = String::from_utf8_lossy(&buf[..end]).into_owned();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    Reply {
        status,
        head,
        body: buf[end + 4..].to_vec(),
    }
}

#[test]
fn the_state_matches_the_contract() {
    let rig = Rig::new();
    let r = rig.get("api/state");
    assert_eq!(r.status, 200);
    let v = r.json();
    assert_eq!(v["protocol"], json!(1));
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
    assert!(
        r.head
            .contains("Content-Security-Policy: default-src 'self'")
    );
}

#[test]
fn the_page_and_its_files_are_served_with_the_security_headers() {
    let rig = Rig::new();
    for (rest, ty) in [
        ("", "text/html; charset=utf-8"),
        ("app.css", "text/css; charset=utf-8"),
        ("app.js", "text/javascript; charset=utf-8"),
    ] {
        let r = rig.get(rest);
        assert_eq!(r.status, 200, "{rest}");
        assert!(
            r.head.contains(&format!("Content-Type: {ty}")),
            "{rest}: {}",
            r.head
        );
        assert!(!r.body.is_empty());
        for h in [
            "Cache-Control: no-store",
            "X-Content-Type-Options: nosniff",
            "Referrer-Policy: no-referrer",
        ] {
            assert!(r.head.contains(h), "{rest} {h}");
        }
    }
    assert_eq!(rig.get("").body, super::pages::INDEX_HTML.as_bytes());
    // A different token never gets the page.
    let r = raw(
        rig.addr,
        format!("GET /e/{}/ HTTP/1.1\r\nHost: x\r\n\r\n", "a".repeat(64)).as_bytes(),
    );
    assert_eq!(r.status, 404);
    assert!(r.body.is_empty());
}

#[test]
fn unknown_tokens_and_paths_are_empty_404s() {
    let rig = Rig::new();
    let wrong = "0".repeat(64);
    for path in [
        format!("/e/{wrong}/api/state"),
        "/e/short/api/state".to_owned(),
        "/".to_owned(),
        "/e/".to_owned(),
        format!("/e/{}", rig.token),
        rig.path("nothing"),
        rig.path("api/nothing"),
        rig.path("api/hologram/missing"),
        rig.path("api/hologram/bad%20name"),
    ] {
        let r = raw(
            rig.addr,
            format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes(),
        );
        assert_eq!(r.status, 404, "{path}");
        assert!(r.body.is_empty(), "{path}");
        assert!(!r.head.to_ascii_lowercase().contains("access-control-allow"));
    }
}

#[test]
fn wrong_methods_and_bad_requests_are_refused() {
    let rig = Rig::new();
    assert_eq!(rig.post("api/state", &json!({})).status, 405);
    assert_eq!(rig.get("api/apply").status, 405);
    let r = raw(
        rig.addr,
        format!(
            "DELETE {} HTTP/1.1\r\nHost: x\r\n\r\n",
            rig.path("api/state")
        )
        .as_bytes(),
    );
    assert_eq!(r.status, 405);
    let r = raw(rig.addr, b"GET / HTTP/1.0\r\nHost: x\r\n\r\n");
    assert_eq!(r.status, 505);
    let r = raw(rig.addr, b"garbage\r\n\r\n");
    assert_eq!(r.status, 400);
    assert_eq!(r.json()["error"], json!("bad_request"));
    let r = raw(
        rig.addr,
        format!("GET {} HTTP/1.1\r\n\r\n", rig.path("api/state")).as_bytes(),
    );
    assert_eq!(r.status, 400, "no Host");
    // Invalid JSON and invalid UTF-8 in the body.
    let body = b"{\"changes\": \xff}";
    let mut req = format!(
        "POST {} HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        rig.path("api/apply"),
        body.len()
    )
    .into_bytes();
    req.extend_from_slice(body);
    let r = raw(rig.addr, &req);
    assert_eq!(r.status, 400);
    assert_eq!(rig.post("api/apply", &json!({"nope": 1})).status, 400);
    assert_eq!(rig.post("api/apply", &json!({"changes": "x"})).status, 400);
    assert_eq!(rig.post("api/validate", &json!({})).status, 400);
    assert_eq!(rig.post("api/teleport", &json!({})).status, 400);
}

#[test]
fn an_oversize_body_gets_413_and_an_oversize_head_431() {
    let rig = Rig::new();
    let r = raw(
        rig.addr,
        format!(
            "POST {} HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            rig.path("api/apply"),
            super::http::MAX_BODY + 1
        )
        .as_bytes(),
    );
    assert_eq!(r.status, 413);
    let r = raw(
        rig.addr,
        format!(
            "GET {} HTTP/1.1\r\nHost: x\r\nX: {}\r\n\r\n",
            rig.path("api/state"),
            "a".repeat(20_000)
        )
        .as_bytes(),
    );
    assert_eq!(r.status, 431);
}

#[test]
fn a_slow_client_gets_408_and_does_not_block_others() {
    let rig = Rig::new();
    let mut slow = TcpStream::connect(rig.addr).unwrap();
    slow.write_all(b"GET /e/").unwrap();
    // While the slow one hangs, a normal request is served.
    assert_eq!(rig.get("api/state").status, 200);
    slow.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let r = read_reply(&mut slow);
    assert_eq!(r.status, 408);
}

#[test]
fn apply_changes_the_server_and_reports_per_change_results() {
    let rig = Rig::new();
    let state = rig.get("api/state").json();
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
    let v = r.json();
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
    let h = rig.get("api/hologram/store").json();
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
    let v = rig.get("api/state").json();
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
        .json();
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
    assert_eq!(r.json()["results"][0]["error"], json!("forbidden"));
    assert!(be.registry.get("shop").unwrap().enabled);
    drop(rig);

    let be = FakeBackend::new();
    be.players.lock().unwrap().clear();
    let rig = Rig::with(be.clone(), Owner::Console);
    let v = rig.get("api/state").json();
    assert_eq!(v["user"]["console"], json!(true));
    assert_eq!(v["user"]["name"], json!("console"));
    let r = rig.post(
        "api/apply",
        &json!({"changes": [{"op": "delete", "name": "shop"}]}),
    );
    assert_eq!(r.json()["results"][0]["ok"], json!(true));
}

#[test]
fn deleting_can_be_switched_off_in_the_config() {
    let be = FakeBackend::new();
    be.configure(|c| c.allow_delete = false);
    let rig = Rig::with(be, Owner::Player("Steve".into()));
    assert_eq!(
        rig.get("api/state").json()["user"]["can"]["delete"],
        json!(false)
    );
    let r = rig.post(
        "api/apply",
        &json!({"changes": [{"op": "delete", "name": "shop"}]}),
    );
    assert_eq!(r.json()["results"][0]["error"], json!("forbidden"));
}

#[test]
fn validate_reports_field_paths_and_changes_nothing() {
    let rig = Rig::new();
    let mut h = rig.get("api/hologram/shop").json();
    assert_eq!(
        rig.post("api/validate", &json!({"hologram": h})).json(),
        json!({"ok": true})
    );
    h["pages"][0]["lines"][0]["height"] = json!(5);
    let v = rig.post("api/validate", &json!({"hologram": h})).json();
    assert_eq!(v["ok"], json!(false));
    assert_eq!(v["fields"][0]["path"], json!("pages[0].lines[0].height"));
    assert_eq!(
        rig.be.registry.get("shop").unwrap().pages[0].lines[0].height,
        0.3
    );
    let v = rig
        .post("api/validate", &json!({"hologram": {"pages": []}}))
        .json();
    assert_eq!(v["fields"][0]["path"], json!("name"));
}

#[test]
fn teleport_needs_a_player_and_the_node() {
    let rig = Rig::new();
    assert_eq!(
        rig.post("api/teleport", &json!({"name": "shop"})).json(),
        json!({"ok": true})
    );
    let (who, loc) = rig.be.teleports.lock().unwrap()[0].clone();
    assert_eq!(who, "Steve");
    assert!((loc.x - 1.5).abs() < 1e-9 && loc.world == "world");
    let r = rig.post("api/teleport", &json!({"name": "ghost"})).json();
    assert_eq!(r["error"], json!("missing"));
    drop(rig);
    let rig = Rig::with(FakeBackend::new(), Owner::Console);
    assert_eq!(
        rig.post("api/teleport", &json!({"name": "shop"})).json()["error"],
        json!("forbidden")
    );
    drop(rig);
    let be = FakeBackend::new();
    be.players.lock().unwrap().insert("Bob".into(), vec![]);
    let rig = Rig::with(be, Owner::Player("Bob".into()));
    assert_eq!(
        rig.post("api/teleport", &json!({"name": "shop"})).json()["error"],
        json!("forbidden")
    );
}

#[test]
fn poll_returns_at_once_when_the_revision_is_newer_and_waits_otherwise() {
    let rig = Rig::new();
    let rev = rig.get("api/state").json()["revision"].as_u64().unwrap();
    // Nothing changed: the poll waits until its timeout and repeats the state.
    let t = Instant::now();
    let v = rig.get(&format!("api/poll?since={rev}")).json();
    assert!(
        t.elapsed() >= Duration::from_millis(1400),
        "{:?}",
        t.elapsed()
    );
    assert_eq!(v["revision"], json!(rev));
    assert_eq!(v["changed"], json!([]));
    // A command changes the hologram while a poll waits.
    let addr = rig.addr;
    let path = rig.path(&format!("api/poll?since={rev}"));
    let waiter = std::thread::spawn(move || {
        raw(
            addr,
            format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes(),
        )
    });
    std::thread::sleep(Duration::from_millis(150));
    let t = Instant::now();
    rig.be
        .registry
        .update("shop", &mut |h| h.enabled = false)
        .unwrap();
    let v = waiter.join().unwrap().json();
    assert!(t.elapsed() < Duration::from_millis(900));
    assert_eq!(v["changed"], json!(["shop"]));
    assert!(v["revision"].as_u64().unwrap() > rev);
    // Removal and a client that is ahead of the plugin.
    rig.be.registry.remove("shop");
    let v = rig.get(&format!("api/poll?since={}", rev + 1)).json();
    assert_eq!(v["removed"], json!(["shop"]));
    let v = rig.get("api/poll?since=999999").json();
    assert_eq!(v["reset"], json!(true));
    assert_eq!(rig.get("api/poll?since=abc").status, 400);
}

#[test]
fn a_poll_ends_when_its_session_is_closed() {
    let rig = Rig::new();
    let rev = rig.get("api/state").json()["revision"].as_u64().unwrap();
    let addr = rig.addr;
    let path = rig.path(&format!("api/poll?since={rev}"));
    let waiter = std::thread::spawn(move || {
        raw(
            addr,
            format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes(),
        )
    });
    std::thread::sleep(Duration::from_millis(150));
    let t = Instant::now();
    assert_eq!(rig.svc.close(&Owner::Player("steve".into())), 1);
    let r = waiter.join().unwrap();
    assert!(t.elapsed() < Duration::from_millis(1000));
    assert_eq!(r.status, 200);
}

#[test]
fn the_rate_limit_answers_429_with_retry_after() {
    let rig = Rig::new();
    let mut last = 0;
    for _ in 0..60 {
        last = rig.get("api/hologram/shop").status;
        assert_eq!(last, 200);
    }
    let r = rig.get("api/hologram/shop");
    assert_eq!(r.status, 429, "{last}");
    assert!(r.head.contains("Retry-After: "));
    assert_eq!(r.json()["error"], json!("rate_limited"));
}

#[test]
fn close_ends_the_session_and_the_listener() {
    let rig = Rig::new();
    assert_eq!(
        rig.post("api/close", &json!({})).json(),
        json!({"ok": true})
    );
    assert_eq!(rig.get("api/state").status, 404);
}

#[test]
fn a_hung_server_thread_gives_a_500_and_cancels_the_job() {
    let be = FakeBackend::new();
    let rig = Rig::with(be.clone(), Owner::Player("Steve".into()));
    be.hang.store(true, Ordering::SeqCst);
    let t = Instant::now();
    let r = rig.post(
        "api/apply",
        &json!({"changes": [{"op": "delete", "name": "shop"}]}),
    );
    assert_eq!(r.status, 500);
    assert_eq!(
        r.json(),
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
    assert_eq!(r.json()["results"].as_array().unwrap().len(), 500);
}

#[test]
fn at_most_16_connections_are_served_at_once() {
    let rig = Rig::new();
    // 16 connections that send nothing hold all slots; the next one is turned away at once.
    let held: Vec<TcpStream> = (0..16)
        .map(|_| TcpStream::connect(rig.addr).unwrap())
        .collect();
    std::thread::sleep(Duration::from_millis(150));
    let r = raw(rig.addr, b"GET / HTTP/1.1\r\nHost: x\r\n\r\n");
    assert_eq!(r.status, 503);
    drop(held);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(rig.get("api/state").status, 200);
}

#[test]
fn the_listener_starts_with_the_first_session_and_stops_with_the_last() {
    let be = FakeBackend::new();
    let svc = EditorService::with(be.clone(), Arc::new(Counting::default()), fast());
    assert!(!svc.running());
    assert!(svc.local_addr().is_none());
    let OpenOutcome::Link(a) = svc.open(&Owner::Player("Steve".into())) else {
        panic!()
    };
    let addr = svc.local_addr().unwrap();
    assert!(svc.running());
    let OpenOutcome::Link(b) = svc.open(&Owner::Console) else {
        panic!()
    };
    assert_ne!(a, b);
    assert_eq!(
        svc.local_addr(),
        Some(addr),
        "the second session reuses the listener"
    );
    assert_eq!(svc.session_count(), 2);
    assert_eq!(svc.close(&Owner::Player("Steve".into())), 1);
    assert!(svc.running());
    assert_eq!(svc.close(&Owner::Console), 1);
    assert!(!svc.running());
    assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_err());
    assert_eq!(svc.close(&Owner::Console), 0);
    // It starts again on demand.
    assert!(matches!(svc.open(&Owner::Console), OpenOutcome::Link(_)));
    svc.shutdown();
    assert!(!svc.running());
}

#[test]
fn open_reports_disabled_and_the_session_limit() {
    let be = FakeBackend::new();
    be.configure(|c| c.enabled = false);
    let svc = EditorService::with(be.clone(), Arc::new(Counting::default()), fast());
    assert_eq!(svc.open(&Owner::Console), OpenOutcome::Disabled);
    assert!(!svc.running());
    be.configure(|c| c.max_sessions = 2);
    assert!(matches!(svc.open(&Owner::Console), OpenOutcome::Link(_)));
    assert!(matches!(svc.open(&Owner::Console), OpenOutcome::Link(_)));
    assert_eq!(svc.open(&Owner::Console), OpenOutcome::Limit);
    svc.shutdown();
}

#[test]
fn a_taken_port_is_reported_once_and_not_retried() {
    let blocker = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = blocker.local_addr().unwrap().port();
    let be = FakeBackend::new();
    be.configure(|c| c.port = port);
    let svc = EditorService::with(be.clone(), Arc::new(Counting::default()), fast());
    assert_eq!(svc.open(&Owner::Console), OpenOutcome::PortInUse(port));
    assert_eq!(svc.open(&Owner::Console), OpenOutcome::PortInUse(port));
    assert!(!svc.running());
    let w = be.warnings.lock().unwrap().clone();
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].contains(&port.to_string()));
}

#[test]
fn a_bad_bind_address_is_reported() {
    let be = FakeBackend::new();
    be.configure(|c| c.bind = "203.0.113.77".to_owned());
    let svc = EditorService::with(be.clone(), Arc::new(Counting::default()), fast());
    assert!(matches!(
        svc.open(&Owner::Console),
        OpenOutcome::BindFailed(_)
    ));
    assert_eq!(be.warnings.lock().unwrap().len(), 1);
}

#[test]
fn the_public_url_is_used_for_the_link() {
    let be = FakeBackend::new();
    be.configure(|c| c.public_url = "https://holo.example.org".to_owned());
    let svc = EditorService::with(be, Arc::new(Counting::default()), fast());
    let OpenOutcome::Link(l) = svc.open(&Owner::Console) else {
        panic!()
    };
    assert_eq!(l, format!("https://holo.example.org/e/{:064x}/", 1));
    svc.shutdown();
}

#[test]
fn shutdown_returns_quickly_even_with_a_poll_waiting() {
    let rig = Rig::new();
    let rev = rig.get("api/state").json()["revision"].as_u64().unwrap();
    let addr = rig.addr;
    let path = rig.path(&format!("api/poll?since={rev}"));
    let waiter = std::thread::spawn(move || {
        raw(
            addr,
            format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes(),
        )
    });
    std::thread::sleep(Duration::from_millis(150));
    let t = Instant::now();
    rig.svc.shutdown();
    assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
    waiter.join().unwrap();
    assert!(!rig.svc.running());
}

#[test]
fn real_random_tokens_are_used_by_default() {
    let be = FakeBackend::new();
    let svc = EditorService::new(be);
    let OpenOutcome::Link(a) = svc.open(&Owner::Console) else {
        panic!()
    };
    let OpenOutcome::Link(b) = svc.open(&Owner::Console) else {
        panic!()
    };
    let tok = |l: &str| l.rsplit('/').nth(1).unwrap().to_owned();
    assert_eq!(tok(&a).len(), 64);
    assert_ne!(tok(&a), tok(&b));
    svc.shutdown();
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
            self.rig.svc.shutdown();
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
        let sha = crate::editor::session::hex(Sha1::digest(&jar).as_slice());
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
        let svc = Arc::new(EditorService::with_assets(
            be.clone(),
            Arc::new(Counting::default()),
            fast(),
            assets,
        ));
        let rig = Rig::open(be, Owner::Player("Steve".into()), svc);
        Assets { rig, fetcher, dir }
    }

    fn wait_ready(a: &Assets) {
        let t = Instant::now();
        loop {
            if a.rig.get("assets/status").json()["state"] == json!("ready") {
                return;
            }
            assert!(t.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn state_status_prepare_and_files_over_http() {
        let a = setup("flow");
        let st = a.rig.get("api/state").json();
        assert_eq!(
            st["assets"],
            json!({"state": "missing", "version": "26.4.1"})
        );
        let r = a.rig.get("assets/status");
        assert_eq!(r.status, 200);
        assert_eq!(r.json()["state"], json!("missing"));
        assert_eq!(a.rig.get("assets/f/textures/item/stick.png").status, 503);
        let r = a.rig.post("assets/prepare", &json!({}));
        assert_eq!(r.status, 200);
        wait_ready(&a);
        assert_eq!(
            a.rig.get("api/state").json()["assets"]["state"],
            json!("ready")
        );

        let r = a.rig.get("assets/f/textures/item/stick.png");
        assert_eq!(r.status, 200);
        assert_eq!(r.body, tiny_png(16, 16));
        assert!(r.head.contains("Content-Type: image/png"), "{}", r.head);
        assert!(
            r.head.contains("Cache-Control: private, max-age=3600"),
            "{}",
            r.head
        );
        assert!(r.head.contains("img-src 'self' data: blob:"), "{}", r.head);
        assert!(r.head.contains("X-Content-Type-Options: nosniff"));

        // Other answers keep no-store.
        let r = a.rig.get("api/state");
        assert!(r.head.contains("Cache-Control: no-store"), "{}", r.head);
        let r = a.rig.get("assets/status");
        assert!(r.head.contains("Cache-Control: no-store"), "{}", r.head);
        let r = a.rig.get("assets/f/textures/item/none.png");
        assert_eq!(r.status, 404);
        assert!(r.body.is_empty());
        assert!(r.head.contains("Cache-Control: no-store"));

        let r = a.rig.get("assets/index?prefix=models/");
        assert_eq!(r.json(), json!(["models/item/stick.json"]));
        assert_eq!(a.rig.get("assets/index?prefix=..").status, 400);
        assert_eq!(a.rig.get("assets/f/textures/%2e%2e%2fx").status, 404);
        // The HTTP reader already refuses `..` in a path.
        assert_eq!(a.rig.get("assets/f/textures/../x").status, 400);
        assert_eq!(a.fetcher.downloads(), 1);
    }

    #[test]
    fn asset_routes_need_the_token() {
        let a = setup("token");
        let bad = format!("/e/{}/assets/status", "f".repeat(64));
        let r = raw(
            a.rig.addr,
            format!("GET {bad} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes(),
        );
        assert_eq!(r.status, 404);
        assert!(r.body.is_empty());
    }

    #[test]
    fn asset_requests_have_their_own_much_higher_limit() {
        let a = setup("limit");
        // More than the 60 of the API, all fine.
        for i in 0..100 {
            assert_eq!(a.rig.get("assets/status").status, 200, "request {i}");
        }
        // The API budget was not used up by them.
        assert_eq!(a.rig.get("api/state").status, 200);
        // And the API limit still holds.
        let mut limited = false;
        for _ in 0..70 {
            if a.rig.get("api/state").status == 429 {
                limited = true;
                break;
            }
        }
        assert!(limited);
        // Asset requests still pass while the API is limited.
        assert_eq!(a.rig.get("assets/status").status, 200);
    }

    #[test]
    fn the_asset_limit_is_600_per_minute() {
        let a = setup("limit600");
        let mut ok = 0;
        let mut limited = None;
        for _ in 0..620 {
            let r = a.rig.get("assets/status");
            match r.status {
                200 => ok += 1,
                429 => {
                    limited = Some(r);
                    break;
                }
                s => panic!("{s}"),
            }
        }
        assert_eq!(ok, 600);
        assert!(limited.unwrap().head.contains("Retry-After:"));
    }

    #[test]
    fn a_running_download_does_not_block_other_requests() {
        let a = setup("noblock");
        a.fetcher.set_delay(Duration::from_millis(1200));
        let r = a.rig.post("assets/prepare", &json!({}));
        assert_eq!(r.json()["state"], json!("downloading"));
        let t = Instant::now();
        assert_eq!(a.rig.get("api/state").status, 200);
        let st = a.rig.get("assets/status");
        assert_eq!(st.json()["state"], json!("downloading"));
        assert!(
            t.elapsed() < Duration::from_millis(500),
            "{:?}",
            t.elapsed()
        );
        wait_ready(&a);
    }

    #[test]
    fn the_preview_scripts_are_served_behind_the_token() {
        let a = setup("js");
        for f in ["mc-assets.js", "mc3d.js", "mobs.js", "mcfont.js"] {
            let r = a.rig.get(f);
            assert_eq!(r.status, 200, "{f}");
            assert!(r.head.contains("Content-Type: text/javascript"), "{f}");
            assert!(r.head.contains("Content-Security-Policy"), "{f}");
            assert!(r.head.contains("Cache-Control: no-store"), "{f}");
            let bad = format!("/e/{}/{f}", "0".repeat(64));
            let r = raw(
                a.rig.addr,
                format!("GET {bad} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes(),
            );
            assert_eq!(r.status, 404, "{f}");
        }
    }

    #[test]
    fn skins_over_http_use_only_allowed_urls() {
        let a = setup("skin");
        let hash = "ab".repeat(32);
        a.fetcher.on(
            &format!("https://textures.minecraft.net/texture/{hash}"),
            Ok(tiny_png(64, 64)),
        );
        let r = a.rig.get(&format!("assets/skin/{hash}"));
        assert_eq!(r.status, 200);
        assert!(r.head.contains("Content-Type: image/png"));
        assert!(r.head.contains("Cache-Control: private, max-age=3600"));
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
