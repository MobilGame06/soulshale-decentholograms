//! The `<Hologram>` JSON of the editor contract (`docs/EDITOR-API.md`), mapped to and from the
//! model types, with the same limits the commands enforce.
//!
//! Keys of the hologram files that this crate does not know are not part of the JSON: they stay
//! in the file, because every save merges them back (`store::yaml::merge_unknown`), exactly like
//! a save after a command.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::commands::args::MAX_COORD;
use crate::commands::cx::{MAX_NAME_LEN, name_allowed};
use crate::config::Defaults;
use crate::model::{
    Action, ClickType, Facing, FlagSet, Hologram, Line, Location, Page, flags::Flag,
};

/// Range of the display and update range, as the commands and the loader clamp it.
pub const RANGE: (u32, u32) = (1, 64);
/// Range of the update interval in ticks.
pub const INTERVAL: (u32, u32) = (1, 1200);
/// Range of a line height.
pub const HEIGHT: (f64, f64) = (0.0, 2.5);
/// Range of a line offset.
pub const OFFSET: (f64, f64) = (-2.5, 2.5);
/// Most pages of one hologram.
pub const MAX_PAGES: usize = 100;
/// Most lines of one page.
pub const MAX_LINES: usize = 200;
/// Most actions of one click type of a page.
pub const MAX_ACTIONS: usize = 64;
/// Longest line content in bytes.
pub const MAX_CONTENT: usize = 4096;
/// Longest action argument in bytes.
pub const MAX_ARG: usize = 2048;
/// Longest permission node or world name in bytes.
pub const MAX_TEXT: usize = 256;

/// The action types of the catalog, with the argument name and a short help.
pub const ACTION_TYPES: &[(&str, &str, &str)] = &[
    ("MESSAGE", "text", "Send a message to the player."),
    ("COMMAND", "command", "Run a command as the player."),
    ("CONSOLE", "command", "Run a command from the console."),
    (
        "CONNECT",
        "server",
        "Send the player to another server of the network.",
    ),
    (
        "TELEPORT",
        "[world:]x:y:z[:yaw:pitch]",
        "Teleport the player to a position.",
    ),
    (
        "SOUND",
        "name[:volume[:pitch]]",
        "Play a sound to the player.",
    ),
    (
        "PERMISSION",
        "node",
        "Stop the actions after this one unless the player has the permission.",
    ),
    (
        "NEXT_PAGE",
        "[hologram]",
        "Show the next page (of this or another hologram).",
    ),
    (
        "PREV_PAGE",
        "[hologram]",
        "Show the previous page (of this or another hologram).",
    ),
    (
        "PAGE",
        "[hologram:]page",
        "Show a page by its number, starting at 1.",
    ),
    ("NONE", "", "Do nothing (a placeholder in the list)."),
];

/// The flags of the catalog with a short help.
pub const FLAG_HELP: &[(&str, &str)] = &[
    (
        "DISABLE_UPDATING",
        "Do not refresh placeholders and animations.",
    ),
    ("DISABLE_PLACEHOLDERS", "Show placeholders as written."),
    ("DISABLE_ANIMATIONS", "Show animations as written."),
    ("DISABLE_ACTIONS", "Clicks run no actions."),
];

/// One field error: where and what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    /// Path such as `pages[0].lines[2].height`.
    pub path: String,
    /// What is wrong.
    pub message: String,
}

impl FieldError {
    /// The JSON form.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({"path": self.path, "message": self.message})
    }
}

