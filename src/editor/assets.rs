//! The asset service of the editor: the Minecraft client resources (textures, models, fonts) that
//! the editor preview draws with. They are not part of this plugin: the client jar is downloaded
//! from Mojang on request (or taken from `editor.client-jar`), checked against the SHA-1 of the
//! version manifest, cached on disk and served read-only from an allowlist of paths.
//!
//! * [`hosts`]: the host allowlists. [`manifest`]: manifest and version json parsing.
//! * [`fetch`]: HTTPS through the system `curl`, behind the [`fetch::Fetcher`] trait.
//! * [`jar`]: the jar index and path allowlist. [`skin`]: player skins.
//! * This file: the state machine ([`AssetService`]), the clock and the routes under `assets/`.
//!
//! The download runs on its own thread; no request ever waits for it.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::json;

use super::http::{Method, Request, Response};
use crate::config::EditorConfig;

pub mod fetch;
pub mod hosts;
pub mod jar;
pub mod manifest;
pub mod skin;

#[cfg(test)]
pub(crate) mod testkit;
#[cfg(test)]
mod tests;

use fetch::{FetchError, Fetcher};
use jar::{Jar, ReadError};
use skin::{SkinError, Skins};

/// How long a failed download blocks the next attempt.
pub const BACKOFF: Duration = Duration::from_secs(10 * 60);
/// Largest manifest or version json.
const MAX_META: u64 = 8 * 1024 * 1024;

/// Time, replaceable in tests.
pub trait Clock: Send + Sync {
    /// A monotonic instant.
    fn now(&self) -> Instant;
    /// Seconds since 1970.
    fn unix(&self) -> u64;
}

/// The real clock.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn unix(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }
}

/// Lower case hex.
fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(char::from(DIGITS[usize::from(b >> 4)]));
        out.push(char::from(DIGITS[usize::from(b & 15)]));
    }
    out
}

/// The settings of the service (from `editor:` in `config.yml`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetConfig {
    /// `editor.assets`.
    pub enabled: bool,
    /// `editor.client-jar` (empty: none).
    pub client_jar: Option<PathBuf>,
    /// The cache folder; `None` when it is relative and the plugin folder is unknown.
    pub cache_dir: Option<PathBuf>,
    /// The Minecraft version of the server.
    pub minecraft: String,
}

impl AssetConfig {
    /// Builds the settings; relative paths are inside the plugin folder `data_dir`.
    #[must_use]
    pub fn from_editor(cfg: &EditorConfig, data_dir: Option<&Path>, minecraft: String) -> Self {
        let resolve = |p: &str| -> Option<PathBuf> {
            let path = Path::new(p);
            if path.is_absolute() {
                Some(path.to_path_buf())
            } else {
                data_dir.map(|d| d.join(path))
            }
        };
        AssetConfig {
            enabled: cfg.assets,
            client_jar: (!cfg.client_jar.is_empty())
                .then(|| resolve(&cfg.client_jar))
                .flatten(),
            cache_dir: resolve(&cfg.assets_cache),
            minecraft,
        }
    }
}

/// The state of the assets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// `editor.assets` is false.
    Off,
    /// Nothing downloaded yet.
    Missing,
    /// A download is running.
    Downloading,
    /// Served.
    Ready,
    /// The last attempt failed.
    Error,
}

impl State {
    /// The name in the JSON.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            State::Off => "off",
            State::Missing => "missing",
            State::Downloading => "downloading",
            State::Ready => "ready",
            State::Error => "error",
        }
    }
}

/// A snapshot for `assets/status`.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    /// State.
    pub state: State,
    /// Minecraft version (the resolved one once downloaded).
    pub version: String,
    /// The reason of an error, else empty.
    pub message: String,
    /// 0.0 to 1.0.
    pub progress: f64,
}

