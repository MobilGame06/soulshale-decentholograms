//! Click types and the `TYPE:data` action strings stored in hologram files.

use std::fmt;

#[cfg(test)]
mod edge_e_action;

/// How a hologram was clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ClickType {
    /// Left click (attack).
    Left,
    /// Right click (interact).
    Right,
    /// Left click while sneaking.
    ShiftLeft,
    /// Right click while sneaking.
    ShiftRight,
}

impl ClickType {
    /// Every click type in file order.
    pub const ALL: [ClickType; 4] = [
        ClickType::Left,
        ClickType::Right,
        ClickType::ShiftLeft,
        ClickType::ShiftRight,
    ];

    /// The file / command name (`SHIFT_LEFT`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            ClickType::Left => "LEFT",
            ClickType::Right => "RIGHT",
            ClickType::ShiftLeft => "SHIFT_LEFT",
            ClickType::ShiftRight => "SHIFT_RIGHT",
        }
    }

    /// Parses a name, ignoring case.
    #[must_use]
    pub fn parse(text: &str) -> Option<ClickType> {
        let t = text.trim();
        ClickType::ALL
            .into_iter()
            .find(|c| c.name().eq_ignore_ascii_case(t))
    }

    /// Combines the button and the sneak state.
    #[must_use]
    pub const fn from_input(right: bool, sneaking: bool) -> ClickType {
        match (right, sneaking) {
            (false, false) => ClickType::Left,
            (true, false) => ClickType::Right,
            (false, true) => ClickType::ShiftLeft,
            (true, true) => ClickType::ShiftRight,
        }
    }
}

impl fmt::Display for ClickType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Target of a `TELEPORT` action.
#[derive(Debug, Clone, PartialEq)]
pub struct TeleportTarget {
    /// World name; `None` means the clicker's current world.
    pub world: Option<String>,
    /// X.
    pub x: f64,
    /// Y.
    pub y: f64,
    /// Z.
    pub z: f64,
    /// Yaw; `None` keeps the current one.
    pub yaw: Option<f64>,
    /// Pitch; `None` keeps the current one.
    pub pitch: Option<f64>,
}

/// One action of a page.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// `MESSAGE:<text>`: message to the clicker.
    Message(String),
    /// `COMMAND:<text>`: command (starting with `/`) or chat line run as the clicker.
    Command(String),
    /// `CONSOLE:<command>`: command run from the console.
    Console(String),
    /// `CONNECT:<server>`: BungeeCord connect.
    Connect(String),
    /// `TELEPORT:[world:]x:y:z[:yaw:pitch]`.
    Teleport(TeleportTarget),
    /// `SOUND:<name>[:<volume>[:<pitch>]]`.
    Sound {
        /// Bukkit or vanilla sound name.
        name: String,
        /// Volume (default 1).
        volume: f32,
        /// Pitch (default 1).
        pitch: f32,
    },
    /// `PERMISSION:<node>`: stops the chain without the node.
    Permission(String),
    /// `NEXT_PAGE[:<hologram>]`.
    NextPage(Option<String>),
    /// `PREV_PAGE[:<hologram>]`.
    PrevPage(Option<String>),
    /// `PAGE:[<hologram>:]<page>` with a 1-based page.
    Page {
        /// Hologram name; `None` is the clicked one.
        hologram: Option<String>,
        /// 1-based page number.
        page: usize,
    },
    /// `NONE`.
    None,
}

/// Why an action string was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionError {
    /// The type word is not an action type.
    UnknownType(String),
    /// The data is missing or malformed.
    BadData {
        /// The action type.
        kind: &'static str,
        /// What is wrong.
        reason: String,
    },
}

impl fmt::Display for ActionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownType(t) => write!(f, "Invalid action type `{t}`"),
            Self::BadData { kind, reason } => write!(f, "Invalid {kind} action: {reason}"),
        }
    }
}

impl std::error::Error for ActionError {}

fn bad(kind: &'static str, reason: impl Into<String>) -> ActionError {
    ActionError::BadData {
        kind,
        reason: reason.into(),
    }
}

fn opt_name(data: &str) -> Option<String> {
    let t = data.trim();
    (!t.is_empty()).then(|| t.to_owned())
}

fn num(kind: &'static str, what: &str, text: &str) -> Result<f64, ActionError> {
    match text.trim().parse::<f64>() {
        Ok(v) if v.is_finite() => Ok(v),
        _ => Err(bad(kind, format!("{what} is not a number: `{text}`"))),
    }
}

