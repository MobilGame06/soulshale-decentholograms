//! The pure description of what one viewer's client gets for one display: the entity kind, the
//! position and rotation and the metadata list. The render backend (`ViewerBackend`) turns the
//! description into packets; nothing here touches the SDK.
//!
//! Mapping (FEASIBILITY 1, row 5): `TEXT` is one `text_display` with the lines joined by `\n`,
//! `ITEM` an `item_display`, `BLOCK` a `block_display`. Attributes that are not set keep the
//! client's vanilla value, except where a value is always sent so that unsetting works without
//! a respawn (billboard, scale, translation, brightness, shadow, background, flags).

use std::mem::discriminant;

use super::value::{Alignment, Chroma, Rgba};
use super::{AttributeValue, DisplayHologram, DisplayKind};
use crate::model::Vec3;
use crate::render::backend::{EntityKind, Meta};

/// The vanilla text display line width.
pub const VANILLA_LINE_WIDTH: i32 = 200;
/// The vanilla text display background (`0x40000000`).
pub const VANILLA_BACKGROUND: i32 = 0x4000_0000;
/// Blocks per unit of the display view range (the vanilla base distance).
const VIEW_RANGE_BASE: f64 = 64.0;
/// The largest view range multiplier (a display range of 4096 blocks).
const MAX_VIEW_RANGE: f64 = 64.0;

/// What the renderer resolved for one viewer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RenderInput {
    /// The formatted text of a text display, lines joined by `\n`, in `&` colour syntax.
    pub text: String,
    /// The skull texture of an item display after `{player}` and placeholders, when set.
    pub skull: Option<String>,
    /// Milliseconds since the epoch, for chroma colours.
    pub now_ms: u64,
}

/// What to spawn for one viewer.
#[derive(Debug, Clone, PartialEq)]
pub struct Described {
    /// The entity kind.
    pub kind: EntityKind,
    /// The position.
    pub pos: Vec3,
    /// The yaw (the `yaw` attribute overrides the location's).
    pub yaw: f32,
    /// The pitch (the `pitch` attribute overrides the location's).
    pub pitch: f32,
    /// The metadata, in a stable order.
    pub meta: Vec<Meta>,
}

fn colour_at(v: &AttributeValue, now_ms: u64) -> Option<Rgba> {
    match v {
        AttributeValue::Rgba(c) => Some(*c),
        AttributeValue::Chroma(c) => Some(c.color_at(now_ms)),
        _ => None,
    }
}

fn float(d: &DisplayHologram, name: &str) -> Option<f32> {
    match d.attr(name) {
        Some(AttributeValue::Float(f)) if f.is_finite() => Some(*f),
        _ => None,
    }
}

fn vec3(d: &DisplayHologram, name: &str, default: [f32; 3]) -> [f32; 3] {
    match d.attr(name) {
        Some(AttributeValue::Vector3f(v)) if v.iter().all(|x| x.is_finite()) => *v,
        _ => default,
    }
}

/// The most characters of text one display sends (the client refuses text components over
/// about 2 MiB of NBT and drops the connection).
pub const MAX_TEXT_CHARS: usize = 16_000;

/// The text cut to [`MAX_TEXT_CHARS`] characters, never inside a character.
fn limit_text(text: &str) -> String {
    match text.char_indices().nth(MAX_TEXT_CHARS) {
        Some((end, _)) => text[..end].to_owned(),
        None => text.to_owned(),
    }
}

/// An angle as `f32`; a value that does not fit (a huge number in a file) gives 0.
fn finite_f32(v: f64) -> f32 {
    let f = v as f32;
    if f.is_finite() { f } else { 0.0 }
}

/// The view range multiplier that makes the client draw the display out to its display range.
#[must_use]
pub fn view_range(display_range: f64) -> f32 {
    // A file can hold any finite range; an unbounded multiplier would overflow to infinity.
    let ratio = display_range / VIEW_RANGE_BASE;
    if ratio.is_nan() {
        1.0
    } else {
        ratio.clamp(1.0, MAX_VIEW_RANGE) as f32
    }
}