/// A hologram as JSON, with its revision.
#[must_use]
pub fn hologram_to_json(h: &Hologram, revision: u64) -> Value {
    let pages: Vec<Value> = h
        .pages
        .iter()
        .map(|p| {
            let lines: Vec<Value> = p
                .lines
                .iter()
                .map(|l| {
                    let mut o = Map::new();
                    o.insert("content".into(), json!(l.content));
                    o.insert("height".into(), json!(l.height));
                    o.insert("offsetX".into(), json!(l.offset_x));
                    o.insert("offsetZ".into(), json!(l.offset_z));
                    if let Some(f) = l.facing {
                        o.insert("facing".into(), json!(f.0));
                    }
                    o.insert(
                        "permission".into(),
                        json!(l.permission.clone().unwrap_or_default()),
                    );
                    o.insert("flags".into(), json!(l.flags.names()));
                    Value::Object(o)
                })
                .collect();
            let mut actions = Map::new();
            for ct in ClickType::ALL {
                let list: Vec<Value> = p
                    .actions
                    .get(&ct)
                    .map(|v| {
                        v.iter()
                            .map(|a| {
                                let (t, arg) = action_parts(a);
                                json!({"type": t, "arg": arg})
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                actions.insert(ct.name().to_owned(), Value::Array(list));
            }
            json!({"lines": lines, "actions": actions})
        })
        .collect();
    let mut o = Map::new();
    o.insert("name".into(), json!(h.name));
    o.insert("revision".into(), json!(revision));
    o.insert("enabled".into(), json!(h.enabled));
    o.insert(
        "location".into(),
        json!({"world": h.location.world, "x": h.location.x, "y": h.location.y, "z": h.location.z}),
    );
    o.insert("facing".into(), json!(h.facing.0));
    o.insert("downOrigin".into(), json!(h.down_origin));
    o.insert("displayRange".into(), json!(h.display_range));
    o.insert("updateRange".into(), json!(h.update_range));
    o.insert("updateInterval".into(), json!(h.update_interval));
    o.insert(
        "permission".into(),
        json!(h.permission.clone().unwrap_or_default()),
    );
    o.insert("flags".into(), json!(h.flags.names()));
    o.insert("pages".into(), Value::Array(pages));
    if !h.persistent {
        o.insert("temporary".into(), json!(true));
    }
    Value::Object(o)
}

/// Type word and argument of an action.
#[must_use]
pub fn action_parts(a: &Action) -> (&'static str, String) {
    let text = a.to_string();
    let t = a.type_name();
    let arg = text
        .strip_prefix(t)
        .map(|r| r.strip_prefix(':').unwrap_or(r))
        .unwrap_or_default()
        .to_owned();
    (t, arg)
}

struct Reader {
    errors: Vec<FieldError>,
}

impl Reader {
    fn err(&mut self, path: &str, message: impl Into<String>) {
        self.errors.push(FieldError {
            path: path.to_owned(),
            message: message.into(),
        });
    }

    fn number(&mut self, v: &Value, path: &str) -> Option<f64> {
        match v.as_f64().filter(|f| f.is_finite()) {
            Some(f) => Some(f),
            None => {
                self.err(path, "must be a number");
                None
            }
        }
    }

    fn ranged(&mut self, v: &Value, path: &str, (lo, hi): (f64, f64)) -> Option<f64> {
        let n = self.number(v, path)?;
        if n < lo || n > hi {
            self.err(path, format!("must be between {lo} and {hi}"));
            return None;
        }
        Some(n)
    }

    fn whole(&mut self, v: &Value, path: &str, (lo, hi): (u32, u32)) -> Option<u32> {
        let n = v.as_i64().or_else(|| {
            v.as_f64()
                .filter(|f| f.fract() == 0.0 && f.abs() < 1e12)
                .map(|f| f as i64)
        });
        match n {
            Some(n) if n >= i64::from(lo) && n <= i64::from(hi) => u32::try_from(n).ok(),
            _ => {
                self.err(
                    path,
                    format!("must be a whole number between {lo} and {hi}"),
                );
                None
            }
        }
    }

    fn boolean(&mut self, v: &Value, path: &str) -> Option<bool> {
        match v.as_bool() {
            Some(b) => Some(b),
            None => {
                self.err(path, "must be true or false");
                None
            }
        }
    }

    fn text(&mut self, v: &Value, path: &str, max: usize) -> Option<String> {
        let Some(s) = v.as_str() else {
            self.err(path, "must be text");
            return None;
        };
        if s.len() > max {
            self.err(path, format!("must be at most {max} bytes"));
            return None;
        }
        if s.chars().any(|c| c.is_control()) {
            self.err(path, "must not contain control characters");
            return None;
        }
        Some(s.to_owned())
    }

    fn permission(&mut self, v: &Value, path: &str) -> Option<Option<String>> {
        if v.is_null() {
            return Some(None);
        }
        let s = self.text(v, path, MAX_TEXT)?;
        if s.chars().any(char::is_whitespace) {
            self.err(path, "must not contain spaces");
            return None;
        }
        Some((!s.is_empty()).then_some(s))
    }

    fn flags(&mut self, v: &Value, path: &str) -> FlagSet {
        let mut set = FlagSet::empty();
        if v.is_null() {
            return set;
        }
        let Some(items) = v.as_array() else {
            self.err(path, "must be a list of flag names");
            return set;
        };
        for (i, item) in items.iter().enumerate() {
            let p = format!("{path}[{i}]");
            match item.as_str().and_then(Flag::parse) {
                Some(f) => {
                    set.insert(f);
                }
                None => self.err(&p, "is not a known flag"),
            }
        }
        set
    }
}

fn valid_world_text(w: &str) -> bool {
    !w.is_empty()
        && w.len() <= MAX_TEXT
        && !w.contains(':')
        && !w.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Builds a hologram from JSON and checks every field. `name` is the name the change targets
/// (a `name` inside the JSON must equal it). `existing` is the stored hologram of an update:
/// its world needs no check when it is kept, and its `persistent` flag carries over. A missing
/// optional field takes the configured default; `location` and `pages` are required.
///
/// # Errors
/// All field errors found.
pub fn hologram_from_json(
    v: &Value,
    name: &str,
    existing: Option<&Hologram>,
    defaults: &Defaults,
    world_exists: &dyn Fn(&str) -> bool,
) -> Result<Hologram, Vec<FieldError>> {
    let mut r = Reader { errors: Vec::new() };
    let Some(o) = v.as_object() else {
        r.err("", "the hologram must be an object");
        return Err(r.errors);
    };
    if let Some(n) = o.get("name")
        && n.as_str() != Some(name)
    {
        r.err("name", "must equal the name of the change");
    }
    if !name_allowed(name) {
        r.err(
            "name",
            format!(
                "must be 1 to {MAX_NAME_LEN} characters of letters, digits, `_` and `-`, and not a reserved file name"
            ),
        );
    }
    let mut h = Hologram::new(name, Location::new("", 0.0, 0.0, 0.0), defaults);
    h.persistent = existing.is_none_or(|e| e.persistent);

    match o.get("location") {
        Some(Value::Object(l)) => read_location(&mut r, l, existing, world_exists, &mut h),
        _ => r.err("location", "is required: {world, x, y, z}"),
    }
    if let Some(x) = o.get("enabled")
        && let Some(b) = r.boolean(x, "enabled")
    {
        h.enabled = b;
    }
    if let Some(x) = o.get("facing")
        && let Some(f) = r.ranged(x, "facing", (-180.0, 180.0))
    {
        h.facing = Facing(f);
        h.location.yaw = f;
    }
    if let Some(x) = o.get("downOrigin")
        && let Some(b) = r.boolean(x, "downOrigin")
    {
        h.down_origin = b;
    }
    if let Some(x) = o.get("displayRange")
        && let Some(n) = r.whole(x, "displayRange", RANGE)
    {
        h.display_range = n;
    }
    if let Some(x) = o.get("updateRange")
        && let Some(n) = r.whole(x, "updateRange", RANGE)
    {
        h.update_range = n;
    }
    if let Some(x) = o.get("updateInterval")
        && let Some(n) = r.whole(x, "updateInterval", INTERVAL)
    {
        h.update_interval = n;
    }
    if let Some(x) = o.get("permission")
        && let Some(p) = r.permission(x, "permission")
    {
        h.permission = p;
    }
    if let Some(x) = o.get("flags") {
        h.flags = r.flags(x, "flags");
    }
    match o.get("pages") {
        Some(Value::Array(pages)) if !pages.is_empty() => {
            if pages.len() > MAX_PAGES {
                r.err("pages", format!("at most {MAX_PAGES} pages"));
            } else {
                h.pages = pages
                    .iter()
                    .enumerate()
                    .map(|(i, p)| read_page(&mut r, p, i, defaults, h.facing))
                    .collect();
            }
        }
        _ => r.err("pages", "must be a list with at least one page"),
    }
    if r.errors.is_empty() {
        Ok(h)
    } else {
        Err(r.errors)
    }
}

fn read_location(
    r: &mut Reader,
    l: &Map<String, Value>,
    existing: Option<&Hologram>,
    world_exists: &dyn Fn(&str) -> bool,
    h: &mut Hologram,
) {
    match l.get("world").and_then(Value::as_str) {
        Some(w) if valid_world_text(w) => {
            let kept = existing.is_some_and(|e| e.location.world == w);
            if kept || world_exists(w) {
                h.location.world = w.to_owned();
            } else {
                r.err("location.world", format!("the world `{w}` is not loaded"));
            }
        }
        _ => r.err("location.world", "must be a world name"),
    }
    for (key, slot) in [
        ("x", &mut h.location.x),
        ("y", &mut h.location.y),
        ("z", &mut h.location.z),
    ] {
        let path = format!("location.{key}");
        match l.get(key) {
            Some(v) => {
                if let Some(n) = r.ranged(v, &path, (-MAX_COORD, MAX_COORD)) {
                    *slot = n;
                }
            }
            None => r.err(&path, "is required"),
        }
    }
}

fn read_page(r: &mut Reader, p: &Value, i: usize, defaults: &Defaults, facing: Facing) -> Page {
    let base = format!("pages[{i}]");
    let mut page = Page::default();
    let Some(o) = p.as_object() else {
        r.err(&base, "must be an object");
        return page;
    };
    match o.get("lines") {
        Some(Value::Array(lines)) => {
            if lines.len() > MAX_LINES {
                r.err(
                    &format!("{base}.lines"),
                    format!("at most {MAX_LINES} lines"),
                );
            } else {
                page.lines = lines
                    .iter()
                    .enumerate()
                    .map(|(j, l)| read_line(r, l, &format!("{base}.lines[{j}]"), defaults, facing))
                    .collect();
            }
        }
        _ => r.err(&format!("{base}.lines"), "must be a list"),
    }
    match o.get("actions") {
        None | Some(Value::Null) => {}
        Some(Value::Object(a)) => read_actions(r, a, &base, &mut page.actions),
        Some(_) => r.err(&format!("{base}.actions"), "must be an object"),
    }
    page
}

fn read_line(r: &mut Reader, l: &Value, path: &str, defaults: &Defaults, facing: Facing) -> Line {
    let Some(o) = l.as_object() else {
        r.err(path, "must be an object");
        return Line::new(defaults.text.clone(), defaults);
    };
    let content = match o.get("content") {
        Some(c) => r
            .text(c, &format!("{path}.content"), MAX_CONTENT)
            .unwrap_or_default(),
        None => defaults.text.clone(),
    };
    let mut line = Line::new(content, defaults);
    if let Some(x) = o.get("height")
        && let Some(n) = r.ranged(x, &format!("{path}.height"), HEIGHT)
    {
        line.height = n;
    }
    if let Some(x) = o.get("offsetX")
        && let Some(n) = r.ranged(x, &format!("{path}.offsetX"), OFFSET)
    {
        line.offset_x = n;
    }
    if let Some(x) = o.get("offsetZ")
        && let Some(n) = r.ranged(x, &format!("{path}.offsetZ"), OFFSET)
    {
        line.offset_z = n;
    }
    if let Some(x) = o.get("facing").filter(|x| !x.is_null())
        && let Some(n) = r.ranged(x, &format!("{path}.facing"), (-180.0, 180.0))
    {
        // Like the file reader: a facing equal to the hologram's is not a line facing.
        line.facing = Some(Facing(n)).filter(|f| *f != facing);
    }
    if let Some(x) = o.get("permission")
        && let Some(p) = r.permission(x, &format!("{path}.permission"))
    {
        line.permission = p;
    }
    if let Some(x) = o.get("flags") {
        line.flags = r.flags(x, &format!("{path}.flags"));
    }
    line
}

fn read_actions(
    r: &mut Reader,
    a: &Map<String, Value>,
    base: &str,
    out: &mut BTreeMap<ClickType, Vec<Action>>,
) {
    for (key, list) in a {
        let path = format!("{base}.actions.{key}");
        let Some(click) = ClickType::parse(key).filter(|c| c.name() == key.as_str()) else {
            r.err(
                &path,
                "is not a click type (LEFT, RIGHT, SHIFT_LEFT, SHIFT_RIGHT)",
            );
            continue;
        };
        let Some(items) = list.as_array() else {
            r.err(&path, "must be a list of actions");
            continue;
        };
        if items.len() > MAX_ACTIONS {
            r.err(&path, format!("at most {MAX_ACTIONS} actions"));
            continue;
        }
        for (j, item) in items.iter().enumerate() {
            if let Some(action) = read_action(r, item, &format!("{path}[{j}]")) {
                out.entry(click).or_default().push(action);
            }
        }
    }
}

fn read_action(r: &mut Reader, item: &Value, path: &str) -> Option<Action> {
    let Some(o) = item.as_object() else {
        r.err(path, "must be an object {type, arg}");
        return None;
    };
    let ty = o.get("type").and_then(Value::as_str).unwrap_or("");
    let ty = ty.to_ascii_uppercase();
    if !ACTION_TYPES.iter().any(|(t, _, _)| *t == ty) {
        r.err(&format!("{path}.type"), "is not an action type");
        return None;
    }
    let arg = match o.get("arg") {
        None | Some(Value::Null) => String::new(),
        Some(v) => r.text(v, &format!("{path}.arg"), MAX_ARG)?,
    };
    let text = if arg.is_empty() {
        ty
    } else {
        format!("{ty}:{arg}")
    };
    match Action::parse(&text) {
        Ok(a) => Some(a),
        Err(e) => {
            r.err(&format!("{path}.arg"), e.to_string());
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> Defaults {
        Defaults::default()
    }

    fn any_world(_: &str) -> bool {
        true
    }

    fn sample() -> Value {
        json!({
            "name": "shop", "revision": 3, "enabled": true,
            "location": {"world": "world", "x": 10.5, "y": 64.0, "z": -3.25},
            "facing": 90.0, "downOrigin": true, "displayRange": 30, "updateRange": 20,
            "updateInterval": 40, "permission": "a.b", "flags": ["DISABLE_ACTIONS"],
            "pages": [{
                "lines": [
                    {"content": "&aWelcome", "height": 0.3, "offsetX": 0.5, "offsetZ": -0.5,
                     "permission": "", "flags": ["DISABLE_UPDATING"], "facing": 45.0},
                    {"content": "#ICON: DIAMOND", "height": 0.6, "offsetX": 0.0, "offsetZ": 0.0,
                     "permission": "x.y", "flags": []}
                ],
                "actions": {
                    "LEFT": [{"type": "NEXT_PAGE", "arg": ""}, {"type": "MESSAGE", "arg": "Hi {player}"}],
                    "RIGHT": [], "SHIFT_LEFT": [{"type": "SOUND", "arg": "ui.button.click"}],
                    "SHIFT_RIGHT": [{"type": "TELEPORT", "arg": "world:1:2:3"}]
                }
            }]
        })
    }

    fn build(v: &Value) -> Result<Hologram, Vec<FieldError>> {
        hologram_from_json(v, "shop", None, &defaults(), &any_world)
    }

    #[test]
    fn json_round_trips_through_the_model() {
        let h = build(&sample()).unwrap();
        assert_eq!(h.display_range, 30);
        assert_eq!(h.pages[0].lines[0].facing, Some(Facing(45.0)));
        assert!(h.flags.contains(Flag::DisableActions));
        let again = hologram_to_json(&h, 3);
        assert_eq!(again, sample());
        let h2 = build(&again).unwrap();
        assert_eq!(h, h2);
    }

    #[test]
    fn unknown_keys_are_ignored_and_the_file_keeps_its_own() {
        let mut v = sample();
        v["mystery"] = json!(1);
        v["pages"][0]["extra"] = json!("x");
        assert!(build(&v).is_ok());
    }

    #[test]
    fn missing_optional_fields_take_the_defaults() {
        let v = json!({"location": {"world": "w", "x": 1, "y": 2, "z": 3},
                       "pages": [{"lines": [{"content": "hi"}]}]});
        let h = build(&v).unwrap();
        assert_eq!(h.display_range, 48);
        assert!((h.pages[0].lines[0].height - 0.3).abs() < 1e-9);
        assert!(h.enabled);
    }

    fn paths(v: &Value) -> Vec<String> {
        build(v).unwrap_err().into_iter().map(|e| e.path).collect()
    }

    #[test]
    fn field_errors_carry_their_paths() {
        let mut v = sample();
        v["pages"][0]["lines"][1]["height"] = json!(9.0);
        v["pages"][0]["lines"][0]["offsetX"] = json!("x");
        v["displayRange"] = json!(0);
        v["updateInterval"] = json!(5000);
        v["facing"] = json!(181);
        v["flags"] = json!(["NOPE"]);
        v["location"]["x"] = json!(30_000_001.0);
        v["pages"][0]["actions"]["MIDDLE"] = json!([]);
        v["pages"][0]["actions"]["LEFT"][0]["type"] = json!("FLY");
        v["pages"][0]["actions"]["RIGHT"] = json!([{"type": "CONNECT", "arg": ""}]);
        let p = paths(&v);
        for want in [
            "pages[0].lines[1].height",
            "pages[0].lines[0].offsetX",
            "displayRange",
            "updateInterval",
            "facing",
            "flags[0]",
            "location.x",
            "pages[0].actions.MIDDLE",
            "pages[0].actions.LEFT[0].type",
            "pages[0].actions.RIGHT[0].arg",
        ] {
            assert!(p.iter().any(|x| x == want), "{want} in {p:?}");
        }
    }

    #[test]
    fn names_follow_the_command_rules() {
        let v = sample();
        for bad in [
            "a b",
            "",
            "CON",
            "com1",
            "NUL",
            "a.b",
            &"x".repeat(MAX_NAME_LEN + 1),
        ] {
            assert!(
                hologram_from_json(&v, bad, None, &defaults(), &any_world).is_err(),
                "{bad}"
            );
        }
        let mut other = sample();
        other["name"] = json!("different");
        assert!(paths(&other).contains(&"name".to_owned()));
    }

    #[test]
    fn required_fields() {
        assert!(paths(&json!({"pages": [{"lines": []}]})).contains(&"location".to_owned()));
        assert!(
            paths(&json!({"location": {"world": "w", "x": 0, "y": 0, "z": 0}}))
                .contains(&"pages".to_owned())
        );
        assert!(
            paths(&json!({"location": {"world": "w", "x": 0, "y": 0, "z": 0}, "pages": []}))
                .contains(&"pages".to_owned())
        );
        assert_eq!(
            hologram_from_json(&json!([1]), "a", None, &defaults(), &any_world).unwrap_err()[0]
                .path,
            ""
        );
        let mut v = sample();
        v["location"] = json!({"world": "w", "x": 1, "y": 2});
        assert!(paths(&v).contains(&"location.z".to_owned()));
    }

    #[test]
    fn worlds_must_exist_unless_unchanged() {
        let v = sample();
        let none = |_: &str| false;
        assert!(hologram_from_json(&v, "shop", None, &defaults(), &none).is_err());
        let stored = build(&v).unwrap();
        assert!(hologram_from_json(&v, "shop", Some(&stored), &defaults(), &none).is_ok());
        let mut moved = sample();
        moved["location"]["world"] = json!("elsewhere");
        assert!(hologram_from_json(&moved, "shop", Some(&stored), &defaults(), &none).is_err());
        for w in ["a:b", "a b", "", "a\nb"] {
            let mut x = sample();
            x["location"]["world"] = json!(w);
            assert!(
                hologram_from_json(&x, "shop", Some(&stored), &defaults(), &any_world).is_err()
            );
        }
    }

    #[test]
    fn text_limits() {
        let mut v = sample();
        v["pages"][0]["lines"][0]["content"] = json!("a\nb");
        assert!(paths(&v).contains(&"pages[0].lines[0].content".to_owned()));
        v["pages"][0]["lines"][0]["content"] = json!("x".repeat(MAX_CONTENT + 1));
        assert!(!paths(&v).is_empty());
        let mut v = sample();
        v["permission"] = json!("has space");
        assert!(paths(&v).contains(&"permission".to_owned()));
        let mut v = sample();
        v["pages"] = json!(
            (0..=MAX_PAGES)
                .map(|_| json!({"lines": []}))
                .collect::<Vec<_>>()
        );
        assert!(paths(&v).contains(&"pages".to_owned()));
        let mut v = sample();
        v["pages"][0]["lines"] = json!((0..=MAX_LINES).map(|_| json!({})).collect::<Vec<_>>());
        assert!(paths(&v).contains(&"pages[0].lines".to_owned()));
    }

    #[test]
    fn a_line_facing_equal_to_the_hologram_is_dropped_like_in_the_file() {
        let mut v = sample();
        v["pages"][0]["lines"][0]["facing"] = json!(90.0);
        let h = build(&v).unwrap();
        assert_eq!(h.pages[0].lines[0].facing, None);
    }

    #[test]
    fn persistence_carries_over_from_the_stored_hologram() {
        let mut stored = build(&sample()).unwrap();
        stored.persistent = false;
        let h =
            hologram_from_json(&sample(), "shop", Some(&stored), &defaults(), &any_world).unwrap();
        assert!(!h.persistent);
        assert_eq!(hologram_to_json(&h, 1)["temporary"], json!(true));
    }

    #[test]
    fn action_parts_split_type_and_argument() {
        assert_eq!(
            action_parts(&Action::parse("MESSAGE:hello: there").unwrap()),
            ("MESSAGE", "hello: there".to_owned())
        );
        assert_eq!(action_parts(&Action::None), ("NONE", String::new()));
        assert_eq!(
            action_parts(&Action::parse("PAGE:shop:2").unwrap()),
            ("PAGE", "shop:2".to_owned())
        );
    }

    #[test]
    fn every_catalog_action_type_parses_with_a_sample_argument() {
        for (ty, _, _) in ACTION_TYPES {
            let arg = match *ty {
                "TELEPORT" => "1:2:3",
                "PAGE" => "1",
                "CONNECT" | "SOUND" => "x",
                _ => "",
            };
            let item = json!({"type": ty.to_ascii_lowercase(), "arg": arg});
            let mut r = Reader { errors: Vec::new() };
            assert!(
                read_action(&mut r, &item, "a").is_some(),
                "{ty}: {:?}",
                r.errors
            );
        }
    }
}
