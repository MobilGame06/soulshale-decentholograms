//! The entity metadata layout: which `set_entity_data` item (index and serializer) each [`Meta`]
//! becomes for each entity kind. Pure, so the table is unit tested without the SDK; the adapter
//! (`host/packets.rs`) only turns a [`RawItem`] into an SDK `EntityData::item` call.
//!
//! Sources of the indices (SDK checkout `soulshale-44bc0fc14e92fbc4/00a313a`, tag
//! `v0.1.0-beta.38+mc26.4.1`):
//!
//! - all entities: `crates/soulshale-plugin/src/packets.rs:555` silent = 4,
//!   `:560` no gravity = 5 (also read by the Bedrock bridge, `soulshale-bedrock/src/entity.rs:414`).
//! - display entities: `packets.rs:570` interpolation delay = 8, `:575` interpolation duration = 9,
//!   `:580` teleport duration = 10, `:585` translation = 11, `:594` scale = 12,
//!   `:603` left rotation = 13, `:612` right rotation = 14, `:621` billboard = 15,
//!   `:626` brightness = 16, `:631` view range = 17, `:636` shadow radius/strength = 18/19,
//!   `:642` culling width/height = 20/21, `:648` glow colour = 22.
//! - text display: `packets.rs:653` text = 23 (`component`; the Bedrock bridge reads the text
//!   from index 23 too, `soulshale-bedrock/src/entity.rs:385`), `:658` line width = 24,
//!   `:663` background = 25, `:668` opacity = 26 (byte), `:673` flags = 27 (byte).
//! - item display: `packets.rs:678` item = 23 (`item_stack`), `:683` context = 24 (byte).
//! - block display: `packets.rs:688` block state = 23 (`block_state`).
//! - `minecraft:item`: the stack is index 8 (`soulshale-bedrock/src/entity.rs:404`,
//!   `index == 8 && is_item`).
//! - `minecraft:interaction`: width = 8 and height = 9 (floats; `soulshale-bedrock/src/entity.rs:374`
//!   and `:375`). The response flag is index 10 (boolean) by the vanilla layout (the next
//!   entity data item after the height); the SDK sources do not name it, so it is a
//!   `[verify]` item for the live test (`docs/testing/LIVE-TEST.md`).
//!
//! Display-only items sent to a mob would corrupt its data, so [`raw_items`] returns nothing
//! when a [`Meta`] does not apply to the kind.

use super::backend::{EntityKind, Meta};

/// Index constants (see the module comment for the sources).
pub mod index {
    /// Silent (`boolean`).
    pub const SILENT: u8 = 4;
    /// No gravity (`boolean`).
    pub const NO_GRAVITY: u8 = 5;
    /// Display: interpolation delay (`int`).
    pub const INTERPOLATION_DELAY: u8 = 8;
    /// Display: interpolation duration (`int`).
    pub const INTERPOLATION_DURATION: u8 = 9;
    /// Display: teleport duration (`int`).
    pub const TELEPORT_DURATION: u8 = 10;
    /// Display: translation (`vector3`).
    pub const TRANSLATION: u8 = 11;
    /// Display: scale (`vector3`).
    pub const SCALE: u8 = 12;
    /// Display: left rotation (`quaternion`).
    pub const LEFT_ROTATION: u8 = 13;
    /// Display: right rotation (`quaternion`).
    pub const RIGHT_ROTATION: u8 = 14;
    /// Display: billboard (`byte`).
    pub const BILLBOARD: u8 = 15;
    /// Display: brightness override (`int`).
    pub const BRIGHTNESS: u8 = 16;
    /// Display: view range (`float`).
    pub const VIEW_RANGE: u8 = 17;
    /// Display: shadow radius (`float`).
    pub const SHADOW_RADIUS: u8 = 18;
    /// Display: shadow strength (`float`).
    pub const SHADOW_STRENGTH: u8 = 19;
    /// Display: culling width (`float`).
    pub const CULL_WIDTH: u8 = 20;
    /// Display: culling height (`float`).
    pub const CULL_HEIGHT: u8 = 21;
    /// Display: glow colour (`int`).
    pub const GLOW_COLOR: u8 = 22;
    /// Text display: text (`component`).
    pub const TEXT: u8 = 23;
    /// Text display: line width (`int`).
    pub const LINE_WIDTH: u8 = 24;
    /// Text display: background (`int`).
    pub const BACKGROUND: u8 = 25;
    /// Text display: opacity (`byte`).
    pub const TEXT_OPACITY: u8 = 26;
    /// Text display: flags (`byte`).
    pub const TEXT_FLAGS: u8 = 27;
    /// Item display: item (`item_stack`).
    pub const DISPLAY_ITEM: u8 = 23;
    /// Item display: context (`byte`).
    pub const ITEM_CONTEXT: u8 = 24;
    /// Block display: block state (`block_state`).
    pub const DISPLAY_BLOCK: u8 = 23;
    /// `minecraft:item`: the stack (`item_stack`).
    pub const ITEM_ENTITY_STACK: u8 = 8;
    /// Interaction: width (`float`).
    pub const INTERACTION_WIDTH: u8 = 8;
    /// Interaction: height (`float`).
    pub const INTERACTION_HEIGHT: u8 = 9;
    /// Interaction: response (`boolean`), vanilla layout, `[verify]`.
    pub const INTERACTION_RESPONSE: u8 = 10;
}

