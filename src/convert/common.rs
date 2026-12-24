//! Helpers the five converters share: reading YAML values like Bukkit's configuration does,
//! parsing the location texts of the other plugins and building the holograms.

use serde_yaml_ng::Value;

use super::{ConvertError, Converted, Report};
use crate::config::Defaults;
use crate::model::{Action, ClickType, Hologram, Line, Location, Page, is_valid_name};

/// How many notes a conversion keeps (a file with thousands of broken holograms must not flood
/// the chat).
pub const MAX_NOTES: usize = 50;

/// How many holograms one conversion builds. A file with more is a mistake or an attack: every
/// hologram is registered and written to its own file.
pub const MAX_HOLOGRAMS: usize = 10_000;

/// Parses a YAML text; an empty file is an empty mapping.
pub(super) fn parse_yaml(input: &str) -> Result<Value, ConvertError> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    match serde_yaml_ng::from_str::<Value>(input) {
        Ok(Value::Null) => Ok(Value::Mapping(serde_yaml_ng::Mapping::new())),
        Ok(v) => Ok(v),
        Err(e) => Err(ConvertError::Input(format!(
            "the file is not valid YAML: {e}"
        ))),
    }
}

/// A scalar as Bukkit's `getString` would give it (text, number, boolean).
pub(super) fn scalar_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// The key of a mapping entry as text (`getKeys(false)` turns numbers into text too).
pub(super) fn key_string(k: &Value) -> Option<String> {
    scalar_string(k)
}

/// A child of a mapping by key.
pub(super) fn child<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.as_mapping()?.get(key)
}

/// A string at a path of keys.
pub(super) fn string_at(v: &Value, path: &[&str]) -> Option<String> {
    let mut cur = v;
    for k in path {
        cur = child(cur, k)?;
    }
    scalar_string(cur)
}

/// A number at a path of keys (`getDouble`: a number or a numeric text).
pub(super) fn number_at(v: &Value, path: &[&str]) -> Option<f64> {
    let mut cur = v;
    for k in path {
        cur = child(cur, k)?;
    }
    match cur {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// `getStringList`: the scalar elements of a list as text; anything that is not a list is empty.
pub(super) fn string_list(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Sequence(items)) => items.iter().filter_map(scalar_string).collect(),
        _ => Vec::new(),
    }
}

/// The `(name, section)` pairs of a mapping, in file order. Non-mapping input has none.
pub(super) fn entries(v: &Value) -> Vec<(String, &Value)> {
    v.as_mapping()
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| key_string(k).map(|k| (k, v)))
                .collect()
        })
        .unwrap_or_default()
}

/// Case-insensitive ASCII prefix test that never splits a character.
pub(super) fn starts_with_ci(text: &str, prefix: &str) -> bool {
    text.len() >= prefix.len()
        && text.is_char_boundary(prefix.len())
        && text[..prefix.len()].eq_ignore_ascii_case(prefix)
}

/// The location parser of the original (`asLocationE`): commas become dots, the text is split at
/// `sep`, four or more parts give world and coordinates, six or more add yaw and pitch (extra
/// parts are ignored). The world is not checked: files of worlds that are not loaded wait for
/// their world.
pub(super) fn parse_location(text: &str, sep: char) -> Result<Location, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("the location is empty".to_owned());
    }
    let text = text.replace(',', ".");
    let parts: Vec<&str> = text.split(sep).collect();
    if parts.len() < 4 {
        return Err(format!("wrong location format: {text}"));
    }
    let world = parts[0].trim();
    if world.is_empty() {
        return Err("the world name is empty".to_owned());
    }
    let num = |field: &str, s: &str| -> Result<f64, String> {
        match s.trim().parse::<f64>() {
            Ok(v) if v.is_finite() => Ok(v),
            _ => Err(format!("{field} is not a number: `{}`", s.trim())),
        }
    };
    let mut loc = Location::new(
        world,
        num("x", parts[1])?,
        num("y", parts[2])?,
        num("z", parts[3])?,
    );
    if parts.len() >= 6 {
        // The original reads them and then forces the pitch to 0 and the yaw to the facing;
        // they are only validated here.
        num("yaw", parts[4])?;
        num("pitch", parts[5])?;
    }
    loc.yaw = 0.0;
    loc.pitch = 0.0;
    Ok(loc)
}

/// A hologram with one page of the given lines (no actions).
pub(super) fn single_page(
    name: &str,
    location: Location,
    lines: &[String],
    defaults: &Defaults,
) -> Hologram {
    let mut h = Hologram::new(name, location, defaults);
    h.pages = vec![Page {
        lines: lines
            .iter()
            .map(|l| Line::new(l.clone(), defaults))
            .collect(),
        ..Page::default()
    }];
    h
}

