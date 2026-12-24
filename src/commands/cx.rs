//! What the command handlers share: the reply being built, lookups that answer with the right
//! message, number validation and the "save and refresh" step after every edit.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::args::{f2, paginate, parse_int, parse_number};
use super::{Env, Pager, Reply};
use crate::contracts::EditError;
use crate::model::{Hologram, Location, PlayerId, Vec3};

/// Height of the eyes above the feet of a standing player.
pub const EYE_HEIGHT: f64 = 1.62;
/// List entries per page.
pub const PER_PAGE: usize = 15;

/// Serialises "change the registry, then write the file" so that two senders editing the same
/// hologram at the same time cannot leave an older state in the file than in memory (commands
/// run concurrently). Never held while calling the engine.
static EDIT_LOCK: Mutex<()> = Mutex::new(());

/// Takes the edit lock (a poisoned lock is still usable: it guards no data).
pub fn edit_guard() -> MutexGuard<'static, ()> {
    EDIT_LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Names the file system of a Windows host treats as devices; a hologram of such a name could
/// not be saved there.
fn is_reserved_file_name(name: &str) -> bool {
    let up = name.to_ascii_uppercase();
    if matches!(up.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    ["COM", "LPT"].iter().any(|p| {
        up.strip_prefix(p)
            .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
    })
}

/// The longest name a new hologram gets (the file name must fit the file system).
pub const MAX_NAME_LEN: usize = 128;

/// Whether `name` may be given to a new hologram: valid characters, not a reserved file name.
#[must_use]
pub fn name_allowed(name: &str) -> bool {
    crate::model::is_valid_name(name) && name.len() <= MAX_NAME_LEN && !is_reserved_file_name(name)
}

/// [`Cx::name_taken`] on a registry: whether a hologram exists whose name equals `name`
/// ignoring case, other than `except`. The web editor uses the same rule.
#[must_use]
pub fn registry_name_taken(
    registry: &dyn crate::contracts::HologramView,
    name: &str,
    except: Option<&str>,
) -> bool {
    registry
        .names()
        .iter()
        .any(|n| n.eq_ignore_ascii_case(name) && Some(n.as_str()) != except)
}

/// A handler stopped after it had put its message into the reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stop;

/// Result of a handler step.
pub type R<T> = Result<T, Stop>;

/// The state of one command run.
pub struct Cx<'e, 'a> {
    /// The environment.
    pub env: &'e Env<'a>,
    /// The reply so far.
    pub out: Vec<Reply>,
}

impl<'e, 'a> Cx<'e, 'a> {
    /// Starts a run.
    #[must_use]
    pub fn new(env: &'e Env<'a>) -> Self {
        Cx {
            env,
            out: Vec::new(),
        }
    }

    /// Adds a phrase.
    pub fn say(&mut self, key: &str, args: &[&str]) {
        let line = self.env.lang.format(key, args);
        self.out.push(Reply::Text(line));
    }

    /// Adds a phrase and stops the handler.
    ///
    /// # Errors
    /// Always [`Stop`].
    pub fn fail<T>(&mut self, key: &str, args: &[&str]) -> R<T> {
        self.say(key, args);
        Err(Stop)
    }

    /// Adds an empty line.
    pub fn blank(&mut self) {
        self.out.push(Reply::Text(String::new()));
    }

    /// The sender as a player, or the `only_player` message.
    ///
    /// # Errors
    /// [`Stop`] for the console.
    pub fn player(&mut self) -> R<PlayerId> {
        match self.env.player_id() {
            Some(id) => Ok(id),
            None => self.fail("only_player", &[]),
        }
    }

    /// Whether a hologram exists whose name equals `name` ignoring case, other than `except`.
    /// The files are named after the holograms, and many file systems ignore case, so `Shop`
    /// and `shop` must not both exist.
    #[must_use]
    pub fn name_taken(&self, name: &str, except: Option<&str>) -> bool {
        registry_name_taken(self.env.registry, name, except)
    }

    /// A hologram by name, or the `hologram.does_not_exist` message.
    ///
    /// # Errors
    /// [`Stop`] when there is none.
    pub fn hologram(&mut self, name: &str) -> R<Arc<Hologram>> {
        match self.env.registry.get(name) {
            Some(h) => Ok(h),
            None => self.fail("hologram.does_not_exist", &[name]),
        }
    }

    /// A 1-based page number as a 0-based index into `h.pages`.
    ///
    /// # Errors
    /// [`Stop`] with `page.does_not_exist` for text that is not a number or out of range.
    pub fn page_index(&mut self, h: &Hologram, token: &str) -> R<usize> {
        match parse_int(token).and_then(|n| usize::try_from(n).ok()) {
            Some(n) if n >= 1 && n <= h.pages.len() => Ok(n - 1),
            _ => self.fail("page.does_not_exist", &[token]),
        }
    }

    /// A 1-based line number as a 0-based index into the lines of page `page`.
    ///
    /// # Errors
    /// [`Stop`] with `line.does_not_exist`.
    pub fn line_index(&mut self, h: &Hologram, page: usize, token: &str) -> R<usize> {
        let len = h.pages.get(page).map_or(0, |p| p.lines.len());
        match parse_int(token).and_then(|n| usize::try_from(n).ok()) {
            Some(n) if n >= 1 && n <= len => Ok(n - 1),
            _ => self.fail("line.does_not_exist", &[token]),
        }
    }

    /// An integer in `min..=max`; otherwise the phrase `key` with `min` and `max` as arguments.
    ///
    /// # Errors
    /// [`Stop`].
    pub fn int_in(&mut self, token: &str, min: i32, max: i32, key: &str) -> R<i32> {
        match parse_int(token) {
            Some(v) if (min..=max).contains(&v) => Ok(v),
            _ => self.fail(key, &[&min.to_string(), &max.to_string()]),
        }
    }

    /// A number in `min..=max`; otherwise `validation.number_range` with the label.
    ///
    /// # Errors
    /// [`Stop`].
    pub fn number_in(&mut self, token: &str, min: f64, max: f64, label: &str) -> R<f64> {
        match parse_number(token) {
            Some(v) if v >= min && v <= max => Ok(v),
            _ => self.fail("validation.number_range", &[label, &f2(min), &f2(max)]),
        }
    }

    /// The content for a new line: the words joined, or the configured default text; the
    /// `<HAND>` token becomes the held item for a player.
    pub fn content(&self, words: &[&str]) -> String {
        let text = if words.is_empty() {
            self.env.config.defaults.text.clone()
        } else {
            words.join(" ")
        };
        self.replace_hand(text)
    }

    /// Replaces `<HAND>` with the content of the item in the sender's hand (`#ICON: STONE` for
    /// an empty hand). When the text already starts with `#ICON:`, `#HEAD:` or `#SMALLHEAD:`
    /// the prefix of the replacement is dropped, so `#HEAD: <HAND>` works.
    pub fn replace_hand(&self, text: String) -> String {
        use crate::model::HAND_TOKEN;
        if !text.contains(HAND_TOKEN) {
            return text;
        }
        let Some(id) = self.env.player_id() else {
            return text;
        };
        let item = self
            .env
            .host
            .hand_content(id)
            .unwrap_or_else(|| "#ICON: STONE".to_owned());
        let upper = text.trim_start().to_ascii_uppercase();
        let prefixed = ["#ICON:", "#HEAD:", "#SMALLHEAD:"]
            .iter()
            .any(|p| upper.starts_with(p));
        let item = match item.trim_start().get(..6) {
            Some(h) if prefixed && h.eq_ignore_ascii_case("#ICON:") => {
                item.trim_start()[6..].trim_start().to_owned()
            }
            _ => item,
        };
        text.replace(HAND_TOKEN, &item)
    }

    /// Where the sender is: world and feet position, from the player directory.
    #[must_use]
    pub fn sender_position(&self) -> Option<(String, Vec3)> {
        let id = self.env.player_id()?;
        self.env
            .players
            .snapshots()
            .into_iter()
            .find(|s| s.id == id)
            .map(|s| (s.world, s.pos))
    }

    /// The location a new hologram gets: the sender's feet, or the eyes with
    /// `holograms-eye-level-positioning`.
    ///
    /// # Errors
    /// [`Stop`] with `only_player` for the console, or `command.position_unknown`.
    pub fn sender_location(&mut self) -> R<Location> {
        self.player()?;
        match self.sender_position() {
            Some((world, pos)) => {
                let y = if self.env.config.holograms_eye_level {
                    pos.y + EYE_HEIGHT
                } else {
                    pos.y
                };
                Ok(Location::new(world, pos.x, y, pos.z))
            }
            None => self.fail("command.position_unknown", &[]),
        }
    }

    /// Edits a hologram, then saves it and re-renders it for its viewers.
    ///
    /// # Errors
    /// [`Stop`] with `hologram.does_not_exist` when it vanished.
    pub fn commit(&mut self, name: &str, edit: &mut dyn FnMut(&mut Hologram)) -> R<Arc<Hologram>> {
        let updated = {
            let _guard = edit_guard();
            let result = self.env.registry.update(name, edit);
            if let Ok(h) = &result {
                self.save(h);
            }
            result
        };
        match updated {
            Ok(h) => {
                self.env.engine.refresh(name);
                Ok(h)
            }
            Err(_) => self.fail("hologram.does_not_exist", &[name]),
        }
    }

    /// Saves a hologram (temporary ones are not written); reports a failure.
    pub fn save(&mut self, h: &Hologram) {
        if !h.persistent {
            return;
        }
        if let Err(e) = self.env.persist.save(h) {
            let text = e.to_string();
            self.say("save_failed", &[&h.name, &text]);
        }
    }

    /// Maps a registry error to its message.
    ///
    /// # Errors
    /// Always [`Stop`].
    pub fn edit_error<T>(&mut self, e: &EditError) -> R<T> {
        match e {
            EditError::AlreadyExists(n) => self.fail("hologram.already_exists", &[n]),
            EditError::NotFound(n) => self.fail("hologram.does_not_exist", &[n]),
            EditError::InvalidName(n) => self.fail("hologram.invalid_name", &[n]),
        }
    }

    /// Adds the page switcher below a list when there is more than one page.
    ///
    /// `command_format` has `{page}` where the 1-based page number goes.
    pub fn pager(&mut self, current: usize, last: usize, command_format: &str) {
        if last == 0 {
            return;
        }
        let lang = self.env.lang;
        let number = (current + 1).to_string();
        let go = |n: usize| command_format.replace("{page}", &n.to_string());
        let left = format!(" {}", lang.format("pager.previous", &[]));
        self.out.push(Reply::Pager(Pager {
            previous: (current > 0).then(|| go(current)),
            next: (current < last).then(|| go(current + 2)),
            left,
            middle: lang.format("pager.page", &[&number]),
            right: lang.format("pager.next", &[]),
            previous_hover: lang.format("pager.previous_hover", &[]),
            next_hover: lang.format("pager.next_hover", &[]),
        }));
        self.blank();
    }

    /// The window of a list for a 1-based page.
    #[must_use]
    pub fn window(total: usize, page: i64) -> (usize, usize, usize, usize) {
        paginate(total, page, PER_PAGE)
    }
}

#[cfg(test)]
pub(crate) mod testing {
    //! A fixture shared by the handler tests: registry, recording persist and engine, players.

    use std::sync::Mutex;

    use crate::commands::{CommandHost, Env, Sender, TeleportError};
    use crate::config::Config;
    use crate::contracts::HologramView as _;
    use crate::contracts::{
        EngineControl, EngineError, HologramEdit, MemoryRegistry, Persist, PlayerDirectory,
    };
    use crate::engine::visibility::PlayerSnapshot;
    use crate::lang::Lang;
    use crate::model::{Hologram, Location, PlayerId, Vec3};
    use crate::store::StoreError;

    /// Records what the engine was asked.
    #[derive(Default)]
    pub struct RecEngine {
        pub calls: Mutex<Vec<String>>,
        pub pages: Mutex<Vec<(PlayerId, String, usize)>>,
    }

    impl EngineControl for RecEngine {
        fn show_page(
            &self,
            viewer: PlayerId,
            hologram: &str,
            page: usize,
        ) -> Result<(), EngineError> {
            self.pages
                .lock()
                .unwrap()
                .push((viewer, hologram.to_owned(), page));
            Ok(())
        }
        fn page_of(&self, _: PlayerId, _: &str) -> usize {
            0
        }
        fn refresh(&self, hologram: &str) {
            self.calls
                .lock()
                .unwrap()
                .push(format!("refresh {hologram}"));
        }
        fn hide_everywhere(&self, hologram: &str) {
            self.calls.lock().unwrap().push(format!("hide {hologram}"));
        }
        fn reload(&self) -> Result<(), EngineError> {
            self.calls.lock().unwrap().push("reload".to_owned());
            Ok(())
        }
    }

    /// Records saves and deletes.
    #[derive(Default)]
    pub struct RecPersist {
        pub saved: Mutex<Vec<String>>,
        pub deleted: Mutex<Vec<String>>,
        pub fail: Mutex<bool>,
    }

    impl Persist for RecPersist {
        fn save(&self, h: &Hologram) -> Result<(), StoreError> {
            if *self.fail.lock().unwrap() {
                return Err(StoreError::Invalid("disk full".to_owned()));
            }
            self.saved.lock().unwrap().push(h.name.clone());
            Ok(())
        }
        fn delete(&self, name: &str) -> Result<bool, StoreError> {
            self.deleted.lock().unwrap().push(name.to_owned());
            Ok(true)
        }
    }

    /// Records what `/dh editor` asked and answers with a fixed outcome.
    pub struct RecEditor {
        pub outcome: Mutex<crate::editor::OpenOutcome>,
        pub opened: Mutex<Vec<crate::editor::Owner>>,
        pub closed: Mutex<Vec<crate::editor::Owner>>,
    }

    impl Default for RecEditor {
        fn default() -> Self {
            RecEditor {
                outcome: Mutex::new(crate::editor::OpenOutcome::Link(
                    "http://localhost:8765/e/abc/".to_owned(),
                )),
                opened: Mutex::new(Vec::new()),
                closed: Mutex::new(Vec::new()),
            }
        }
    }

    impl crate::editor::EditorControl for RecEditor {
        fn open(&self, owner: &crate::editor::Owner) -> crate::editor::OpenOutcome {
            self.opened.lock().unwrap().push(owner.clone());
            self.outcome.lock().unwrap().clone()
        }
        fn close(&self, owner: &crate::editor::Owner) -> usize {
            self.closed.lock().unwrap().push(owner.clone());
            2
        }
        fn shutdown(&self) {}
    }

    /// Fixed list of players.
    #[derive(Default)]
    pub struct FakePlayers {
        pub list: Vec<(PlayerId, String, String, Vec3)>,
    }

    impl PlayerDirectory for FakePlayers {
        fn name_of(&self, id: PlayerId) -> Option<String> {
            self.list.iter().find(|p| p.0 == id).map(|p| p.1.clone())
        }
        fn find(&self, name: &str) -> Option<PlayerId> {
            self.list
                .iter()
                .find(|p| p.1.eq_ignore_ascii_case(name))
                .map(|p| p.0)
        }
        fn online_names(&self) -> Vec<String> {
            self.list.iter().map(|p| p.1.clone()).collect()
        }
        fn snapshots(&self) -> Vec<PlayerSnapshot> {
            self.list
                .iter()
                .map(|p| PlayerSnapshot {
                    id: p.0,
                    world: p.2.clone(),
                    pos: p.3,
                })
                .collect()
        }
    }

    /// Host with a configurable hand and world list.
    #[derive(Default)]
    pub struct FakeHost {
        pub hand: Option<String>,
        pub worlds: Vec<String>,
        pub teleports: Mutex<Vec<(PlayerId, Location)>>,
    }

    impl CommandHost for FakeHost {
        fn world_exists(&self, world: &str) -> bool {
            self.worlds.iter().any(|w| w == world)
        }
        fn teleport(&self, player: PlayerId, to: &Location) -> Result<(), TeleportError> {
            self.teleports.lock().unwrap().push((player, to.clone()));
            Ok(())
        }
        fn hand_content(&self, _: PlayerId) -> Option<String> {
            self.hand.clone()
        }
        fn item_names(&self) -> Vec<String> {
            vec!["STONE".into(), "STICK".into(), "DIAMOND".into()]
        }
        fn entity_names(&self) -> Vec<String> {
            vec!["COW".into(), "CREEPER".into()]
        }
    }

    /// Everything a test needs; `run` builds an [`Env`] for one call.
    pub struct Fixture {
        pub lang: Lang,
        pub config: Config,
        pub registry: MemoryRegistry,
        pub persist: RecPersist,
        pub engine: RecEngine,
        pub players: FakePlayers,
        pub host: FakeHost,
        pub sender: Sender,
        pub displays: crate::model::display::hub::DisplayHub,
        pub editor: RecEditor,
    }

    pub const ME: PlayerId = PlayerId(1);

    impl Fixture {
        pub fn new() -> Self {
            Fixture {
                lang: Lang::default(),
                config: Config {
                    holograms_eye_level: false,
                    ..Config::default()
                },
                registry: MemoryRegistry::default(),
                persist: RecPersist::default(),
                engine: RecEngine::default(),
                players: FakePlayers {
                    list: vec![
                        (ME, "Me".into(), "world".into(), Vec3::new(10.7, 64.0, -3.2)),
                        (
                            PlayerId(2),
                            "Bob".into(),
                            "world".into(),
                            Vec3::new(0.0, 70.0, 0.0),
                        ),
                    ],
                },
                host: FakeHost {
                    worlds: vec!["world".into(), "nether".into()],
                    ..FakeHost::default()
                },
                sender: Sender::Player(ME),
                displays: crate::model::display::hub::DisplayHub::new(),
                editor: RecEditor::default(),
            }
        }

        pub fn console(mut self) -> Self {
            self.sender = Sender::Console;
            self
        }

        pub fn with_holo(self, name: &str) -> Self {
            let mut h = Hologram::new(
                name,
                Location::new("world", 1.5, 70.0, 2.5),
                &self.config.defaults,
            );
            h.pages[0].lines.clear();
            for t in ["one", "two", "three"] {
                h.pages[0]
                    .lines
                    .push(crate::model::Line::new(t, &self.config.defaults));
            }
            self.registry.insert(h).unwrap();
            self
        }

        pub fn run_as(&self, has: &dyn Fn(&str) -> bool, text: &str) -> Vec<String> {
            crate::commands::run(&self.env(has), text)
        }

        pub fn run(&self, text: &str) -> Vec<String> {
            self.run_as(&|_| true, text)
        }

        pub fn rich(&self, text: &str) -> Vec<crate::commands::Reply> {
            crate::commands::run_rich(&self.env(&|_| true), text)
        }

        pub fn env<'a>(&'a self, has: &'a dyn Fn(&str) -> bool) -> Env<'a> {
            Env {
                lang: &self.lang,
                config: &self.config,
                plugin_name: "DecentHolograms",
                version: "0.1.0",
                has_node: has,
                sender: self.sender,
                registry: &self.registry,
                persist: &self.persist,
                engine: &self.engine,
                players: &self.players,
                host: &self.host,
                displays: &self.displays,
                editor: &self.editor,
            }
        }

        pub fn holo(&self, name: &str) -> std::sync::Arc<Hologram> {
            self.registry.get(name).expect("hologram")
        }

        pub fn calls(&self) -> Vec<String> {
            self.engine.calls.lock().unwrap().clone()
        }

        pub fn saved(&self) -> Vec<String> {
            self.persist.saved.lock().unwrap().clone()
        }
    }

    impl Default for Fixture {
        fn default() -> Self {
            Self::new()
        }
    }

    /// Whether any line of a reply contains `needle`.
    pub fn has(lines: &[String], needle: &str) -> bool {
        lines.iter().any(|l| l.contains(needle))
    }
}