/// The value of one metadata item.
#[derive(Debug, Clone, PartialEq)]
pub enum RawValue {
    /// A byte (serializer `byte`).
    Byte(i8),
    /// An int (`int`).
    Int(i32),
    /// A float (`float`).
    Float(f32),
    /// A boolean (`boolean`).
    Bool(bool),
    /// Three floats (`vector3`).
    Vec3([f32; 3]),
    /// A quaternion (`quaternion`).
    Quat([f32; 4]),
    /// A text in `&` colour syntax (`component`).
    Text(String),
    /// An item stack (`item_stack`).
    Item {
        /// Item id.
        id: String,
        /// Component name and SNBT value.
        components: Vec<(String, String)>,
    },
    /// A block state string (`block_state`).
    Block(String),
}

/// One metadata item: index, serializer name and value.
#[derive(Debug, Clone, PartialEq)]
pub struct RawItem {
    /// The index in the entity data layout.
    pub index: u8,
    /// The serializer name the SDK takes (`byte`, `int`, `float`, `boolean`, `vector3`,
    /// `quaternion`, `component`, `item_stack`, `block_state`).
    pub serializer: &'static str,
    /// The value.
    pub value: RawValue,
}

fn item(index: u8, serializer: &'static str, value: RawValue) -> RawItem {
    RawItem {
        index,
        serializer,
        value,
    }
}

fn is_display(kind: &EntityKind) -> bool {
    matches!(
        kind,
        EntityKind::TextDisplay | EntityKind::ItemDisplay | EntityKind::BlockDisplay
    )
}

/// Packs a brightness override like `EntityData::display_brightness` (`block << 4 | sky << 20`,
/// `-1` for none).
#[must_use]
pub fn pack_brightness(b: Option<(u8, u8)>) -> i32 {
    match b {
        None => -1,
        Some((block, sky)) => i32::from(block.min(15)) << 4 | i32::from(sky.min(15)) << 20,
    }
}

fn finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

fn finite3(v: [f32; 3]) -> [f32; 3] {
    v.map(finite)
}

