//! Display holograms (`/dh displays`): the attribute model, the YAML form, the attribute
//! defaults, the mapping to display entity metadata, the registry and the per-viewer engine.
//!
//! This file fixes the vocabulary (kinds, attribute names, value types, the hologram value); the
//! submodules hold the behaviour:
//!
//! * [`value`]: enums, colours (RGBA, HSV, chroma) and the colour command syntax.
//! * [`attr`]: parsing, formatting and tab completion of attribute values.
//! * `defaults`: `attribute-defaults.yml`.
//! * [`yaml`]: the `displays/<name>.yml` file form.
//! * [`meta`]: the pure description of what a viewer's client gets (entity kind + metadata).
//! * [`hub`]: the registry with persistence and host hooks, shared by commands and engine.
//! * [`store`]: file persistence for displays.
//! * [`engine`]: visibility, spawn, update and removal per viewer over the render backend.

pub mod attr;
pub mod defaults;
#[cfg(test)]
mod edge_e_display;
pub mod engine;
pub mod hub;
pub mod meta;
pub mod store;
pub mod value;
pub mod yaml;

pub use value::{Alignment, Billboard, Chroma, ItemDisplayType, Rgba};

use super::location::Location;

/// What a display shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DisplayKind {
    /// Text lines (`text_display`).
    Text,
    /// An item (`item_display`).
    Item,
    /// A block (`block_display`).
    Block,
}

impl DisplayKind {
    /// Every kind, in the order of the `create` usage.
    pub const ALL: [DisplayKind; 3] = [DisplayKind::Text, DisplayKind::Item, DisplayKind::Block];

    /// Parses `TEXT|ITEM|BLOCK`, ignoring case.
    #[must_use]
    pub fn parse(s: &str) -> Option<DisplayKind> {
        match s.trim().to_ascii_uppercase().as_str() {
            "TEXT" => Some(DisplayKind::Text),
            "ITEM" => Some(DisplayKind::Item),
            "BLOCK" => Some(DisplayKind::Block),
            _ => None,
        }
    }

    /// The upper case name used in files and messages.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            DisplayKind::Text => "TEXT",
            DisplayKind::Item => "ITEM",
            DisplayKind::Block => "BLOCK",
        }
    }
}

/// The value types of attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueType {
    /// `billboard_constraints`.
    Billboard,
    /// `vector3f`.
    Vector3f,
    /// `float`.
    Float,
    /// `integer`.
    Integer,
    /// `boolean`.
    Boolean,
    /// `string`.
    Text,
    /// `brightness`.
    Brightness,
    /// `rgba`.
    Rgba,
    /// `text_alignment`.
    TextAlignment,
    /// `item_display_type`.
    ItemDisplayType,
    /// `chroma`.
    Chroma,
}

impl ValueType {
    /// The `value-type` text of the YAML files.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            ValueType::Billboard => "billboard_constraints",
            ValueType::Vector3f => "vector3f",
            ValueType::Float => "float",
            ValueType::Integer => "integer",
            ValueType::Boolean => "boolean",
            ValueType::Text => "string",
            ValueType::Brightness => "brightness",
            ValueType::Rgba => "rgba",
            ValueType::TextAlignment => "text_alignment",
            ValueType::ItemDisplayType => "item_display_type",
            ValueType::Chroma => "chroma",
        }
    }

    /// The type named by a `value-type` text.
    #[must_use]
    pub fn from_id(id: &str) -> Option<ValueType> {
        const ALL: [ValueType; 11] = [
            ValueType::Billboard,
            ValueType::Vector3f,
            ValueType::Float,
            ValueType::Integer,
            ValueType::Boolean,
            ValueType::Text,
            ValueType::Brightness,
            ValueType::Rgba,
            ValueType::TextAlignment,
            ValueType::ItemDisplayType,
            ValueType::Chroma,
        ];
        ALL.into_iter().find(|t| t.id() == id.trim())
    }
}

