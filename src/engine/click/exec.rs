//! Executing the actions of a click over a small host trait, so the whole behaviour of every
//! action type is testable without a server. The SDK adapter implements [`ActionHost`].

use crate::bungee;
use crate::contracts::{EngineControl, HologramView};
use crate::engine::click::{ActionExecutor, ActionOutcome};
use crate::model::{Action, PlayerId, TeleportTarget};
use crate::sound::SoundTable;
use crate::text::format::{ColorPass, PlaceholderResolver};

/// What an action does to the game. Every method is called from a scheduled task, never from a
/// packet listener or an event handler (docs/ARCHITECTURE.md section 4).
pub trait ActionHost {
    /// The viewer's name (`{player}`).
    fn player_name(&self, viewer: PlayerId) -> Option<String>;
    /// Sends a message (`&` colour codes) to the viewer.
    ///
    /// # Errors
    /// A description of why it was not sent.
    fn send_message(&self, viewer: PlayerId, legacy: &str) -> Result<(), String>;
    /// Runs a command line (no leading `/`) as the viewer.
    ///
    /// # Errors
    /// A description of why it did not run.
    fn player_command(&self, viewer: PlayerId, line: &str) -> Result<(), String>;
    /// Says a chat line as the viewer.
    ///
    /// # Errors
    /// A description of why it was not said.
    fn player_chat(&self, viewer: PlayerId, text: &str) -> Result<(), String>;
    /// Runs a command line (no leading `/`) from the console.
    ///
    /// # Errors
    /// A description of why it did not run.
    fn console_command(&self, line: &str) -> Result<(), String>;
    /// Sends a plugin message to the viewer.
    ///
    /// # Errors
    /// A description of why it was not sent.
    fn plugin_message(&self, viewer: PlayerId, channel: &str, data: &[u8]) -> Result<(), String>;
    /// Teleports the viewer.
    ///
    /// # Errors
    /// A description of why it did not happen (unknown world and the like).
    fn teleport(&self, viewer: PlayerId, target: &TeleportTarget) -> Result<(), String>;
    /// Plays a sound (vanilla id, `minecraft:entity.creeper.primed`) to the viewer at their
    /// position.
    ///
    /// # Errors
    /// A description of why it did not play.
    fn play_sound(
        &self,
        viewer: PlayerId,
        sound: &str,
        volume: f32,
        pitch: f32,
    ) -> Result<(), String>;
    /// Whether the viewer has the permission node.
    fn has_permission(&self, viewer: PlayerId, node: &str) -> bool;
}

/// A `COMMAND:` action text: a command (starts with `/`) or a chat line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandKind {
    /// A command without the leading `/`.
    Command(String),
    /// A chat line.
    Chat(String),
    /// Nothing to run.
    Empty,
}

/// Splits a `COMMAND:` text. Leading whitespace is ignored; `/spawn` is the command `spawn`,
/// `hello` is a chat line, `/` alone and blank text are empty.
#[must_use]
pub fn split_command(text: &str) -> CommandKind {
    let t = text.trim();
    if t.is_empty() {
        return CommandKind::Empty;
    }
    match t.strip_prefix('/') {
        Some(rest) if rest.trim().is_empty() => CommandKind::Empty,
        Some(rest) => CommandKind::Command(rest.trim_start().to_owned()),
        None => CommandKind::Chat(text.trim_start().to_owned()),
    }
}

/// The text of a `CONSOLE:` action as a command line: a leading `/` is dropped.
#[must_use]
pub fn console_line(text: &str) -> Option<String> {
    let t = text.trim().trim_start_matches('/').trim_start();
    (!t.is_empty()).then(|| t.to_owned())
}

/// Replaces `{player}` by the name.
#[must_use]
pub fn substitute_player(text: &str, name: &str) -> String {
    text.replace("{player}", name)
}

/// The loudest volume a sound action plays (the client only uses it to extend the audible
/// distance; a huge file value must not reach the packet).
pub const MAX_VOLUME: f32 = 100.0;

/// The largest coordinate a teleport action accepts (a bit beyond the world border limit).
pub const MAX_TELEPORT_XZ: f64 = 30_000_000.0;
/// The largest height a teleport action accepts.
pub const MAX_TELEPORT_Y: f64 = 100_000.0;

/// Whether a teleport target is a position the game can hold.
#[must_use]
pub fn teleport_in_bounds(t: &TeleportTarget) -> bool {
    t.x.abs() <= MAX_TELEPORT_XZ && t.z.abs() <= MAX_TELEPORT_XZ && t.y.abs() <= MAX_TELEPORT_Y
}