impl Status {
    /// The `assets/status` body.
    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        json!({
            "state": self.state.as_str(),
            "version": self.version,
            "message": self.message,
            "progress": self.progress,
        })
    }

    /// The `assets` object of `api/state`.
    #[must_use]
    pub fn summary(&self) -> serde_json::Value {
        json!({"state": self.state.as_str(), "version": self.version})
    }
}

struct Inner {
    cfg: AssetConfig,
    state: State,
    message: String,
    version: String,
    retry_at: Option<Instant>,
    jar: Option<Arc<Jar>>,
    checked: bool,
}

impl Inner {
    fn new(cfg: AssetConfig) -> Inner {
        Inner {
            cfg,
            state: State::Missing,
            message: String::new(),
            version: String::new(),
            retry_at: None,
            jar: None,
            checked: false,
        }
    }
}

/// A name that is safe in a file name.
fn file_safe(version: &str) -> String {
    let s: String = version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .take(40)
        .collect();
    if s.is_empty() || s.starts_with('.') {
        "unknown".to_owned()
    } else {
        s
    }
}

/// SHA-1 of a file as lower case hex.
fn sha1_file(path: &Path) -> std::io::Result<String> {
    use sha1::{Digest, Sha1};
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha1::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(h.finalize().as_slice()))
}

/// The file that remembers the verified SHA-1 of a cached jar (`client-x.jar` -> `client-x.jar.sha1`).
fn sum_file(jar: &Path) -> PathBuf {
    let mut name = jar.as_os_str().to_owned();
    name.push(".sha1");
    PathBuf::from(name)
}

/// Whether a cached jar still matches the SHA-1 stored when it was downloaded. A jar without that
/// file (placed or cached by an older version) is accepted; the zip itself is checked on opening.
fn cache_is_intact(jar: &Path) -> bool {
    let Ok(want) = std::fs::read_to_string(sum_file(jar)) else {
        return true;
    };
    sha1_file(jar).is_ok_and(|got| got == want.trim())
}

static PART: AtomicU64 = AtomicU64::new(0);

/// The asset service: state, download and serving.
pub struct AssetService {
    fetcher: Arc<dyn Fetcher>,
    clock: Arc<dyn Clock>,
    warn: Box<dyn Fn(&str) + Send + Sync>,
    inner: Mutex<Inner>,
    done: AtomicU64,
    total: AtomicU64,
    cancel: AtomicBool,
    /// The thread of the running download, so that `shutdown` can wait for its `curl` to be killed.
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
    skins: Skins,
}

impl AssetService {
    /// A service over a fetcher and a clock; `warn` logs a warning.
    #[must_use]
    pub fn new(
        fetcher: Arc<dyn Fetcher>,
        clock: Arc<dyn Clock>,
        warn: Box<dyn Fn(&str) + Send + Sync>,
    ) -> AssetService {
        let skins = Skins::new(Arc::clone(&fetcher), Arc::clone(&clock));
        AssetService {
            fetcher,
            clock,
            warn,
            inner: Mutex::new(Inner::new(AssetConfig {
                enabled: false,
                client_jar: None,
                cache_dir: None,
                minecraft: String::new(),
            })),
            done: AtomicU64::new(0),
            total: AtomicU64::new(0),
            cancel: AtomicBool::new(false),
            worker: Mutex::new(None),
            skins,
        }
    }

