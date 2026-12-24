//! Pure conversion between hologram file text and [`Hologram`].
//!
//! File layout (FEATURES 4.1): `location`, `enabled`, `permission`, `flags`, `display-range`,
//! `update-range`, `update-interval`, `facing`, `down-origin`, `pages[].lines[]`,
//! `pages[].actions`. The legacy format with a top-level `lines:` mapping is migrated to one page.
//!
//! Reading works on the YAML value tree, field by field, so one wrongly typed field costs a
//! warning and not the whole hologram. Writing builds a [`Mapping`] from the hologram and
//! [`merge_unknown`] carries over every key of the existing file this crate does not know
//! (hand-written notes, keys of other versions), so a load plus save never loses data.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_yaml_ng::{Mapping, Value};

use super::StoreError;
use crate::config::Defaults;
use crate::model::{
    Action, ClickType, Facing, FlagSet, Hologram, Line, Location, Page, is_valid_name,
};

/// Top level keys this crate reads or writes (`lines` is the legacy layout, dropped on save).
const TOP_KEYS: [&str; 11] = [
    "location",
    "enabled",
    "permission",
    "flags",
    "display-range",
    "update-range",
    "update-interval",
    "facing",
    "down-origin",
    "pages",
    "lines",
];
const PAGE_KEYS: [&str; 2] = ["lines", "actions"];
const LINE_KEYS: [&str; 7] = [
    "content",
    "height",
    "offsetX",
    "offsetZ",
    "facing",
    "permission",
    "flags",
];

#[derive(Debug, Serialize)]
struct LineDto {
    content: String,
    height: f64,
    #[serde(rename = "offsetX")]
    offset_x: f64,
    #[serde(rename = "offsetZ")]
    offset_z: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    facing: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    permission: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    flags: Vec<String>,
}

#[derive(Debug, Serialize)]
struct PageDto {
    lines: Vec<LineDto>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    actions: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Serialize)]
struct HologramDto {
    location: String,
    enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    permission: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    flags: Vec<String>,
    #[serde(rename = "display-range")]
    display_range: u32,
    #[serde(rename = "update-range")]
    update_range: u32,
    #[serde(rename = "update-interval")]
    update_interval: u32,
    facing: f64,
    #[serde(rename = "down-origin")]
    down_origin: bool,
    pages: Vec<PageDto>,
}

/// Parses file text into a YAML value (a leading byte order mark is ignored).
///
/// # Errors
/// [`StoreError::Parse`] when the text is not YAML.
pub fn parse_text(text: &str) -> Result<Value, StoreError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    serde_yaml_ng::from_str(text).map_err(|e| StoreError::Parse(e.to_string()))
}

fn root_mapping(v: &Value) -> Result<&Mapping, StoreError> {
    v.as_mapping()
        .ok_or_else(|| StoreError::Invalid("the file is not a YAML mapping".to_owned()))
}

/// The world a parsed file names.
///
/// # Errors
/// [`StoreError::Invalid`] when there is no usable `location`.
pub fn world_of(v: &Value) -> Result<String, StoreError> {
    let loc = root_mapping(v)?
        .get("location")
        .and_then(Value::as_str)
        .ok_or_else(|| StoreError::Invalid("the file has no `location`".to_owned()))?;
    loc.parse::<Location>()
        .map(|l| l.world)
        .map_err(|e| StoreError::Invalid(format!("location: {e}")))
}

/// The world a hologram file names, read without building the hologram. Used to defer files of
/// worlds that are not loaded yet.
///
/// # Errors
/// [`StoreError`] when the text is not YAML or has no usable `location`.
pub fn peek_world(text: &str) -> Result<String, StoreError> {
    world_of(&parse_text(text)?)
}

/// Collects warnings with the hologram name in front.
struct Warn<'a> {
    name: &'a str,
    out: Vec<String>,
}

impl Warn<'_> {
    fn push(&mut self, message: impl std::fmt::Display) {
        self.out.push(format!("{}: {message}", self.name));
    }
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().filter(|f| f.is_finite())
}

fn whole(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| {
        let f = number(v)?;
        // Whole floats (`48.0`) are accepted, anything beyond i32 is clamped by the caller.
        (f.fract() == 0.0 && f.abs() < 1e12).then(|| f.trunc() as i64)
    })
}

