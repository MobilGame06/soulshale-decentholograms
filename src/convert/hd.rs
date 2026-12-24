//! HolographicDisplays: `plugins/HolographicDisplays/database.yml`.
//!
//! ```yaml
//! name:
//!   location: world, x, y, z          # 2.x
//!   lines: ['text', 'ICON: DIAMOND', '{papi: player_name}', '{empty}']
//! name3:
//!   position: {world: world, x: 1.0, y: 2.0, z: 3.0}   # 3.x
//!   lines: [...]
//! ```

use serde_yaml_ng::Value;

use super::common::{
    Builder, child, entries, number_at, parse_location, parse_yaml, scalar_string, single_page,
    starts_with_ci, string_at, string_list,
};
use super::{ConvertError, Converted, Converter};
use crate::config::Defaults;
use crate::model::Location;

/// The HolographicDisplays converter.
pub struct HolographicDisplays;

/// Replaces every `{papi: name}` by `%name%` (up to the first `}`; the original matches greedily
/// and would merge two placeholders of one line, this keeps them apart).
pub(super) fn convert_papi(line: &str) -> String {
    const OPEN: &str = "{papi: ";
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(i) = rest.find(OPEN) {
        let after = &rest[i + OPEN.len()..];
        match after.find('}') {
            Some(end) if end > 0 => {
                out.push_str(&rest[..i]);
                out.push('%');
                out.push_str(&after[..end]);
                out.push('%');
                rest = &after[end + 1..];
            }
            _ => {
                out.push_str(&rest[..i + OPEN.len()]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn prepare(line: &str) -> String {
    let line = convert_papi(line);
    if starts_with_ci(&line, "ICON:") {
        return format!("#{line}");
    }
    if line.trim().eq_ignore_ascii_case("{empty}") {
        return String::new();
    }
    line
}

/// A line of the file: text, or (newer files) a section with a `text` key.
fn lines_of(holo: &Value) -> Vec<String> {
    match child(holo, "lines") {
        Some(Value::Sequence(items)) => items
            .iter()
            .filter_map(|i| match i {
                Value::Mapping(_) => string_at(i, &["text"]),
                other => scalar_string(other),
            })
            .collect(),
        other => string_list(other),
    }
}

fn location_of(holo: &Value) -> Result<Location, String> {
    if let Some(text) = string_at(holo, &["location"]).filter(|t| !t.trim().is_empty()) {
        return parse_location(&text.replace(", ", ":"), ':');
    }
    // The 3.x layout.
    let Some(world) = string_at(holo, &["position", "world"]) else {
        return Err("no location and no position.world".to_owned());
    };
    let coord = |k: &str| number_at(holo, &["position", k]).unwrap_or(0.0);
    let (x, y, z) = (coord("x"), coord("y"), coord("z"));
    if world.trim().is_empty() || ![x, y, z].iter().all(|v| v.is_finite()) {
        return Err("invalid position".to_owned());
    }
    Ok(Location::new(world.trim(), x, y, z))
}

impl Converter for HolographicDisplays {
    fn plugin(&self) -> &'static str {
        "HolographicDisplays"
    }

    fn default_file(&self) -> &'static str {
        "HolographicDisplays/database.yml"
    }

    fn limited(&self) -> bool {
        false
    }

    fn convert(&self, input: &str, defaults: &Defaults) -> Result<Converted, ConvertError> {
        let root = parse_yaml(input)?;
        let mut out = Builder::default();
        for (name, holo) in entries(&root) {
            let loc = match location_of(holo) {
                Ok(l) => l,
                Err(e) => {
                    out.fail(&name, &format!("invalid location: {e}"));
                    continue;
                }
            };
            let lines: Vec<String> = lines_of(holo).iter().map(|l| prepare(l)).collect();
            out.add(single_page(&name, loc, &lines, defaults));
        }
        Ok(out.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::Report;

    fn run(input: &str) -> Converted {
        HolographicDisplays
            .convert(input, &Defaults::default())
            .unwrap()
    }

    #[test]
    fn a_2x_and_3x_sample() {
        let c = run("\
old:
  location: world, 10.5, 64.0, -3.5
  lines:
  - '&eHello {papi: player_name}!'
  - 'ICON: DIAMOND'
  - '{empty}'
  - ' {EMPTY} '
  - 'Money: {papi: vault_eco_balance} / {papi: vault_eco_rank}'
new:
  position:
    world: nether
    x: 1.5
    y: 2
    z: -3
  lines:
  - 'text'
  - text: 'from a section'
  - 7
broken:
  lines: [x]
badworld:
  location: ''
  lines: [x]
badnumber:
  location: world, x, 1, 1
  lines: [x]
");
        assert_eq!(c.report, Report::of(2, 0, 3));
        let old = &c.holograms[0];
        assert_eq!(old.name, "old");
        assert_eq!(old.location.world, "world");
        assert_eq!(
            (old.location.x, old.location.y, old.location.z),
            (10.5, 64.0, -3.5)
        );
        let lines: Vec<&str> = old.pages[0]
            .lines
            .iter()
            .map(|l| l.content.as_str())
            .collect();
        assert_eq!(
            lines,
            vec![
                "&eHello %player_name%!",
                "#ICON: DIAMOND",
                "",
                "",
                "Money: %vault_eco_balance% / %vault_eco_rank%",
            ]
        );
        let new = &c.holograms[1];
        assert_eq!(new.location.world, "nether");
        assert_eq!(
            (new.location.x, new.location.y, new.location.z),
            (1.5, 2.0, -3.0)
        );
        let lines: Vec<&str> = new.pages[0]
            .lines
            .iter()
            .map(|l| l.content.as_str())
            .collect();
        assert_eq!(lines, vec!["text", "from a section", "7"]);
    }

    #[test]
    fn papi_table() {
        for (input, want) in [
            ("{papi: a}", "%a%"),
            ("x{papi: a}y", "x%a%y"),
            ("{papi: a}{papi: b}", "%a%%b%"),
            ("{papi: a} and {papi: b}", "%a% and %b%"),
            ("{papi: }", "{papi: }"),
            ("{papi: a", "{papi: a"),
            ("{papi:a}", "{papi:a}"),
            ("{PAPI: a}", "{PAPI: a}"),
            ("no placeholder", "no placeholder"),
            ("{papi: {papi: a}", "%{papi: a%"),
            ("", ""),
            ("\u{e9}{papi: \u{e9}}\u{e9}", "\u{e9}%\u{e9}%\u{e9}"),
        ] {
            assert_eq!(convert_papi(input), want, "{input}");
        }
    }

    #[test]
    fn position_defaults_missing_coordinates_to_zero() {
        let c = run("a:\n  position:\n    world: w\n  lines: [x]\n");
        assert_eq!(c.report, Report::of(1, 0, 0));
        assert_eq!(c.holograms[0].location, Location::new("w", 0.0, 0.0, 0.0));
    }

    #[test]
    fn the_location_text_wins_over_the_position() {
        let c = run(
            "a:\n  location: w, 1, 2, 3\n  position: {world: x, x: 9, y: 9, z: 9}\n  lines: [x]\n",
        );
        assert_eq!(c.holograms[0].location, Location::new("w", 1.0, 2.0, 3.0));
    }

    #[test]
    fn odd_input() {
        assert!(
            HolographicDisplays
                .convert("a: [", &Defaults::default())
                .is_err()
        );
        assert_eq!(run("").report, Report::default());
        assert_eq!(run("a: 5\n").report, Report::of(0, 0, 1));
        assert_eq!(
            run("a:\n  position: {world: ''}\n").report,
            Report::of(0, 0, 1)
        );
    }
}
