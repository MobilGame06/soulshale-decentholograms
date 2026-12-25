//! The web editor: `/dh editor` opens a browser page for the holograms, like the LuckPerms editor
//! does for permissions. The page, the login and the HTTP are Soul2Web's; the plugin offers its
//! routes (`docs/EDITOR-API.md`) and sends the revision changes on a live channel.
//!
//! Everything here is pure Rust over `std`, behind the [`Backend`] trait, so it is unit tested
//! against a fake host. The SDK is only touched in `host/web.rs`.
//!
//! * [`http`]: the request and the answer of a route, as plain data.
//! * [`revisions`]: global and per hologram revisions (also for changes made by commands).
//! * [`json`]: the hologram JSON and its validation.
//! * [`apply`]: one change of a batch, on the server thread, with the commands' rules.
//! * [`assets`]: the Minecraft client assets for the preview (download, cache, serving).
//! * [`api`]: routing and the endpoints.
//! * [`service`]: the [`Editor`] the adapter holds: routes, revision events, shutdown.

use std::sync::Arc;

use crate::contracts::{EngineControl, HologramEdit, Persist};
use crate::model::Location;
use crate::plugin::Core;

pub mod api;
pub mod apply;
pub mod assets;
pub mod http;
pub mod json;
pub mod revisions;
pub mod service;

#[cfg(test)]
mod testing;

pub use service::Editor;

/// A unit of work for the server thread.
pub type Job = Box<dyn FnOnce() + Send + 'static>;

/// Why a teleport did not happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeleportFailure {
    /// The owner is not online.
    Offline,
    /// The world is not loaded.
    NoWorld,
    /// The host refused (text for the answer).
    Failed(String),
}

/// Everything the editor needs from the plugin and the server.
pub trait Backend: Send + Sync {
    /// The hologram registry.
    fn registry(&self) -> Arc<dyn HologramEdit>;
    /// File persistence.
    fn persist(&self) -> Arc<dyn Persist>;
    /// The engine (refresh and hide).
    fn engine(&self) -> Arc<dyn EngineControl>;
    /// The configuration and phrases.
    fn core(&self) -> Arc<Core>;
    /// Names of the custom animations.
    fn custom_animations(&self) -> Vec<String>;
    /// Entity names for `#ENTITY:` lines.
    fn entity_types(&self) -> Vec<String>;
    /// Runs a job on the server thread, soon. Must not run it on the calling thread.
    ///
    /// # Errors
    /// A message when the job could not be queued.
    fn run_on_server(&self, job: Job) -> Result<(), String>;
    /// Whether a world is loaded (server thread).
    fn world_exists(&self, world: &str) -> bool;
    /// The loaded worlds (server thread).
    fn world_names(&self) -> Vec<String>;
    /// Whether a player has a permission node: `None` when the player is not online.
    fn has_permission(&self, player: &str, node: &str) -> Option<bool>;
    /// Moves a player (server thread).
    ///
    /// # Errors
    /// [`TeleportFailure`].
    fn teleport(&self, player: &str, to: &Location) -> Result<(), TeleportFailure>;
    /// The Minecraft version.
    fn minecraft_version(&self) -> String;
    /// The plugin's data folder (relative cache paths are inside it), when known.
    fn data_dir(&self) -> Option<std::path::PathBuf> {
        None
    }
    /// The server name shown in the editor.
    fn server_name(&self) -> String;
    /// Logs a warning.
    fn warn(&self, message: &str);
}

/// Who is logged in to the editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    /// The console.
    Console,
    /// A player, by name.
    Player(String),
}

impl Owner {
    /// The name shown in the editor (`console` for the console).
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Owner::Console => "console",
            Owner::Player(n) => n,
        }
    }
}

/// The editor page and its files, embedded in the plugin.
pub mod pages {
    /// `editor/index.html`.
    pub const INDEX_HTML: &str = include_str!("../../editor/index.html");
    /// `editor/app.css`.
    pub const APP_CSS: &str = include_str!("../../editor/app.css");
    /// `editor/app.js`.
    pub const APP_JS: &str = include_str!("../../editor/app.js");
    /// `editor/mc-assets.js`.
    pub const MC_ASSETS_JS: &str = include_str!("../../editor/mc-assets.js");
    /// `editor/mc3d.js`.
    pub const MC3D_JS: &str = include_str!("../../editor/mc3d.js");
    /// `editor/mobs.js`.
    pub const MOBS_JS: &str = include_str!("../../editor/mobs.js");
    /// `editor/mcfont.js`.
    pub const MCFONT_JS: &str = include_str!("../../editor/mcfont.js");
}