/// Describes a display for one viewer.
#[must_use]
pub fn describe(d: &DisplayHologram, input: &RenderInput) -> Described {
    let kind = match d.kind {
        DisplayKind::Text => EntityKind::TextDisplay,
        DisplayKind::Item => EntityKind::ItemDisplay,
        DisplayKind::Block => EntityKind::BlockDisplay,
    };
    let mut meta = Vec::with_capacity(12);

    let billboard = match d.attr("billboard") {
        Some(AttributeValue::Billboard(b)) => b.meta_id(),
        _ => 0,
    };
    meta.push(Meta::Billboard(billboard));
    meta.push(Meta::Scale(vec3(d, "scale", [1.0; 3])));
    meta.push(Meta::Translation(vec3(d, "translation", [0.0; 3])));
    meta.push(Meta::Brightness(match d.attr("brightness") {
        Some(AttributeValue::Brightness { block, sky }) => Some((*block.min(&15), *sky.min(&15))),
        _ => None,
    }));
    meta.push(Meta::Shadow {
        radius: float(d, "shadow-radius").unwrap_or(0.0).clamp(0.0, 32.0),
        strength: float(d, "shadow-strength").unwrap_or(1.0).clamp(0.0, 32.0),
    });
    meta.push(Meta::ViewRange(view_range(d.settings.display_range)));
    if matches!(d.kind, DisplayKind::Item | DisplayKind::Block)
        && let Some(c) = d
            .attr("glow-color")
            .and_then(|v| colour_at(v, input.now_ms))
    {
        meta.push(Meta::GlowColor(c.argb()));
    }

    match d.kind {
        DisplayKind::Text => describe_text(d, input, &mut meta),
        DisplayKind::Item => describe_item(d, input, &mut meta),
        DisplayKind::Block => meta.push(Meta::Block(
            d.block
                .clone()
                .unwrap_or_else(|| "minecraft:air".to_owned()),
        )),
    }

    Described {
        kind,
        pos: Vec3::new(d.location.x, d.location.y, d.location.z),
        yaw: float(d, "yaw").unwrap_or_else(|| finite_f32(d.location.yaw)),
        pitch: float(d, "pitch").unwrap_or_else(|| finite_f32(d.location.pitch)),
        meta,
    }
}

fn describe_text(d: &DisplayHologram, input: &RenderInput, meta: &mut Vec<Meta>) {
    meta.push(Meta::Text(limit_text(&input.text)));
    meta.push(Meta::LineWidth(match d.attr("line-width") {
        Some(AttributeValue::Integer(w)) if *w >= 1 => *w,
        _ => VANILLA_LINE_WIDTH,
    }));
    meta.push(Meta::Background(
        d.attr("background-color")
            .and_then(|v| colour_at(v, input.now_ms))
            .map_or(VANILLA_BACKGROUND, Rgba::argb),
    ));
    meta.push(Meta::TextOpacity(match d.attr("text-opacity") {
        Some(AttributeValue::Integer(o)) => (*o).clamp(0, 255) as u8,
        _ => 255,
    }));
    let flag = |name: &str, bit: u8| {
        if matches!(d.attr(name), Some(AttributeValue::Boolean(true))) {
            bit
        } else {
            0
        }
    };
    let align = match d.attr("alignment") {
        Some(AttributeValue::TextAlignment(Alignment::Left)) => 8,
        Some(AttributeValue::TextAlignment(Alignment::Right)) => 16,
        _ => 0,
    };
    meta.push(Meta::TextFlags(
        flag("text-shadow", 1) | flag("see-through", 2) | align,
    ));
}

fn describe_item(d: &DisplayHologram, input: &RenderInput, meta: &mut Vec<Meta>) {
    let id = d.item.clone().unwrap_or_else(|| "minecraft:air".to_owned());
    let mut components = Vec::new();
    if matches!(d.attr("enchanted"), Some(AttributeValue::Boolean(true))) {
        components.push((
            "minecraft:enchantment_glint_override".to_owned(),
            "true".to_owned(),
        ));
    }
    if let Some(c) = d
        .attr("leather-color")
        .and_then(|v| colour_at(v, input.now_ms))
    {
        components.push(("minecraft:dyed_color".to_owned(), c.rgb().to_string()));
    }
    if id == "minecraft:player_head"
        && let Some(profile) = input.skull.as_deref().and_then(skull_profile_snbt)
    {
        components.push(("minecraft:profile".to_owned(), profile));
    }
    meta.push(Meta::Item { id, components });
    meta.push(Meta::ItemContext(match d.attr("display-type") {
        Some(AttributeValue::ItemDisplayType(t)) => t.meta_id(),
        _ => 0,
    }));
}

