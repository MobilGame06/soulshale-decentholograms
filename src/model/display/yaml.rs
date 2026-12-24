//! The `displays/<name>.yml` file form (FEATURES 4.2) and the typed attribute value encoding
//! shared with `attribute-defaults.yml`.
//!
//! ```yaml
//! type: TEXT
//! location: {world: world, x: 0.5, y: 64.0, z: 0.5, yaw: 0.0, pitch: 0.0}
//! settings: {enabled: true, display-range: 256.0, update-interval: 20}
//! attributes:
//!   scale: {value-type: vector3f, value: {x: 1.0, y: 1.0, z: 1.0}}
//! pages: [{lines: ["Hello"]}]
//! ```

use serde_yaml_ng::{Mapping, Value};

use super::value::{Alignment, Billboard, Chroma, ItemDisplayType, Rgba, f32_to_f64};
use super::{
    AttributeValue, DisplayHologram, DisplayKind, DisplaySettings, ValueType, attr, attribute,
};
use crate::model::Location;

fn key(s: &str) -> Value {
    Value::String(s.to_owned())
}

fn num(v: f64) -> Value {
    serde_yaml_ng::to_value(v).unwrap_or(Value::Null)
}

fn int(v: i64) -> Value {
    Value::Number(v.into())
}

fn get<'a>(map: &'a Mapping, name: &str) -> Option<&'a Value> {
    map.get(name)
}

fn as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|f| f.is_finite()),
        Value::String(s) => s.trim().parse::<f64>().ok().filter(|f| f.is_finite()),
        _ => None,
    }
}

fn as_i64(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64)),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn as_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn clamp_u8(v: i64) -> u8 {
    v.clamp(0, 255) as u8
}

/// Encodes a value as `(value-type, value)`.
#[must_use]
pub fn encode_value(v: &AttributeValue) -> (&'static str, Value) {
    let f = |x: f32| num(f32_to_f64(x));
    let value = match v {
        AttributeValue::Billboard(b) => key(b.name()),
        AttributeValue::Vector3f([x, y, z]) => {
            let mut m = Mapping::new();
            m.insert(key("x"), f(*x));
            m.insert(key("y"), f(*y));
            m.insert(key("z"), f(*z));
            Value::Mapping(m)
        }
        AttributeValue::Float(x) => f(*x),
        AttributeValue::Integer(i) => int(i64::from(*i)),
        AttributeValue::Boolean(b) => Value::Bool(*b),
        AttributeValue::Text(s) => Value::String(s.clone()),
        AttributeValue::Brightness { block, sky } => {
            let mut m = Mapping::new();
            m.insert(key("block-light"), int(i64::from(*block)));
            m.insert(key("sky-light"), int(i64::from(*sky)));
            Value::Mapping(m)
        }
        AttributeValue::Rgba(c) => {
            let mut m = Mapping::new();
            m.insert(key("red"), int(i64::from(c.r)));
            m.insert(key("green"), int(i64::from(c.g)));
            m.insert(key("blue"), int(i64::from(c.b)));
            m.insert(key("alpha"), int(i64::from(c.a)));
            Value::Mapping(m)
        }
        AttributeValue::TextAlignment(a) => key(a.name()),
        AttributeValue::ItemDisplayType(t) => key(t.name()),
        AttributeValue::Chroma(c) => {
            let mut m = Mapping::new();
            m.insert(key("period"), int(i64::from(c.period)));
            if let Some(a) = c.alpha {
                m.insert(key("alpha"), int(i64::from(a)));
            }
            if let Some(s) = c.saturation {
                m.insert(key("saturation"), int(i64::from(s)));
            }
            if let Some(x) = c.value {
                m.insert(key("value"), int(i64::from(x)));
            }
            Value::Mapping(m)
        }
    };
    (v.value_type().id(), value)
}

fn vec3(v: &Value) -> Result<[f32; 3], String> {
    let Value::Mapping(m) = v else {
        return Err("expected a map with x, y and z".to_owned());
    };
    let c = |n: &str| match get(m, n) {
        None | Some(Value::Null) => Ok(0.0),
        Some(x) => as_f64(x)
            .map(|f| f as f32)
            .filter(|f| f.is_finite())
            .ok_or_else(|| format!("`{n}` is not a number")),
    };
    Ok([c("x")?, c("y")?, c("z")?])
}