/// A typed attribute value (the YAML `value-type` plus `value`).
#[derive(Debug, Clone, PartialEq)]
pub enum AttributeValue {
    /// `CENTER|VERTICAL|HORIZONTAL|FIXED`.
    Billboard(Billboard),
    /// Three floats.
    Vector3f([f32; 3]),
    /// A float.
    Float(f32),
    /// An integer.
    Integer(i32),
    /// A boolean.
    Boolean(bool),
    /// A string.
    Text(String),
    /// Block and sky light, 0..=15.
    Brightness {
        /// Block light.
        block: u8,
        /// Sky light.
        sky: u8,
    },
    /// A colour.
    Rgba(Rgba),
    /// `LEFT|CENTER|RIGHT`.
    TextAlignment(Alignment),
    /// `NONE|HEAD|GUI|...`.
    ItemDisplayType(ItemDisplayType),
    /// Animated hue cycle.
    Chroma(Chroma),
}

impl AttributeValue {
    /// The value type of this value.
    #[must_use]
    pub const fn value_type(&self) -> ValueType {
        match self {
            AttributeValue::Billboard(_) => ValueType::Billboard,
            AttributeValue::Vector3f(_) => ValueType::Vector3f,
            AttributeValue::Float(_) => ValueType::Float,
            AttributeValue::Integer(_) => ValueType::Integer,
            AttributeValue::Boolean(_) => ValueType::Boolean,
            AttributeValue::Text(_) => ValueType::Text,
            AttributeValue::Brightness { .. } => ValueType::Brightness,
            AttributeValue::Rgba(_) => ValueType::Rgba,
            AttributeValue::TextAlignment(_) => ValueType::TextAlignment,
            AttributeValue::ItemDisplayType(_) => ValueType::ItemDisplayType,
            AttributeValue::Chroma(_) => ValueType::Chroma,
        }
    }

    /// The human readable text, which is also what the command syntax reads back
    /// (`1 2 3`, `RGBA 0 0 0 64`, `CHROMA 20`).
    #[must_use]
    pub fn text(&self) -> String {
        use value::fmt_f32;
        match self {
            AttributeValue::Billboard(b) => b.name().to_owned(),
            AttributeValue::Vector3f([x, y, z]) => {
                format!("{} {} {}", fmt_f32(*x), fmt_f32(*y), fmt_f32(*z))
            }
            AttributeValue::Float(f) => fmt_f32(*f),
            AttributeValue::Integer(i) => i.to_string(),
            AttributeValue::Boolean(b) => b.to_string(),
            AttributeValue::Text(s) => s.clone(),
            AttributeValue::Brightness { block, sky } => format!("{block} {sky}"),
            AttributeValue::Rgba(c) => format!("RGBA {} {} {} {}", c.r, c.g, c.b, c.a),
            AttributeValue::TextAlignment(a) => a.name().to_owned(),
            AttributeValue::ItemDisplayType(t) => t.name().to_owned(),
            AttributeValue::Chroma(c) => {
                let mut s = format!("CHROMA {}", c.period);
                for part in [c.alpha, c.saturation, c.value].into_iter().flatten() {
                    s.push(' ');
                    s.push_str(&part.to_string());
                }
                s
            }
        }
    }
}

/// One attribute: name, the kinds it applies to and its value type.
#[derive(Debug, Clone, Copy)]
pub struct AttributeDef {
    /// Name as used in commands and files.
    pub name: &'static str,
    /// Display kinds that have it.
    pub kinds: &'static [DisplayKind],
    /// Value type.
    pub value_type: ValueType,
    /// Whether the `CHROMA` keyword is accepted (colour attributes except none).
    pub chroma: bool,
}

const ALL: &[DisplayKind] = &[DisplayKind::Text, DisplayKind::Item, DisplayKind::Block];
const TEXT: &[DisplayKind] = &[DisplayKind::Text];
const ITEM: &[DisplayKind] = &[DisplayKind::Item];
const GLOW: &[DisplayKind] = &[DisplayKind::Item, DisplayKind::Block];

const fn def(
    name: &'static str,
    kinds: &'static [DisplayKind],
    value_type: ValueType,
    chroma: bool,
) -> AttributeDef {
    AttributeDef {
        name,
        kinds,
        value_type,
        chroma,
    }
}