/// The items one [`Meta`] becomes for an entity kind; empty when it does not apply to the kind.
#[must_use]
#[allow(clippy::too_many_lines, reason = "one arm per Meta variant")]
pub fn raw_items(kind: &EntityKind, meta: &Meta) -> Vec<RawItem> {
    let display = is_display(kind);
    let text = matches!(kind, EntityKind::TextDisplay);
    match meta {
        Meta::Text(t) if text => vec![item(index::TEXT, "component", RawValue::Text(t.clone()))],
        Meta::Billboard(b) if display => vec![item(
            index::BILLBOARD,
            "byte",
            RawValue::Byte((*b).min(3).cast_signed()),
        )],
        Meta::Background(argb) if text => {
            vec![item(index::BACKGROUND, "int", RawValue::Int(*argb))]
        }
        Meta::TextFlags(f) if text => vec![item(
            index::TEXT_FLAGS,
            "byte",
            RawValue::Byte(f.cast_signed()),
        )],
        Meta::LineWidth(w) if text => vec![item(
            index::LINE_WIDTH,
            "int",
            RawValue::Int((*w).clamp(1, 1_000_000)),
        )],
        Meta::TextOpacity(o) if text => vec![item(
            index::TEXT_OPACITY,
            "byte",
            RawValue::Byte(o.cast_signed()),
        )],
        Meta::Scale(s) if display => {
            vec![item(index::SCALE, "vector3", RawValue::Vec3(finite3(*s)))]
        }
        Meta::Translation(t) if display => vec![item(
            index::TRANSLATION,
            "vector3",
            RawValue::Vec3(finite3(*t)),
        )],
        Meta::Brightness(b) if display => vec![item(
            index::BRIGHTNESS,
            "int",
            RawValue::Int(pack_brightness(*b)),
        )],
        Meta::ViewRange(r) if display => {
            vec![item(
                index::VIEW_RANGE,
                "float",
                RawValue::Float(finite(*r)),
            )]
        }
        Meta::Item { id, components } => {
            let idx = match kind {
                EntityKind::Item => index::ITEM_ENTITY_STACK,
                EntityKind::ItemDisplay => index::DISPLAY_ITEM,
                _ => return Vec::new(),
            };
            vec![item(
                idx,
                "item_stack",
                RawValue::Item {
                    id: id.clone(),
                    components: components.clone(),
                },
            )]
        }
        Meta::ItemContext(c) if matches!(kind, EntityKind::ItemDisplay) => vec![item(
            index::ITEM_CONTEXT,
            "byte",
            RawValue::Byte(c.min(&8).cast_signed()),
        )],
        Meta::Block(state) if matches!(kind, EntityKind::BlockDisplay) => vec![item(
            index::DISPLAY_BLOCK,
            "block_state",
            RawValue::Block(state.clone()),
        )],
        Meta::InteractionSize {
            width,
            height,
            response,
        } if matches!(kind, EntityKind::Interaction) => vec![
            item(
                index::INTERACTION_WIDTH,
                "float",
                RawValue::Float(finite(*width).max(0.0)),
            ),
            item(
                index::INTERACTION_HEIGHT,
                "float",
                RawValue::Float(finite(*height).max(0.0)),
            ),
            item(
                index::INTERACTION_RESPONSE,
                "boolean",
                RawValue::Bool(*response),
            ),
        ],
        Meta::NoGravity(on) => vec![item(index::NO_GRAVITY, "boolean", RawValue::Bool(*on))],
        Meta::Silent(on) => vec![item(index::SILENT, "boolean", RawValue::Bool(*on))],
        Meta::GlowColor(c) if display => {
            vec![item(index::GLOW_COLOR, "int", RawValue::Int(*c))]
        }
        Meta::TeleportDuration(d) if display => vec![item(
            index::TELEPORT_DURATION,
            "int",
            RawValue::Int(i32::from((*d).min(59))),
        )],
        Meta::Shadow { radius, strength } if display => vec![
            item(
                index::SHADOW_RADIUS,
                "float",
                RawValue::Float(finite(*radius)),
            ),
            item(
                index::SHADOW_STRENGTH,
                "float",
                RawValue::Float(finite(*strength)),
            ),
        ],
        Meta::LeftRotation(q) if display => vec![item(
            index::LEFT_ROTATION,
            "quaternion",
            RawValue::Quat(q.map(finite)),
        )],
        Meta::RightRotation(q) if display => vec![item(
            index::RIGHT_ROTATION,
            "quaternion",
            RawValue::Quat(q.map(finite)),
        )],
        Meta::InterpolationDelay(t) if display => {
            vec![item(index::INTERPOLATION_DELAY, "int", RawValue::Int(*t))]
        }
        Meta::InterpolationDuration(t) if display => vec![item(
            index::INTERPOLATION_DURATION,
            "int",
            RawValue::Int((*t).max(0)),
        )],
        Meta::CullingSize { width, height } if display => vec![
            item(
                index::CULL_WIDTH,
                "float",
                RawValue::Float(finite(*width).max(0.0)),
            ),
            item(
                index::CULL_HEIGHT,
                "float",
                RawValue::Float(finite(*height).max(0.0)),
            ),
        ],
        _ => Vec::new(),
    }
}

/// All items of a list of metas for one kind, later metas replacing earlier ones of the same
/// index (the SDK's `EntityData::item` does the same, this keeps the tests honest).
#[must_use]
pub fn raw_items_all(kind: &EntityKind, metas: &[Meta]) -> Vec<RawItem> {
    let mut out: Vec<RawItem> = Vec::new();
    for m in metas {
        for it in raw_items(kind, m) {
            match out.iter_mut().find(|o| o.index == it.index) {
                Some(slot) => *slot = it,
                None => out.push(it),
            }
        }
    }
    out
}