/// The SNBT of a `minecraft:profile` component for a skull texture value: a player name, a UUID
/// or a Base64 textures value. `None` for an empty value, `HEADDATABASE_<id>` (no integration)
/// and anything that is none of those.
#[must_use]
pub fn skull_profile_snbt(value: &str) -> Option<String> {
    let v = value.trim();
    if v.is_empty() || v.to_ascii_uppercase().starts_with("HEADDATABASE_") {
        return None;
    }
    if let Some(parts) = parse_uuid(v) {
        return Some(format!(
            "{{id:[I;{},{},{},{}]}}",
            parts[0], parts[1], parts[2], parts[3]
        ));
    }
    let base64 = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | '-' | '_');
    if v.len() >= 40 && v.chars().all(base64) {
        return Some(format!(
            "{{properties:[{{name:\"textures\",value:\"{v}\"}}]}}"
        ));
    }
    if (1..=16).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Some(format!("{{name:\"{v}\"}}"));
    }
    None
}

fn parse_uuid(v: &str) -> Option<[i32; 4]> {
    if v.len() != 36 {
        return None;
    }
    let dashes: Vec<usize> = v.match_indices('-').map(|(i, _)| i).collect();
    if dashes != [8, 13, 18, 23] {
        return None;
    }
    let hex: String = v.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u128::from_str_radix(&hex, 16).ok()?;
    Some([
        (n >> 96) as u32 as i32,
        (n >> 64) as u32 as i32,
        (n >> 32) as u32 as i32,
        n as u32 as i32,
    ])
}

/// What changed between two descriptions of the same display.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Nothing to send.
    Same,
    /// Send these metadata items.
    Update(Vec<Meta>),
    /// An item that was sent is gone (an attribute was unset): respawn with a fresh id.
    Respawn,
}

/// Compares two metadata lists.
#[must_use]
pub fn diff(old: &[Meta], new: &[Meta]) -> Change {
    if old
        .iter()
        .any(|o| !new.iter().any(|n| discriminant(o) == discriminant(n)))
    {
        return Change::Respawn;
    }
    let changed: Vec<Meta> = new.iter().filter(|n| !old.contains(n)).cloned().collect();
    if changed.is_empty() {
        Change::Same
    } else {
        Change::Update(changed)
    }
}

/// Whether the display changes by itself every tick (a chroma colour is set).
#[must_use]
pub fn has_chroma(d: &DisplayHologram) -> bool {
    d.attributes
        .iter()
        .any(|(_, v)| matches!(v, AttributeValue::Chroma(Chroma { .. })))
}

/// Normalises an item or block id typed by a user: `DIRT` and `dirt` become `minecraft:dirt`,
/// `ns:path` is kept. A block id may carry `[property=value,...]`. `None` when the text is not
/// shaped like an id.
#[must_use]
pub fn normalize_id(raw: &str, allow_state: bool) -> Option<String> {
    let t = raw.trim().to_ascii_lowercase();
    let (base, state) = match t.find('[') {
        Some(i) if allow_state && t.ends_with(']') => (&t[..i], Some(&t[i..])),
        Some(_) => return None,
        None => (t.as_str(), None),
    };
    let (ns, path) = match base.split_once(':') {
        Some((ns, path)) => (ns, path),
        None => ("minecraft", base),
    };
    let ns_ok = !ns.is_empty()
        && ns.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.')
        });
    let path_ok = !path.is_empty()
        && path.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.' | b'/')
        });
    if !ns_ok || !path_ok || base.len() > 200 {
        return None;
    }
    if let Some(s) = state {
        let inner = &s[1..s.len() - 1];
        let state_ok = inner.split(',').all(|kv| {
            kv.split_once('=').is_some_and(|(k, v)| {
                !k.is_empty()
                    && !v.is_empty()
                    && k.bytes()
                        .chain(v.bytes())
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            })
        });
        if !state_ok {
            return None;
        }
    }
    Some(format!("{ns}:{path}{}", state.unwrap_or("")))
}

#[cfg(test)]
mod tests {
    use super::super::defaults::AttributeDefaults;
    use super::super::value::{Billboard, ItemDisplayType};
    use super::*;
    use crate::model::Location;

    fn display(kind: DisplayKind) -> DisplayHologram {
        let mut d = DisplayHologram::new("d", kind, Location::new("w", 1.0, 2.0, 3.0));
        match kind {
            DisplayKind::Text => d.lines = vec!["x".into()],
            DisplayKind::Item => d.item = Some("minecraft:diamond".into()),
            DisplayKind::Block => d.block = Some("minecraft:stone".into()),
        }
        d
    }

    fn input(text: &str) -> RenderInput {
        RenderInput {
            text: text.into(),
            skull: None,
            now_ms: 0,
        }
    }

