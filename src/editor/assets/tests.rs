//! Tests of the asset service and its routes, all against a fake fetcher.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::fetch::FetchError;
use super::hosts::MANIFEST_URL;
use super::testkit::{FakeClock, FakeFetcher, make_jar, temp_dir, tiny_png};
use super::*;
use crate::editor::http::Request;

const VERSION: &str = "1.21.4";
const META: &str = "https://piston-meta.mojang.com/v1/packages/b/1.21.4.json";
const JAR_URL: &str = "https://piston-data.mojang.com/v1/objects/c/client.jar";

fn sha1_hex(data: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    hex(Sha1::digest(data).as_slice())
}

fn sample_jar() -> Vec<u8> {
    make_jar(&[
        (
            "assets/minecraft/textures/item/diamond_sword.png",
            &tiny_png(16, 16),
        ),
        (
            "assets/minecraft/models/item/diamond_sword.json",
            br#"{"parent":"item/generated"}"#,
        ),
        ("assets/minecraft/lang/en_us.json", b"{}"),
        ("assets/minecraft/texts/splashes.txt", b"hi"),
        ("assets/minecraft/sounds.json", b"{}"),
        ("net/minecraft/client/Main.class", b"\xca\xfe"),
    ])
}

struct Env {
    fetcher: Arc<FakeFetcher>,
    clock: Arc<FakeClock>,
    dir: std::path::PathBuf,
    warnings: Arc<std::sync::Mutex<Vec<String>>>,
    svc: Arc<AssetService>,
    jar: Vec<u8>,
}

impl Env {
    fn new(tag: &str) -> Env {
        let fetcher = Arc::new(FakeFetcher::default());
        let clock = Arc::new(FakeClock::default());
        let warnings = Arc::new(std::sync::Mutex::new(Vec::new()));
        let w = Arc::clone(&warnings);
        let svc = Arc::new(AssetService::new(
            fetcher.clone(),
            clock.clone(),
            Box::new(move |m| w.lock().unwrap().push(m.to_owned())),
        ));
        let dir = temp_dir(tag);
        let env = Env {
            fetcher,
            clock,
            dir,
            warnings,
            svc,
            jar: sample_jar(),
        };
        env.serve(&env.jar.clone(), env.jar.len() as u64, &sha1_hex(&env.jar));
        env.configure(true);
        env
    }

    fn cfg(&self, enabled: bool) -> AssetConfig {
        AssetConfig {
            enabled,
            client_jar: None,
            cache_dir: Some(self.dir.join("cache")),
            minecraft: VERSION.to_owned(),
        }
    }

    fn configure(&self, enabled: bool) {
        self.svc.configure(self.cfg(enabled));
    }

    /// What Mojang answers: the manifest, the version file and the jar.
    fn serve(&self, jar: &[u8], size: u64, sha1: &str) {
        let manifest = json!({
            "latest": {"release": VERSION},
            "versions": [{"id": VERSION, "type": "release", "url": META}]
        });
        self.fetcher
            .on(MANIFEST_URL, Ok(manifest.to_string().into_bytes()));
        let version =
            json!({"downloads": {"client": {"url": JAR_URL, "sha1": sha1, "size": size}}});
        self.fetcher.on(META, Ok(version.to_string().into_bytes()));
        self.fetcher.on(JAR_URL, Ok(jar.to_vec()));
    }

