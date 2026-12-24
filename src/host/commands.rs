//! Command tree registration (work package WP6). Builds one tree per root word from
//! `commands::spec` and answers through the pure dispatcher in [`crate::commands`].
//!
//! Tree shape (per root): the root literal runs the bare command; one literal per group word
//! (`hologram`, `holograms`, `holo`, `h`, ...) with one literal per sub command word below it, and
//! the sub commands of the general group directly below the root (plus the shortcuts such as
//! `create`). Below a sub command word the arguments follow as `Word` nodes, the last text
//! argument as a greedy string, each with a suggestion callback. A greedy `args` node next to
//! the literals catches everything the literals do not accept (unknown words, too few
//! arguments), so the plugin's own messages answer instead of the host's parse error.
//! Execution always re-reads `Invocation::line`, so the typed text reaches the dispatcher
//! unchanged. `requires` stays off the tree: the rule `dh.admin OR node` (with group
//! expansion) is applied in the handler and in the suggestion callbacks.

use crate::model::Location as ModelLocation;
use std::sync::Arc;

use soulshale_plugin::prelude::*;
use soulshale_plugin::{Concurrent, Invocation, Location, SuggestRequest, Vec3, World};

use super::{DecentHolograms, Registrar};
use crate::commands::spec::{ArgKind, CommandSpec, Group, ROOTS, SHORTCUTS};
use crate::commands::{
    self, CommandHost, Env, Pager, Reply, Sender as CmdSender, TeleportError, complete,
};
use crate::model::PlayerId;
use crate::plugin::{DISPLAY_NAME, VERSION};
use crate::runtime::Runtime;

type Cmd = Command<DecentHolograms, Concurrent>;

fn has_node(sender: soulshale_plugin::Sender, node: &str) -> bool {
    match sender {
        soulshale_plugin::Sender::Player(uuid) | soulshale_plugin::Sender::Entity(uuid) => {
            Player::new(uuid).has_permission(node).unwrap_or(false)
        }
        _ => true,
    }
}

fn cmd_sender(sender: soulshale_plugin::Sender) -> CmdSender {
    match sender {
        soulshale_plugin::Sender::Player(u) => CmdSender::Player(PlayerId::from_parts(u.hi, u.lo)),
        _ => CmdSender::Console,
    }
}

/// The host queries of the commands, over the SDK.
struct SdkHost<'c> {
    ctx: &'c Ctx<'c>,
}

impl CommandHost for SdkHost<'_> {
    fn world_exists(&self, world: &str) -> bool {
        World::find(world).is_ok()
    }

    fn teleport(&self, player: PlayerId, to: &ModelLocation) -> Result<(), TeleportError> {
        let world = World::find(&to.world).map_err(|_| TeleportError::NoWorld)?;
        let (hi, lo) = player.to_parts();
        let target = Location {
            world: world.0,
            pos: Vec3 {
                x: to.x,
                y: to.y,
                z: to.z,
            },
            yaw: to.yaw as f32,
            pitch: to.pitch as f32,
        };
        Player::new(Uuid { hi, lo })
            .move_to(&target)
            .map_err(|e| TeleportError::Failed(e.to_string()))
    }

    fn hand_content(&self, player: PlayerId) -> Option<String> {
        let (hi, lo) = player.to_parts();
        let uuid = Uuid { hi, lo };
        let stack = self.ctx.player(uuid).entity().slot("mainhand").ok()?;
        if stack.is_empty() {
            return None;
        }
        Some(super::items::held_item_content(self.ctx, uuid))
    }
}