    fn find(m: &[Meta], f: impl Fn(&Meta) -> bool) -> Option<&Meta> {
        m.iter().find(|x| f(x))
    }

    #[test]
    fn entity_kinds_and_positions() {
        for (k, want) in [
            (DisplayKind::Text, EntityKind::TextDisplay),
            (DisplayKind::Item, EntityKind::ItemDisplay),
            (DisplayKind::Block, EntityKind::BlockDisplay),
        ] {
            let mut d = display(k);
            d.location.yaw = 30.0;
            d.location.pitch = -10.0;
            let r = describe(&d, &input("t"));
            assert_eq!(r.kind, want);
            assert_eq!(r.pos, Vec3::new(1.0, 2.0, 3.0));
            assert_eq!((r.yaw, r.pitch), (30.0, -10.0));
        }
    }

    #[test]
    fn yaw_and_pitch_attributes_override_the_location() {
        let mut d = display(DisplayKind::Block);
        d.location.yaw = 30.0;
        d.set_attr("yaw", AttributeValue::Float(-90.0));
        d.set_attr("pitch", AttributeValue::Float(45.0));
        let r = describe(&d, &input(""));
        assert_eq!((r.yaw, r.pitch), (-90.0, 45.0));
    }

    #[test]
    fn a_new_text_display_with_defaults_matches_the_vanilla_look() {
        let mut d = display(DisplayKind::Text);
        AttributeDefaults::builtin_only().apply_new(&mut d);
        let r = describe(&d, &input("&6Hi\nthere"));
        let m = &r.meta;
        assert!(m.contains(&Meta::Text("&6Hi\nthere".into())));
        assert!(m.contains(&Meta::Billboard(3)));
        assert!(m.contains(&Meta::Scale([1.0; 3])));
        assert!(m.contains(&Meta::Translation([0.0; 3])));
        assert!(m.contains(&Meta::Brightness(None)));
        assert!(m.contains(&Meta::Shadow {
            radius: 0.0,
            strength: 1.0
        }));
        assert!(m.contains(&Meta::LineWidth(300)));
        assert!(m.contains(&Meta::Background(0x4000_0000)));
        assert!(m.contains(&Meta::TextOpacity(255)));
        assert!(m.contains(&Meta::TextFlags(0)));
        assert!(find(m, |x| matches!(x, Meta::GlowColor(_))).is_none());
    }

    #[test]
    fn every_text_attribute_reaches_the_metadata() {
        let mut d = display(DisplayKind::Text);
        d.set_attr("billboard", AttributeValue::Billboard(Billboard::Vertical));
        d.set_attr("scale", AttributeValue::Vector3f([2.0, 3.0, 4.0]));
        d.set_attr("translation", AttributeValue::Vector3f([0.5, -1.0, 8.0]));
        d.set_attr(
            "brightness",
            AttributeValue::Brightness { block: 3, sky: 12 },
        );
        d.set_attr("shadow-radius", AttributeValue::Float(4.0));
        d.set_attr("shadow-strength", AttributeValue::Float(100.0));
        d.set_attr("alignment", AttributeValue::TextAlignment(Alignment::Right));
        d.set_attr(
            "background-color",
            AttributeValue::Rgba(Rgba::new(255, 0, 0, 128)),
        );
        d.set_attr("line-width", AttributeValue::Integer(500));
        d.set_attr("text-opacity", AttributeValue::Integer(77));
        d.set_attr("see-through", AttributeValue::Boolean(true));
        d.set_attr("text-shadow", AttributeValue::Boolean(true));
        d.settings.display_range = 128.0;
        let m = describe(&d, &input("t")).meta;
        assert!(m.contains(&Meta::Billboard(1)));
        assert!(m.contains(&Meta::Scale([2.0, 3.0, 4.0])));
        assert!(m.contains(&Meta::Translation([0.5, -1.0, 8.0])));
        assert!(m.contains(&Meta::Brightness(Some((3, 12)))));
        assert!(m.contains(&Meta::Shadow {
            radius: 4.0,
            strength: 32.0
        }));
        assert!(m.contains(&Meta::Background(0x80ff_0000_u32 as i32)));
        assert!(m.contains(&Meta::LineWidth(500)));
        assert!(m.contains(&Meta::TextOpacity(77)));
        assert!(m.contains(&Meta::TextFlags(1 | 2 | 16)));
        assert!(m.contains(&Meta::ViewRange(2.0)));
    }