/// The attribute table (FEATURES section 12), in the order the original lists them.
pub const ATTRIBUTES: &[AttributeDef] = &[
    def("billboard", ALL, ValueType::Billboard, false),
    def("scale", ALL, ValueType::Vector3f, false),
    def("translation", ALL, ValueType::Vector3f, false),
    def("yaw", ALL, ValueType::Float, false),
    def("pitch", ALL, ValueType::Float, false),
    def("brightness", ALL, ValueType::Brightness, false),
    def("shadow-radius", ALL, ValueType::Float, false),
    def("shadow-strength", ALL, ValueType::Float, false),
    def("alignment", TEXT, ValueType::TextAlignment, false),
    def("background-color", TEXT, ValueType::Rgba, true),
    def("line-width", TEXT, ValueType::Integer, false),
    def("text-opacity", TEXT, ValueType::Integer, false),
    def("see-through", TEXT, ValueType::Boolean, false),
    def("text-shadow", TEXT, ValueType::Boolean, false),
    def("glow-color", GLOW, ValueType::Rgba, true),
    def("display-type", ITEM, ValueType::ItemDisplayType, false),
    def("enchanted", ITEM, ValueType::Boolean, false),
    def("leather-color", ITEM, ValueType::Rgba, true),
    def("skull-texture", ITEM, ValueType::Text, false),
];

/// Looks an attribute up by name (ignoring case).
#[must_use]
pub fn attribute(name: &str) -> Option<&'static AttributeDef> {
    ATTRIBUTES
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(name.trim()))
}

/// The attributes a kind has, in table order.
pub fn attributes_of(kind: DisplayKind) -> impl Iterator<Item = &'static AttributeDef> {
    ATTRIBUTES.iter().filter(move |a| a.kinds.contains(&kind))
}

/// Settings common to all displays.
#[derive(Debug, Clone, PartialEq)]
pub struct DisplaySettings {
    /// Enabled displays are shown.
    pub enabled: bool,
    /// Display range in blocks (default 256, 1..=256).
    pub display_range: f64,
    /// Ticks between placeholder updates (default 20, 1..=1200).
    pub update_interval: u32,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            display_range: 256.0,
            update_interval: 20,
        }
    }
}

/// A display hologram. Typed attribute values are kept as `(name, value)` pairs in insertion
/// order, at most one per name.
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayHologram {
    /// Name, same rules as classic holograms.
    pub name: String,
    /// What it shows.
    pub kind: DisplayKind,
    /// Where it is (with yaw and pitch).
    pub location: Location,
    /// Common settings.
    pub settings: DisplaySettings,
    /// Set attributes.
    pub attributes: Vec<(String, AttributeValue)>,
    /// Text lines (TEXT only).
    pub lines: Vec<String>,
    /// Item id (ITEM only).
    pub item: Option<String>,
    /// Block id (BLOCK only).
    pub block: Option<String>,
}

impl DisplayHologram {
    /// A display with default settings, no attributes and no content.
    #[must_use]
    pub fn new(name: impl Into<String>, kind: DisplayKind, location: Location) -> Self {
        Self {
            name: name.into(),
            kind,
            location,
            settings: DisplaySettings::default(),
            attributes: Vec::new(),
            lines: Vec::new(),
            item: None,
            block: None,
        }
    }