    /// The real service (system `curl`, system clock).
    #[must_use]
    pub fn real(warn: Box<dyn Fn(&str) + Send + Sync>) -> AssetService {
        AssetService::new(Arc::new(fetch::Curl), Arc::new(SystemClock), warn)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Applies the settings; a change starts over (a running download keeps running).
    pub fn configure(&self, cfg: AssetConfig) {
        self.cancel.store(false, Ordering::SeqCst);
        let mut g = self.lock();
        if g.cfg != cfg {
            let running = g.state == State::Downloading;
            let version = std::mem::take(&mut g.version);
            *g = Inner::new(cfg);
            if running {
                g.state = State::Downloading;
                g.version = version;
            }
        }
    }

    /// Cancels a running download (plugin shutdown).
    ///
    /// Waits (at most two seconds) until the download thread has killed its `curl` and removed the
    /// partial file, because the process may end right after this call.
    pub fn shutdown(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        let handle = self
            .worker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(handle) = handle {
            let until = Instant::now() + Duration::from_secs(2);
            while !handle.is_finished() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }

    fn cache_file(cfg: &AssetConfig) -> Option<PathBuf> {
        cfg.cache_dir
            .as_ref()
            .map(|d| d.join(format!("client-{}.jar", file_safe(&cfg.minecraft))))
    }

    /// Looks at the disk and the clock and settles the state (never the network).
    fn refresh(&self, g: &mut Inner) {
        if !g.cfg.enabled {
            g.state = State::Off;
            g.jar = None;
            return;
        }
        if g.state == State::Off {
            g.state = State::Missing;
        }
        if g.state == State::Downloading || g.jar.is_some() {
            return;
        }
        if let Some(path) = g.cfg.client_jar.clone() {
            match Jar::open(&path) {
                Ok(j) => {
                    g.jar = Some(Arc::new(j));
                    g.state = State::Ready;
                    g.message.clear();
                    g.version.clone_from(&g.cfg.minecraft);
                }
                Err(e) => {
                    g.state = State::Error;
                    g.message = format!("client-jar: {e}");
                }
            }
            return;
        }
        if g.cfg.cache_dir.is_none() {
            g.state = State::Error;
            g.message =
                "the plugin folder is unknown, set editor.assets-cache to a full path".to_owned();
            return;
        }
        if g.state == State::Error {
            if g.retry_at.is_some_and(|t| self.clock.now() >= t) {
                g.state = State::Missing;
                g.retry_at = None;
            } else {
                return;
            }
        }
        if g.state == State::Missing && !g.checked {
            g.checked = true;
            if let Some(path) = Self::cache_file(&g.cfg).filter(|p| p.exists()) {
                let opened = if cache_is_intact(&path) {
                    Jar::open(&path)
                } else {
                    Err("the cached jar does not match its SHA-1 checksum".to_owned())
                };
                match opened {
                    Ok(j) => {
                        g.jar = Some(Arc::new(j));
                        g.state = State::Ready;
                        g.message.clear();
                        g.version.clone_from(&g.cfg.minecraft);
                    }
                    Err(_) => {
                        let _ = std::fs::remove_file(&path);
                        let _ = std::fs::remove_file(sum_file(&path));
                    }
                }
            }
        }
    }

    fn snapshot(&self, g: &Inner) -> Status {
        let progress = match g.state {
            State::Ready => 1.0,
            State::Downloading => {
                let total = self.total.load(Ordering::SeqCst);
                if total == 0 {
                    0.0
                } else {
                    (self.done.load(Ordering::SeqCst) as f64 / total as f64).clamp(0.0, 1.0)
                }
            }
            _ => 0.0,
        };
        Status {
            state: g.state,
            version: if g.version.is_empty() {
                g.cfg.minecraft.clone()
            } else {
                g.version.clone()
            },
            message: g.message.clone(),
            progress,
        }
    }

    /// The current status.
    #[must_use]
    pub fn status(&self) -> Status {
        let mut g = self.lock();
        self.refresh(&mut g);
        self.snapshot(&g)
    }

    /// Starts the download when the state is `missing`; always returns the status. Concurrent
    /// calls start one download.
    #[must_use]
    pub fn prepare(self: &Arc<Self>) -> Status {
        let mut g = self.lock();
        self.refresh(&mut g);
        if g.state == State::Missing {
            g.state = State::Downloading;
            g.message.clear();
            self.done.store(0, Ordering::SeqCst);
            self.total.store(0, Ordering::SeqCst);
            let cfg = g.cfg.clone();
            let me = Arc::clone(self);
            let spawned = std::thread::Builder::new()
                .name("dh-editor-assets".to_owned())
                .spawn(move || me.run(&cfg));
            match spawned {
                Ok(handle) => {
                    *self.worker.lock().unwrap_or_else(PoisonError::into_inner) = Some(handle);
                }
                Err(e) => {
                    g.state = State::Error;
                    g.message = format!("the download thread could not start: {e}");
                    g.retry_at = Some(self.clock.now() + BACKOFF);
                }
            }
        }
        self.snapshot(&g)
    }

    fn run(&self, cfg: &AssetConfig) {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.download(cfg)))
            .unwrap_or_else(|_| Err("the download failed unexpectedly".to_owned()));
        let mut g = self.lock();
        match result {
            Ok((jar, version)) => {
                g.jar = Some(Arc::new(jar));
                g.state = State::Ready;
                g.message.clear();
                g.version = version;
                g.checked = true;
            }
            Err(m) if self.cancel.load(Ordering::SeqCst) => {
                g.state = State::Missing;
                g.message = m;
            }
            Err(m) => {
                (self.warn)(&format!(
                    "editor: the Minecraft assets could not be downloaded: {m} (next try in 10 minutes)"
                ));
                g.state = State::Error;
                g.message = m;
                g.retry_at = Some(self.clock.now() + BACKOFF);
            }
        }
    }