/// Guesses the kind an update belongs to when the backend lost track of it (after a plugin
/// reload): text metas mean a text display, items an item display, size an interaction.
#[must_use]
pub fn guess_kind(metas: &[Meta]) -> EntityKind {
    for m in metas {
        match m {
            Meta::Text(_)
            | Meta::Background(_)
            | Meta::TextFlags(_)
            | Meta::LineWidth(_)
            | Meta::TextOpacity(_) => return EntityKind::TextDisplay,
            Meta::Item { .. } | Meta::ItemContext(_) => return EntityKind::ItemDisplay,
            Meta::Block(_) => return EntityKind::BlockDisplay,
            Meta::InteractionSize { .. } => return EntityKind::Interaction,
            _ => {}
        }
    }
    EntityKind::TextDisplay
}

/// The entity UUID the client sees, derived from the entity id: a version 4 shaped UUID with a
/// fixed plugin marker so it never collides with real entities (real ones are random).
#[must_use]
pub fn entity_uuid(id: i32) -> (u64, u64) {
    // Version 4 in `hi`, variant bits `10` in `lo`, the id in the low 32 bits of `lo`.
    let hi = 0xdec0_1070_0000_4000;
    let lo = 0x8dec_0107_0000_0000 | u64::from(id.cast_unsigned());
    (hi, lo)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(kind: &EntityKind, m: Meta) -> Vec<(u8, &'static str)> {
        raw_items(kind, &m)
            .into_iter()
            .map(|i| (i.index, i.serializer))
            .collect()
    }

    #[test]
    fn text_display_indices() {
        let k = EntityKind::TextDisplay;
        assert_eq!(one(&k, Meta::Text("a".into())), vec![(23, "component")]);
        assert_eq!(one(&k, Meta::LineWidth(5)), vec![(24, "int")]);
        assert_eq!(one(&k, Meta::Background(1)), vec![(25, "int")]);
        assert_eq!(one(&k, Meta::TextOpacity(7)), vec![(26, "byte")]);
        assert_eq!(one(&k, Meta::TextFlags(1)), vec![(27, "byte")]);
        assert_eq!(one(&k, Meta::Billboard(3)), vec![(15, "byte")]);
        assert_eq!(one(&k, Meta::Scale([1.0; 3])), vec![(12, "vector3")]);
        assert_eq!(one(&k, Meta::Translation([0.0; 3])), vec![(11, "vector3")]);
        assert_eq!(one(&k, Meta::Brightness(None)), vec![(16, "int")]);
        assert_eq!(one(&k, Meta::ViewRange(1.0)), vec![(17, "float")]);
        assert_eq!(one(&k, Meta::GlowColor(1)), vec![(22, "int")]);
        assert_eq!(one(&k, Meta::TeleportDuration(2)), vec![(10, "int")]);
    }

    #[test]
    fn extra_display_indices() {
        let k = EntityKind::TextDisplay;
        assert_eq!(
            one(
                &k,
                Meta::Shadow {
                    radius: 1.0,
                    strength: 1.0
                }
            ),
            vec![(18, "float"), (19, "float")]
        );
        assert_eq!(
            one(&k, Meta::LeftRotation([0.0; 4])),
            vec![(13, "quaternion")]
        );
        assert_eq!(
            one(&k, Meta::RightRotation([0.0; 4])),
            vec![(14, "quaternion")]
        );
        assert_eq!(one(&k, Meta::InterpolationDelay(1)), vec![(8, "int")]);
        assert_eq!(one(&k, Meta::InterpolationDuration(1)), vec![(9, "int")]);
        assert_eq!(
            one(
                &k,
                Meta::CullingSize {
                    width: 1.0,
                    height: 2.0
                }
            ),
            vec![(20, "float"), (21, "float")]
        );
    }

    #[test]
    fn item_indices_depend_on_the_kind() {
        let m = Meta::Item {
            id: "minecraft:stone".into(),
            components: vec![],
        };
        assert_eq!(one(&EntityKind::Item, m.clone()), vec![(8, "item_stack")]);
        assert_eq!(
            one(&EntityKind::ItemDisplay, m.clone()),
            vec![(23, "item_stack")]
        );
        assert!(one(&EntityKind::TextDisplay, m.clone()).is_empty());
        assert!(one(&EntityKind::Mob("minecraft:cow".into()), m).is_empty());
        assert_eq!(
            one(&EntityKind::ItemDisplay, Meta::ItemContext(5)),
            vec![(24, "byte")]
        );
        assert_eq!(
            one(
                &EntityKind::BlockDisplay,
                Meta::Block("minecraft:stone".into())
            ),
            vec![(23, "block_state")]
        );
    }

    #[test]
    fn interaction_indices() {
        let m = Meta::InteractionSize {
            width: 1.0,
            height: 2.0,
            response: true,
        };
        assert_eq!(
            one(&EntityKind::Interaction, m.clone()),
            vec![(8, "float"), (9, "float"), (10, "boolean")]
        );
        assert!(one(&EntityKind::TextDisplay, m).is_empty());
    }

    #[test]
    fn display_metas_never_reach_mobs_or_interactions() {
        let mob = EntityKind::Mob("minecraft:cow".into());
        for kind in [mob, EntityKind::Interaction, EntityKind::Item] {
            for m in [
                Meta::Text("x".into()),
                Meta::Billboard(1),
                Meta::Background(0),
                Meta::Scale([1.0; 3]),
                Meta::ViewRange(1.0),
                Meta::TeleportDuration(1),
                Meta::GlowColor(0),
            ] {
                assert!(raw_items(&kind, &m).is_empty(), "{kind:?} {m:?}");
            }
        }
        // Generic items apply everywhere.
        assert_eq!(
            one(&EntityKind::Mob("minecraft:cow".into()), Meta::Silent(true)),
            vec![(4, "boolean")]
        );
        assert_eq!(
            one(&EntityKind::Item, Meta::NoGravity(true)),
            vec![(5, "boolean")]
        );
    }

    #[test]
    fn values_are_sanitised() {
        let k = EntityKind::TextDisplay;
        let v = |m| raw_items(&k, &m).remove(0).value;
        assert_eq!(v(Meta::Billboard(9)), RawValue::Byte(3));
        assert_eq!(v(Meta::TextOpacity(255)), RawValue::Byte(-1));
        assert_eq!(v(Meta::TextFlags(23)), RawValue::Byte(23));
        assert_eq!(v(Meta::LineWidth(-4)), RawValue::Int(1));
        assert_eq!(
            v(Meta::Scale([f32::NAN, 1.0, f32::INFINITY])),
            RawValue::Vec3([0.0, 1.0, 0.0])
        );
        assert_eq!(v(Meta::TeleportDuration(200)), RawValue::Int(59));
        let i = raw_items(
            &EntityKind::Interaction,
            &Meta::InteractionSize {
                width: -1.0,
                height: f32::NAN,
                response: false,
            },
        );
        assert_eq!(i[0].value, RawValue::Float(0.0));
        assert_eq!(i[1].value, RawValue::Float(0.0));
        assert_eq!(i[2].value, RawValue::Bool(false));
    }

    #[test]
    fn brightness_packing() {
        assert_eq!(pack_brightness(None), -1);
        assert_eq!(pack_brightness(Some((15, 15))), 15 << 4 | 15 << 20);
        assert_eq!(pack_brightness(Some((0, 0))), 0);
        assert_eq!(pack_brightness(Some((200, 1))), 15 << 4 | 1 << 20);
    }

    #[test]
    fn later_metas_replace_earlier_ones() {
        let all = raw_items_all(
            &EntityKind::TextDisplay,
            &[
                Meta::Text("a".into()),
                Meta::Billboard(1),
                Meta::Text("b".into()),
            ],
        );
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].value, RawValue::Text("b".into()));
    }

    #[test]
    fn kind_guess() {
        assert_eq!(
            guess_kind(&[Meta::Text("a".into())]),
            EntityKind::TextDisplay
        );
        assert_eq!(
            guess_kind(&[Meta::Item {
                id: "x".into(),
                components: vec![]
            }]),
            EntityKind::ItemDisplay
        );
        assert_eq!(
            guess_kind(&[Meta::InteractionSize {
                width: 1.0,
                height: 1.0,
                response: true
            }]),
            EntityKind::Interaction
        );
        assert_eq!(guess_kind(&[]), EntityKind::TextDisplay);
    }

    #[test]
    fn entity_uuids_are_distinct_and_v4_shaped() {
        let (h1, l1) = entity_uuid(1);
        let (h2, l2) = entity_uuid(2);
        assert_ne!((h1, l1), (h2, l2));
        assert_eq!((h1 >> 12) & 0xf, 4);
        assert_eq!(l1 >> 62, 2);
        assert_ne!(entity_uuid(-1), entity_uuid(1));
        assert_ne!(entity_uuid(i32::MAX), entity_uuid(i32::MIN));
    }
}