/// Text of a scalar (numbers and booleans are written without quotes by hand all the time).
fn scalar_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Null => Some(String::new()),
        _ => None,
    }
}

fn read_f64(m: &Mapping, key: &str, w: &mut Warn<'_>, scope: &str) -> Option<f64> {
    let v = m.get(key)?;
    if v.is_null() {
        return None;
    }
    let n = number(v);
    if n.is_none() {
        w.push(format!("{scope}`{key}` is not a number, ignored"));
    }
    n
}

fn read_bool(m: &Mapping, key: &str, w: &mut Warn<'_>) -> Option<bool> {
    let v = m.get(key)?;
    if v.is_null() {
        return None;
    }
    let b = v.as_bool();
    if b.is_none() {
        w.push(format!("`{key}` is not true or false, ignored"));
    }
    b
}

fn read_string(m: &Mapping, key: &str, w: &mut Warn<'_>, scope: &str) -> Option<String> {
    let v = m.get(key)?;
    if v.is_null() {
        return None;
    }
    let s = scalar_text(v);
    if s.is_none() {
        w.push(format!("{scope}`{key}` is not text, ignored"));
    }
    s.filter(|s| !s.is_empty())
}

fn read_range(m: &Mapping, key: &str, default: u32, (lo, hi): (u32, u32), w: &mut Warn<'_>) -> u32 {
    let Some(v) = m.get(key).filter(|v| !v.is_null()) else {
        return default.clamp(lo, hi);
    };
    let Some(n) = whole(v) else {
        w.push(format!("`{key}` is not a whole number, using the default"));
        return default.clamp(lo, hi);
    };
    let clamped = n.clamp(i64::from(lo), i64::from(hi));
    if clamped != n {
        w.push(format!(
            "`{key}` {n} is outside {lo}..={hi}, using {clamped}"
        ));
    }
    u32::try_from(clamped).unwrap_or(lo)
}

fn read_flags(v: Option<&Value>, w: &mut Warn<'_>, scope: &str) -> FlagSet {
    let Some(v) = v.filter(|v| !v.is_null()) else {
        return FlagSet::empty();
    };
    let names: Vec<String> = match v {
        Value::Sequence(s) => s.iter().filter_map(scalar_text).collect(),
        Value::String(one) => vec![one.clone()],
        _ => {
            w.push(format!("{scope}`flags` is not a list, ignored"));
            return FlagSet::empty();
        }
    };
    let (flags, unknown) = FlagSet::from_names(&names);
    for f in unknown {
        w.push(format!("unknown {scope}flag `{f}`"));
    }
    flags
}

/// Parses a hologram file. `name` is the file name without `.yml`. Returns the hologram and one
/// warning per skipped detail (bad action, unknown flag, clamped number).
///
/// # Errors
/// [`StoreError`] when the whole hologram must be skipped (not YAML, bad name or location).
pub fn parse_hologram(
    name: &str,
    text: &str,
    d: &Defaults,
) -> Result<(Hologram, Vec<String>), StoreError> {
    parse_hologram_value(name, &parse_text(text)?, d)
}

