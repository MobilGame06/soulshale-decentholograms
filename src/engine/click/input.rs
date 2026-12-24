//! Serverbound click packets as plain values, and what the listener does with them.
//!
//! The listener (host adapter) decodes `attack` and `interact` into a [`PacketClick`] and asks
//! [`route`] what to do. Nothing here touches the SDK.

use super::Lookup;
use crate::model::ClickType;
use crate::render::backend::EntityId;

/// The hand of an `interact` packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hand {
    /// The main hand.
    Main,
    /// The off hand (a second packet for the same click).
    Off,
}

impl Hand {
    /// Parses the enum name the packet value uses (`main_hand`, `off_hand`), ignoring case. An
    /// unknown name counts as the off hand so that it never fires an action twice.
    #[must_use]
    pub fn parse(name: &str) -> Hand {
        let n = name.trim().to_ascii_lowercase();
        if n == "main_hand" || n == "main" || n == "right" {
            Hand::Main
        } else {
            Hand::Off
        }
    }
}

/// A decoded `attack` or `interact` packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PacketClick {
    /// The entity id the client sent.
    pub entity_id: EntityId,
    /// `interact` (right click) or `attack` (left click).
    pub right: bool,
    /// The hand (always [`Hand::Main`] for attacks).
    pub hand: Hand,
    /// `using_secondary_action` of an interact packet (sneaking); `false` for attacks.
    pub secondary: bool,
}

impl PacketClick {
    /// An `attack` packet.
    #[must_use]
    pub const fn attack(entity_id: EntityId) -> Self {
        Self {
            entity_id,
            right: false,
            hand: Hand::Main,
            secondary: false,
        }
    }

    /// An `interact` packet.
    #[must_use]
    pub const fn interact(entity_id: EntityId, hand: Hand, secondary: bool) -> Self {
        Self {
            entity_id,
            right: true,
            hand,
            secondary,
        }
    }

    /// Whether the packet needs the sneak state from the server (attacks carry none).
    #[must_use]
    pub const fn needs_sneak_state(&self) -> bool {
        !self.right
    }

    /// The click type; `sneak_state` is the server's view of the player and only read for
    /// attacks.
    #[must_use]
    pub fn click_type(&self, sneak_state: impl FnOnce() -> bool) -> ClickType {
        let sneaking = if self.right {
            self.secondary
        } else {
            sneak_state()
        };
        ClickType::from_input(self.right, sneaking)
    }
}

/// What the listener does with a packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// Not ours: leave the packet to the server.
    Pass,
    /// Ours but not an action: cancel the packet and do nothing (off hand, retired id).
    Cancel,
    /// Ours: cancel the packet and hand the click to a scheduled task.
    Handle,
}

/// Decides what to do with a click packet given what the index knows about its entity id.
#[must_use]
pub fn route(click: &PacketClick, lookup: &Lookup) -> Route {
    match lookup {
        Lookup::Unknown => Route::Pass,
        Lookup::Retired => Route::Cancel,
        Lookup::Live(_) if click.hand == Hand::Off => Route::Cancel,
        Lookup::Live(_) => Route::Handle,
    }
}

/// Converts the packet's `entity_id` number (any integer width) to an entity id; `None` when it
/// does not fit.
#[must_use]
pub fn entity_id_from(value: i64) -> Option<EntityId> {
    EntityId::try_from(value).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::click::ClickTarget;
    use crate::model::PlayerId;

    fn live() -> Lookup {
        Lookup::Live(ClickTarget {
            hologram: "h".into(),
            page: 0,
            viewer: PlayerId(1),
        })
    }

    #[test]
    fn hand_names() {
        assert_eq!(Hand::parse("main_hand"), Hand::Main);
        assert_eq!(Hand::parse(" MAIN_HAND "), Hand::Main);
        assert_eq!(Hand::parse("off_hand"), Hand::Off);
        assert_eq!(Hand::parse(""), Hand::Off);
        assert_eq!(Hand::parse("weird"), Hand::Off);
    }

    #[test]
    fn click_type_matrix() {
        let attack = PacketClick::attack(5);
        assert!(attack.needs_sneak_state());
        assert_eq!(attack.click_type(|| false), ClickType::Left);
        assert_eq!(attack.click_type(|| true), ClickType::ShiftLeft);
        let right = PacketClick::interact(5, Hand::Main, false);
        assert!(!right.needs_sneak_state());
        assert_eq!(
            right.click_type(|| panic!("not asked for interact")),
            ClickType::Right
        );
        let shift = PacketClick::interact(5, Hand::Main, true);
        assert_eq!(shift.click_type(|| false), ClickType::ShiftRight);
    }

    #[test]
    fn routing() {
        let main = PacketClick::interact(1, Hand::Main, false);
        let off = PacketClick::interact(1, Hand::Off, false);
        let atk = PacketClick::attack(1);
        assert_eq!(route(&main, &live()), Route::Handle);
        assert_eq!(route(&atk, &live()), Route::Handle);
        assert_eq!(route(&off, &live()), Route::Cancel);
        assert_eq!(route(&main, &Lookup::Retired), Route::Cancel);
        assert_eq!(route(&atk, &Lookup::Retired), Route::Cancel);
        assert_eq!(route(&main, &Lookup::Unknown), Route::Pass);
        assert_eq!(route(&off, &Lookup::Unknown), Route::Pass);
    }

    #[test]
    fn entity_id_range() {
        assert_eq!(entity_id_from(7), Some(7));
        assert_eq!(entity_id_from(-1), Some(-1));
        assert_eq!(entity_id_from(i64::from(i32::MAX) + 1), None);
        assert_eq!(entity_id_from(i64::MIN), None);
    }
}
