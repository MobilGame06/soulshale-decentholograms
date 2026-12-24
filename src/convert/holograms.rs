//! Holograms: `plugins/Holograms/holograms.yml`.
//!
//! ```yaml
//! holograms:
//!   id:
//!     location: world;x;y;z
//!     lines: ['text', 'ITEM:DIAMOND']
//! ```

use super::common::{
    Builder, child, entries, parse_location, parse_yaml, single_page, starts_with_ci, string_at,
    string_list,
};
use super::{ConvertError, Converted, Converter};
use crate::config::Defaults;

/// The Holograms converter.
pub struct Holograms;

fn prepare(line: &str) -> String {
    if starts_with_ci(line, "ITEM:") {
        format!("#ICON{}", &line[4..])
    } else {
        line.to_owned()
    }
}

impl Converter for Holograms {
    fn plugin(&self) -> &'static str {
        "Holograms"
    }

    fn default_file(&self) -> &'static str {
        "Holograms/holograms.yml"
    }

    fn limited(&self) -> bool {
        true
    }

    fn convert(&self, input: &str, defaults: &Defaults) -> Result<Converted, ConvertError> {
        let root = parse_yaml(input)?;
        let mut out = Builder::default();
        let Some(section) = child(&root, "holograms").filter(|v| v.is_mapping()) else {
            out.info("The file has no 'holograms' section.");
            return Ok(out.finish());
        };
        for (id, holo) in entries(section) {
            let Some(loc_text) = string_at(holo, &["location"]) else {
                out.fail(&id, "the location is missing");
                continue;
            };
            let loc = match parse_location(&loc_text, ';') {
                Ok(l) => l,
                Err(e) => {
                    out.fail(&id, &format!("invalid location: {e}"));
                    continue;
                }
            };
            let lines: Vec<String> = string_list(child(holo, "lines"))
                .iter()
                .map(|l| prepare(l))
                .collect();
            out.add(single_page(&id, loc, &lines, defaults));
        }
        Ok(out.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::Report;

    fn run(input: &str) -> Converted {
        Holograms.convert(input, &Defaults::default()).unwrap()
    }

    #[test]
    fn a_sample_file() {
        let c = run("\
holograms:
  rules:
    location: world;1.5;70;2.5
    lines:
    - '&cRules'
    - 'ITEM:DIAMOND'
    - 'item: STONE'
    - 'ITEMS are fun'
  nolines:
    location: nether;0;0;0
  noloc:
    lines: [x]
  badloc:
    location: world;x;1;1
    lines: [x]
");
        assert_eq!(c.report, Report::of(2, 0, 2));
        let h = &c.holograms[0];
        assert_eq!(h.name, "rules");
        assert_eq!(h.location.x, 1.5);
        let lines: Vec<&str> = h.pages[0]
            .lines
            .iter()
            .map(|l| l.content.as_str())
            .collect();
        assert_eq!(
            lines,
            vec!["&cRules", "#ICON:DIAMOND", "#ICON: STONE", "ITEMS are fun"]
        );
        assert!((h.pages[0].lines[1].height - 0.6).abs() < 1e-9);
        assert!(c.holograms[1].pages[0].lines.is_empty());
    }

    #[test]
    fn odd_input() {
        assert!(Holograms.convert("a: [", &Defaults::default()).is_err());
        assert_eq!(run("").report, Report::default());
        assert_eq!(run("holograms:\n").report, Report::default());
        assert_eq!(run("holograms: 5\n").report, Report::default());
        assert!(run("other: 1\n").notes[0].contains("'holograms'"));
    }

    #[test]
    fn prefix_replacement() {
        assert_eq!(prepare("ITEM:STONE"), "#ICON:STONE");
        assert_eq!(prepare("item:STONE"), "#ICON:STONE");
        assert_eq!(prepare("ITEM"), "ITEM");
        assert_eq!(prepare("x ITEM:y"), "x ITEM:y");
        assert_eq!(prepare("\u{e9}tem:"), "\u{e9}tem:");
    }
}
