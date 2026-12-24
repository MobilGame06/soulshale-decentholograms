//! The lifecycle of the editor: the listener starts with the first session and stops with the
//! last one; `/dh editor` and the plugin shutdown go through [`EditorService`].

use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::assets::{AssetConfig, AssetService};
use super::revisions::Revisions;
use super::server::{self, ServerHandle, StartError};
use super::session::{CreateError, OsTokens, Owner, SessionStore, TokenSource};
use super::{Backend, EditorControl, OpenOutcome};

/// Timings and limits (the values of the contract; tests shorten them).
#[derive(Debug, Clone, Copy)]
pub struct Tuning {
    /// Longest wait of `api/poll`.
    pub poll_max: Duration,
    /// How often a poll looks again.
    pub poll_step: Duration,
    /// Read timeout of a request.
    pub read_timeout: Duration,
    /// How long a request waits for the server thread.
    pub job_timeout: Duration,
    /// Connections at once.
    pub max_connections: usize,
    /// How long a stop waits for the connection threads.
    pub stop_wait: Duration,
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning {
            poll_max: Duration::from_secs(25),
            poll_step: Duration::from_millis(200),
            read_timeout: Duration::from_secs(10),
            job_timeout: Duration::from_secs(10),
            max_connections: 16,
            stop_wait: Duration::from_secs(3),
        }
    }
}

/// What the connection threads share for one run of the listener.
pub struct Shared {
    /// The plugin.
    pub backend: Arc<dyn Backend>,
    /// The sessions.
    pub sessions: Mutex<SessionStore>,
    /// The revisions.
    pub revisions: Revisions,
    /// The Minecraft assets of the preview.
    pub assets: Arc<AssetService>,
    /// Timings.
    pub tuning: Tuning,
    /// Set to end the listener and every connection now.
    pub shutdown: AtomicBool,
    /// Set (under the session lock) when the listener ended or decided to end.
    pub stopped: AtomicBool,
    /// Open connections.
    pub active: AtomicUsize,
}

impl Shared {
    /// Locks the sessions.
    pub fn sessions(&self) -> MutexGuard<'_, SessionStore> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Default)]
struct State {
    shared: Option<Arc<Shared>>,
    handle: Option<ServerHandle>,
}

/// The editor service.
pub struct EditorService {
    backend: Arc<dyn Backend>,
    tokens: Arc<dyn TokenSource>,
    tuning: Tuning,
    assets: Arc<AssetService>,
    state: Mutex<State>,
    /// The warning for a failed start is logged once per cause, not on every try.
    last_warning: Mutex<Option<String>>,
}

impl EditorService {
    /// A service over a backend, with random tokens.
    #[must_use]
    pub fn new(backend: Arc<dyn Backend>) -> EditorService {
        EditorService::with(backend, Arc::new(OsTokens), Tuning::default())
    }

    /// A service with a token source and timings of your own (tests).
    #[must_use]
    pub fn with(
        backend: Arc<dyn Backend>,
        tokens: Arc<dyn TokenSource>,
        tuning: Tuning,
    ) -> EditorService {
        let b = Arc::clone(&backend);
        let assets = Arc::new(AssetService::real(Box::new(move |m| b.warn(m))));
        EditorService::with_assets(backend, tokens, tuning, assets)
    }

