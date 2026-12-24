//! CMI: `plugins/CMI/Saves/holograms.yml` (older versions `plugins/CMI/holograms.yml`).
//!
//! ```yaml
//! HoloName:
//!   Loc: world;x;y;z
//!   Lines:
//!   - 'text'
//!   - '!nextpage!'
//!   - 'ICON:DIAMOND'
//! ```

use serde_yaml_ng::Value;

use super::common::{
    Builder, child, entries, paged, parse_location, parse_yaml, starts_with_ci, string_at,
    string_list,
};
use super::{ConvertError, Converted, Converter};
use crate::config::Defaults;

/// The CMI converter.
pub struct Cmi;

/// The line that starts a new page.
const NEXT_PAGE: &str = "!nextpage!";

fn prepare(line: &str) -> String {
    if starts_with_ci(line, "ICON:") {
        format!("#{line}")
    } else {
        line.to_owned()
    }
}

/// Splits the lines at `!nextpage!` (any case). Every marker closes the current page, even an
/// empty one; the last page is kept only when it has lines. (The original shares one list between
/// the pages and so loses the earlier pages; this keeps them as intended.)
pub(super) fn split_pages(lines: &[String]) -> Vec<Vec<String>> {
    let mut pages = Vec::new();
    let mut current = Vec::new();
    for line in lines {
        if line.eq_ignore_ascii_case(NEXT_PAGE) {
            pages.push(std::mem::take(&mut current));
        } else {
            current.push(prepare(line));
        }
    }
    if !current.is_empty() {
        pages.push(current);
    }
    pages
}

fn convert_section(name: &str, section: &Value, defaults: &Defaults, out: &mut Builder) {
    // The auto-generated holograms CMI uses for its page switching.
    if name.ends_with("#>") || name.ends_with("#<") {
        out.skip(name, "an auto-generated next/previous page hologram");
        return;
    }
    let Some(loc_text) = string_at(section, &["Loc"]) else {
        out.fail(name, "the location (Loc) is missing");
        return;
    };
    let loc = match parse_location(&loc_text.replace(';', ":"), ':') {
        Ok(l) => l,
        Err(e) => {
            out.fail(name, &format!("invalid location: {e}"));
            return;
        }
    };
    let pages = split_pages(&string_list(child(section, "Lines")));
    out.add(paged(name, loc, &pages, defaults));
}

impl Converter for Cmi {
    fn plugin(&self) -> &'static str {
        "CMI"
    }

    fn default_file(&self) -> &'static str {
        "CMI/Saves/holograms.yml"
    }

    fn fallback_file(&self) -> Option<&'static str> {
        Some("CMI/holograms.yml")
    }

    fn limited(&self) -> bool {
        true
    }

    fn convert(&self, input: &str, defaults: &Defaults) -> Result<Converted, ConvertError> {
        let root = parse_yaml(input)?;
        let mut out = Builder::default();
        for (name, section) in entries(&root) {
            convert_section(&name, section, defaults, &mut out);
        }
        Ok(out.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::Report;
    use crate::model::{Action, ClickType};

    fn run(input: &str) -> Converted {
        Cmi.convert(input, &Defaults::default()).unwrap()
    }

    #[test]
    fn a_sample_file() {
        let c = run("\
Spawn:
  Loc: world;10.5;64.0;-3.5
  Lines:
  - '&6Welcome'
  - 'ICON:DIAMOND'
  - '!nextpage!'
  - 'Page two'
  - '!NextPage!'
  - 'Page three'
Spawn#>:
  Loc: world;11;64;-3
  Lines: ['Next']
Spawn#<:
  Loc: world;9;64;-3
  Lines: ['Prev']
Broken:
  Lines: ['x']
BadLoc:
  Loc: nowhere
  Lines: ['x']
");
        assert_eq!(c.report, Report::of(1, 2, 2));
        let h = &c.holograms[0];
        assert_eq!(h.name, "Spawn");
        assert_eq!(
            (h.location.world.as_str(), h.location.x, h.location.y),
            ("world", 10.5, 64.0)
        );
        assert_eq!(h.location.z, -3.5);
        assert_eq!(h.pages.len(), 3);
        let content = |p: usize| -> Vec<&str> {
            h.pages[p]
                .lines
                .iter()
                .map(|l| l.content.as_str())
                .collect()
        };
        assert_eq!(content(0), vec!["&6Welcome", "#ICON:DIAMOND"]);
        assert_eq!(content(1), vec!["Page two"]);
        assert_eq!(content(2), vec!["Page three"]);
        for p in &h.pages {
            assert_eq!(
                p.actions[&ClickType::Left],
                vec![Action::PrevPage(Some("Spawn".into()))]
            );
            assert_eq!(
                p.actions[&ClickType::Right],
                vec![Action::NextPage(Some("Spawn".into()))]
            );
        }
        assert!(c.notes.iter().any(|n| n.contains("Spawn#>")));
        assert!(c.notes.iter().any(|n| n.contains("Broken")));
        assert!(c.notes.iter().any(|n| n.contains("BadLoc")));
    }

    #[test]
    fn page_splitting_table() {
        let l = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let p = |v: &[&[&str]]| v.iter().map(|x| l(x)).collect::<Vec<_>>();
        assert_eq!(split_pages(&l(&[])), p(&[]));
        assert_eq!(split_pages(&l(&["a"])), p(&[&["a"]]));
        assert_eq!(
            split_pages(&l(&["a", "!nextpage!", "b"])),
            p(&[&["a"], &["b"]])
        );
        assert_eq!(split_pages(&l(&["a", "!nextpage!"])), p(&[&["a"]]));
        assert_eq!(split_pages(&l(&["!nextpage!", "a"])), p(&[&[], &["a"]]));
        assert_eq!(
            split_pages(&l(&["a", "!nextpage!", "!nextpage!", "b"])),
            p(&[&["a"], &[], &["b"]])
        );
        assert_eq!(split_pages(&l(&["!nextpage!"])), p(&[&[]]));
        // Not exactly the marker: stays a line.
        assert_eq!(split_pages(&l(&[" !nextpage!"])), p(&[&[" !nextpage!"]]));
    }

    #[test]
    fn colon_in_location_and_unicode() {
        let c = run(
            "Ünï:\n  Loc: 'w:1;2;3'\n  Lines: ['x']\nok:\n  Loc: 'w;1;2;3;90;0'\n  Lines: ['\u{2588} bar']\n",
        );
        // The first name is not a valid hologram name; the second is fine.
        assert_eq!(c.holograms.len(), 1);
        assert_eq!(c.holograms[0].pages[0].lines[0].content, "\u{2588} bar");
        assert_eq!(c.report.failed, 1);
    }

    #[test]
    fn hologram_without_lines_is_one_empty_page() {
        let c = run("empty:\n  Loc: w;0;0;0\n");
        assert_eq!(c.report, Report::of(1, 0, 0));
        assert_eq!(c.holograms[0].pages.len(), 1);
        assert!(c.holograms[0].pages[0].lines.is_empty());
    }

    #[test]
    fn broken_and_odd_input() {
        assert!(Cmi.convert("a: [", &Defaults::default()).is_err());
        assert_eq!(run("").report, Report::default());
        assert_eq!(run("- a\n- b\n").report, Report::default());
        assert_eq!(run("just text").report, Report::default());
        // A section that is a plain value has no location.
        assert_eq!(run("a: 5\n").report, Report::of(0, 0, 1));
    }
}