/// [`parse_hologram`] for text that was parsed already.
///
/// # Errors
/// [`StoreError`] when the whole hologram must be skipped (bad name or location).
pub fn parse_hologram_value(
    name: &str,
    value: &Value,
    d: &Defaults,
) -> Result<(Hologram, Vec<String>), StoreError> {
    if !is_valid_name(name) {
        return Err(StoreError::Invalid(format!(
            "`{name}` is not a valid hologram name"
        )));
    }
    let root = root_mapping(value)?;
    let mut w = Warn {
        name,
        out: Vec::new(),
    };
    let loc_text = root
        .get("location")
        .and_then(Value::as_str)
        .ok_or_else(|| StoreError::Invalid("the file has no `location`".to_owned()))?;
    let mut location: Location = loc_text
        .parse()
        .map_err(|e| StoreError::Invalid(format!("location: {e}")))?;
    let facing = match read_f64(root, "facing", &mut w, "") {
        Some(f) => Facing::normalized(f),
        None => Facing::SOUTH,
    };
    // The stored location has no pitch and its yaw is the facing.
    location.yaw = facing.0;
    location.pitch = 0.0;
    let flags = read_flags(root.get("flags"), &mut w, "");

    let mut pages: Vec<Page> = match root.get("pages") {
        Some(Value::Sequence(seq)) => seq
            .iter()
            .enumerate()
            .filter_map(|(i, p)| match p.as_mapping() {
                Some(pm) => Some(build_page(pm, d, facing, &mut w)),
                None => {
                    w.push(format!("page {} is not a mapping, skipped", i + 1));
                    None
                }
            })
            .collect(),
        Some(Value::Null) | None => Vec::new(),
        Some(_) => {
            w.push("`pages` is not a list, ignored");
            Vec::new()
        }
    };
    if pages.is_empty()
        && !matches!(root.get("pages"), Some(Value::Sequence(s)) if !s.is_empty())
        && let Some(legacy) = root.get("lines")
    {
        let lines = legacy_lines(legacy)
            .into_iter()
            .filter_map(|l| build_line(l, d, facing, &mut w))
            .collect();
        pages.push(Page {
            lines,
            ..Page::default()
        });
        w.push("migrated the legacy `lines:` format, the next save writes `pages:`");
    }
    if pages.is_empty() {
        pages.push(Page::default());
    }

    let h = Hologram {
        name: name.to_owned(),
        location,
        enabled: read_bool(root, "enabled", &mut w).unwrap_or(true),
        permission: read_string(root, "permission", &mut w, ""),
        flags,
        display_range: read_range(root, "display-range", d.display_range, (1, 64), &mut w),
        update_range: read_range(root, "update-range", d.update_range, (1, 64), &mut w),
        update_interval: read_range(
            root,
            "update-interval",
            d.update_interval,
            (1, 1200),
            &mut w,
        ),
        facing,
        down_origin: read_bool(root, "down-origin", &mut w).unwrap_or(d.down_origin),
        pages,
        persistent: true,
    };
    Ok((h, w.out))
}

/// The line values of a legacy `lines:` section in reading order: numeric keys (`1`, `2`, ...)
/// by number, any other keys in file order.
fn legacy_lines(v: &Value) -> Vec<&Value> {
    match v {
        Value::Sequence(s) => s.iter().collect(),
        Value::Mapping(m) => {
            let mut entries: Vec<(&Value, &Value)> = m.iter().collect();
            let number_of = |k: &Value| match k {
                Value::Number(n) => n.as_i64(),
                Value::String(s) => s.trim().parse::<i64>().ok(),
                _ => None,
            };
            if entries.iter().all(|(k, _)| number_of(k).is_some()) {
                entries.sort_by_key(|(k, _)| number_of(k));
            }
            entries.into_iter().map(|(_, v)| v).collect()
        }
        _ => Vec::new(),
    }
}

fn build_page(p: &Mapping, d: &Defaults, facing: Facing, w: &mut Warn<'_>) -> Page {
    let lines = match p.get("lines") {
        Some(Value::Sequence(seq)) => seq
            .iter()
            .filter_map(|l| build_line(l, d, facing, w))
            .collect(),
        Some(Value::Null) | None => Vec::new(),
        Some(_) => {
            w.push("`lines` of a page is not a list, ignored");
            Vec::new()
        }
    };
    let mut actions: BTreeMap<ClickType, Vec<Action>> = BTreeMap::new();
    match p.get("actions") {
        Some(Value::Mapping(map)) => {
            for (k, list) in map {
                let key = scalar_text(k).unwrap_or_default();
                let Some(click) = ClickType::parse(&key) else {
                    w.push(format!("unknown click type `{key}`, kept in the file"));
                    continue;
                };
                let items: Vec<&Value> = match list {
                    Value::Sequence(s) => s.iter().collect(),
                    Value::Null => Vec::new(),
                    one => vec![one],
                };
                for item in items {
                    let Some(text) = scalar_text(item) else {
                        w.push(format!("an action of {click} is not text, skipped"));
                        continue;
                    };
                    match Action::parse(&text) {
                        Ok(a) => actions.entry(click).or_default().push(a),
                        Err(e) => w.push(format!("Failed to parse action `{text}`: {e}")),
                    }
                }
            }
        }
        Some(Value::Null) | None => {}
        Some(_) => w.push("`actions` of a page is not a mapping, ignored"),
    }
    Page {
        lines,
        actions,
        flags: FlagSet::empty(),
    }
}

