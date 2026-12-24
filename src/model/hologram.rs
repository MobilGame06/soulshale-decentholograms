//! Classic holograms: pages of lines, flags, actions.

use std::collections::BTreeMap;

use super::action::{Action, ClickType};
use super::facing::Facing;
use super::flags::FlagSet;
use super::location::Location;
use crate::config::Defaults;

/// Token a command replaces with the item in the sender's hand.
pub const HAND_TOKEN: &str = "<HAND>";

/// The kind of a line, decided by the prefix of its content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineKind {
    /// Plain text.
    Text,
    /// `#ICON:` a spinning dropped-item look.
    Icon,
    /// `#HEAD:` an item or block on a head.
    Head,
    /// `#SMALLHEAD:` the same, smaller.
    SmallHead,
    /// `#ENTITY:` a mob.
    Entity,
}

impl LineKind {
    /// The kind of `content` (prefix match ignoring case; anything else is text).
    #[must_use]
    pub fn of(content: &str) -> LineKind {
        let t = content.trim_start();
        let starts = |p: &str| {
            t.len() >= p.len()
                && t.is_char_boundary(p.len())
                && t[..p.len()].eq_ignore_ascii_case(p)
        };
        if starts("#ICON:") {
            LineKind::Icon
        } else if starts("#SMALLHEAD:") {
            LineKind::SmallHead
        } else if starts("#HEAD:") {
            LineKind::Head
        } else if starts("#ENTITY:") {
            LineKind::Entity
        } else {
            LineKind::Text
        }
    }

    /// The configured default height of a new line of this kind. Entity lines have a computed
    /// height; the text height is used until the entity type is known.
    #[must_use]
    pub fn default_height(self, d: &Defaults) -> f64 {
        match self {
            LineKind::Text | LineKind::Entity => d.height_text,
            LineKind::Icon => d.height_icon,
            LineKind::Head => d.height_head,
            LineKind::SmallHead => d.height_smallhead,
        }
    }
}

/// One line.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The stored content (text with colour codes, or a `#ICON:` style content).
    pub content: String,
    /// Vertical space the line takes, `0..=2.5`.
    pub height: f64,
    /// X offset, `-2.5..=2.5`.
    pub offset_x: f64,
    /// Z offset, `-2.5..=2.5`.
    pub offset_z: f64,
    /// Own facing; `None` follows the hologram.
    pub facing: Option<Facing>,
    /// Permission needed to see this line.
    pub permission: Option<String>,
    /// Line flags.
    pub flags: FlagSet,
}

impl Line {
    /// A new line with the default height of its kind.
    #[must_use]
    pub fn new(content: impl Into<String>, d: &Defaults) -> Line {
        let content = content.into();
        let height = LineKind::of(&content).default_height(d);
        Line {
            content,
            height,
            offset_x: 0.0,
            offset_z: 0.0,
            facing: None,
            permission: None,
            flags: FlagSet::empty(),
        }
    }

    /// The kind of this line.
    #[must_use]
    pub fn kind(&self) -> LineKind {
        LineKind::of(&self.content)
    }
}

/// One page of a hologram.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Page {
    /// The lines, top to bottom.
    pub lines: Vec<Line>,
    /// Actions by click type, run in order.
    pub actions: BTreeMap<ClickType, Vec<Action>>,
    /// Page flags (internal, not stored).
    pub flags: FlagSet,
}

impl Page {
    /// Sum of the line heights.
    #[must_use]
    pub fn height(&self) -> f64 {
        self.lines.iter().map(|l| l.height).sum()
    }

    /// Whether any click type has an action (decides whether hitboxes are spawned).
    #[must_use]
    pub fn has_actions(&self) -> bool {
        self.actions.values().any(|v| !v.is_empty())
    }
}

/// A classic hologram.
#[derive(Debug, Clone, PartialEq)]
pub struct Hologram {
    /// Name, `[a-zA-Z0-9_-]+`; also the file name.
    pub name: String,
    /// Where it is. Its pitch is always 0 and its yaw is the facing.
    pub location: Location,
    /// Enabled holograms are shown.
    pub enabled: bool,
    /// Permission needed to see it.
    pub permission: Option<String>,
    /// Hologram flags.
    pub flags: FlagSet,
    /// Distance in blocks at which it is shown.
    pub display_range: u32,
    /// Distance in blocks at which it is updated.
    pub update_range: u32,
    /// Ticks between placeholder updates.
    pub update_interval: u32,
    /// Facing for head and entity lines.
    pub facing: Facing,
    /// Anchor at the bottom: new lines push the hologram up.
    pub down_origin: bool,
    /// At least one page.
    pub pages: Vec<Page>,
    /// `false` for temporary holograms (clone with `temp`): never saved.
    pub persistent: bool,
}

/// Whether `name` is a valid hologram name (`[a-zA-Z0-9_-]+`).
#[must_use]
pub fn is_valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

impl Hologram {
    /// A new hologram with one page holding one line of the default text.
    #[must_use]
    pub fn new(name: impl Into<String>, location: Location, d: &Defaults) -> Hologram {
        Hologram {
            name: name.into(),
            location,
            enabled: true,
            permission: None,
            flags: FlagSet::empty(),
            display_range: d.display_range,
            update_range: d.update_range,
            update_interval: d.update_interval,
            facing: Facing::SOUTH,
            down_origin: d.down_origin,
            pages: vec![Page {
                lines: vec![Line::new(d.text.clone(), d)],
                ..Page::default()
            }],
            persistent: true,
        }
    }

    /// The page at a 0-based index.
    #[must_use]
    pub fn page(&self, index: usize) -> Option<&Page> {
        self.pages.get(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_follow_the_prefix() {
        assert_eq!(LineKind::of("hello"), LineKind::Text);
        assert_eq!(LineKind::of("#ICON: STONE"), LineKind::Icon);
        assert_eq!(LineKind::of("#icon:STONE"), LineKind::Icon);
        assert_eq!(LineKind::of("#HEAD: PLAYER_HEAD"), LineKind::Head);
        assert_eq!(LineKind::of("#SMALLHEAD: STONE"), LineKind::SmallHead);
        assert_eq!(LineKind::of("#ENTITY: cow"), LineKind::Entity);
        assert_eq!(LineKind::of("#ICONS"), LineKind::Text);
        assert_eq!(LineKind::of("ünï"), LineKind::Text);
    }

    #[test]
    fn names() {
        assert!(is_valid_name("shop_1-a"));
        assert!(!is_valid_name(""));
        assert!(!is_valid_name("a b"));
        assert!(!is_valid_name("a.yml"));
    }

    #[test]
    fn new_hologram_uses_the_defaults() {
        let d = Defaults::default();
        let h = Hologram::new("x", Location::new("w", 0.0, 0.0, 0.0), &d);
        assert_eq!(h.pages.len(), 1);
        assert_eq!(h.pages[0].lines[0].content, "Blank Line");
        assert!((h.pages[0].lines[0].height - 0.3).abs() < 1e-9);
        assert_eq!(
            (h.display_range, h.update_range, h.update_interval),
            (48, 48, 20)
        );
    }

    #[test]
    fn line_heights_per_kind() {
        let d = Defaults::default();
        assert!((Line::new("#HEAD: X", &d).height - 0.75).abs() < 1e-9);
        assert!((Line::new("#ICON: X", &d).height - 0.6).abs() < 1e-9);
    }
}