fn mapping<'a>(v: &'a Value, what: &str) -> Result<&'a Mapping, String> {
    match v {
        Value::Mapping(m) => Ok(m),
        _ => Err(format!("expected a map for {what}")),
    }
}

/// Decodes a typed value.
///
/// # Errors
/// A message when the type is unknown or the value does not fit the type.
pub fn decode_value(type_id: &str, v: &Value) -> Result<AttributeValue, String> {
    let Some(t) = ValueType::from_id(type_id) else {
        return Err(format!("unknown value type `{type_id}`"));
    };
    let text = |v: &Value| as_text(v).ok_or_else(|| "expected a text".to_owned());
    match t {
        ValueType::Billboard => {
            let s = text(v)?;
            Billboard::parse(&s)
                .map(AttributeValue::Billboard)
                .ok_or_else(|| format!("unknown billboard `{s}`"))
        }
        ValueType::Vector3f => vec3(v).map(AttributeValue::Vector3f),
        ValueType::Float => as_f64(v)
            .map(|f| f as f32)
            .filter(|f| f.is_finite())
            .map(AttributeValue::Float)
            .ok_or_else(|| "expected a number".to_owned()),
        ValueType::Integer => as_i64(v)
            .and_then(|i| i32::try_from(i).ok())
            .map(AttributeValue::Integer)
            .ok_or_else(|| "expected an integer".to_owned()),
        ValueType::Boolean => match v {
            Value::Bool(b) => Ok(AttributeValue::Boolean(*b)),
            Value::String(s) if s.eq_ignore_ascii_case("true") => Ok(AttributeValue::Boolean(true)),
            Value::String(s) if s.eq_ignore_ascii_case("false") => {
                Ok(AttributeValue::Boolean(false))
            }
            _ => Err("expected true or false".to_owned()),
        },
        ValueType::Text => text(v).map(AttributeValue::Text),
        ValueType::Brightness => {
            let m = mapping(v, "brightness")?;
            let light = |n: &str| match get(m, n) {
                None | Some(Value::Null) => Ok(0u8),
                Some(x) => as_i64(x)
                    .map(|i| i.clamp(0, 15) as u8)
                    .ok_or_else(|| format!("`{n}` is not an integer")),
            };
            Ok(AttributeValue::Brightness {
                block: light("block-light")?,
                sky: light("sky-light")?,
            })
        }
        ValueType::Rgba => {
            let m = mapping(v, "rgba")?;
            let c = |n: &str, default: Option<u8>| match get(m, n) {
                None | Some(Value::Null) => default.ok_or_else(|| format!("`{n}` is missing")),
                Some(x) => as_i64(x)
                    .map(clamp_u8)
                    .ok_or_else(|| format!("`{n}` is not an integer")),
            };
            Ok(AttributeValue::Rgba(Rgba::new(
                c("red", None)?,
                c("green", None)?,
                c("blue", None)?,
                c("alpha", Some(255))?,
            )))
        }
        ValueType::TextAlignment => {
            let s = text(v)?;
            Alignment::parse(&s)
                .map(AttributeValue::TextAlignment)
                .ok_or_else(|| format!("unknown alignment `{s}`"))
        }
        ValueType::ItemDisplayType => {
            let s = text(v)?;
            ItemDisplayType::parse(&s)
                .map(AttributeValue::ItemDisplayType)
                .ok_or_else(|| format!("unknown item display type `{s}`"))
        }
        ValueType::Chroma => {
            let m = mapping(v, "chroma")?;
            let opt = |n: &str, max: i64| match get(m, n) {
                None | Some(Value::Null) => Ok(None),
                Some(x) => as_i64(x)
                    .map(|i| Some(i.clamp(0, max) as u8))
                    .ok_or_else(|| format!("`{n}` is not an integer")),
            };
            let period = match get(m, "period") {
                None | Some(Value::Null) => Chroma::DEFAULT_PERIOD,
                Some(x) => as_i64(x)
                    .map(|i| i.clamp(1, 200) as u32)
                    .ok_or_else(|| "`period` is not an integer".to_owned())?,
            };
            Ok(AttributeValue::Chroma(Chroma {
                period,
                alpha: opt("alpha", 255)?,
                saturation: opt("saturation", 100)?,
                value: opt("value", 100)?,
            }))
        }
    }
}

