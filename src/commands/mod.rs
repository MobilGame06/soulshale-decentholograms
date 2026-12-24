//! Commands. [`spec`] holds the types and the general/hologram/lines/pages tables (WP6); the
//! displays, features and convert groups keep their own tables and handlers in their own files
//! (WP9, WP10). [`run`] is the pure dispatcher the SDK adapter calls with the text after the
//! root word; [`run_rich`] returns the same reply with clickable parts kept as data.
//!
//! Layout: [`args`] tokens and number parsing, [`cx`] the helper the handlers share (validation,
//! saving, refreshing), [`general`], [`hologram`], [`lines`] and [`pages`] the handlers,
//! [`complete`] tab completion, [`help`] the help pages.

pub mod args;
pub mod complete;
pub mod convert;
pub mod cx;
pub mod displays;
pub mod features;
pub mod general;
pub mod help;
pub mod hologram;
pub mod lines;
pub mod pages;
pub mod spec;

use crate::config::Config;
use crate::contracts::{EngineControl, HologramEdit, Persist, PlayerDirectory};
use crate::lang::Lang;
use crate::model::display::hub::DisplayHub;
use crate::model::{Location, PlayerId};
use crate::perms;
use args::Args;
use cx::Cx;
use spec::{CommandSpec, Group};

/// Who runs a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sender {
    /// The console (or a command block): every permission, no position.
    Console,
    /// A player.
    Player(PlayerId),
}

/// Why a teleport did not happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeleportError {
    /// The target world is not loaded.
    NoWorld,
    /// The host refused or cannot teleport (text for the log).
    Failed(String),
}

/// Queries and actions of the host that commands need and that no contract covers. The SDK
/// adapter implements it; the defaults make the pure tests work without a host.
pub trait CommandHost {
    /// Whether a world (name or UUID text) is loaded.
    fn world_exists(&self, _world: &str) -> bool {
        true
    }

    /// Moves a player to a location in any world.
    ///
    /// # Errors
    /// [`TeleportError`].
    fn teleport(&self, _player: PlayerId, _to: &Location) -> Result<(), TeleportError> {
        Err(TeleportError::Failed("no host".to_owned()))
    }

    /// The content that stands for the item in the player's main hand (`DIAMOND_SWORD`), `None`
    /// for an empty hand or when it cannot be read.
    fn hand_content(&self, _player: PlayerId) -> Option<String> {
        None
    }

    /// Item names for tab completion after `#ICON:`, `#HEAD:` and `#SMALLHEAD:`.
    fn item_names(&self) -> Vec<String> {
        Vec::new()
    }

    /// Entity names for tab completion after `#ENTITY:`.
    fn entity_names(&self) -> Vec<String> {
        Vec::new()
    }
}

/// A host that knows nothing (tests, and the default when no adapter is installed).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoHost;

impl CommandHost for NoHost {}

/// What a command run needs to know about its environment.
pub struct Env<'a> {
    /// Phrase table.
    pub lang: &'a Lang,
    /// Configuration.
    pub config: &'a Config,
    /// Plugin display name.
    pub plugin_name: &'a str,
    /// Plugin version.
    pub version: &'a str,
    /// Whether the sender has one permission node (console: always true).
    pub has_node: &'a dyn Fn(&str) -> bool,
    /// The sender.
    pub sender: Sender,
    /// The hologram registry.
    pub registry: &'a dyn HologramEdit,
    /// File persistence.
    pub persist: &'a dyn Persist,
    /// The engine.
    pub engine: &'a dyn EngineControl,
    /// Online players.
    pub players: &'a dyn PlayerDirectory,
    /// Host queries (worlds, teleport, held item).
    pub host: &'a dyn CommandHost,
    /// The display holograms (`/dh displays`).
    pub displays: &'a DisplayHub,
    /// The web editor (`/dh editor`).
    pub editor: &'a dyn crate::editor::EditorControl,
}

impl Env<'_> {
    /// Whether the sender is a player.
    #[must_use]
    pub fn is_player(&self) -> bool {
        matches!(self.sender, Sender::Player(_))
    }

    /// The sender's player id.
    #[must_use]
    pub fn player_id(&self) -> Option<PlayerId> {
        match self.sender {
            Sender::Player(id) => Some(id),
            Sender::Console => None,
        }
    }

    /// Whether the sender has `dh.admin`.
    #[must_use]
    pub fn is_admin(&self) -> bool {
        (self.has_node)(perms::ADMIN)
    }

    /// The rule of the original: `dh.admin`, or the node of the command (or a node that grants
    /// it: group node, `dh.command`, the `hologram` spelling).
    #[must_use]
    pub fn allowed(&self, spec: &CommandSpec) -> bool {
        self.is_admin() || perms::has(self.has_node, &spec.full_node())
    }

    /// Whether the sender may enter a command group at all (`dh.command.<group>`).
    #[must_use]
    pub fn group_allowed(&self, group: Group) -> bool {
        self.is_admin() || perms::has(self.has_node, group.node_prefix())
    }
}

/// One line of a reply.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// Plain text in `&` colour syntax (empty text is an empty line).
    Text(String),
    /// Text that shows `hover` and puts `command` into the chat field when clicked.
    Suggest {
        /// The text.
        text: String,
        /// The hover text.
        hover: String,
        /// The command to suggest.
        command: String,
    },
    /// The page switcher below a list.
    Pager(Pager),
    /// Text that opens `url` in the browser when clicked (the editor link).
    OpenUrl {
        /// The text.
        text: String,
        /// The hover text.
        hover: String,
        /// The address to open.
        url: String,
    },
}