    fn get_meta(&self, url: &str, hosts: &[&str], what: &str) -> Result<Vec<u8>, String> {
        if !hosts::allowed_url(url, hosts) {
            return Err(format!("{what}: the host is not allowed"));
        }
        self.fetcher
            .get(url, MAX_META)
            .map_err(|e| format!("{what}: {e}"))
    }

    fn download(&self, cfg: &AssetConfig) -> Result<(Jar, String), String> {
        let dir = cfg.cache_dir.as_ref().ok_or("no cache folder")?;
        std::fs::create_dir_all(dir).map_err(|e| format!("the cache folder: {e}"))?;
        let list = self.get_meta(hosts::MANIFEST_URL, hosts::META_HOSTS, "version manifest")?;
        let pick = manifest::pick_version(&list, &cfg.minecraft)?;
        if pick.fallback {
            (self.warn)(&format!(
                "editor: Minecraft {} is not in the version manifest, using the assets of {}",
                cfg.minecraft, pick.id
            ));
        }
        let vjson = self.get_meta(&pick.url, hosts::META_HOSTS, "version file")?;
        let dl = manifest::parse_client(&vjson)?;
        self.total.store(dl.size, Ordering::SeqCst);
        let safe = file_safe(&cfg.minecraft);
        let final_path = dir.join(format!("client-{safe}.jar"));
        let tmp = dir.join(format!(
            "client-{safe}.{}.{}.part",
            std::process::id(),
            PART.fetch_add(1, Ordering::SeqCst)
        ));
        let verified = self.fetch_jar(&dl, &tmp);
        if let Err(e) = verified {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        std::fs::rename(&tmp, &final_path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("the jar could not be saved: {e}")
        })?;
        match Jar::open(&final_path) {
            Ok(j) => {
                // Best effort: without it the jar is still used, just not re-verified on start.
                let _ = std::fs::write(sum_file(&final_path), &dl.sha1);
                Ok((j, pick.id))
            }
            Err(e) => {
                let _ = std::fs::remove_file(&final_path);
                Err(e)
            }
        }
    }

    fn fetch_jar(&self, dl: &manifest::ClientDownload, tmp: &Path) -> Result<(), String> {
        self.fetcher
            .download(
                &dl.url,
                dl.size,
                tmp,
                &|n| self.done.store(n, Ordering::SeqCst),
                &self.cancel,
            )
            .map_err(|e| match e {
                FetchError::TooLarge => "the jar is larger than announced".to_owned(),
                e => format!("the jar: {e}"),
            })?;
        let len = std::fs::metadata(tmp)
            .map_err(|e| format!("the jar: {e}"))?
            .len();
        if len != dl.size {
            return Err(format!(
                "the jar is incomplete ({len} of {} bytes)",
                dl.size
            ));
        }
        let sum = sha1_file(tmp).map_err(|e| format!("the jar: {e}"))?;
        if sum != dl.sha1 {
            return Err("the jar does not match its SHA-1 checksum".to_owned());
        }
        Ok(())
    }

