//! `attribute-defaults.yml`: the values new displays start with and `reset-attribute` restores.
//!
//! The file has one section per display kind. An entry with `enabled: true` is used as the
//! default; an entry that is disabled or missing falls back to the built-in default of the
//! attribute, which is "not set" for the attributes the client has a vanilla default for
//! (`yaw`, `pitch`, `brightness`, `glow-color`, `leather-color`, `skull-texture`).

use std::collections::BTreeMap;

use serde_yaml_ng::Value;

use super::value::{Alignment, Billboard, ItemDisplayType, Rgba};
use super::yaml::{decode_attribute, encode_value};
use super::{
    ATTRIBUTES, AttributeDef, AttributeValue, DisplayHologram, DisplayKind, attributes_of,
};

/// The file name inside the data folder.
pub const FILE_NAME: &str = "attribute-defaults.yml";

/// The built-in default of an attribute for a kind; `None` is "not set".
#[must_use]
pub fn builtin(kind: DisplayKind, def: &AttributeDef) -> Option<AttributeValue> {
    Some(match def.name {
        "billboard" => AttributeValue::Billboard(if kind == DisplayKind::Text {
            Billboard::Center
        } else {
            Billboard::Fixed
        }),
        "scale" => AttributeValue::Vector3f([1.0; 3]),
        "translation" => AttributeValue::Vector3f([0.0; 3]),
        "shadow-radius" => AttributeValue::Float(0.0),
        "shadow-strength" => AttributeValue::Float(1.0),
        "alignment" => AttributeValue::TextAlignment(Alignment::Center),
        "background-color" => AttributeValue::Rgba(Rgba::DEFAULT_BACKGROUND),
        "line-width" => AttributeValue::Integer(300),
        "text-opacity" => AttributeValue::Integer(255),
        "see-through" | "text-shadow" | "enchanted" => AttributeValue::Boolean(false),
        "display-type" => AttributeValue::ItemDisplayType(ItemDisplayType::None),
        _ => return None,
    })
}

/// The example value written for a disabled entry.
fn sample(def: &AttributeDef) -> AttributeValue {
    match def.name {
        "yaw" | "pitch" => AttributeValue::Float(0.0),
        "brightness" => AttributeValue::Brightness { block: 15, sky: 15 },
        "glow-color" | "leather-color" => AttributeValue::Rgba(Rgba::new(255, 128, 255, 255)),
        "skull-texture" => AttributeValue::Text("{player}".to_owned()),
        _ => builtin(DisplayKind::Text, def).unwrap_or(AttributeValue::Float(0.0)),
    }
}

fn comment(def: &AttributeDef) -> &'static str {
    match def.name {
        "billboard" => {
            "How the display turns towards the player: CENTER, VERTICAL, HORIZONTAL, FIXED"
        }
        "scale" => "Size (1 = normal), each value above 0 and at most 100",
        "translation" => "Offset from the location, each value above -8 and at most 8",
        "yaw" => "Rotation override in degrees, -180 to 180 (off by default)",
        "pitch" => "Rotation override in degrees, -90 to 90 (off by default)",
        "brightness" => "Fixed light level, block-light and sky-light 0 to 15 (off by default)",
        "shadow-radius" => "Radius of the shadow circle, 0 to 32 (0 = none)",
        "shadow-strength" => "Opacity of the shadow circle (1 = normal, above 7 = black)",
        "alignment" => "Text alignment: LEFT, CENTER, RIGHT",
        "background-color" => "Colour behind the text (red, green, blue, alpha 0 to 255)",
        "line-width" => "Width in pixels before the text wraps",
        "text-opacity" => "Opacity of the text, 0 to 255",
        "see-through" => "Whether the text shows through blocks",
        "text-shadow" => "Whether the text has a shadow",
        "glow-color" => "Colour of the glow outline (off by default)",
        "display-type" => {
            "How the item is rendered: NONE, THIRD_PERSON_LEFT_HAND, THIRD_PERSON_RIGHT_HAND, FIRST_PERSON_LEFT_HAND, FIRST_PERSON_RIGHT_HAND, HEAD, GUI, GROUND, FIXED"
        }
        "enchanted" => "Whether the item has the enchantment glint",
        "leather-color" => "Colour of dyeable items (off by default)",
        "skull-texture" => {
            "Texture of player heads: player name, UUID, Base64, {player} or HEADDATABASE_<id> (off by default)"
        }
        _ => "",
    }
}