/// The page switcher: `<left> <middle> <right>` where the arrows click when there is a page.
#[derive(Debug, Clone, PartialEq)]
pub struct Pager {
    /// Command the left arrow runs (`None` on the first page).
    pub previous: Option<String>,
    /// Command the right arrow runs (`None` on the last page).
    pub next: Option<String>,
    /// Left part (` &b«««`).
    pub left: String,
    /// Middle part (` &8| &3Page #2 &8| `).
    pub middle: String,
    /// Right part (`&b»»»`).
    pub right: String,
    /// Hover text of the left arrow.
    pub previous_hover: String,
    /// Hover text of the right arrow.
    pub next_hover: String,
}

impl Reply {
    /// The reply as one line of `&` text (what the console shows).
    #[must_use]
    pub fn plain(&self) -> String {
        match self {
            Reply::Text(t) => t.clone(),
            Reply::Suggest { text, .. } | Reply::OpenUrl { text, .. } => text.clone(),
            Reply::Pager(p) => format!("{}{}{}", p.left, p.middle, p.right),
        }
    }
}

/// Every sub command of every group.
pub fn specs() -> impl Iterator<Item = &'static CommandSpec> {
    spec::SPECS
        .iter()
        .chain(convert::SPECS)
        .chain(features::SPECS)
        .chain(displays::SPECS)
        .chain(features::PROFILER_SPECS)
}

/// Finds a sub command of a group by name or alias.
#[must_use]
pub fn find(group: Group, word: &str) -> Option<&'static CommandSpec> {
    specs().find(|s| s.group == group && s.matches(word))
}

/// Finds what `/dh <word>` means: a general command, or a shortcut for a hologram command.
#[must_use]
pub fn find_general(word: &str) -> Option<&'static CommandSpec> {
    find(Group::General, word)
        .or_else(|| find(Group::Hologram, word).filter(|s| spec::SHORTCUTS.contains(&s.name)))
}

/// Runs the text after the root word (`""`, `"version"`, `"features list"`) and returns the
/// lines to send, in `&` colour syntax.
#[must_use]
pub fn run(env: &Env<'_>, args: &str) -> Vec<String> {
    run_rich(env, args).iter().map(Reply::plain).collect()
}

/// [`run`] with clickable parts kept as data.
#[must_use]
pub fn run_rich(env: &Env<'_>, text: &str) -> Vec<Reply> {
    let args = Args::parse(text);
    let say = |key: &str, a: &[&str]| Reply::Text(env.lang.format(key, a));
    let Some(first) = args.get(0) else {
        return vec![Reply::Text(version_line(env))];
    };
    let group = Group::of_word(first).filter(|g| *g != Group::General);
    let (skip, spec) = match group {
        Some(g) => {
            let Some(word) = args.get(1) else {
                return vec![say("command.use_help", &[])];
            };
            match find(g, word) {
                Some(spec) => (2, spec),
                None if !env.group_allowed(g) => return vec![say("no_perm", &[])],
                None => {
                    return vec![
                        say("command.unknown_sub_command", &[]),
                        say("command.use_help", &[]),
                    ];
                }
            }
        }
        None => match find_general(first) {
            Some(spec) => (1, spec),
            None if env.is_admin() => {
                return vec![
                    say("command.unknown_sub_command", &[]),
                    say("command.use_help", &[]),
                ];
            }
            None => return vec![Reply::Text(version_line(env))],
        },
    };
    if !env.allowed(spec) {
        return vec![say("no_perm", &[])];
    }
    if spec.player_only && !env.is_player() {
        return vec![say("only_player", &[])];
    }
    let tail = Args::from_words(args.from(skip));
    if tail.len() < spec.required_args() {
        return vec![say("command.usage", &[&spec.usage()])];
    }
    dispatch(env, spec, &tail)
}

fn dispatch(env: &Env<'_>, spec: &'static CommandSpec, tail: &Args<'_>) -> Vec<Reply> {
    let text_only = |lines: Vec<String>| lines.into_iter().map(Reply::Text).collect();
    match spec.group {
        Group::Features => return text_only(features::run(env, spec, tail.from(0))),
        Group::Displays => return text_only(displays::run(env, spec, tail.from(0))),
        Group::Profiler => return text_only(features::run_profiler(env, spec, tail.from(0))),
        Group::General if spec.name == "convert" => {
            return text_only(convert::run(env, spec, tail.from(0)));
        }
        _ => {}
    }
    let mut cx = Cx::new(env);
    let _ = match spec.group {
        Group::General => general::run(&mut cx, spec, tail),
        Group::Hologram => hologram::run(&mut cx, spec, tail),
        Group::Lines => lines::run(&mut cx, spec, tail),
        Group::Pages => pages::run(&mut cx, spec, tail),
        Group::Features | Group::Displays | Group::Profiler => Ok(()),
    };
    cx.out
}

fn version_line(env: &Env<'_>) -> String {
    env.lang
        .format("command.version", &[env.plugin_name, env.version])
}

#[cfg(test)]
mod edge_d_commands;
#[cfg(test)]
mod edge_d_lang;
#[cfg(test)]
mod tests;