impl Action {
    /// The action type word (`MESSAGE`).
    #[must_use]
    pub const fn type_name(&self) -> &'static str {
        match self {
            Action::Message(_) => "MESSAGE",
            Action::Command(_) => "COMMAND",
            Action::Console(_) => "CONSOLE",
            Action::Connect(_) => "CONNECT",
            Action::Teleport(_) => "TELEPORT",
            Action::Sound { .. } => "SOUND",
            Action::Permission(_) => "PERMISSION",
            Action::NextPage(_) => "NEXT_PAGE",
            Action::PrevPage(_) => "PREV_PAGE",
            Action::Page { .. } => "PAGE",
            Action::None => "NONE",
        }
    }

    /// Parses `TYPE:data`: the type is read up to the first `:` and ignores case; the data is
    /// everything after it, unchanged.
    ///
    /// # Errors
    /// [`ActionError`] for an unknown type or bad data.
    pub fn parse(text: &str) -> Result<Action, ActionError> {
        let (ty, data) = match text.split_once(':') {
            Some((t, d)) => (t.trim(), d),
            None => (text.trim(), ""),
        };
        match ty.to_ascii_uppercase().as_str() {
            "MESSAGE" => Ok(Action::Message(data.to_owned())),
            "COMMAND" => Ok(Action::Command(data.to_owned())),
            "CONSOLE" => Ok(Action::Console(data.to_owned())),
            "CONNECT" => match opt_name(data) {
                Some(s) => Ok(Action::Connect(s)),
                None => Err(bad("CONNECT", "the server name is empty")),
            },
            "TELEPORT" => parse_teleport(data),
            "SOUND" => parse_sound(data),
            "PERMISSION" => Ok(Action::Permission(data.trim().to_owned())),
            "NEXT_PAGE" => Ok(Action::NextPage(opt_name(data))),
            "PREV_PAGE" => Ok(Action::PrevPage(opt_name(data))),
            "PAGE" => parse_page(data),
            "NONE" => Ok(Action::None),
            _ => Err(ActionError::UnknownType(ty.to_owned())),
        }
    }
}

fn parse_teleport(data: &str) -> Result<Action, ActionError> {
    const K: &str = "TELEPORT";
    let parts: Vec<&str> = data.split(':').collect();
    let (world, nums) = match parts.len() {
        3 | 5 => (None, &parts[..]),
        4 | 6 => (Some(parts[0].trim()), &parts[1..]),
        n => return Err(bad(K, format!("expected 3, 4, 5 or 6 parts, got {n}"))),
    };
    if world == Some("") {
        return Err(bad(K, "the world name is empty"));
    }
    let (yaw, pitch) = if nums.len() == 5 {
        (
            Some(num(K, "yaw", nums[3])?),
            Some(num(K, "pitch", nums[4])?),
        )
    } else {
        (None, None)
    };
    Ok(Action::Teleport(TeleportTarget {
        world: world.map(str::to_owned),
        x: num(K, "x", nums[0])?,
        y: num(K, "y", nums[1])?,
        z: num(K, "z", nums[2])?,
        yaw,
        pitch,
    }))
}

fn parse_sound(data: &str) -> Result<Action, ActionError> {
    const K: &str = "SOUND";
    let parts: Vec<&str> = data.split(':').collect();
    let name = parts[0].trim();
    if name.is_empty() {
        return Err(bad(K, "the sound name is empty"));
    }
    match parts.len() {
        1 => Ok(Action::Sound {
            name: name.to_owned(),
            volume: 1.0,
            pitch: 1.0,
        }),
        2 => {
            // The original accepts a volume without a pitch; the pitch is then 1.
            #[allow(clippy::cast_possible_truncation)]
            let volume = num(K, "volume", parts[1])? as f32;
            Ok(Action::Sound {
                name: name.to_owned(),
                volume,
                pitch: 1.0,
            })
        }
        3 => {
            #[allow(clippy::cast_possible_truncation)]
            let (volume, pitch) = (
                num(K, "volume", parts[1])? as f32,
                num(K, "pitch", parts[2])? as f32,
            );
            Ok(Action::Sound {
                name: name.to_owned(),
                volume,
                pitch,
            })
        }
        _ => Err(bad(
            K,
            "expected `name`, `name:volume` or `name:volume:pitch`",
        )),
    }
}

fn parse_page(data: &str) -> Result<Action, ActionError> {
    const K: &str = "PAGE";
    let (hologram, page) = match data.split_once(':') {
        Some((h, p)) => (opt_name(h), p),
        None => (None, data),
    };
    match page.trim().parse::<usize>() {
        Ok(n) if n >= 1 => Ok(Action::Page { hologram, page: n }),
        _ => Err(bad(
            K,
            format!("`{}` is not a page number (1 or more)", page.trim()),
        )),
    }
}

