//! FutureHolograms: `plugins/FutureHolograms/holograms.yml`.
//!
//! ```yaml
//! shop:
//!   location: world,10.5,64,-3.5
//!   refresh: 20
//!   page1:
//!     lines: ['text', 'ICON:...']
//!   page2:
//!     lines: ['more']
//! ```

use super::common::{
    Builder, child, entries, paged, parse_location, parse_yaml, string_at, string_list,
};
use super::{ConvertError, Converted, Converter};
use crate::config::Defaults;

/// The FutureHolograms converter.
pub struct FutureHolograms;

/// Keys of a hologram section that are settings, not pages.
fn is_setting(key: &str) -> bool {
    matches!(
        key,
        "default" | "refresh" | "cooldown" | "refreshRate" | "location"
    )
}

impl Converter for FutureHolograms {
    fn plugin(&self) -> &'static str {
        "FutureHolograms"
    }

    fn default_file(&self) -> &'static str {
        "FutureHolograms/holograms.yml"
    }

    fn limited(&self) -> bool {
        true
    }

    fn convert(&self, input: &str, defaults: &Defaults) -> Result<Converted, ConvertError> {
        let root = parse_yaml(input)?;
        let mut out = Builder::default();
        for (name, section) in entries(&root) {
            if !section.is_mapping() {
                out.fail(&name, "not a hologram section");
                continue;
            }
            let Some(loc_text) = string_at(section, &["location"]) else {
                out.fail(&name, "the location is missing");
                continue;
            };
            let loc = match parse_location(&loc_text.replace(',', ":"), ':') {
                Ok(l) => l,
                Err(e) => {
                    out.fail(&name, &format!("invalid location: {e}"));
                    continue;
                }
            };
            let mut pages = Vec::new();
            for (key, page) in entries(section) {
                if is_setting(&key) {
                    continue;
                }
                let lines = string_list(child(page, "lines"));
                if !lines.is_empty() {
                    pages.push(lines);
                }
            }
            out.add(paged(&name, loc, &pages, defaults));
        }
        Ok(out.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::Report;

    fn run(input: &str) -> Converted {
        FutureHolograms
            .convert(input, &Defaults::default())
            .unwrap()
    }

    #[test]
    fn a_sample_file() {
        let c = run("\
shop:
  location: world,10.5,64,-3.5
  refresh: 20
  default: page1
  page1:
    lines:
    - '&bShop'
    - 'ICON:EMERALD'
  empty:
    lines: []
  page2:
    lines:
    - 'Second'
  note: just a value
nolocation:
  page1:
    lines: [x]
badlocation:
  location: world,a,b,c
  page1:
    lines: [x]
");
        assert_eq!(c.report, Report::of(1, 0, 2));
        let h = &c.holograms[0];
        assert_eq!(h.name, "shop");
        assert_eq!(
            (h.location.x, h.location.y, h.location.z),
            (10.5, 64.0, -3.5)
        );
        assert_eq!(h.pages.len(), 2);
        assert_eq!(h.pages[0].lines[1].content, "ICON:EMERALD");
        assert_eq!(h.pages[1].lines[0].content, "Second");
        assert!(h.pages[0].has_actions());
    }

    #[test]
    fn only_settings_means_one_empty_page() {
        let c = run("a:\n  location: w,1,2,3\n  refresh: 5\n");
        assert_eq!(c.report, Report::of(1, 0, 0));
        assert!(c.holograms[0].pages[0].lines.is_empty());
    }

    #[test]
    fn odd_input() {
        assert!(FutureHolograms.convert("[", &Defaults::default()).is_err());
        assert_eq!(run("").report, Report::default());
        assert_eq!(run("a: 1\nb: [1]\n").report, Report::of(0, 0, 2));
    }

    #[test]
    fn settings_are_not_pages() {
        for k in ["default", "refresh", "cooldown", "refreshRate", "location"] {
            assert!(is_setting(k));
        }
        assert!(!is_setting("page1"));
        assert!(!is_setting("Default"));
    }
}