/// Clamps a sound volume: finite and not negative.
#[must_use]
pub fn clamp_volume(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, MAX_VOLUME)
    } else {
        1.0
    }
}

/// Clamps a sound pitch to the range the client plays (0.5 to 2).
#[must_use]
pub fn clamp_pitch(p: f32) -> f32 {
    if p.is_finite() {
        p.clamp(0.5, 2.0)
    } else {
        1.0
    }
}

/// Runs actions for a click. Create one per click.
pub struct ActionRunner<'a> {
    /// What the actions do to the game.
    pub host: &'a dyn ActionHost,
    /// Host placeholders (`%player_name%`).
    pub resolver: &'a dyn PlaceholderResolver,
    /// The colour pass for `MESSAGE`.
    pub colors: &'a dyn ColorPass,
    /// Bukkit sound names.
    pub sounds: &'a SoundTable,
    /// Page switching.
    pub engine: &'a dyn EngineControl,
    /// Hologram lookup (page counts).
    pub registry: &'a dyn HologramView,
}

impl ActionRunner<'_> {
    /// `{player}` first, then host placeholders (the order of the original).
    fn expand(&self, viewer: PlayerId, text: &str) -> String {
        let named = match self.host.player_name(viewer) {
            Some(n) => substitute_player(text, &n),
            None => text.to_owned(),
        };
        self.resolver.resolve(Some(viewer), &named)
    }

    fn page_step(
        &self,
        viewer: PlayerId,
        clicked: &str,
        target: Option<&String>,
        forward: bool,
    ) -> ActionOutcome {
        let name = target.map_or(clicked, String::as_str);
        let Some(h) = self.registry.get(name) else {
            return ActionOutcome::Continue;
        };
        let current = self.engine.page_of(viewer, name);
        let next = if forward {
            current.checked_add(1)
        } else {
            current.checked_sub(1)
        };
        match next {
            Some(n) if n < h.pages.len() => self.go(viewer, name, n),
            _ => ActionOutcome::Continue,
        }
    }

    fn go(&self, viewer: PlayerId, name: &str, page0: usize) -> ActionOutcome {
        match self.engine.show_page(viewer, name, page0) {
            Ok(()) => ActionOutcome::Continue,
            Err(e) => {
                ActionOutcome::Failed(format!("cannot show page {} of {name}: {e:?}", page0 + 1))
            }
        }
    }
}

fn failed(kind: &str, e: String) -> ActionOutcome {
    ActionOutcome::Failed(format!("{kind} action failed: {e}"))
}

fn done(kind: &str, r: Result<(), String>) -> ActionOutcome {
    match r {
        Ok(()) => ActionOutcome::Continue,
        Err(e) => failed(kind, e),
    }
}