/// Builds the environment for one call and runs `f` with it.
fn with_env<T>(
    plugin: &DecentHolograms,
    ctx: &Ctx<'_>,
    sender: soulshale_plugin::Sender,
    f: impl FnOnce(&Env<'_>) -> T,
) -> T {
    let has = |node: &str| has_node(sender, node);
    let rt = &plugin.runtime;
    let (engine, players, persist) = (rt.engine.get(), rt.players.get(), rt.persist.get());
    let core = rt.core.get();
    let editor = rt.editor.get();
    let host = SdkHost { ctx };
    let env = Env {
        lang: &core.lang,
        config: &core.config,
        plugin_name: DISPLAY_NAME,
        version: VERSION,
        has_node: &has,
        sender: cmd_sender(sender),
        registry: &*rt.registry,
        persist: &*persist,
        engine: &*engine,
        players: &*players,
        host: &host,
        displays: &rt.displays,
        editor: &*editor,
    };
    f(&env)
}

/// JSON string literal.
fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A component that wraps legacy text with an optional click and hover event.
fn clickable(text: &str, action: &str, command: &str, hover: &str) -> String {
    format!(
        "{{\"text\":\"\",\"extra\":[{}],\"click_event\":{{\"action\":{},\"command\":{}}},\"hover_event\":{{\"action\":\"show_text\",\"value\":{}}}}}",
        Text::legacy(text).as_str(),
        json_string(action),
        json_string(command),
        Text::legacy(hover).as_str(),
    )
}

fn send(inv: &Invocation<'_>, reply: &Reply) -> Result<()> {
    match reply {
        Reply::Text(t) => inv.reply(&Text::legacy(t)),
        Reply::Suggest {
            text,
            hover,
            command,
        } => inv.reply(&Text::json(clickable(
            text,
            "suggest_command",
            command,
            hover,
        ))),
        Reply::Pager(p) => inv.reply(&pager_text(p)),
        Reply::OpenUrl { text, hover, url } => inv.reply(&Text::json(format!(
            "{{\"text\":\"\",\"extra\":[{}],\"click_event\":{{\"action\":\"open_url\",\"url\":{}}},\"hover_event\":{{\"action\":\"show_text\",\"value\":{}}}}}",
            Text::legacy(text).as_str(),
            json_string(url),
            Text::legacy(hover).as_str(),
        ))),
    }
}

fn pager_text(p: &Pager) -> Text {
    let part = |text: &str, click: &Option<String>, hover: &str| -> String {
        match click {
            Some(cmd) => clickable(text, "run_command", cmd, hover),
            None => Text::legacy(text).as_str().to_owned(),
        }
    };
    Text::json(format!(
        "{{\"text\":\"\",\"extra\":[{},{},{}]}}",
        part(&p.left, &p.previous, &p.previous_hover),
        Text::legacy(&p.middle).as_str(),
        part(&p.right, &p.next, &p.next_hover),
    ))
}

/// The text after the root word of the typed line.
fn after_root(line: &str) -> String {
    let t = line.trim_start().trim_start_matches('/');
    match t.split_once(' ') {
        Some((_, rest)) => rest.to_owned(),
        None => String::new(),
    }
}

fn execute(plugin: &DecentHolograms, ctx: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let text = after_root(inv.line());
    let replies = with_env(plugin, ctx, inv.sender(), |env| {
        commands::run_rich(env, &text)
    });
    for r in &replies {
        send(inv, r)?;
    }
    Ok(1)
}

fn arg_type(kind: ArgKind) -> ArgType {
    match kind {
        ArgKind::Text | ArgKind::Content => ArgType::GreedyString,
        _ => ArgType::Word,
    }
}

/// Whether an argument can hold characters a `Word` node refuses (`:` in `minecraft:stone`,
/// `-l:world:1:2:3` and `my:node`, `~` in relative coordinates). The host parses a `Word` as
/// `[0-9A-Za-z_.+-]` only and answers anything else with `command.expected.separator`, so such an
/// argument and everything after it becomes one greedy node. The plugin splits the typed line
/// itself, so only the suggestions need to know where inside the greedy text the cursor is.
fn takes_any_text(a: &crate::commands::spec::ArgSpec) -> bool {
    matches!(a.kind, ArgKind::Coord(_))
        || (a.kind == ArgKind::Word
            && matches!(a.name, "x" | "item" | "block" | "permission"))
        // `clone <hologram> <name> [temp] [-l:world:x:y:z]`
        || a.name == "temp"
}

/// The chain of argument nodes of one sub command, starting with the argument at `index`.
fn arg_chain(spec: &'static CommandSpec, index: usize) -> Option<Cmd> {
    let a = spec.args.get(index)?;
    if takes_any_text(a) {
        return Some(
            Cmd::argument(a.name, ArgType::GreedyString)
                .suggests(move |p, ctx, req| Ok(suggest(p, ctx, req, spec, index)))
                .executes(execute),
        );
    }
    let mut node = Cmd::argument(a.name, arg_type(a.kind))
        .suggests(move |p, ctx, req| Ok(suggest(p, ctx, req, spec, index)));
    if index + 1 >= spec.required_args() {
        node = node.executes(execute);
    }
    if !matches!(arg_type(a.kind), ArgType::GreedyString)
        && let Some(next) = arg_chain(spec, index + 1)
    {
        node = node.then(next);
    }
    Some(node)
}

/// Splits the text typed into a greedy node that stands for several arguments: the words typed
/// before the last one are the earlier arguments, the last fragment is the one being completed.
fn split_greedy(partial: &str) -> (Vec<&str>, &str) {
    match partial.rsplit_once(' ') {
        Some((done, last)) => (done.split_whitespace().collect(), last),
        None => (Vec::new(), partial),
    }
}

fn suggest(
    plugin: &DecentHolograms,
    ctx: &Ctx<'_>,
    req: &SuggestRequest<'_>,
    spec: &'static CommandSpec,
    index: usize,
) -> Vec<String> {
    let mut prior: Vec<String> = spec
        .args
        .iter()
        .take(index)
        .map(|a| req.string(a.name).unwrap_or("").to_owned())
        .collect();
    let remaining = req.remaining().to_owned();
    let mut index = index;
    let mut partial = remaining.as_str();
    if spec.args.get(index).is_some_and(takes_any_text) {
        let (done, last) = split_greedy(&remaining);
        index += done.len();
        prior.extend(done.iter().map(|w| (*w).to_owned()));
        partial = last;
    }
    let prior_refs: Vec<&str> = prior.iter().map(String::as_str).collect();
    let partial = partial.to_owned();
    with_env(plugin, ctx, req.sender(), |env| {
        complete::arg(env, spec, index, &prior_refs, &partial)
    })
}

/// One literal per word of a sub command, each with the argument chain below it.
fn spec_nodes(spec: &'static CommandSpec) -> Vec<Cmd> {
    std::iter::once(spec.name)
        .chain(spec.aliases.iter().copied())
        .map(|word| {
            let mut node = Cmd::literal(word);
            if spec.required_args() == 0 {
                node = node.executes(execute);
            }
            if let Some(chain) = arg_chain(spec, 0) {
                node = node.then(chain);
            }
            node
        })
        .collect()
}

/// The tree of one root word.
fn tree(root: &str) -> Cmd {
    let mut tree = Cmd::literal(root).executes(execute);
    for spec in commands::specs().filter(|s| s.group == Group::General) {
        for n in spec_nodes(spec) {
            tree = tree.then(n);
        }
    }
    for name in SHORTCUTS {
        if let Some(spec) = commands::find(Group::Hologram, name) {
            for n in spec_nodes(spec) {
                tree = tree.then(n);
            }
        }
    }
    for group in Group::ALL.into_iter().filter(|g| *g != Group::General) {
        for word in group.words() {
            let mut g = Cmd::literal(word).executes(execute);
            for spec in commands::specs().filter(|s| s.group == group) {
                for n in spec_nodes(spec) {
                    g = g.then(n);
                }
            }
            tree = tree.then(g);
        }
    }
    tree.then(Cmd::argument("args", ArgType::GreedyString).executes(execute))
}

/// Registers `/dh` and its four aliases (one tree per root word).
///
/// # Errors
/// When the host refuses a command.
pub fn register(load: &mut Registrar<'_>, _rt: &Arc<Runtime>) -> Result<()> {
    for root in ROOTS {
        load.command(tree(root))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first argument of a sub command that the host would parse as a `Word`, and the
    /// character of its value that the host refuses.
    fn is_greedy_from(group: Group, name: &str, arg: &str) -> bool {
        let spec = commands::specs()
            .find(|s| s.group == group && s.name == name)
            .expect("spec");
        spec.args
            .iter()
            .find(|a| a.name == arg)
            .is_some_and(takes_any_text)
    }

    #[test]
    fn arguments_with_colons_and_tildes_are_greedy() {
        // Found live: `set-item d minecraft:stone`, `move h ~ ~1 ~`, `clone a b -l:w:1:2:3` and
        // `setpermission h a:b` were refused with `command.expected.separator`.
        assert!(is_greedy_from(Group::Displays, "set-item", "item"));
        assert!(is_greedy_from(Group::Displays, "set-block", "block"));
        assert!(is_greedy_from(Group::Displays, "move", "x"));
        assert!(is_greedy_from(Group::Hologram, "move", "x"));
        assert!(is_greedy_from(Group::Hologram, "clone", "temp"));
        assert!(is_greedy_from(
            Group::Hologram,
            "setpermission",
            "permission"
        ));
        assert!(!is_greedy_from(Group::Hologram, "clone", "name"));
    }

    #[test]
    fn greedy_text_is_split_into_done_words_and_the_fragment() {
        assert_eq!(split_greedy(""), (vec![], ""));
        assert_eq!(split_greedy("~"), (vec![], "~"));
        assert_eq!(split_greedy("~ 7"), (vec!["~"], "7"));
        assert_eq!(split_greedy("~ 7 "), (vec!["~", "7"], ""));
    }
}