/// A hologram with several pages: every page gets `PREV_PAGE` on left click and `NEXT_PAGE` on
/// right click, as the original's page converters do. No pages gives one empty page.
pub(super) fn paged(
    name: &str,
    location: Location,
    pages: &[Vec<String>],
    defaults: &Defaults,
) -> Hologram {
    let mut h = Hologram::new(name, location, defaults);
    let built: Vec<Page> = pages
        .iter()
        .map(|lines| {
            let mut page = Page {
                lines: lines
                    .iter()
                    .map(|l| Line::new(l.clone(), defaults))
                    .collect(),
                ..Page::default()
            };
            page.actions.insert(
                ClickType::Left,
                vec![Action::PrevPage(Some(name.to_owned()))],
            );
            page.actions.insert(
                ClickType::Right,
                vec![Action::NextPage(Some(name.to_owned()))],
            );
            page
        })
        .collect();
    h.pages = if built.is_empty() {
        vec![Page::default()]
    } else {
        built
    };
    h
}

/// Collects holograms and counters while a converter walks its file.
#[derive(Debug, Default)]
pub(super) struct Builder {
    holograms: Vec<Hologram>,
    skipped: usize,
    failed: usize,
    notes: Vec<String>,
    omitted: usize,
}

impl Builder {
    fn note(&mut self, text: String) {
        if self.notes.len() < MAX_NOTES {
            self.notes.push(text);
        } else {
            self.omitted += 1;
        }
    }

    /// Counts a skipped hologram with a reason.
    pub(super) fn skip(&mut self, name: &str, why: &str) {
        self.skipped += 1;
        self.note(format!("Skipped '{name}': {why}"));
    }

    /// Counts a failed hologram with a reason.
    pub(super) fn fail(&mut self, name: &str, why: &str) {
        self.failed += 1;
        self.note(format!("Cannot convert '{name}': {why}"));
    }

    /// Adds a finished hologram; a name the plugin refuses fails instead.
    pub(super) fn add(&mut self, hologram: Hologram) {
        if !is_valid_name(&hologram.name) {
            self.fail(
                &hologram.name.clone(),
                "the name may only contain letters, digits, _ and -",
            );
            return;
        }
        if self.holograms.len() >= MAX_HOLOGRAMS {
            let name = hologram.name.clone();
            self.fail(&name, "too many holograms in one file");
            return;
        }
        if self.holograms.iter().any(|h| h.name == hologram.name) {
            let name = hologram.name.clone();
            self.skip(&name, "a hologram with that name was already converted");
            return;
        }
        self.holograms.push(hologram);
    }

    /// Adds a note that does not change a counter.
    pub(super) fn info(&mut self, text: impl Into<String>) {
        self.note(text.into());
    }