    #[test]
    fn alignment_flags() {
        for (a, bits) in [
            (Alignment::Left, 8),
            (Alignment::Center, 0),
            (Alignment::Right, 16),
        ] {
            let mut d = display(DisplayKind::Text);
            d.set_attr("alignment", AttributeValue::TextAlignment(a));
            assert!(
                describe(&d, &input(""))
                    .meta
                    .contains(&Meta::TextFlags(bits))
            );
        }
    }

    #[test]
    fn out_of_range_values_are_clamped_for_the_client() {
        let mut d = display(DisplayKind::Text);
        d.set_attr(
            "brightness",
            AttributeValue::Brightness { block: 99, sky: 99 },
        );
        d.set_attr("text-opacity", AttributeValue::Integer(9999));
        d.set_attr("line-width", AttributeValue::Integer(-4));
        d.set_attr("shadow-radius", AttributeValue::Float(f32::NAN));
        d.set_attr("scale", AttributeValue::Vector3f([f32::INFINITY, 1.0, 1.0]));
        let m = describe(&d, &input("")).meta;
        assert!(m.contains(&Meta::Brightness(Some((15, 15)))));
        assert!(m.contains(&Meta::TextOpacity(255)));
        assert!(m.contains(&Meta::LineWidth(VANILLA_LINE_WIDTH)));
        assert!(m.contains(&Meta::Shadow {
            radius: 0.0,
            strength: 1.0
        }));
        assert!(m.contains(&Meta::Scale([1.0; 3])));
        d.set_attr("text-opacity", AttributeValue::Integer(-5));
        assert!(
            describe(&d, &input(""))
                .meta
                .contains(&Meta::TextOpacity(0))
        );
    }

    #[test]
    fn chroma_changes_with_time() {
        let mut d = display(DisplayKind::Text);
        d.set_attr(
            "background-color",
            AttributeValue::Chroma(Chroma::default()),
        );
        assert!(has_chroma(&d));
        let at = |ms| {
            describe(
                &d,
                &RenderInput {
                    now_ms: ms,
                    ..input("")
                },
            )
            .meta
        };
        let red = Meta::Background(Rgba::new(255, 0, 0, 255).argb());
        let green = Meta::Background(Rgba::new(0, 255, 0, 255).argb());
        assert!(at(0).contains(&red));
        assert!(at(20 * 120).contains(&green));
        assert_eq!(diff(&at(0), &at(20 * 120)), Change::Update(vec![green]));
        assert!(!has_chroma(&display(DisplayKind::Text)));
    }

    #[test]
    fn item_display_metadata() {
        let mut d = display(DisplayKind::Item);
        d.set_attr(
            "display-type",
            AttributeValue::ItemDisplayType(ItemDisplayType::Head),
        );
        d.set_attr("enchanted", AttributeValue::Boolean(true));
        d.set_attr(
            "leather-color",
            AttributeValue::Rgba(Rgba::new(1, 2, 3, 99)),
        );
        d.set_attr(
            "glow-color",
            AttributeValue::Rgba(Rgba::new(255, 128, 255, 255)),
        );
        let m = describe(&d, &input("")).meta;
        assert!(m.contains(&Meta::ItemContext(5)));
        assert!(m.contains(&Meta::Item {
            id: "minecraft:diamond".into(),
            components: vec![
                ("minecraft:enchantment_glint_override".into(), "true".into()),
                ("minecraft:dyed_color".into(), "66051".into()),
            ],
        }));
        assert!(m.contains(&Meta::GlowColor(Rgba::new(255, 128, 255, 255).argb())));
        assert!(find(&m, |x| matches!(x, Meta::Text(_) | Meta::Block(_))).is_none());
    }

    #[test]
    fn skull_texture_only_on_player_heads() {
        let mut d = display(DisplayKind::Item);
        d.set_attr("skull-texture", AttributeValue::Text("{player}".into()));
        let with = RenderInput {
            skull: Some("Notch".into()),
            ..input("")
        };
        let m = describe(&d, &with).meta;
        assert!(m.contains(&Meta::Item {
            id: "minecraft:diamond".into(),
            components: vec![]
        }));
        d.item = Some("minecraft:player_head".into());
        let m = describe(&d, &with).meta;
        assert!(m.contains(&Meta::Item {
            id: "minecraft:player_head".into(),
            components: vec![("minecraft:profile".into(), "{name:\"Notch\"}".into())],
        }));
        let none = describe(&d, &input("")).meta;
        assert!(none.contains(&Meta::Item {
            id: "minecraft:player_head".into(),
            components: vec![]
        }));
    }