fn build_line(v: &Value, d: &Defaults, facing: Facing, w: &mut Warn<'_>) -> Option<Line> {
    let m = match v {
        Value::Mapping(m) => m,
        Value::String(s) => return Some(Line::new(s.clone(), d)),
        _ => {
            w.push("a line is not a mapping, skipped");
            return None;
        }
    };
    let content = match m.get("content") {
        None => d.text.clone(),
        Some(c) => scalar_text(c).unwrap_or_else(|| {
            w.push("a line `content` is not text, using the default text");
            d.text.clone()
        }),
    };
    let mut line = Line::new(content, d);
    if let Some(h) = read_f64(m, "height", w, "line ") {
        if !(0.0..=2.5).contains(&h) {
            w.push(format!("line height {h} is outside 0..=2.5, clamped"));
        }
        line.height = h.clamp(0.0, 2.5);
    }
    for (key, slot) in [
        ("offsetX", &mut line.offset_x),
        ("offsetZ", &mut line.offset_z),
    ] {
        if let Some(o) = read_f64(m, key, w, "line ") {
            if !(-2.5..=2.5).contains(&o) {
                w.push(format!("line {key} {o} is outside -2.5..=2.5, clamped"));
            }
            *slot = o.clamp(-2.5, 2.5);
        }
    }
    line.facing = read_f64(m, "facing", w, "line ")
        .map(Facing::normalized)
        .filter(|f| *f != facing);
    line.permission = read_string(m, "permission", w, "line ");
    line.flags = read_flags(m.get("flags"), w, "line ");
    Some(line)
}