    /// The value of an attribute, when set.
    #[must_use]
    pub fn attr(&self, name: &str) -> Option<&AttributeValue> {
        self.attributes
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v)
    }

    /// Sets an attribute (replacing a set value). The name is stored in canonical form when it
    /// is a known attribute.
    pub fn set_attr(&mut self, name: &str, value: AttributeValue) {
        let canonical = attribute(name).map_or_else(|| name.to_owned(), |a| a.name.to_owned());
        match self.attributes.iter_mut().find(|(n, _)| *n == canonical) {
            Some(slot) => slot.1 = value,
            None => self.attributes.push((canonical, value)),
        }
    }

    /// Unsets an attribute; returns whether it was set.
    pub fn unset_attr(&mut self, name: &str) -> bool {
        let before = self.attributes.len();
        self.attributes
            .retain(|(n, _)| !n.eq_ignore_ascii_case(name.trim()));
        self.attributes.len() != before
    }

    /// The text lines joined for a text display.
    #[must_use]
    pub fn joined_lines(&self) -> String {
        self.lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attribute_table_is_complete_and_unique() {
        assert_eq!(ATTRIBUTES.len(), 19);
        let mut names: Vec<_> = ATTRIBUTES.iter().map(|a| a.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 19);
        assert!(attribute("Billboard").is_some());
        assert!(attribute("nope").is_none());
    }

    #[test]
    fn kinds_parse_and_scope() {
        assert_eq!(DisplayKind::parse("block"), Some(DisplayKind::Block));
        assert_eq!(DisplayKind::parse("x"), None);
        assert!(attribute("enchanted").is_some_and(|a| !a.kinds.contains(&DisplayKind::Text)));
        assert_eq!(DisplaySettings::default().display_range, 256.0);
        assert_eq!(attributes_of(DisplayKind::Text).count(), 14);
        assert_eq!(attributes_of(DisplayKind::Item).count(), 13);
        assert_eq!(attributes_of(DisplayKind::Block).count(), 9);
    }

    #[test]
    fn colour_attributes_accept_chroma() {
        let chroma: Vec<_> = ATTRIBUTES
            .iter()
            .filter(|a| a.chroma)
            .map(|a| a.name)
            .collect();
        assert_eq!(
            chroma,
            vec!["background-color", "glow-color", "leather-color"]
        );
    }

    #[test]
    fn value_type_ids_round_trip() {
        for a in ATTRIBUTES {
            assert_eq!(ValueType::from_id(a.value_type.id()), Some(a.value_type));
        }
        assert_eq!(ValueType::from_id("chroma"), Some(ValueType::Chroma));
        assert_eq!(ValueType::from_id("bogus"), None);
    }

    #[test]
    fn attribute_text_forms() {
        let cases: &[(AttributeValue, &str)] = &[
            (AttributeValue::Billboard(Billboard::Center), "CENTER"),
            (AttributeValue::Vector3f([1.0, 0.5, 2.0]), "1 0.5 2"),
            (AttributeValue::Float(-0.25), "-0.25"),
            (AttributeValue::Integer(300), "300"),
            (AttributeValue::Boolean(true), "true"),
            (AttributeValue::Text("{player}".into()), "{player}"),
            (AttributeValue::Brightness { block: 3, sky: 15 }, "3 15"),
            (
                AttributeValue::Rgba(Rgba::new(0, 0, 0, 64)),
                "RGBA 0 0 0 64",
            ),
            (AttributeValue::TextAlignment(Alignment::Left), "LEFT"),
            (AttributeValue::ItemDisplayType(ItemDisplayType::Gui), "GUI"),
            (AttributeValue::Chroma(Chroma::default()), "CHROMA 20"),
            (
                AttributeValue::Chroma(Chroma {
                    period: 5,
                    alpha: Some(1),
                    saturation: None,
                    value: Some(9),
                }),
                "CHROMA 5 1 9",
            ),
        ];
        for (v, want) in cases {
            assert_eq!(&v.text(), want);
        }
    }

    #[test]
    fn set_and_unset_attributes() {
        let mut d = DisplayHologram::new("a", DisplayKind::Text, Location::new("w", 0.0, 0.0, 0.0));
        d.set_attr("Scale", AttributeValue::Vector3f([2.0; 3]));
        d.set_attr("scale", AttributeValue::Vector3f([3.0; 3]));
        assert_eq!(d.attributes.len(), 1);
        assert_eq!(d.attributes[0].0, "scale");
        assert_eq!(d.attr("SCALE"), Some(&AttributeValue::Vector3f([3.0; 3])));
        assert!(d.unset_attr("scale"));
        assert!(!d.unset_attr("scale"));
        assert!(d.attr("scale").is_none());
        d.lines = vec!["a".into(), "b".into()];
        assert_eq!(d.joined_lines(), "a\nb");
    }
}