/// Decodes a `{value-type, value}` node for an attribute and checks that the attribute accepts
/// the type. `Ok(None)` for a `null` value.
///
/// # Errors
/// A message for the log.
pub fn decode_attribute(def_name: &str, node: &Value) -> Result<Option<AttributeValue>, String> {
    let def = attribute(def_name).ok_or_else(|| format!("unknown attribute `{def_name}`"))?;
    let m = mapping(node, "the attribute")?;
    let type_id = get(m, "value-type")
        .and_then(as_text)
        .ok_or_else(|| "`value-type` is missing".to_owned())?;
    let raw = get(m, "value").ok_or_else(|| "`value` is missing".to_owned())?;
    if matches!(raw, Value::Null) {
        return Ok(None);
    }
    let value = decode_value(&type_id, raw)?;
    if !attr::accepts(def, &value) {
        return Err(format!(
            "value type `{type_id}` does not fit attribute `{}`",
            def.name
        ));
    }
    Ok(Some(value))
}

/// Encodes an attribute as its `{value-type, value}` node.
#[must_use]
pub fn encode_attribute(v: &AttributeValue) -> Value {
    let (type_id, value) = encode_value(v);
    let mut m = Mapping::new();
    m.insert(key("value-type"), key(type_id));
    m.insert(key("value"), value);
    Value::Mapping(m)
}

/// The result of reading a display file.
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    /// The display.
    pub display: DisplayHologram,
    /// Things that were skipped.
    pub warnings: Vec<String>,
}

fn parse_location(v: Option<&Value>) -> Result<Location, String> {
    let m = mapping(v.ok_or("`location` is missing")?, "`location`")?;
    let world = get(m, "world")
        .and_then(as_text)
        .filter(|w| !w.is_empty())
        .ok_or("`location.world` is missing")?;
    let c = |n: &str, required: bool| match get(m, n) {
        None | Some(Value::Null) if !required => Ok(0.0),
        None | Some(Value::Null) => Err(format!("`location.{n}` is missing")),
        Some(x) => as_f64(x).ok_or_else(|| format!("`location.{n}` is not a number")),
    };
    Ok(Location {
        world,
        x: c("x", true)?,
        y: c("y", true)?,
        z: c("z", true)?,
        yaw: c("yaw", false)?,
        pitch: c("pitch", false)?,
    })
}

fn parse_settings(v: Option<&Value>, warnings: &mut Vec<String>) -> DisplaySettings {
    let mut s = DisplaySettings::default();
    let Some(Value::Mapping(m)) = v else {
        return s;
    };
    if let Some(Value::Bool(b)) = get(m, "enabled") {
        s.enabled = *b;
    }
    if let Some(r) = get(m, "display-range") {
        match as_f64(r) {
            Some(f) if f > 0.0 => s.display_range = f,
            _ => warnings.push("settings.display-range is invalid; using 256".to_owned()),
        }
    }
    if let Some(i) = get(m, "update-interval") {
        match as_i64(i)
            .and_then(|i| u32::try_from(i).ok())
            .filter(|i| *i >= 1)
        {
            Some(i) => s.update_interval = i,
            None => warnings.push("settings.update-interval is invalid; using 20".to_owned()),
        }
    }
    s
}