/// The text of the default `attribute-defaults.yml`, written on the first start. It describes
/// the built-in defaults, so loading it changes nothing.
#[must_use]
pub fn default_yaml() -> String {
    let mut out = String::from(
        "# Default attribute values for new displays (/dh displays).\n\
         # enabled: true  - new displays get this value and `reset-attribute` restores it.\n\
         # enabled: false - the attribute is left at its built-in default.\n\
         # Existing displays are not changed when this file changes.\n\
         display:\n",
    );
    for kind in DisplayKind::ALL {
        out.push_str(&format!("  {}:\n", kind.name()));
        for def in attributes_of(kind) {
            let value = builtin(kind, def);
            let enabled = value.is_some();
            let shown = value.unwrap_or_else(|| sample(def));
            let (type_id, node) = encode_value(&shown);
            out.push_str(&format!("    # {}\n", comment(def)));
            out.push_str(&format!("    {}:\n", def.name));
            out.push_str(&format!("      enabled: {enabled}\n"));
            out.push_str(&format!("      value-type: {type_id}\n"));
            out.push_str("      value:");
            push_value(&mut out, &node, 8);
        }
    }
    out
}

fn push_value(out: &mut String, v: &Value, indent: usize) {
    match v {
        Value::Mapping(m) => {
            out.push('\n');
            for (k, x) in m {
                out.push_str(&" ".repeat(indent));
                out.push_str(&format!("{}: {}\n", k.as_str().unwrap_or(""), scalar(x)));
            }
        }
        other => {
            out.push(' ');
            out.push_str(&scalar(other));
            out.push('\n');
        }
    }
}

fn scalar(v: &Value) -> String {
    match v {
        Value::String(s) => format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        _ => "null".to_owned(),
    }
}

/// The loaded defaults: the enabled entries of the file, per kind.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AttributeDefaults {
    configured: BTreeMap<(DisplayKind, String), AttributeValue>,
}

impl AttributeDefaults {
    /// Defaults with no file entries: the built-in values.
    #[must_use]
    pub fn builtin_only() -> Self {
        Self::default()
    }

    /// Reads the file text; problems are returned as warnings and the entry is ignored.
    #[must_use]
    pub fn parse(text: &str) -> (AttributeDefaults, Vec<String>) {
        let mut out = AttributeDefaults::default();
        let mut warnings = Vec::new();
        let root: Value = match serde_yaml_ng::from_str(text) {
            Ok(v) => v,
            Err(e) => {
                return (
                    out,
                    vec![format!(
                        "{FILE_NAME} is not valid YAML ({e}); using the built-in defaults"
                    )],
                );
            }
        };
        let Some(Value::Mapping(display)) = root.get("display") else {
            warnings.push(format!(
                "{FILE_NAME} has no `display` section; using the built-in defaults"
            ));
            return (out, warnings);
        };
        for kind in DisplayKind::ALL {
            let section = display
                .iter()
                .find(|(k, _)| {
                    k.as_str()
                        .is_some_and(|k| k.eq_ignore_ascii_case(kind.name()))
                })
                .map(|(_, v)| v);
            let Some(Value::Mapping(entries)) = section else {
                warnings.push(format!(
                    "no attribute defaults for {} displays; using the built-in ones",
                    kind.name()
                ));
                continue;
            };
            for (k, node) in entries {
                let Some(name) = k.as_str() else {
                    warnings.push("an attribute name in the defaults is not text".to_owned());
                    continue;
                };
                let Some(def) = super::attribute(name) else {
                    warnings.push(format!("unknown attribute `{name}` in the defaults"));
                    continue;
                };
                if !def.kinds.contains(&kind) {
                    warnings.push(format!(
                        "attribute `{name}` is not applicable to {} displays",
                        kind.name()
                    ));
                    continue;
                }
                let enabled = node
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if !enabled {
                    continue;
                }
                match decode_attribute(name, node) {
                    Ok(Some(v)) => {
                        out.configured.insert((kind, def.name.to_owned()), v);
                    }
                    Ok(None) => {}
                    Err(e) => warnings.push(format!("default of `{name}`: {e}")),
                }
            }
        }
        (out, warnings)
    }