    pub(super) fn finish(mut self) -> Converted {
        if self.omitted > 0 {
            let n = self.omitted;
            self.notes.push(format!("... and {n} more notes"));
        }
        Converted {
            report: Report::of(self.holograms.len(), self.skipped, self.failed),
            holograms: self.holograms,
            notes: self.notes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locations() {
        let ok = |t: &str, sep: char| parse_location(t, sep).unwrap();
        assert_eq!(ok("w:1:2:3", ':'), Location::new("w", 1.0, 2.0, 3.0));
        assert_eq!(ok("w;1,5;2;3", ';'), Location::new("w", 1.5, 2.0, 3.0));
        assert_eq!(
            ok(" w : 1 : 2 : 3 ", ':'),
            Location::new("w", 1.0, 2.0, 3.0)
        );
        assert_eq!(ok("w:1:2:3:90:45", ':'), Location::new("w", 1.0, 2.0, 3.0));
        assert_eq!(
            ok("w:1:2:3:90:45:7:8", ':'),
            Location::new("w", 1.0, 2.0, 3.0)
        );
        // Five parts: the fifth is ignored like the original does.
        assert_eq!(ok("w:1:2:3:90", ':'), Location::new("w", 1.0, 2.0, 3.0));
        assert_eq!(
            ok("123e4567-e89b-12d3-a456-426614174000:0:0:0", ':').world,
            "123e4567-e89b-12d3-a456-426614174000"
        );
        for bad in [
            "",
            "   ",
            "w:1:2",
            ":1:2:3",
            "w:a:2:3",
            "w:1:2:NaN",
            "w:1:inf:3",
            "w:1:2:3:x:5",
            "w:1:2:3:5:y",
        ] {
            assert!(parse_location(bad, ':').is_err(), "{bad}");
        }
        assert!(parse_location("w:1:2:3", ';').is_err());
    }

    #[test]
    fn yaml_helpers() {
        let v = parse_yaml("a:\n  b: 5\n  c: [x, 2, true, [y], {z: 1}]\n7: seven\n").unwrap();
        assert_eq!(string_at(&v, &["a", "b"]).as_deref(), Some("5"));
        assert_eq!(number_at(&v, &["a", "b"]), Some(5.0));
        assert_eq!(number_at(&v, &["a", "c"]), None);
        assert_eq!(string_at(&v, &["a", "nope"]), None);
        assert_eq!(string_at(&v, &["a", "b", "deeper"]), None);
        assert_eq!(
            string_list(child(child(&v, "a").unwrap(), "c")),
            vec!["x", "2", "true"]
        );
        assert!(string_list(None).is_empty());
        assert!(string_list(child(&v, "7")).is_empty());
        let names: Vec<_> = entries(&v).into_iter().map(|(k, _)| k).collect();
        assert_eq!(names, vec!["a", "7"]);
        assert!(entries(&Value::Null).is_empty());
    }

    #[test]
    fn yaml_input_edge_cases() {
        assert!(parse_yaml("").unwrap().is_mapping());
        assert!(parse_yaml("\u{feff}a: 1").unwrap().is_mapping());
        assert!(parse_yaml("a: [").is_err());
        assert!(parse_yaml("- 1").unwrap().is_sequence());
    }

    #[test]
    fn prefix_test_is_case_insensitive_and_char_safe() {
        assert!(starts_with_ci("icon: STONE", "ICON:"));
        assert!(starts_with_ci("ICON:", "icon:"));
        assert!(!starts_with_ci("ico", "ICON:"));
        assert!(!starts_with_ci("ünïcode", "ICON:"));
        assert!(!starts_with_ci("", "ICON:"));
    }

    #[test]
    fn builder_rules() {
        let d = Defaults::default();
        let loc = || Location::new("w", 0.0, 0.0, 0.0);
        let mut b = Builder::default();
        b.add(single_page("ok", loc(), &["x".into()], &d));
        b.add(single_page("bad name", loc(), &[], &d));
        b.add(single_page("ok", loc(), &[], &d));
        b.skip("s", "because");
        b.fail("f", "broken");
        let c = b.finish();
        assert_eq!(c.holograms.len(), 1);
        assert_eq!(c.report, Report::of(1, 2, 2));
        assert_eq!(c.report.total, 5);
        assert!(c.notes.iter().any(|n| n.contains("Skipped 's': because")));
        assert!(c.notes.iter().any(|n| n.contains("Cannot convert 'f'")));
    }

    #[test]
    fn notes_are_capped() {
        let mut b = Builder::default();
        for i in 0..(MAX_NOTES + 10) {
            b.fail(&format!("n{i}"), "x");
        }
        let c = b.finish();
        assert_eq!(c.report.failed, MAX_NOTES + 10);
        assert_eq!(c.notes.len(), MAX_NOTES + 1);
        assert!(c.notes.last().is_some_and(|n| n.contains("10 more")));
    }

    #[test]
    fn paged_adds_page_actions_to_every_page() {
        let d = Defaults::default();
        let h = paged(
            "p",
            Location::new("w", 0.0, 0.0, 0.0),
            &[vec!["a".into()], vec!["b".into(), "c".into()]],
            &d,
        );
        assert_eq!(h.pages.len(), 2);
        assert_eq!(h.pages[1].lines.len(), 2);
        for p in &h.pages {
            assert_eq!(
                p.actions[&ClickType::Left],
                vec![Action::PrevPage(Some("p".into()))]
            );
            assert_eq!(
                p.actions[&ClickType::Right],
                vec![Action::NextPage(Some("p".into()))]
            );
        }
        let empty = paged("p", Location::new("w", 0.0, 0.0, 0.0), &[], &d);
        assert_eq!(empty.pages.len(), 1);
        assert!(empty.pages[0].lines.is_empty());
        assert!(!empty.pages[0].has_actions());
    }

    #[test]
    fn single_page_uses_the_kind_heights() {
        let d = Defaults::default();
        let h = single_page(
            "s",
            Location::new("w", 0.0, 0.0, 0.0),
            &["text".into(), "#ICON: STONE".into(), String::new()],
            &d,
        );
        let heights: Vec<f64> = h.pages[0].lines.iter().map(|l| l.height).collect();
        assert_eq!(heights, vec![0.3, 0.6, 0.3]);
        assert!(h.persistent);
    }
}