/// Reads a display file. `name` is the file stem.
///
/// # Errors
/// A message when the file is not YAML or misses a required part (`type`, `location`, the
/// content of its type); such a file is skipped by the caller.
pub fn parse_display(name: &str, text: &str) -> Result<Parsed, String> {
    let root: Value = serde_yaml_ng::from_str(text).map_err(|e| format!("not valid YAML: {e}"))?;
    let root = mapping(&root, "the file")?;
    let mut warnings = Vec::new();
    let kind_text = get(root, "type")
        .and_then(as_text)
        .ok_or("`type` is missing")?;
    let kind =
        DisplayKind::parse(&kind_text).ok_or_else(|| format!("unknown type `{kind_text}`"))?;
    let location = parse_location(get(root, "location"))?;
    let mut display = DisplayHologram::new(name, kind, location);
    display.settings = parse_settings(get(root, "settings"), &mut warnings);

    match kind {
        DisplayKind::Text => {
            let pages = match get(root, "pages") {
                Some(Value::Sequence(p)) if !p.is_empty() => p,
                _ => return Err("a text display needs at least one page".to_owned()),
            };
            let Value::Mapping(page) = &pages[0] else {
                return Err("the first page is not a map".to_owned());
            };
            let Some(Value::Sequence(lines)) = get(page, "lines") else {
                return Err("the first page has no `lines`".to_owned());
            };
            display.lines = lines
                .iter()
                .map(|l| as_text(l).unwrap_or_default())
                .collect();
        }
        DisplayKind::Item => {
            display.item = Some(
                get(root, "item")
                    .and_then(as_text)
                    .filter(|s| !s.is_empty())
                    .ok_or("an item display needs an `item`")?,
            );
        }
        DisplayKind::Block => {
            display.block = Some(
                get(root, "block")
                    .and_then(as_text)
                    .filter(|s| !s.is_empty())
                    .ok_or("a block display needs a `block`")?,
            );
        }
    }

    if let Some(Value::Mapping(attrs)) = get(root, "attributes") {
        for (k, node) in attrs {
            let Some(attr_name) = k.as_str() else {
                warnings.push("an attribute name is not text; skipped".to_owned());
                continue;
            };
            let Some(def) = attribute(attr_name) else {
                warnings.push(format!("unknown attribute `{attr_name}`; skipped"));
                continue;
            };
            if !def.kinds.contains(&kind) {
                warnings.push(format!(
                    "attribute `{attr_name}` does not apply to {} displays; skipped",
                    kind.name()
                ));
                continue;
            }
            match decode_attribute(attr_name, node) {
                Ok(Some(v)) => display.set_attr(def.name, v),
                Ok(None) => {}
                Err(e) => warnings.push(format!("attribute `{attr_name}`: {e}; skipped")),
            }
        }
    }
    Ok(Parsed { display, warnings })
}