    #[test]
    fn block_display_metadata() {
        let mut d = display(DisplayKind::Block);
        d.block = Some("minecraft:oak_stairs[facing=east]".into());
        d.set_attr("glow-color", AttributeValue::Chroma(Chroma::default()));
        let m = describe(&d, &input("")).meta;
        assert!(m.contains(&Meta::Block("minecraft:oak_stairs[facing=east]".into())));
        assert!(m.contains(&Meta::GlowColor(Rgba::new(255, 0, 0, 255).argb())));
        assert!(find(&m, |x| matches!(x, Meta::Text(_) | Meta::TextFlags(_))).is_none());
    }

    #[test]
    fn skull_profile_forms() {
        let uuid = "069a79f4-44e9-4726-a5be-fca90e38aaf5";
        let b64 = "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvYWJjIn19fQ==";
        let cases: &[(&str, Option<&str>)] = &[
            ("Notch", Some("{name:\"Notch\"}")),
            ("  Steve_1 ", Some("{name:\"Steve_1\"}")),
            (
                uuid,
                Some("{id:[I;110787060,1156138790,-1514210135,238594805]}"),
            ),
            ("", None),
            ("   ", None),
            ("HEADDATABASE_123", None),
            ("headdatabase_5", None),
            ("{player}", None),
            ("a b", None),
            ("ThisNameIsFarTooLongForAPlayer", None),
            ("not-a-uuid-not-a-uuid-not-a-uuid-xxxx", None),
        ];
        for (input, want) in cases {
            assert_eq!(skull_profile_snbt(input).as_deref(), *want, "{input:?}");
        }
        assert_eq!(
            skull_profile_snbt(b64),
            Some(format!(
                "{{properties:[{{name:\"textures\",value:\"{b64}\"}}]}}"
            ))
        );
        assert_eq!(
            skull_profile_snbt("069A79F4-44E9-4726-A5BE-FCA90E38AAF5"),
            skull_profile_snbt(uuid)
        );
    }

    #[test]
    fn diff_cases() {
        let a = vec![
            Meta::Billboard(3),
            Meta::Scale([1.0; 3]),
            Meta::Text("a".into()),
        ];
        assert_eq!(diff(&a, &a), Change::Same);
        let b = vec![
            Meta::Billboard(3),
            Meta::Scale([2.0; 3]),
            Meta::Text("a".into()),
        ];
        assert_eq!(diff(&a, &b), Change::Update(vec![Meta::Scale([2.0; 3])]));
        let c = vec![Meta::Billboard(3), Meta::Text("a".into())];
        assert_eq!(diff(&a, &c), Change::Respawn);
        let mut e = a.clone();
        e.push(Meta::GlowColor(1));
        assert_eq!(diff(&a, &e), Change::Update(vec![Meta::GlowColor(1)]));
        assert_eq!(diff(&[], &[]), Change::Same);
    }

    #[test]
    fn id_normalisation_table() {
        let cases: &[(&str, bool, Option<&str>)] = &[
            ("DIRT", false, Some("minecraft:dirt")),
            ("minecraft:Stone", false, Some("minecraft:stone")),
            ("mod:thing/sub", false, Some("mod:thing/sub")),
            (" grass_block ", false, Some("minecraft:grass_block")),
            ("", false, None),
            (":x", false, None),
            ("a:", false, None),
            ("a b", false, None),
            ("minecraft:stone[x=y]", false, None),
            (
                "minecraft:oak_stairs[facing=east,half=top]",
                true,
                Some("minecraft:oak_stairs[facing=east,half=top]"),
            ),
            (
                "OAK_STAIRS[Facing=East]",
                true,
                Some("minecraft:oak_stairs[facing=east]"),
            ),
            ("minecraft:oak_stairs[facing]", true, None),
            ("minecraft:oak_stairs[facing=east", true, None),
            ("minecraft:oak_stairs[]", true, None),
            ("na\u{ef}ve", false, None),
            ("a:b:c", false, None),
        ];
        for (raw, state, want) in cases {
            assert_eq!(normalize_id(raw, *state).as_deref(), *want, "{raw:?}");
        }
        assert!(normalize_id(&"a".repeat(300), false).is_none());
    }

    #[test]
    fn view_range_scales_with_the_display_range() {
        assert_eq!(view_range(256.0), 4.0);
        assert_eq!(view_range(64.0), 1.0);
        assert_eq!(view_range(1.0), 1.0);
    }
}