impl ActionExecutor for ActionRunner<'_> {
    fn execute(&self, viewer: PlayerId, hologram: &str, action: &Action) -> ActionOutcome {
        match action {
            Action::None => ActionOutcome::Continue,
            Action::Message(text) => {
                let legacy = self.colors.process(&self.expand(viewer, text));
                done("MESSAGE", self.host.send_message(viewer, &legacy))
            }
            Action::Command(text) => match split_command(&self.expand(viewer, text)) {
                CommandKind::Command(line) => {
                    done("COMMAND", self.host.player_command(viewer, &line))
                }
                CommandKind::Chat(line) => done("COMMAND", self.host.player_chat(viewer, &line)),
                CommandKind::Empty => failed("COMMAND", "the command is empty".into()),
            },
            Action::Console(text) => match console_line(&self.expand(viewer, text)) {
                Some(line) => done("CONSOLE", self.host.console_command(&line)),
                None => failed("CONSOLE", "the command is empty".into()),
            },
            Action::Connect(server) => match bungee::connect_payload(server) {
                Some(payload) => done(
                    "CONNECT",
                    self.host.plugin_message(viewer, bungee::CHANNEL, &payload),
                ),
                None => failed("CONNECT", format!("invalid server name `{server}`")),
            },
            Action::Teleport(target) if !teleport_in_bounds(target) => ActionOutcome::Stop,
            Action::Teleport(target) => match self.host.teleport(viewer, target) {
                Ok(()) => ActionOutcome::Continue,
                // A teleport that cannot happen stops the chain, as in the original.
                Err(_) => ActionOutcome::Stop,
            },
            Action::Sound {
                name,
                volume,
                pitch,
            } => match self.sounds.resolve(name) {
                Some(id) => done(
                    "SOUND",
                    self.host
                        .play_sound(viewer, &id, clamp_volume(*volume), clamp_pitch(*pitch)),
                ),
                None => failed("SOUND", format!("unknown sound `{name}`")),
            },
            Action::Permission(node) => {
                let node = node.trim();
                if !node.is_empty() && self.host.has_permission(viewer, node) {
                    ActionOutcome::Continue
                } else {
                    ActionOutcome::Stop
                }
            }
            Action::NextPage(h) => self.page_step(viewer, hologram, h.as_ref(), true),
            Action::PrevPage(h) => self.page_step(viewer, hologram, h.as_ref(), false),
            Action::Page { hologram: h, page } => {
                let name = h.as_deref().unwrap_or(hologram);
                match self.registry.get(name) {
                    Some(holo) if (1..=holo.pages.len()).contains(page) => {
                        self.go(viewer, name, page - 1)
                    }
                    _ => ActionOutcome::Continue,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Defaults;
    use crate::contracts::{EditError, EngineError, HologramEdit, MemoryRegistry};
    use crate::engine::click::run_chain;
    use crate::model::{Hologram, Location};
    use crate::text::format::HexColors;
    use std::cell::RefCell;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MockHost {
        log: RefCell<Vec<String>>,
        perms: Vec<&'static str>,
        fail_teleport: bool,
        fail_send: bool,
    }

    impl ActionHost for MockHost {
        fn player_name(&self, _: PlayerId) -> Option<String> {
            Some("Steve".into())
        }
        fn send_message(&self, _: PlayerId, t: &str) -> Result<(), String> {
            if self.fail_send {
                return Err("offline".into());
            }
            self.log.borrow_mut().push(format!("msg:{t}"));
            Ok(())
        }
        fn player_command(&self, _: PlayerId, l: &str) -> Result<(), String> {
            self.log.borrow_mut().push(format!("cmd:{l}"));
            Ok(())
        }
        fn player_chat(&self, _: PlayerId, l: &str) -> Result<(), String> {
            self.log.borrow_mut().push(format!("chat:{l}"));
            Ok(())
        }
        fn console_command(&self, l: &str) -> Result<(), String> {
            self.log.borrow_mut().push(format!("console:{l}"));
            Ok(())
        }
        fn plugin_message(&self, _: PlayerId, c: &str, d: &[u8]) -> Result<(), String> {
            self.log.borrow_mut().push(format!("pm:{c}:{}", d.len()));
            Ok(())
        }
        fn teleport(&self, _: PlayerId, t: &TeleportTarget) -> Result<(), String> {
            if self.fail_teleport {
                return Err("no such world".into());
            }
            self.log.borrow_mut().push(format!("tp:{}", t.x));
            Ok(())
        }
        fn play_sound(&self, _: PlayerId, s: &str, v: f32, p: f32) -> Result<(), String> {
            self.log.borrow_mut().push(format!("snd:{s}:{v}:{p}"));
            Ok(())
        }
        fn has_permission(&self, _: PlayerId, n: &str) -> bool {
            self.perms.contains(&n)
        }
    }

    #[derive(Default)]
    struct MockEngine {
        pages: Mutex<Vec<(String, usize)>>,
        current: usize,
        fail: bool,
    }

    impl EngineControl for MockEngine {
        fn show_page(&self, _: PlayerId, h: &str, p: usize) -> Result<(), EngineError> {
            if self.fail {
                return Err(EngineError::ViewerGone);
            }
            self.pages.lock().unwrap().push((h.to_owned(), p));
            Ok(())
        }
        fn page_of(&self, _: PlayerId, _: &str) -> usize {
            self.current
        }
        fn refresh(&self, _: &str) {}
        fn hide_everywhere(&self, _: &str) {}
        fn reload(&self) -> Result<(), EngineError> {
            Ok(())
        }
    }

    struct Upper;
    impl PlaceholderResolver for Upper {
        fn resolve(&self, _: Option<PlayerId>, t: &str) -> String {
            t.replace("%x%", "X")
        }
    }

    fn registry(pages: usize) -> MemoryRegistry {
        let r = MemoryRegistry::default();
        let mut h = Hologram::new("h", Location::new("w", 0.0, 0.0, 0.0), &Defaults::default());
        for _ in 1..pages {
            h.pages.push(h.pages[0].clone());
        }
        let _: Result<_, EditError> = r.insert(h);
        r
    }

    fn sounds() -> SoundTable {
        let mut t = SoundTable::default();
        t.insert_vanilla("entity.creeper.primed");
        t
    }

    fn run(
        host: &MockHost,
        engine: &MockEngine,
        pages: usize,
        actions: &[&str],
    ) -> (usize, Vec<String>) {
        let reg = registry(pages);
        let snd = sounds();
        let runner = ActionRunner {
            host,
            resolver: &Upper,
            colors: &HexColors,
            sounds: &snd,
            engine,
            registry: &reg,
        };
        let parsed: Vec<Action> = actions.iter().map(|a| Action::parse(a).unwrap()).collect();
        run_chain(&parsed, PlayerId(1), "h", &runner)
    }

    #[test]
    fn command_split() {
        use CommandKind::*;
        assert_eq!(split_command("/spawn"), Command("spawn".into()));
        assert_eq!(
            split_command("  /  spawn now "),
            Command("spawn now".into())
        );
        assert_eq!(split_command("hello world"), Chat("hello world".into()));
        assert_eq!(split_command("  hi"), Chat("hi".into()));
        assert_eq!(split_command(""), Empty);
        assert_eq!(split_command("   "), Empty);
        assert_eq!(split_command("/"), Empty);
        assert_eq!(split_command("//a"), Command("/a".into()));
        assert_eq!(
            split_command("/\u{e9}\u{4e2d}"),
            Command("\u{e9}\u{4e2d}".into())
        );
    }

    #[test]
    fn console_lines() {
        assert_eq!(console_line("say hi").as_deref(), Some("say hi"));
        assert_eq!(console_line("/say hi").as_deref(), Some("say hi"));
        assert_eq!(console_line("//x").as_deref(), Some("x"));
        assert_eq!(console_line(" / "), None);
        assert_eq!(console_line(""), None);
    }

    #[test]
    fn clamps() {
        assert_eq!(clamp_volume(-1.0), 0.0);
        assert_eq!(clamp_volume(f32::NAN), 1.0);
        assert_eq!(clamp_volume(f32::INFINITY), 1.0);
        assert_eq!(clamp_volume(3.0), 3.0);
        assert_eq!(clamp_pitch(0.0), 0.5);
        assert_eq!(clamp_pitch(9.0), 2.0);
        assert_eq!(clamp_pitch(f32::NAN), 1.0);
        assert_eq!(clamp_pitch(1.5), 1.5);
    }

    #[test]
    fn message_command_console_use_player_and_placeholders() {
        let host = MockHost::default();
        let (ran, failures) = run(
            &host,
            &MockEngine::default(),
            1,
            &[
                "MESSAGE:Hi {player} %x% <#ff0000>red",
                "COMMAND:/warp {player} %x%",
                "COMMAND:hello {player}",
                "CONSOLE:/give {player} stone",
                "NONE",
            ],
        );
        assert_eq!((ran, failures.len()), (5, 0));
        assert_eq!(
            *host.log.borrow(),
            vec![
                "msg:Hi Steve X &#ff0000red",
                "cmd:warp Steve X",
                "chat:hello Steve",
                "console:give Steve stone"
            ]
        );
    }

    #[test]
    fn empty_commands_fail_but_do_not_stop() {
        let host = MockHost::default();
        let (ran, failures) = run(
            &host,
            &MockEngine::default(),
            1,
            &["COMMAND:", "CONSOLE: / ", "MESSAGE:x"],
        );
        assert_eq!(ran, 3);
        assert_eq!(failures.len(), 2);
        assert_eq!(host.log.borrow().len(), 1);
    }

    #[test]
    fn host_errors_are_failures() {
        let host = MockHost {
            fail_send: true,
            ..Default::default()
        };
        let (ran, failures) = run(&host, &MockEngine::default(), 1, &["MESSAGE:a", "NONE"]);
        assert_eq!(ran, 2);
        assert_eq!(failures.len(), 1);
        assert!(failures[0].contains("offline"));
    }

    #[test]
    fn connect_sends_the_bungee_payload() {
        let host = MockHost::default();
        run(&host, &MockEngine::default(), 1, &["CONNECT:lobby"]);
        // 2 + 7 ("Connect") + 2 + 5 ("lobby")
        assert_eq!(*host.log.borrow(), vec!["pm:bungeecord:main:16"]);
    }

    #[test]
    fn teleport_failure_stops_the_chain() {
        let host = MockHost {
            fail_teleport: true,
            ..Default::default()
        };
        let (ran, failures) = run(
            &host,
            &MockEngine::default(),
            1,
            &["TELEPORT:1:2:3", "MESSAGE:never"],
        );
        assert_eq!(ran, 1);
        assert!(failures.is_empty());
        assert!(host.log.borrow().is_empty());

        let ok = MockHost::default();
        let (ran, _) = run(
            &ok,
            &MockEngine::default(),
            1,
            &["TELEPORT:1:2:3", "MESSAGE:yes"],
        );
        assert_eq!(ran, 2);
        assert_eq!(ok.log.borrow()[0], "tp:1");
    }

    #[test]
    fn permission_stops_without_the_node() {
        let host = MockHost {
            perms: vec!["a.b"],
            ..Default::default()
        };
        let (ran, _) = run(
            &host,
            &MockEngine::default(),
            1,
            &["PERMISSION:a.b", "MESSAGE:one"],
        );
        assert_eq!(ran, 2);
        let (ran, _) = run(
            &host,
            &MockEngine::default(),
            1,
            &["PERMISSION:x.y", "MESSAGE:two"],
        );
        assert_eq!(ran, 1);
        let (ran, _) = run(
            &host,
            &MockEngine::default(),
            1,
            &["PERMISSION:", "MESSAGE:three"],
        );
        assert_eq!(ran, 1);
        let (ran, _) = run(
            &host,
            &MockEngine::default(),
            1,
            &["PERMISSION:  ", "MESSAGE:three"],
        );
        assert_eq!(ran, 1);
        assert_eq!(host.log.borrow().len(), 1);
    }

    #[test]
    fn sounds_resolve_clamp_and_report_unknown_names() {
        let host = MockHost::default();
        let (ran, failures) = run(
            &host,
            &MockEngine::default(),
            1,
            &[
                "SOUND:ENTITY_CREEPER_PRIMED",
                "SOUND:entity.creeper.primed:5:9",
                "SOUND:NOT_A_SOUND",
                "SOUND:custom.song:0.5:0.1",
            ],
        );
        assert_eq!(ran, 4);
        assert_eq!(failures.len(), 1);
        assert_eq!(
            *host.log.borrow(),
            vec![
                "snd:minecraft:entity.creeper.primed:1:1",
                "snd:minecraft:entity.creeper.primed:5:2",
                "snd:minecraft:custom.song:0.5:0.5",
            ]
        );
    }

    #[test]
    fn page_actions() {
        let host = MockHost::default();
        let engine = MockEngine {
            current: 1,
            ..Default::default()
        };
        run(
            &host,
            &engine,
            3,
            &[
                "NEXT_PAGE",
                "PREV_PAGE",
                "PAGE:3",
                "PAGE:h:1",
                "NEXT_PAGE:h",
            ],
        );
        assert_eq!(
            *engine.pages.lock().unwrap(),
            vec![
                ("h".to_owned(), 2),
                ("h".to_owned(), 0),
                ("h".to_owned(), 2),
                ("h".to_owned(), 0),
                ("h".to_owned(), 2)
            ]
        );
    }

    #[test]
    fn page_actions_are_ignored_at_the_ends_and_out_of_range() {
        let host = MockHost::default();
        let last = MockEngine {
            current: 2,
            ..Default::default()
        };
        run(
            &host,
            &last,
            3,
            &["NEXT_PAGE", "PAGE:4", "PAGE:other:1", "NEXT_PAGE:ghost"],
        );
        assert!(last.pages.lock().unwrap().is_empty());
        let first = MockEngine::default();
        run(&host, &first, 3, &["PREV_PAGE"]);
        assert!(first.pages.lock().unwrap().is_empty());
        let single = MockEngine::default();
        run(&host, &single, 1, &["NEXT_PAGE", "PREV_PAGE"]);
        assert!(single.pages.lock().unwrap().is_empty());
    }

    #[test]
    fn engine_errors_are_failures_not_stops() {
        let host = MockHost::default();
        let engine = MockEngine {
            fail: true,
            ..Default::default()
        };
        let (ran, failures) = run(&host, &engine, 2, &["NEXT_PAGE", "MESSAGE:after"]);
        assert_eq!(ran, 2);
        assert_eq!(failures.len(), 1);
    }

    #[test]
    fn unicode_and_long_text_pass_through() {
        let host = MockHost::default();
        let long = "x".repeat(100_000);
        run(
            &host,
            &MockEngine::default(),
            1,
            &[
                "MESSAGE:\u{4f60}\u{597d} {player}",
                &format!("MESSAGE:{long}"),
            ],
        );
        let log = host.log.borrow();
        assert_eq!(log[0], "msg:\u{4f60}\u{597d} Steve");
        assert_eq!(log[1].len(), 4 + long.len());
    }
}