    /// A service with its own asset service (tests: a fake fetcher).
    #[must_use]
    pub fn with_assets(
        backend: Arc<dyn Backend>,
        tokens: Arc<dyn TokenSource>,
        tuning: Tuning,
        assets: Arc<AssetService>,
    ) -> EditorService {
        EditorService {
            backend,
            tokens,
            tuning,
            assets,
            state: Mutex::new(State::default()),
            last_warning: Mutex::new(None),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The address the listener is bound to (while it runs).
    #[must_use]
    pub fn local_addr(&self) -> Option<std::net::SocketAddr> {
        self.state().handle.as_ref().map(ServerHandle::addr)
    }

    /// Number of live sessions.
    #[must_use]
    pub fn session_count(&self) -> usize {
        self.state()
            .shared
            .as_ref()
            .map_or(0, |s| s.sessions().len())
    }

    /// Whether the listener is running.
    #[must_use]
    pub fn running(&self) -> bool {
        let st = self.state();
        st.handle.is_some()
            && st
                .shared
                .as_ref()
                .is_some_and(|s| !s.stopped.load(Ordering::SeqCst))
    }

    fn warn_once(&self, message: &str) {
        let mut last = self
            .last_warning
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if last.as_deref() != Some(message) {
            self.backend.warn(message);
            *last = Some(message.to_owned());
        }
    }

    fn stop_locked(st: &mut State) {
        if let Some(shared) = st.shared.take() {
            shared.shutdown.store(true, Ordering::SeqCst);
            shared.sessions().close_all();
            if let Some(handle) = st.handle.take() {
                handle.stop();
            }
        }
        st.handle = None;
    }

    fn base_url(cfg: &crate::config::EditorConfig, port: u16) -> String {
        if !cfg.public_url.is_empty() {
            return cfg.public_url.clone();
        }
        let host = match cfg.bind.parse::<IpAddr>() {
            Ok(ip) if ip.is_unspecified() => "localhost".to_owned(),
            Ok(IpAddr::V6(ip)) => format!("[{ip}]"),
            Ok(ip) => ip.to_string(),
            Err(_) => "localhost".to_owned(),
        };
        format!("http://{host}:{port}")
    }
}

impl EditorControl for EditorService {
    fn open(&self, owner: &Owner) -> OpenOutcome {
        let core = self.backend.core();
        let cfg = &core.config.editor;
        if !cfg.enabled {
            return OpenOutcome::Disabled;
        }
        let idle = Duration::from_secs(u64::from(cfg.session_minutes) * 60);
        let max = cfg.max_sessions as usize;
        self.assets.configure(AssetConfig::from_editor(
            cfg,
            self.backend.data_dir().as_deref(),
            self.backend.minecraft_version(),
        ));
        let mut st = self.state();
        for _ in 0..4 {
            if st
                .shared
                .as_ref()
                .is_some_and(|s| s.stopped.load(Ordering::SeqCst))
            {
                Self::stop_locked(&mut st);
            }
            if st.shared.is_none() {
                let shared = Arc::new(Shared {
                    backend: Arc::clone(&self.backend),
                    sessions: Mutex::new(SessionStore::new(max, idle)),
                    revisions: Revisions::default(),
                    assets: Arc::clone(&self.assets),
                    tuning: self.tuning,
                    shutdown: AtomicBool::new(false),
                    stopped: AtomicBool::new(false),
                    active: AtomicUsize::new(0),
                });
                match server::start(Arc::clone(&shared), &cfg.bind, cfg.port) {
                    Ok(handle) => {
                        *self
                            .last_warning
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner) = None;
                        st.handle = Some(handle);
                        st.shared = Some(shared);
                    }
                    Err(StartError::InUse) => {
                        self.warn_once(&format!(
                            "editor: port {} is already in use; set editor.port in config.yml",
                            cfg.port
                        ));
                        return OpenOutcome::PortInUse(cfg.port);
                    }
                    Err(StartError::Other(e)) => {
                        self.warn_once(&format!(
                            "editor: could not listen on {}:{}: {e}",
                            cfg.bind, cfg.port
                        ));
                        return OpenOutcome::BindFailed(e);
                    }
                }
            }
            let Some(shared) = st.shared.clone() else {
                continue;
            };
            let created = {
                let mut sessions = shared.sessions();
                if shared.stopped.load(Ordering::SeqCst) {
                    None
                } else {
                    sessions.set_limits(max, idle);
                    Some(sessions.create(owner.clone(), &*self.tokens, Instant::now()))
                }
            };
            match created {
                None => {}
                Some(Ok(token)) => {
                    let port = st.handle.as_ref().map_or(cfg.port, ServerHandle::port);
                    return OpenOutcome::Link(format!("{}/e/{token}/", Self::base_url(cfg, port)));
                }
                Some(Err(CreateError::Limit)) => return OpenOutcome::Limit,
                Some(Err(CreateError::NoEntropy)) => {
                    if shared.sessions().is_empty() {
                        Self::stop_locked(&mut st);
                    }
                    return OpenOutcome::BindFailed(
                        "the system has no secure random numbers".to_owned(),
                    );
                }
            }
        }
        OpenOutcome::BindFailed("the editor is shutting down, try again".to_owned())
    }

    fn close(&self, owner: &Owner) -> usize {
        let mut st = self.state();
        let Some(shared) = st.shared.clone() else {
            return 0;
        };
        let (n, empty) = {
            let mut s = shared.sessions();
            let n = s.close_owner(owner);
            (n, s.is_empty())
        };
        if empty {
            Self::stop_locked(&mut st);
        }
        n
    }

    fn shutdown(&self) {
        self.assets.shutdown();
        let mut st = self.state();
        Self::stop_locked(&mut st);
    }
}