    fn wait(&self) -> Status {
        let t = Instant::now();
        loop {
            let s = self.svc.status();
            if s.state != State::Downloading {
                return s;
            }
            assert!(t.elapsed() < Duration::from_secs(10), "still downloading");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn req(method: Method, query: &str) -> Request {
    Request {
        method,
        path: String::new(),
        query: query.to_owned(),
        json: false,
        body: Vec::new(),
        owner: crate::editor::Owner::Console,
    }
}

fn get(svc: &Arc<AssetService>, path: &str) -> Response {
    let (p, q) = path.split_once('?').unwrap_or((path, ""));
    let segs: Vec<&str> = p.split('/').collect();
    route(svc, &req(Method::Get, q), &segs)
}

fn ready_env(tag: &str) -> Env {
    let env = Env::new(tag);
    let _ = env.svc.prepare();
    assert_eq!(env.wait().state, State::Ready);
    env
}

#[test]
fn disabled_is_off_and_serves_nothing() {
    let env = Env::new("off");
    env.configure(false);
    assert_eq!(env.svc.status().state, State::Off);
    assert_eq!(env.svc.prepare().state, State::Off);
    assert_eq!(
        get(&env.svc, "f/textures/item/diamond_sword.png").status,
        503
    );
    assert_eq!(get(&env.svc, "skin/Notch").status, 503);
    assert!(env.fetcher.calls().is_empty());
}

#[test]
fn missing_then_downloading_then_ready() {
    let env = Env::new("flow");
    let s = env.svc.status();
    assert_eq!((s.state, s.version.as_str()), (State::Missing, VERSION));
    assert!(s.progress.abs() < f64::EPSILON);
    assert_eq!(
        get(&env.svc, "f/textures/item/diamond_sword.png").status,
        503
    );
    assert!(
        env.fetcher.calls().is_empty(),
        "status never touches the network"
    );
    let started = env.svc.prepare();
    assert!(matches!(started.state, State::Downloading | State::Ready));
    let done = env.wait();
    assert_eq!(done.state, State::Ready);
    assert!((done.progress - 1.0).abs() < f64::EPSILON);
    assert_eq!(env.fetcher.downloads(), 1);
    assert!(env.dir.join("cache").join("client-1.21.4.jar").exists());
    let leftovers: Vec<_> = std::fs::read_dir(env.dir.join("cache"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(leftovers, ["client-1.21.4.jar", "client-1.21.4.jar.sha1"]);
    assert!(env.warnings.lock().unwrap().is_empty());
    // Prepare when ready changes nothing.
    assert_eq!(env.svc.prepare().state, State::Ready);
    assert_eq!(env.fetcher.downloads(), 1);
}

#[test]
fn progress_is_reported_while_downloading() {
    let env = Env::new("progress");
    env.fetcher.set_delay(Duration::from_millis(300));
    let s = env.svc.prepare();
    assert_eq!(s.state, State::Downloading);
    std::thread::sleep(Duration::from_millis(100));
    let mid = env.svc.status();
    assert_eq!(mid.state, State::Downloading);
    assert!(mid.progress > 0.0 && mid.progress < 1.0, "{}", mid.progress);
    assert_eq!(env.wait().state, State::Ready);
}

#[test]
fn concurrent_prepares_download_once() {
    let env = Env::new("conc");
    env.fetcher.set_delay(Duration::from_millis(200));
    let handles: Vec<_> = (0..12)
        .map(|_| {
            let svc = Arc::clone(&env.svc);
            std::thread::spawn(move || svc.prepare().state)
        })
        .collect();
    for h in handles {
        assert!(matches!(
            h.join().unwrap(),
            State::Downloading | State::Ready
        ));
    }
    assert_eq!(env.wait().state, State::Ready);
    assert_eq!(env.fetcher.downloads(), 1);
    let manifest_calls = env
        .fetcher
        .calls()
        .iter()
        .filter(|u| *u == MANIFEST_URL)
        .count();
    assert_eq!(manifest_calls, 1);
}

#[test]
fn the_files_are_served_with_content_types() {
    let env = ready_env("serve");
    let r = get(&env.svc, "f/textures/item/diamond_sword.png");
    assert_eq!((r.status, r.content_type), (200, "image/png"));
    assert!(r.private_cache);
    assert_eq!(r.body, tiny_png(16, 16));
    let r = get(&env.svc, "f/models/item/diamond_sword.json");
    assert_eq!((r.status, r.content_type), (200, "application/json"));
    let r = get(&env.svc, "f/texts/splashes.txt");
    assert_eq!(r.content_type, "text/plain; charset=utf-8");
    assert_eq!(get(&env.svc, "f/lang/en_us.json").status, 200);
}

#[test]
fn everything_else_is_a_404() {
    let env = ready_env("deny");
    for p in [
        "f/textures/item/missing.png",
        "f/sounds.json",
        "f/lang/de_de.json",
        "f/net/minecraft/client/Main.class",
        "f/../../etc/passwd",
        "f/textures/../sounds.json",
        "f/textures/%2e%2e/sounds.json",
        "f/textures//item/diamond_sword.png",
        "f/textures/item/diamond_sword.png/",
        "f/textures\\item\\diamond_sword.png",
        "f/assets/minecraft/textures/item/diamond_sword.png",
        "f/C:/x.png",
        "f/textures/item/diamond_sword.png%00",
        "f/",
    ] {
        let r = get(&env.svc, p);
        assert!(matches!(r.status, 404 | 405), "{p}: {}", r.status);
        assert!(r.body.is_empty() || r.status == 405, "{p}");
    }
}

#[test]
fn the_index_lists_by_prefix() {
    let env = ready_env("index");
    let r = get(&env.svc, "index?prefix=textures/item/");
    assert_eq!(r.status, 200);
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v, json!(["textures/item/diamond_sword.png"]));
    for bad in [
        "index",
        "index?prefix=",
        "index?prefix=../",
        "index?prefix=sounds/",
        "index?prefix=/",
        "index?prefix=textures/../x",
    ] {
        assert_eq!(get(&env.svc, bad).status, 400, "{bad}");
    }
}

#[test]
fn the_index_prefix_is_percent_decoded_like_a_browser_sends_it() {
    let env = ready_env("index-encoded");
    // `encodeURIComponent("textures/item/")`
    let r = get(&env.svc, "index?prefix=textures%2Fitem%2F");
    assert_eq!(r.status, 200);
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v, json!(["textures/item/diamond_sword.png"]));
    for bad in [
        "index?prefix=%2E%2E%2F",
        "index?prefix=textures%2F%2e%2e%2Fx",
        "index?prefix=textures%2F%zz",
        "index?prefix=textures%2F%",
        "index?prefix=textures%2F%ff",
        "index?prefix=sounds%2F",
        "index?prefix=textures%00",
    ] {
        assert_eq!(get(&env.svc, bad).status, 400, "{bad}");
    }
}

#[test]
fn wrong_methods_and_unknown_routes() {
    let env = ready_env("routes");
    let post = |rest: &[&str]| route(&env.svc, &req(Method::Post, ""), rest);
    assert_eq!(post(&["status"]).status, 405);
    assert_eq!(post(&["f", "textures", "a.png"]).status, 405);
    assert_eq!(post(&["index"]).status, 405);
    assert_eq!(post(&["skin", "Notch"]).status, 405);
    assert_eq!(get(&env.svc, "prepare").status, 405);
    assert_eq!(get(&env.svc, "nothing").status, 404);
    assert_eq!(get(&env.svc, "").status, 404);
    let r = post(&["prepare"]);
    assert_eq!(r.status, 200);
    assert_eq!(
        serde_json::from_slice::<Value>(&r.body).unwrap()["state"],
        "ready"
    );
}

#[test]
fn status_json_has_the_contract_fields() {
    let env = Env::new("json");
    let v: Value = serde_json::from_slice(&get(&env.svc, "status").body).unwrap();
    assert_eq!(v["state"], "missing");
    assert_eq!(v["version"], VERSION);
    assert_eq!(v["message"], "");
    assert_eq!(v["progress"], 0.0);
    assert_eq!(
        env.svc.status().summary(),
        json!({"state": "missing", "version": VERSION})
    );
}

fn fails_with(env: &Env, needle: &str) {
    let _ = env.svc.prepare();
    let s = env.wait();
    assert_eq!(s.state, State::Error, "{s:?}");
    assert!(
        s.message.contains(needle),
        "{:?} lacks {needle:?}",
        s.message
    );
    assert!(
        std::fs::read_dir(env.dir.join("cache"))
            .map(|d| d.count())
            .unwrap_or(0)
            == 0,
        "no file is left behind"
    );
}

#[test]
fn a_sha1_mismatch_is_an_error() {
    let env = Env::new("sha");
    env.serve(&env.jar.clone(), env.jar.len() as u64, &"0".repeat(40));
    fails_with(&env, "SHA-1");
    assert_eq!(
        get(&env.svc, "f/textures/item/diamond_sword.png").status,
        503
    );
    assert_eq!(env.warnings.lock().unwrap().len(), 1);
}

#[test]
fn a_truncated_download_is_an_error() {
    let env = Env::new("trunc");
    let jar = env.jar.clone();
    env.serve(&jar, jar.len() as u64 + 100, &sha1_hex(&jar));
    fails_with(&env, "incomplete");
}

#[test]
fn an_oversize_download_is_an_error() {
    let env = Env::new("big");
    let jar = env.jar.clone();
    env.serve(&jar, jar.len() as u64 - 10, &sha1_hex(&jar));
    fails_with(&env, "larger");
}

#[test]
fn a_size_over_the_cap_is_refused_before_downloading() {
    let env = Env::new("cap");
    let jar = env.jar.clone();
    env.serve(&jar, manifest::MAX_JAR + 1, &sha1_hex(&jar));
    fails_with(&env, "size");
    assert_eq!(env.fetcher.downloads(), 0);
}

#[test]
fn a_garbage_jar_with_a_matching_checksum_is_an_error() {
    let env = Env::new("garbage");
    let junk = b"this is not a zip file".to_vec();
    env.serve(&junk, junk.len() as u64, &sha1_hex(&junk));
    fails_with(&env, "zip");
}

#[test]
fn hosts_are_checked_before_anything_is_fetched() {
    for evil in [
        "https://evil.example/client.jar",
        "http://piston-data.mojang.com/client.jar",
        "https://piston-data.mojang.com@evil.example/client.jar",
        "https://piston-data.mojang.com:8443/client.jar",
        "https://piston-data.mojang.com.evil.example/client.jar",
        "https://piston-meta.mojang.com/client.jar",
    ] {
        let env = Env::new("evilhost");
        let jar = env.jar.clone();
        let version = json!({"downloads": {"client": {"url": evil, "sha1": sha1_hex(&jar), "size": jar.len()}}});
        env.fetcher.on(META, Ok(version.to_string().into_bytes()));
        fails_with(&env, "not allowed");
        assert_eq!(env.fetcher.downloads(), 0, "{evil}");
        assert!(!env.fetcher.calls().iter().any(|u| u == evil), "{evil}");
    }
    let env = Env::new("evilmeta");
    let manifest = json!({"latest": {"release": VERSION}, "versions": [{"id": VERSION, "url": "https://evil.example/v.json"}]});
    env.fetcher
        .on(MANIFEST_URL, Ok(manifest.to_string().into_bytes()));
    fails_with(&env, "not allowed");
    assert_eq!(env.fetcher.calls(), [MANIFEST_URL]);
}

#[test]
fn a_redirect_is_a_failure() {
    let env = Env::new("redirect");
    env.fetcher.on(JAR_URL, Err(FetchError::Status(302)));
    fails_with(&env, "302");
    let env = Env::new("redirect2");
    env.fetcher.on(MANIFEST_URL, Err(FetchError::Status(301)));
    fails_with(&env, "301");
}

#[test]
fn failures_back_off_for_ten_minutes() {
    let env = Env::new("backoff");
    let jar = env.jar.clone();
    env.serve(&jar, jar.len() as u64, &"1".repeat(40));
    fails_with(&env, "SHA-1");
    let calls = env.fetcher.calls().len();
    // Inside the window: prepare does not try again.
    env.clock.advance(Duration::from_secs(599));
    assert_eq!(env.svc.prepare().state, State::Error);
    assert_eq!(env.fetcher.calls().len(), calls);
    // After it: missing again, and prepare retries (now with the right checksum).
    env.clock.advance(Duration::from_secs(2));
    assert_eq!(env.svc.status().state, State::Missing);
    env.serve(&jar, jar.len() as u64, &sha1_hex(&jar));
    let _ = env.svc.prepare();
    assert_eq!(env.wait().state, State::Ready);
}

#[test]
fn an_unknown_version_falls_back_with_one_warning() {
    let env = Env::new("fallback");
    env.svc.configure(AssetConfig {
        minecraft: "99.9".to_owned(),
        ..env.cfg(true)
    });
    let _ = env.svc.prepare();
    let s = env.wait();
    assert_eq!((s.state, s.version.as_str()), (State::Ready, VERSION));
    let w = env.warnings.lock().unwrap().clone();
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].contains("99.9"));
    assert!(env.dir.join("cache").join("client-99.9.jar").exists());
}

#[test]
fn a_cached_jar_is_used_without_the_network() {
    let env = ready_env("cached");
    let again = Arc::new(AssetService::new(
        Arc::new(FakeFetcher::default()),
        env.clock.clone(),
        Box::new(|_| {}),
    ));
    again.configure(env.cfg(true));
    assert_eq!(again.status().state, State::Ready);
    assert_eq!(get(&again, "f/lang/en_us.json").status, 200);
}

#[test]
fn a_corrupt_cache_file_is_removed() {
    let env = Env::new("corrupt");
    std::fs::create_dir_all(env.dir.join("cache")).unwrap();
    let file = env.dir.join("cache").join("client-1.21.4.jar");
    std::fs::write(&file, b"junk").unwrap();
    assert_eq!(env.svc.status().state, State::Missing);
    assert!(!file.exists());
}

#[test]
fn a_cache_file_changed_after_the_download_is_detected_and_removed() {
    let env = ready_env("flipped");
    let file = env.dir.join("cache").join("client-1.21.4.jar");
    let sum = env.dir.join("cache").join("client-1.21.4.jar.sha1");
    assert_eq!(std::fs::read_to_string(&sum).unwrap(), sha1_hex(&env.jar));
    let new = || {
        let svc = Arc::new(AssetService::new(
            Arc::new(FakeFetcher::default()),
            env.clock.clone(),
            Box::new(|_| {}),
        ));
        svc.configure(env.cfg(true));
        svc
    };
    // Untouched: ready without the network.
    assert_eq!(new().status().state, State::Ready);
    // A flipped byte inside an entry still leaves a readable zip directory.
    let mut bytes = std::fs::read(&file).unwrap();
    bytes[40] ^= 0xFF;
    std::fs::write(&file, &bytes).unwrap();
    assert_eq!(new().status().state, State::Missing);
    assert!(!file.exists());
    assert!(!sum.exists());
}

#[test]
fn a_client_jar_of_the_admin_is_used_instead_of_downloading() {
    let env = Env::new("custom");
    let path = env.dir.join("mine.jar");
    std::fs::write(&path, &env.jar).unwrap();
    env.svc.configure(AssetConfig {
        client_jar: Some(path.clone()),
        ..env.cfg(true)
    });
    assert_eq!(env.svc.status().state, State::Ready);
    assert_eq!(get(&env.svc, "f/lang/en_us.json").status, 200);
    assert!(env.fetcher.calls().is_empty());
    // A missing file is an error that clears when the file appears.
    let other = env.dir.join("later.jar");
    env.svc.configure(AssetConfig {
        client_jar: Some(other.clone()),
        ..env.cfg(true)
    });
    let s = env.svc.status();
    assert_eq!(s.state, State::Error);
    assert!(s.message.starts_with("client-jar"));
    std::fs::write(&other, &env.jar).unwrap();
    assert_eq!(env.svc.status().state, State::Ready);
}

#[test]
fn config_is_built_from_the_editor_section() {
    let mut cfg = EditorConfig::default();
    let data = Path::new("/srv/plugins/dh");
    let c = AssetConfig::from_editor(&cfg, Some(data), "1.21.4".into());
    assert!(c.enabled && c.client_jar.is_none());
    assert_eq!(c.cache_dir, Some(data.join("cache")));
    cfg.assets_cache = "/var/cache/dh".to_owned();
    cfg.client_jar = "client.jar".to_owned();
    cfg.assets = false;
    let c = AssetConfig::from_editor(&cfg, Some(data), "1.21.4".into());
    assert!(!c.enabled);
    assert_eq!(c.client_jar, Some(data.join("client.jar")));
    if cfg!(unix) {
        assert_eq!(c.cache_dir, Some(PathBuf::from("/var/cache/dh")));
    }
    let c = AssetConfig::from_editor(&EditorConfig::default(), None, "x".into());
    assert!(c.cache_dir.is_none());
}

#[test]
fn file_names_are_sanitised() {
    assert_eq!(file_safe("1.21.4"), "1.21.4");
    assert_eq!(file_safe("../../x"), "unknown");
    assert_eq!(file_safe(""), "unknown");
    assert_eq!(file_safe("..."), "unknown");
    assert_eq!(file_safe("a/b\\c:d"), "abcd");
}

#[test]
fn skins_are_served_through_the_route() {
    let env = ready_env("skinroute");
    let hash = "ab".repeat(32);
    env.fetcher.on(
        &format!("https://textures.minecraft.net/texture/{hash}"),
        Ok(tiny_png(64, 64)),
    );
    let r = get(&env.svc, &format!("skin/{hash}"));
    assert_eq!((r.status, r.content_type), (200, "image/png"));
    assert!(r.private_cache);
    assert_eq!(get(&env.svc, "skin/not%20valid").status, 400);
    assert_eq!(get(&env.svc, "skin/Nobody").status, 502);
    env.fetcher.on(
        "https://api.mojang.com/users/profiles/minecraft/Gone",
        Err(FetchError::Status(404)),
    );
    assert_eq!(get(&env.svc, "skin/Gone").status, 404);
    // 10 lookups per minute.
    let mut limited = None;
    for i in 0..12 {
        let r = get(&env.svc, &format!("skin/{:064x}", i + 1000));
        if r.status == 429 {
            limited = Some(r);
            break;
        }
    }
    let r = limited.expect("rate limited");
    assert!(r.retry_after.is_some());
}

#[test]
fn skin_lookups_do_not_need_the_jar() {
    let env = Env::new("skinnojar");
    let hash = "cd".repeat(32);
    env.fetcher.on(
        &format!("https://textures.minecraft.net/texture/{hash}"),
        Ok(tiny_png(64, 32)),
    );
    assert_eq!(get(&env.svc, &format!("skin/{hash}")).status, 200);
}

#[test]
fn shutdown_returns_only_after_the_download_has_stopped() {
    let env = Env::new("cancel-wait");
    env.fetcher.set_delay(Duration::from_millis(300));
    assert_eq!(env.svc.prepare().state, State::Downloading);
    env.svc.shutdown();
    // No waiting: the worker (that kills curl and removes the partial file) is already done.
    let s = env.svc.status();
    assert_eq!(s.state, State::Missing);
    let left: Vec<_> = std::fs::read_dir(env.dir.join("cache"))
        .map(|d| d.map(|e| e.unwrap().file_name()).collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn shutdown_cancels_a_running_download() {
    let env = Env::new("cancel");
    env.fetcher.set_delay(Duration::from_millis(300));
    let n = Arc::new(AtomicUsize::new(0));
    let _ = n.fetch_add(1, Ordering::SeqCst);
    let _ = env.svc.prepare();
    env.svc.shutdown();
    let s = env.wait();
    assert_eq!(s.state, State::Missing);
    assert!(env.warnings.lock().unwrap().is_empty());
    // Configuring again lets it run.
    env.configure(true);
    let _ = env.svc.prepare();
    assert_eq!(env.wait().state, State::Ready);
}