/// Writes a display file.
///
/// # Errors
/// A message when serialisation fails (cannot happen for valid data).
pub fn serialize_display(d: &DisplayHologram) -> Result<String, String> {
    let mut root = Mapping::new();
    root.insert(key("type"), key(d.kind.name()));

    let mut loc = Mapping::new();
    loc.insert(key("world"), key(&d.location.world));
    loc.insert(key("x"), num(d.location.x));
    loc.insert(key("y"), num(d.location.y));
    loc.insert(key("z"), num(d.location.z));
    loc.insert(key("yaw"), num(f32_to_f64(d.location.yaw as f32)));
    loc.insert(key("pitch"), num(f32_to_f64(d.location.pitch as f32)));
    root.insert(key("location"), Value::Mapping(loc));

    let mut settings = Mapping::new();
    settings.insert(key("enabled"), Value::Bool(d.settings.enabled));
    settings.insert(key("display-range"), num(d.settings.display_range));
    settings.insert(
        key("update-interval"),
        int(i64::from(d.settings.update_interval)),
    );
    root.insert(key("settings"), Value::Mapping(settings));

    let mut attrs = Mapping::new();
    let mut ordered: Vec<&(String, AttributeValue)> = d.attributes.iter().collect();
    ordered.sort_by_key(|(n, _)| {
        super::ATTRIBUTES
            .iter()
            .position(|a| a.name == n)
            .unwrap_or(usize::MAX)
    });
    for (n, v) in ordered {
        attrs.insert(key(n), encode_attribute(v));
    }
    root.insert(key("attributes"), Value::Mapping(attrs));

    match d.kind {
        DisplayKind::Text => {
            let mut page = Mapping::new();
            page.insert(
                key("lines"),
                Value::Sequence(d.lines.iter().map(|l| key(l)).collect()),
            );
            root.insert(key("pages"), Value::Sequence(vec![Value::Mapping(page)]));
        }
        DisplayKind::Item => {
            root.insert(key("item"), key(d.item.as_deref().unwrap_or("")));
        }
        DisplayKind::Block => {
            root.insert(key("block"), key(d.block.as_deref().unwrap_or("")));
        }
    }
    serde_yaml_ng::to_string(&Value::Mapping(root)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::display::ATTRIBUTES;

    fn sample(kind: DisplayKind) -> DisplayHologram {
        let mut d = DisplayHologram::new("shop", kind, Location::new("world", 1.5, 64.0, -2.25));
        d.location.yaw = 90.0;
        d.location.pitch = -12.5;
        d.settings = DisplaySettings {
            enabled: false,
            display_range: 100.0,
            update_interval: 7,
        };
        match kind {
            DisplayKind::Text => {
                d.lines = vec!["&6Hello: #1".into(), String::new(), "x # y".into()]
            }
            DisplayKind::Item => d.item = Some("minecraft:diamond_sword".into()),
            DisplayKind::Block => d.block = Some("minecraft:oak_stairs".into()),
        }
        d
    }

    fn every_value(def: &super::super::AttributeDef) -> AttributeValue {
        match def.value_type {
            ValueType::Billboard => AttributeValue::Billboard(Billboard::Vertical),
            ValueType::Vector3f => AttributeValue::Vector3f([0.1, 2.5, -3.0]),
            ValueType::Float => AttributeValue::Float(0.3),
            ValueType::Integer => AttributeValue::Integer(123),
            ValueType::Boolean => AttributeValue::Boolean(true),
            ValueType::Text => AttributeValue::Text("Notch".into()),
            ValueType::Brightness => AttributeValue::Brightness { block: 4, sky: 9 },
            ValueType::Rgba => AttributeValue::Rgba(Rgba::new(1, 2, 3, 4)),
            ValueType::TextAlignment => AttributeValue::TextAlignment(Alignment::Right),
            ValueType::ItemDisplayType => AttributeValue::ItemDisplayType(ItemDisplayType::Gui),
            ValueType::Chroma => AttributeValue::Chroma(Chroma::default()),
        }
    }

    #[test]
    fn every_kind_round_trips_with_every_attribute() {
        for kind in DisplayKind::ALL {
            let mut d = sample(kind);
            for def in ATTRIBUTES.iter().filter(|a| a.kinds.contains(&kind)) {
                d.set_attr(def.name, every_value(def));
            }
            let text = serialize_display(&d).unwrap();
            let back = parse_display("shop", &text).unwrap();
            assert!(back.warnings.is_empty(), "{kind:?}: {:?}", back.warnings);
            let mut want = d.clone();
            let mut got = back.display;
            want.attributes.sort_by(|a, b| a.0.cmp(&b.0));
            got.attributes.sort_by(|a, b| a.0.cmp(&b.0));
            assert_eq!(got, want, "{kind:?}");
        }
    }

    #[test]
    fn chroma_round_trips_on_colour_attributes() {
        let mut d = sample(DisplayKind::Block);
        let c = Chroma {
            period: 9,
            alpha: Some(200),
            saturation: None,
            value: Some(10),
        };
        d.set_attr("glow-color", AttributeValue::Chroma(c));
        let back = parse_display("shop", &serialize_display(&d).unwrap()).unwrap();
        assert_eq!(
            back.display.attr("glow-color"),
            Some(&AttributeValue::Chroma(c))
        );
    }

    #[test]
    fn written_layout_is_the_documented_one() {
        let mut d = sample(DisplayKind::Text);
        d.set_attr("scale", AttributeValue::Vector3f([1.0; 3]));
        d.set_attr(
            "background-color",
            AttributeValue::Rgba(Rgba::new(0, 0, 0, 64)),
        );
        let text = serialize_display(&d).unwrap();
        let expected = "type: TEXT\nlocation:\n  world: world\n  x: 1.5\n  y: 64.0\n  z: -2.25\n  yaw: 90.0\n  pitch: -12.5\nsettings:\n  enabled: false\n  display-range: 100.0\n  update-interval: 7\nattributes:\n  scale:\n    value-type: vector3f\n    value:\n      x: 1.0\n      y: 1.0\n      z: 1.0\n  background-color:\n    value-type: rgba\n    value:\n      red: 0\n      green: 0\n      blue: 0\n      alpha: 64\npages:\n- lines:\n  - '&6Hello: #1'\n  - ''\n  - 'x # y'\n";
        assert_eq!(text, expected);
    }

    #[test]
    fn a_hand_written_original_file_loads() {
        let text = r#"
type: TEXT
location:
  world: world
  x: 10
  y: 70
  z: -5
  yaw: 0
  pitch: 0
settings:
  enabled: true
  display-range: 256.0
  update-interval: 20
attributes:
  billboard:
    value-type: billboard_constraints
    value: CENTER
  scale:
    value-type: vector3f
    value:
      x: 1
      y: 1
      z: 1
  brightness:
    value-type: brightness
    value:
      block-light: 15
      sky-light: 15
  background-color:
    value-type: chroma
    value:
      period: 20
      alpha: 255
pages:
  - lines:
      - "Welcome <#ff0000>to the server"
      - "%player_name%"
"#;
        let p = parse_display("welcome", text).unwrap();
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        let d = p.display;
        assert_eq!(d.kind, DisplayKind::Text);
        assert_eq!(
            (d.location.x, d.location.y, d.location.z),
            (10.0, 70.0, -5.0)
        );
        assert_eq!(d.lines.len(), 2);
        assert_eq!(
            d.attr("billboard"),
            Some(&AttributeValue::Billboard(Billboard::Center))
        );
        assert_eq!(
            d.attr("brightness"),
            Some(&AttributeValue::Brightness { block: 15, sky: 15 })
        );
        assert_eq!(
            d.attr("background-color"),
            Some(&AttributeValue::Chroma(Chroma {
                period: 20,
                alpha: Some(255),
                saturation: None,
                value: None
            }))
        );
    }

    #[test]
    fn missing_optional_parts_use_the_defaults() {
        let p = parse_display(
            "a",
            "type: block\nlocation: {world: w, x: 0, y: 0, z: 0}\nblock: minecraft:stone\n",
        )
        .unwrap();
        assert_eq!(p.display.settings, DisplaySettings::default());
        assert!(p.display.attributes.is_empty());
        assert_eq!(p.display.location.yaw, 0.0);
        assert_eq!(p.display.block.as_deref(), Some("minecraft:stone"));
    }

    #[test]
    fn broken_files_are_errors_not_panics() {
        let cases: &[(&str, &str)] = &[
            ("", "the file"),
            ("- a\n- b\n", "the file"),
            ("{{{{", "not valid YAML"),
            (
                "location: {world: w, x: 0, y: 0, z: 0}\n",
                "`type` is missing",
            ),
            (
                "type: SPHERE\nlocation: {world: w, x: 0, y: 0, z: 0}\n",
                "unknown type",
            ),
            ("type: TEXT\n", "`location` is missing"),
            ("type: TEXT\nlocation: {x: 0, y: 0, z: 0}\n", "world"),
            (
                "type: TEXT\nlocation: {world: w, x: a, y: 0, z: 0}\n",
                "`location.x`",
            ),
            (
                "type: TEXT\nlocation: {world: w, x: 0, y: 0, z: 0}\n",
                "at least one page",
            ),
            (
                "type: TEXT\nlocation: {world: w, x: 0, y: 0, z: 0}\npages: []\n",
                "at least one page",
            ),
            (
                "type: TEXT\nlocation: {world: w, x: 0, y: 0, z: 0}\npages: [1]\n",
                "not a map",
            ),
            (
                "type: TEXT\nlocation: {world: w, x: 0, y: 0, z: 0}\npages: [{}]\n",
                "no `lines`",
            ),
            (
                "type: ITEM\nlocation: {world: w, x: 0, y: 0, z: 0}\n",
                "needs an `item`",
            ),
            (
                "type: BLOCK\nlocation: {world: w, x: 0, y: 0, z: 0}\nblock: ''\n",
                "needs a `block`",
            ),
        ];
        for (text, want) in cases {
            let e = parse_display("x", text).unwrap_err();
            assert!(e.contains(want), "{text:?}: {e}");
        }
    }

    #[test]
    fn bad_attributes_are_skipped_with_a_warning() {
        let text = "type: ITEM\nlocation: {world: w, x: 0, y: 0, z: 0}\nitem: minecraft:stone\nattributes:\n  nope: {value-type: float, value: 1}\n  alignment: {value-type: text_alignment, value: LEFT}\n  scale: {value-type: float, value: 1}\n  yaw: {value-type: float, value: abc}\n  enchanted: {value-type: boolean, value: true}\n  display-type: {value-type: item_display_type, value: SIDEWAYS}\n  pitch: {value-type: mystery, value: 1}\n  glow-color: {value-type: rgba, value: {red: 1}}\n  leather-color: {value-type: rgba, value: null}\n  brightness: {value: 1}\n";
        let p = parse_display("x", text).unwrap();
        assert_eq!(p.display.attributes.len(), 1);
        assert_eq!(
            p.display.attr("enchanted"),
            Some(&AttributeValue::Boolean(true))
        );
        assert_eq!(p.warnings.len(), 8, "{:#?}", p.warnings);
    }

    #[test]
    fn out_of_range_loaded_values_are_clamped_or_defaulted() {
        let text = "type: TEXT\nlocation: {world: w, x: 0, y: 0, z: 0}\nsettings: {display-range: -4, update-interval: 0}\nattributes:\n  brightness: {value-type: brightness, value: {block-light: 99, sky-light: -3}}\n  background-color: {value-type: rgba, value: {red: 999, green: -1, blue: 5, alpha: 70000}}\npages: [{lines: [a, 5, true, null]}]\n";
        let p = parse_display("x", text).unwrap();
        assert_eq!(p.display.settings, DisplaySettings::default());
        assert_eq!(p.warnings.len(), 2);
        assert_eq!(
            p.display.attr("brightness"),
            Some(&AttributeValue::Brightness { block: 15, sky: 0 })
        );
        assert_eq!(
            p.display.attr("background-color"),
            Some(&AttributeValue::Rgba(Rgba::new(255, 0, 5, 255)))
        );
        assert_eq!(p.display.lines, vec!["a", "5", "true", ""]);
    }

    #[test]
    fn unicode_and_special_text_survive() {
        let mut d = sample(DisplayKind::Text);
        d.lines = vec![
            "Ünïcödé \u{1F600} \"quoted\" 'single'".into(),
            "line: with colon".into(),
            "multi\nline".into(),
            "- dash".into(),
            "  lead".into(),
        ];
        let back = parse_display("shop", &serialize_display(&d).unwrap()).unwrap();
        assert_eq!(back.display.lines, d.lines);
    }

    #[test]
    fn float_noise_is_not_written() {
        let mut d = sample(DisplayKind::Block);
        d.set_attr("scale", AttributeValue::Vector3f([0.1, 0.2, 0.3]));
        let text = serialize_display(&d).unwrap();
        assert!(
            text.contains("x: 0.1\n") && text.contains("y: 0.2\n") && text.contains("z: 0.3\n"),
            "{text}"
        );
    }

    #[test]
    fn huge_files_do_not_panic() {
        let mut d = sample(DisplayKind::Text);
        d.lines = (0..5000).map(|i| format!("line {i}")).collect();
        let back = parse_display("x", &serialize_display(&d).unwrap()).unwrap();
        assert_eq!(back.display.lines.len(), 5000);
    }

    #[test]
    fn integer_values_accept_whole_floats_only() {
        assert_eq!(
            decode_value("integer", &num(300.0)),
            Ok(AttributeValue::Integer(300))
        );
        assert!(decode_value("integer", &num(1.5)).is_err());
        assert!(decode_value("integer", &int(i64::MAX)).is_err());
        assert!(decode_value("boolean", &int(1)).is_err());
        assert_eq!(
            decode_value("boolean", &key("TRUE")),
            Ok(AttributeValue::Boolean(true))
        );
    }
}