fn dto_of(h: &Hologram) -> HologramDto {
    let mut location = h.location.clone();
    location.yaw = 0.0;
    location.pitch = 0.0;
    HologramDto {
        location: location.to_string(),
        enabled: h.enabled,
        permission: h.permission.clone().filter(|p| !p.is_empty()),
        flags: h.flags.names(),
        display_range: h.display_range,
        update_range: h.update_range,
        update_interval: h.update_interval,
        facing: h.facing.0,
        down_origin: h.down_origin,
        pages: h
            .pages
            .iter()
            .map(|p| PageDto {
                lines: p
                    .lines
                    .iter()
                    .map(|l| LineDto {
                        content: l.content.clone(),
                        height: l.height,
                        offset_x: l.offset_x,
                        offset_z: l.offset_z,
                        facing: l.facing.filter(|f| *f != h.facing).map(|f| f.0),
                        permission: l.permission.clone().filter(|p| !p.is_empty()),
                        flags: l.flags.names(),
                    })
                    .collect(),
                actions: p
                    .actions
                    .iter()
                    .filter(|(_, v)| !v.is_empty())
                    .map(|(k, v)| {
                        (
                            k.name().to_owned(),
                            v.iter().map(ToString::to_string).collect(),
                        )
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// The hologram as a YAML mapping in the DecentHolograms key order.
///
/// # Errors
/// [`StoreError::Parse`] if the value tree cannot be built (not expected).
pub fn hologram_to_mapping(h: &Hologram) -> Result<Mapping, StoreError> {
    match serde_yaml_ng::to_value(dto_of(h)) {
        Ok(Value::Mapping(m)) => Ok(m),
        Ok(_) => Err(StoreError::Parse("hologram is not a mapping".to_owned())),
        Err(e) => Err(StoreError::Parse(e.to_string())),
    }
}

/// Writes a mapping as file text.
///
/// # Errors
/// [`StoreError::Parse`] if the YAML writer fails (not expected).
pub fn render(m: &Mapping) -> Result<String, StoreError> {
    serde_yaml_ng::to_string(m).map_err(|e| StoreError::Parse(e.to_string()))
}

/// Serializes a hologram in the DecentHolograms file layout.
///
/// # Errors
/// [`StoreError::Parse`] if the YAML writer fails (not expected).
pub fn serialize_hologram(h: &Hologram) -> Result<String, StoreError> {
    render(&hologram_to_mapping(h)?)
}

fn is_known(key: &Value, known: &[&str]) -> bool {
    key.as_str().is_some_and(|k| known.contains(&k))
}

fn text_of(m: &Mapping, key: &str) -> Option<String> {
    m.get(key).and_then(scalar_text)
}

/// Copies every key of `existing` that this crate does not know into `new`: top level keys,
/// keys of page `i`, keys of lines (matched by content, the same position first), and click types
/// other than the four known ones. Known keys of `existing` are never copied: `new` is the truth.
pub fn merge_unknown(new: &mut Mapping, existing: &Value) {
    let Some(old) = existing.as_mapping() else {
        return;
    };
    let old_pages: &[Value] = old
        .get("pages")
        .and_then(Value::as_sequence)
        .map_or(&[], Vec::as_slice);
    if let Some(Value::Sequence(pages)) = new.get_mut("pages") {
        for (i, page) in pages.iter_mut().enumerate() {
            if let (Value::Mapping(pm), Some(Value::Mapping(old_page))) = (page, old_pages.get(i)) {
                merge_page(pm, old_page);
            }
        }
    }
    for (k, v) in old {
        if !is_known(k, &TOP_KEYS) {
            new.insert(k.clone(), v.clone());
        }
    }
}

fn merge_page(new: &mut Mapping, old: &Mapping) {
    let old_lines: &[Value] = old
        .get("lines")
        .and_then(Value::as_sequence)
        .map_or(&[], Vec::as_slice);
    if let Some(Value::Sequence(lines)) = new.get_mut("lines") {
        let mut used = vec![false; old_lines.len()];
        for (j, line) in lines.iter_mut().enumerate() {
            let Value::Mapping(lm) = line else { continue };
            let content = text_of(lm, "content");
            let same = |idx: usize, used: &[bool]| {
                !used[idx]
                    && old_lines[idx]
                        .as_mapping()
                        .is_some_and(|om| text_of(om, "content") == content)
            };
            let found = if j < old_lines.len() && same(j, &used) {
                Some(j)
            } else {
                (0..old_lines.len()).find(|idx| same(*idx, &used))
            };
            if let Some(idx) = found {
                used[idx] = true;
                if let Some(om) = old_lines[idx].as_mapping() {
                    for (k, v) in om {
                        if !is_known(k, &LINE_KEYS) {
                            lm.insert(k.clone(), v.clone());
                        }
                    }
                }
            }
        }
    }
    let extra_actions: Vec<(Value, Value)> = old
        .get("actions")
        .and_then(Value::as_mapping)
        .map(|am| {
            am.iter()
                .filter(|(k, _)| !k.as_str().is_some_and(|k| ClickType::parse(k).is_some()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        })
        .unwrap_or_default();
    if !extra_actions.is_empty() {
        let mut actions = match new.remove("actions") {
            Some(Value::Mapping(m)) => m,
            _ => Mapping::new(),
        };
        for (k, v) in extra_actions {
            actions.insert(k, v);
        }
        new.insert(Value::from("actions"), Value::Mapping(actions));
    }
    for (k, v) in old {
        if !is_known(k, &PAGE_KEYS) {
            new.insert(k.clone(), v.clone());
        }
    }
}

/// Serializes `h` and keeps the unknown keys of the existing file text (see [`merge_unknown`]).
/// Existing text that is not YAML is ignored.
///
/// # Errors
/// [`StoreError::Parse`] if the YAML writer fails (not expected).
pub fn serialize_merged(h: &Hologram, existing: Option<&str>) -> Result<String, StoreError> {
    let mut m = hologram_to_mapping(h)?;
    if let Some(old) = existing.and_then(|t| parse_text(t).ok()) {
        merge_unknown(&mut m, &old);
    }
    render(&m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> Defaults {
        Defaults::default()
    }

    const SAMPLE: &str = "\
location: world:0.500:100.0:0.500
enabled: true
display-range: 64
update-range: 64
update-interval: 20
facing: 90.0
down-origin: false
pages:
- lines:
  - content: Page Line
    height: 0.3
    offsetX: 0.0
    offsetZ: 0.0
  - content: '#ICON: STONE'
    height: 0.6
    facing: 45.0
    permission: some.node
    flags: [DISABLE_ANIMATIONS]
  actions:
    LEFT:
    - MESSAGE:hi
    - SOUND:ENTITY_CREEPER_PRIMED:0.5:2.0
    SHIFT_RIGHT:
    - NEXT_PAGE
";

    #[test]
    fn parses_a_basic_file() {
        let (h, w) = parse_hologram("shop", SAMPLE, &defaults()).unwrap();
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(h.name, "shop");
        assert_eq!(h.location.world, "world");
        assert_eq!(h.location.yaw, 90.0);
        assert_eq!(h.display_range, 64);
        assert_eq!(h.pages[0].lines.len(), 2);
        let l = &h.pages[0].lines[1];
        assert_eq!(l.facing, Some(Facing(45.0)));
        assert_eq!(l.permission.as_deref(), Some("some.node"));
        assert_eq!(h.pages[0].actions[&ClickType::Left].len(), 2);
    }

    #[test]
    fn round_trip_is_stable() {
        let (h, _) = parse_hologram("shop", SAMPLE, &defaults()).unwrap();
        let text = serialize_hologram(&h).unwrap();
        let (again, w) = parse_hologram("shop", &text, &defaults()).unwrap();
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(again, h);
        assert_eq!(serialize_hologram(&again).unwrap(), text);
    }

    #[test]
    fn written_text_has_the_original_layout() {
        let (h, _) = parse_hologram("shop", SAMPLE, &defaults()).unwrap();
        let text = serialize_hologram(&h).unwrap();
        assert!(
            text.starts_with("location: world:0.5:100.0:0.5\nenabled: true\n"),
            "{text}"
        );
        assert!(
            text.contains("\npages:\n- lines:\n  - content: Page Line\n"),
            "{text}"
        );
        assert!(
            text.contains("  actions:\n    LEFT:\n    - MESSAGE:hi\n"),
            "{text}"
        );
    }

    #[test]
    fn a_new_hologram_round_trips() {
        let h = Hologram::new("n", Location::new("w", 1.5, 64.0, -2.0), &defaults());
        let text = serialize_hologram(&h).unwrap();
        let (back, _) = parse_hologram("n", &text, &defaults()).unwrap();
        assert_eq!(back, h);
    }

    #[test]
    fn missing_keys_use_the_defaults() {
        let (h, _) = parse_hologram(
            "a",
            "location: w:1:2:3\npages:\n- lines:\n  - content: x\n",
            &defaults(),
        )
        .unwrap();
        assert!(h.enabled);
        assert_eq!((h.display_range, h.update_interval), (48, 20));
        assert!((h.pages[0].lines[0].height - 0.3).abs() < 1e-9);
    }

    #[test]
    fn bad_actions_and_flags_warn_but_load() {
        let text = "location: w:1:2:3\nflags: [NOPE, DISABLE_ACTIONS]\npages:\n- lines:\n  - content: x\n    flags: [BAD]\n  actions:\n    LEFT: ['DANCE:1', 'NONE']\n    MIDDLE: ['NONE']\n";
        let (h, w) = parse_hologram("a", text, &defaults()).unwrap();
        assert_eq!(w.len(), 4, "{w:?}");
        assert_eq!(h.pages[0].actions[&ClickType::Left], vec![Action::None]);
        assert!(h.flags.contains(crate::model::Flag::DisableActions));
    }

    #[test]
    fn legacy_lines_are_migrated() {
        let text = "location: w:1:2:3\nlines:\n  line1:\n    content: first\n    height: 0.4\n  line2:\n    content: second\n";
        let (h, w) = parse_hologram("old", text, &defaults()).unwrap();
        assert_eq!(h.pages.len(), 1);
        assert_eq!(h.pages[0].lines[0].content, "first");
        assert_eq!(h.pages[0].lines[1].content, "second");
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn broken_files_are_errors() {
        assert!(parse_hologram("a", "x: [", &defaults()).is_err());
        assert!(parse_hologram("a", "enabled: true", &defaults()).is_err());
        assert!(parse_hologram("a", "location: nowhere", &defaults()).is_err());
        assert!(parse_hologram("bad name", "location: w:1:2:3", &defaults()).is_err());
    }

    #[test]
    fn peek_world_reads_only_the_world() {
        assert!(peek_world("location: nether:1:2:3\nfoo: [").is_err());
        assert_eq!(peek_world("location: nether:1:2:3\n").unwrap(), "nether");
        assert!(peek_world("enabled: true").is_err());
    }

    #[test]
    fn ranges_are_clamped() {
        let (h, _) = parse_hologram(
            "a",
            "location: w:1:2:3\ndisplay-range: 999\nupdate-interval: 0\n",
            &defaults(),
        )
        .unwrap();
        assert_eq!((h.display_range, h.update_interval), (64, 1));
    }
}