    /// The jar when the assets are ready.
    fn ready_jar(&self) -> Result<Arc<Jar>, Response> {
        let mut g = self.lock();
        self.refresh(&mut g);
        match (&g.jar, g.state) {
            (Some(j), State::Ready) => Ok(Arc::clone(j)),
            (_, State::Off) => Err(Response::error(
                503,
                "assets_off",
                "assets are switched off",
            )),
            _ => Err(Response::error(
                503,
                "not_ready",
                "the assets are not ready",
            )),
        }
    }

    fn cache_dir(&self) -> Option<PathBuf> {
        let g = self.lock();
        g.cfg.enabled.then(|| g.cfg.cache_dir.clone()).flatten()
    }

    fn enabled(&self) -> bool {
        self.lock().cfg.enabled
    }
}

fn skin_error(e: &SkinError) -> Response {
    match e {
        SkinError::Bad(m) => Response::error(400, "bad_request", m),
        SkinError::NotFound => Response::empty(404),
        SkinError::RateLimited(w) => {
            let mut r = Response::error(429, "rate_limited", "too many skin lookups");
            r.retry_after = Some(*w);
            r
        }
        SkinError::Busy => {
            let mut r = Response::error(429, "busy", "too many skin lookups at once");
            r.retry_after = Some(1);
            r
        }
        SkinError::Upstream => Response::error(502, "upstream", "Mojang did not answer"),
    }
}

/// Decodes `%XX` escapes of a query value (`+` stays a plus). `None` for a broken escape or text
/// that is not UTF-8.
fn percent_decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = raw.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Answers a request below `assets/` (`rest` is the path after `assets`). The login is Soul2Web's.
#[must_use]
pub fn route(svc: &Arc<AssetService>, req: &Request, rest: &[&str]) -> Response {
    let get = req.method == Method::Get;
    let post = req.method == Method::Post;
    let wrong = || Response::error(405, "method_not_allowed", "wrong method for this path");
    match rest {
        ["status"] if get => Response::json(200, &svc.status().to_json()),
        ["prepare"] if post => Response::json(200, &svc.prepare().to_json()),
        ["f", path @ ..] if get && !path.is_empty() => {
            let joined = path.join("/");
            let jar = match svc.ready_jar() {
                Ok(j) => j,
                Err(r) => return r,
            };
            match jar.read(&joined) {
                Ok(bytes) => Response::bytes(jar::content_type(&joined), bytes, true),
                Err(ReadError::NotFound | ReadError::TooLarge) => Response::empty(404),
                Err(ReadError::Broken) => Response::error(500, "internal", "internal error"),
            }
        }
        ["index"] if get => {
            // Browsers send `items%2F` (encodeURIComponent); the check below sees the decoded text.
            let decoded = req.query_param("prefix").and_then(percent_decode);
            let prefix = decoded.as_deref().unwrap_or("");
            if !jar::allowed_prefix(prefix) {
                return Response::error(
                    400,
                    "bad_request",
                    "`prefix` must start with an allowed folder",
                );
            }
            match svc.ready_jar() {
                Ok(j) => Response::json(200, &json!(j.list(prefix))),
                Err(r) => r,
            }
        }
        ["skin", value] if get => {
            if !svc.enabled() {
                return Response::error(503, "assets_off", "assets are switched off");
            }
            let Some(dir) = svc.cache_dir() else {
                return Response::error(503, "not_ready", "no cache folder");
            };
            match svc.skins.resolve(&dir, value) {
                Ok(png) => Response::bytes("image/png", png, true),
                Err(e) => skin_error(&e),
            }
        }
        ["status" | "prepare" | "f" | "index" | "skin", ..] => wrong(),
        _ => Response::empty(404),
    }
}
