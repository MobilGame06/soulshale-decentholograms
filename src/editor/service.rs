//! The [`Editor`]: what the Soul2Web adapter holds. It answers the routes, tells when the
//! revision changed (for the live channel) and ends with the plugin.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use super::assets::{AssetConfig, AssetService};
use super::http::{Request, Response};
use super::revisions::Revisions;
use super::{Backend, api};

/// Timings (the values of the contract; tests shorten them).
#[derive(Debug, Clone, Copy)]
pub struct Tuning {
    /// How long a request waits for the server thread. Soul2Web gives a plugin 10 seconds.
    pub job_timeout: Duration,
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning {
            job_timeout: Duration::from_secs(8),
        }
    }
}

/// What the routes share.
pub struct Shared {
    /// The plugin.
    pub backend: Arc<dyn Backend>,
    /// The revisions.
    pub revisions: Revisions,
    /// The Minecraft assets of the preview.
    pub assets: Arc<AssetService>,
    /// Timings.
    pub tuning: Tuning,
    /// Set when the plugin ends: nothing is answered any more.
    pub closed: AtomicBool,
}

/// The web editor behind Soul2Web.
pub struct Editor {
    shared: Arc<Shared>,
    /// The revision the live channel was told last (`u64::MAX`: nothing yet).
    announced: AtomicU64,
    /// Serializes [`Editor::changed`] so two ticks cannot tell the same revision twice.
    announce: Mutex<()>,
}

impl std::fmt::Debug for Editor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Editor")
    }
}

impl Editor {
    /// An editor over a backend, with the real asset service.
    #[must_use]
    pub fn new(backend: Arc<dyn Backend>) -> Editor {
        let b = Arc::clone(&backend);
        let assets = Arc::new(AssetService::real(Box::new(move |m| b.warn(m))));
        Editor::with(backend, Tuning::default(), assets)
    }

    /// An editor with timings and an asset service of your own (tests: a fake fetcher).
    #[must_use]
    pub fn with(backend: Arc<dyn Backend>, tuning: Tuning, assets: Arc<AssetService>) -> Editor {
        Editor {
            shared: Arc::new(Shared {
                backend,
                revisions: Revisions::default(),
                assets,
                tuning,
                closed: AtomicBool::new(false),
            }),
            announced: AtomicU64::new(u64::MAX),
            announce: Mutex::new(()),
        }
    }

    /// Answers one request below the plugin's page. Called from Soul2Web's threads.
    #[must_use]
    pub fn handle(&self, req: &Request) -> Response {
        if self.shared.closed.load(Ordering::SeqCst) {
            return Response::error(503, "closed", "the editor is shutting down");
        }
        let backend = &self.shared.backend;
        let core = backend.core();
        if !core.config.editor.enabled {
            return Response::error(503, "disabled", "the editor is switched off in config.yml");
        }
        self.shared.assets.configure(AssetConfig::from_editor(
            &core.config.editor,
            backend.data_dir().as_deref(),
            backend.minecraft_version(),
        ));
        api::handle(&self.shared, req)
    }

    /// The global revision when it differs from the one told last, else `None`. Call it about
    /// twice a second; a `Some` is to be sent on the live channel. It also notices changes
    /// that commands made.
    #[must_use]
    pub fn changed(&self) -> Option<u64> {
        let _one = self.announce.lock().unwrap_or_else(PoisonError::into_inner);
        let registry = self.shared.backend.registry();
        let revision = self.shared.revisions.sync(&*registry);
        (self.announced.swap(revision, Ordering::SeqCst) != revision).then_some(revision)
    }

    /// Makes the next [`Editor::changed`] answer again (Soul2Web forgot the kept event).
    pub fn forget(&self) {
        self.announced.store(u64::MAX, Ordering::SeqCst);
    }

    /// Ends a running download and answers nothing from now on (plugin disable).
    pub fn shutdown(&self) {
        self.shared.closed.store(true, Ordering::SeqCst);
        self.shared.assets.shutdown();
    }
}