    /// The default value of an attribute for a kind; `None` is "not set".
    #[must_use]
    pub fn value_for(&self, kind: DisplayKind, def: &AttributeDef) -> Option<AttributeValue> {
        self.configured
            .get(&(kind, def.name.to_owned()))
            .cloned()
            .or_else(|| builtin(kind, def))
    }

    /// Gives a new display every default it does not have yet.
    pub fn apply_new(&self, display: &mut DisplayHologram) {
        for def in attributes_of(display.kind) {
            if display.attr(def.name).is_some() {
                continue;
            }
            if let Some(v) = self.value_for(display.kind, def) {
                display.set_attr(def.name, v);
            }
        }
    }

    /// Restores one attribute to its default (unsets it when the default is "not set").
    pub fn reset(&self, display: &mut DisplayHologram, def: &AttributeDef) {
        match self.value_for(display.kind, def) {
            Some(v) => display.set_attr(def.name, v),
            None => {
                display.unset_attr(def.name);
            }
        }
    }

    /// How many file entries are in use.
    #[must_use]
    pub fn len(&self) -> usize {
        self.configured.len()
    }

    /// Whether no file entry is in use.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.configured.is_empty()
    }
}

/// Every attribute name that has a built-in default for some kind (used by tests and docs).
#[must_use]
pub fn attributes_with_builtin_default() -> Vec<&'static str> {
    ATTRIBUTES
        .iter()
        .filter(|a| {
            DisplayKind::ALL
                .iter()
                .any(|k| a.kinds.contains(k) && builtin(*k, a).is_some())
        })
        .map(|a| a.name)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Location;

    fn disp(kind: DisplayKind) -> DisplayHologram {
        DisplayHologram::new("d", kind, Location::new("w", 0.0, 0.0, 0.0))
    }

    #[test]
    fn the_generated_file_parses_to_exactly_the_builtin_defaults() {
        let text = default_yaml();
        let (defaults, warnings) = AttributeDefaults::parse(&text);
        assert!(warnings.is_empty(), "{warnings:?}\n{text}");
        // 11 enabled text entries, 8 enabled item entries, 5 enabled block entries.
        assert_eq!(defaults.len(), 11 + 7 + 5, "{text}");
        for kind in DisplayKind::ALL {
            for def in attributes_of(kind) {
                assert_eq!(
                    defaults.value_for(kind, def),
                    builtin(kind, def),
                    "{kind:?} {}",
                    def.name
                );
            }
        }
    }

    #[test]
    fn new_displays_get_the_enabled_defaults_only() {
        let (defaults, _) = AttributeDefaults::parse(&default_yaml());
        let mut t = disp(DisplayKind::Text);
        defaults.apply_new(&mut t);
        let names: Vec<&str> = t.attributes.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "billboard",
                "scale",
                "translation",
                "shadow-radius",
                "shadow-strength",
                "alignment",
                "background-color",
                "line-width",
                "text-opacity",
                "see-through",
                "text-shadow"
            ]
        );
        assert_eq!(
            t.attr("billboard"),
            Some(&AttributeValue::Billboard(Billboard::Center))
        );
        assert_eq!(
            t.attr("background-color"),
            Some(&AttributeValue::Rgba(Rgba::new(0, 0, 0, 64)))
        );
        assert!(t.attr("yaw").is_none() && t.attr("brightness").is_none());

        let mut i = disp(DisplayKind::Item);
        defaults.apply_new(&mut i);
        assert_eq!(
            i.attr("billboard"),
            Some(&AttributeValue::Billboard(Billboard::Fixed))
        );
        assert_eq!(
            i.attr("display-type"),
            Some(&AttributeValue::ItemDisplayType(ItemDisplayType::None))
        );
        assert_eq!(i.attr("enchanted"), Some(&AttributeValue::Boolean(false)));
        assert!(i.attr("glow-color").is_none() && i.attr("skull-texture").is_none());

        let mut b = disp(DisplayKind::Block);
        defaults.apply_new(&mut b);
        assert_eq!(b.attributes.len(), 5);
        assert!(b.attr("alignment").is_none());
    }

    #[test]
    fn apply_new_keeps_values_that_are_already_set() {
        let mut t = disp(DisplayKind::Text);
        t.set_attr("scale", AttributeValue::Vector3f([5.0; 3]));
        AttributeDefaults::builtin_only().apply_new(&mut t);
        assert_eq!(t.attr("scale"), Some(&AttributeValue::Vector3f([5.0; 3])));
    }

    #[test]
    fn a_configured_default_overrides_and_reset_restores_it() {
        let text = "display:\n  TEXT:\n    scale:\n      enabled: true\n      value-type: vector3f\n      value: {x: 2, y: 2, z: 2}\n    yaw:\n      enabled: true\n      value-type: float\n      value: 45\n    line-width:\n      enabled: false\n      value-type: integer\n      value: 999\n";
        let (defaults, warnings) = AttributeDefaults::parse(text);
        assert_eq!(warnings.len(), 2, "{warnings:?}"); // ITEM and BLOCK sections missing
        let mut t = disp(DisplayKind::Text);
        defaults.apply_new(&mut t);
        assert_eq!(t.attr("scale"), Some(&AttributeValue::Vector3f([2.0; 3])));
        assert_eq!(t.attr("yaw"), Some(&AttributeValue::Float(45.0)));
        assert_eq!(t.attr("line-width"), Some(&AttributeValue::Integer(300)));

        let scale = crate::model::display::attribute("scale").unwrap();
        t.set_attr("scale", AttributeValue::Vector3f([9.0; 3]));
        defaults.reset(&mut t, scale);
        assert_eq!(t.attr("scale"), Some(&AttributeValue::Vector3f([2.0; 3])));
        let yaw = crate::model::display::attribute("yaw").unwrap();
        AttributeDefaults::builtin_only().reset(&mut t, yaw);
        assert!(
            t.attr("yaw").is_none(),
            "an unset default removes the attribute"
        );
    }

    #[test]
    fn reset_of_an_unset_attribute_with_no_default_is_a_no_op() {
        let mut t = disp(DisplayKind::Item);
        let glow = crate::model::display::attribute("glow-color").unwrap();
        AttributeDefaults::builtin_only().reset(&mut t, glow);
        assert!(t.attributes.is_empty());
    }

    #[test]
    fn bad_entries_are_reported_and_skipped() {
        let text = "display:\n  TEXT:\n    nope: {enabled: true, value-type: float, value: 1}\n    enchanted: {enabled: true, value-type: boolean, value: true}\n    scale: {enabled: true, value-type: float, value: 1}\n    yaw: {enabled: true, value-type: float, value: oops}\n    pitch: {enabled: true, value-type: float}\n  ITEM: {}\n  BLOCK: 5\n";
        let (defaults, warnings) = AttributeDefaults::parse(text);
        assert!(defaults.is_empty(), "{defaults:?}");
        assert_eq!(warnings.len(), 6, "{warnings:#?}");
    }

    #[test]
    fn broken_files_give_the_builtin_defaults() {
        for text in ["", "[[[", "display: 5", "other: 1"] {
            let (d, w) = AttributeDefaults::parse(text);
            assert!(d.is_empty() && !w.is_empty(), "{text:?}");
        }
        let s = crate::model::display::attribute("scale").unwrap();
        let (d, _) = AttributeDefaults::parse("[[[");
        assert_eq!(
            d.value_for(DisplayKind::Text, s),
            Some(AttributeValue::Vector3f([1.0; 3]))
        );
    }

    #[test]
    fn kind_names_in_the_file_ignore_case() {
        let text = "display:\n  text:\n    scale: {enabled: true, value-type: vector3f, value: {x: 3, y: 3, z: 3}}\n";
        let (d, _) = AttributeDefaults::parse(text);
        let s = crate::model::display::attribute("scale").unwrap();
        assert_eq!(
            d.value_for(DisplayKind::Text, s),
            Some(AttributeValue::Vector3f([3.0; 3]))
        );
        assert_eq!(
            d.value_for(DisplayKind::Item, s),
            Some(AttributeValue::Vector3f([1.0; 3]))
        );
    }

    #[test]
    fn builtin_defaults_cover_the_documented_set() {
        let mut names = attributes_with_builtin_default();
        names.sort_unstable();
        assert_eq!(names.len(), 13);
        for off in [
            "yaw",
            "pitch",
            "brightness",
            "glow-color",
            "leather-color",
            "skull-texture",
        ] {
            assert!(!names.contains(&off), "{off}");
        }
    }
}