impl fmt::Display for Action {
    /// The stored `TYPE:data` form; `Action::parse(&a.to_string())` gives `a` back.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Action::Message(s)
            | Action::Command(s)
            | Action::Console(s)
            | Action::Connect(s)
            | Action::Permission(s) => write!(f, "{}:{s}", self.type_name()),
            Action::Teleport(t) => {
                write!(f, "TELEPORT:")?;
                if let Some(w) = &t.world {
                    write!(f, "{w}:")?;
                }
                write!(
                    f,
                    "{}:{}:{}",
                    format_full(t.x),
                    format_full(t.y),
                    format_full(t.z)
                )?;
                if let (Some(yaw), Some(pitch)) = (t.yaw, t.pitch) {
                    write!(f, ":{}:{}", format_full(yaw), format_full(pitch))?;
                }
                Ok(())
            }
            Action::Sound {
                name,
                volume,
                pitch,
            } => {
                if *volume == 1.0 && *pitch == 1.0 {
                    write!(f, "SOUND:{name}")
                } else if *pitch == 1.0 {
                    write!(f, "SOUND:{name}:{volume}")
                } else {
                    write!(f, "SOUND:{name}:{volume}:{pitch}")
                }
            }
            Action::NextPage(h) | Action::PrevPage(h) => match h {
                Some(h) => write!(f, "{}:{h}", self.type_name()),
                None => f.write_str(self.type_name()),
            },
            Action::Page { hologram, page } => match hologram {
                Some(h) => write!(f, "PAGE:{h}:{page}"),
                None => write!(f, "PAGE:{page}"),
            },
            Action::None => f.write_str("NONE"),
        }
    }
}

/// Full-precision number text that parses back to the same value.
fn format_full(v: f64) -> String {
    format!("{v}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(text: &str) -> Action {
        let a = Action::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"));
        let again = Action::parse(&a.to_string()).unwrap();
        assert_eq!(a, again, "{text}");
        a
    }

    #[test]
    fn simple_actions_round_trip() {
        assert_eq!(
            round("MESSAGE:Hello {player}: you"),
            Action::Message("Hello {player}: you".into())
        );
        assert_eq!(round("command:/spawn"), Action::Command("/spawn".into()));
        assert_eq!(
            round("CONSOLE:give {player} stone"),
            Action::Console("give {player} stone".into())
        );
        assert_eq!(round("CONNECT:lobby"), Action::Connect("lobby".into()));
        assert_eq!(round("PERMISSION:a.b"), Action::Permission("a.b".into()));
        assert_eq!(round("NONE"), Action::None);
    }

    #[test]
    fn teleport_forms() {
        let a = round("TELEPORT:1:2.5:-3");
        assert!(matches!(
            a,
            Action::Teleport(TeleportTarget {
                world: None,
                yaw: None,
                ..
            })
        ));
        let a = round("TELEPORT:world:1:2:3");
        assert!(matches!(&a, Action::Teleport(t) if t.world.as_deref() == Some("world")));
        let a = round("TELEPORT:1:2:3:90:10");
        assert!(
            matches!(a, Action::Teleport(TeleportTarget { yaw: Some(y), pitch: Some(p), .. }) if y == 90.0 && p == 10.0)
        );
        let a = round("TELEPORT:w:1:2:3:90:10");
        assert!(matches!(&a, Action::Teleport(t) if t.world.is_some() && t.yaw == Some(90.0)));
        assert!(Action::parse("TELEPORT:1:2").is_err());
        assert!(Action::parse("TELEPORT:a:b:c").is_err());
    }

    #[test]
    fn sound_forms() {
        assert_eq!(
            round("SOUND:ENTITY_CREEPER_PRIMED"),
            Action::Sound {
                name: "ENTITY_CREEPER_PRIMED".into(),
                volume: 1.0,
                pitch: 1.0
            }
        );
        assert_eq!(
            round("SOUND:x:0.5:2"),
            Action::Sound {
                name: "x".into(),
                volume: 0.5,
                pitch: 2.0
            }
        );
        assert_eq!(
            round("SOUND:x:0.5"),
            Action::Sound {
                name: "x".into(),
                volume: 0.5,
                pitch: 1.0
            }
        );
        assert!(Action::parse("SOUND:x:0.5:1:2").is_err());
        assert!(Action::parse("SOUND:x:loud").is_err());
        assert!(Action::parse("SOUND:").is_err());
    }

    #[test]
    fn page_actions() {
        assert_eq!(round("NEXT_PAGE"), Action::NextPage(None));
        assert_eq!(
            round("PREV_PAGE:shop"),
            Action::PrevPage(Some("shop".into()))
        );
        assert_eq!(
            round("PAGE:2"),
            Action::Page {
                hologram: None,
                page: 2
            }
        );
        assert_eq!(
            round("PAGE:shop:3"),
            Action::Page {
                hologram: Some("shop".into()),
                page: 3
            }
        );
        assert!(Action::parse("PAGE:0").is_err());
        assert!(Action::parse("PAGE:x").is_err());
    }

    #[test]
    fn unknown_type_is_an_error() {
        assert_eq!(
            Action::parse("DANCE:now"),
            Err(ActionError::UnknownType("DANCE".into()))
        );
        assert!(Action::parse("CONNECT:").is_err());
    }

    #[test]
    fn click_types() {
        assert_eq!(ClickType::parse("shift_left"), Some(ClickType::ShiftLeft));
        assert_eq!(ClickType::parse("MIDDLE"), None);
        assert_eq!(ClickType::from_input(true, true), ClickType::ShiftRight);
        assert_eq!(ClickType::from_input(false, false), ClickType::Left);
        for c in ClickType::ALL {
            assert_eq!(ClickType::parse(c.name()), Some(c));
        }
    }
}
