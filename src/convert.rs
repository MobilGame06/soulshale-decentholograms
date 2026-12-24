//! Converters from other hologram plugins (CMI, FutureHolograms, GHolo, Holograms,
//! HolographicDisplays). Each [`Converter`] turns the text of the other plugin's data file into
//! holograms; `/dh convert` (`commands/convert.rs`) reads the file, registers and saves the
//! holograms and prints the [`Report`]. The converters are pure: they take text, not a path.

use crate::model::Hologram;

mod cmi;
mod common;
mod ftholograms;
mod gholo;
mod hd;
mod holograms;

#[cfg(test)]
mod edge_e_convert;

pub use common::{MAX_HOLOGRAMS, MAX_NOTES};

/// Counters printed by `/dh convert`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Report {
    /// Holograms found.
    pub total: usize,
    /// Converted.
    pub successful: usize,
    /// Skipped on purpose.
    pub skipped: usize,
    /// Failed.
    pub failed: usize,
}

impl Report {
    /// A report whose total is the sum of the three counters.
    #[must_use]
    pub const fn of(successful: usize, skipped: usize, failed: usize) -> Report {
        Report {
            total: successful + skipped + failed,
            successful,
            skipped,
            failed,
        }
    }
}

/// Why a conversion did not run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConvertError {
    /// The converter is assigned to a later work package.
    NotImplemented(&'static str),
    /// The input could not be read or parsed.
    Input(String),
}

impl std::fmt::Display for ConvertError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotImplemented(what) => write!(f, "not implemented yet: {what}"),
            Self::Input(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for ConvertError {}

/// The result of converting one input file.
#[derive(Debug, Default)]
pub struct Converted {
    /// The new holograms (the caller registers and saves them). Names are valid and unique.
    pub holograms: Vec<Hologram>,
    /// Counters (`successful` is the number of holograms built; the caller moves holograms whose
    /// name already exists from `successful` to `skipped`).
    pub report: Report,
    /// Notes to print (why something was skipped or failed).
    pub notes: Vec<String>,
}

/// A converter for one source plugin.
pub trait Converter: Send + Sync {
    /// The plugin name as typed in `/dh convert <plugin>`.
    fn plugin(&self) -> &'static str;
    /// Where the plugin keeps its file, relative to the server's `plugins` folder.
    fn default_file(&self) -> &'static str;
    /// A second place to look when [`Converter::default_file`] does not exist (older versions).
    fn fallback_file(&self) -> Option<&'static str> {
        None
    }
    /// The file name the source file must have (`holograms.yml`).
    fn file_name(&self) -> &'static str {
        self.default_file()
            .rsplit('/')
            .next()
            .unwrap_or_else(|| self.default_file())
    }
    /// Whether the converter is known to be incomplete ("support is limited").
    fn limited(&self) -> bool;
    /// Converts the text of the source file.
    ///
    /// # Errors
    /// [`ConvertError`].
    fn convert(
        &self,
        input: &str,
        defaults: &crate::config::Defaults,
    ) -> Result<Converted, ConvertError>;
}

/// The plugin names `/dh convert` accepts.
pub const PLUGINS: [&str; 5] = [
    "CMI",
    "FutureHolograms",
    "GHolo",
    "Holograms",
    "HolographicDisplays",
];

/// Short names the original accepts besides the plugin names (`fh`, `gh`, `hd`).
const ALIASES: [(&str, &str); 4] = [
    ("fh", "FutureHolograms"),
    ("fholograms", "FutureHolograms"),
    ("gh", "GHolo"),
    ("hd", "HolographicDisplays"),
];

/// The canonical plugin name for user input (ignores case, accepts the original's aliases).
#[must_use]
pub fn canonical_plugin(name: &str) -> Option<&'static str> {
    let name = name.trim();
    PLUGINS
        .into_iter()
        .find(|p| p.eq_ignore_ascii_case(name))
        .or_else(|| {
            ALIASES
                .iter()
                .find(|(a, _)| a.eq_ignore_ascii_case(name))
                .map(|(_, p)| *p)
        })
}

/// The converter for a plugin name (or alias).
#[must_use]
pub fn converter_for(name: &str) -> Option<&'static dyn Converter> {
    match canonical_plugin(name)? {
        "CMI" => Some(&cmi::Cmi),
        "FutureHolograms" => Some(&ftholograms::FutureHolograms),
        "GHolo" => Some(&gholo::GHolo),
        "Holograms" => Some(&holograms::Holograms),
        "HolographicDisplays" => Some(&hd::HolographicDisplays),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_names() {
        assert_eq!(canonical_plugin("cmi"), Some("CMI"));
        assert_eq!(
            canonical_plugin("holographicdisplays"),
            Some("HolographicDisplays")
        );
        assert_eq!(canonical_plugin("HD"), Some("HolographicDisplays"));
        assert_eq!(canonical_plugin("fh"), Some("FutureHolograms"));
        assert_eq!(canonical_plugin(" gh "), Some("GHolo"));
        assert_eq!(canonical_plugin("x"), None);
        assert_eq!(canonical_plugin(""), None);
    }

    #[test]
    fn every_plugin_has_a_converter_with_a_matching_name() {
        for p in PLUGINS {
            let c = converter_for(p).unwrap_or_else(|| panic!("no converter for {p}"));
            assert_eq!(c.plugin(), p);
            assert!(c.default_file().starts_with(p) || p == "HolographicDisplays");
            assert!(c.default_file().ends_with(c.file_name()));
            assert!(!c.file_name().contains('/'));
        }
        assert!(converter_for("nope").is_none());
    }

    #[test]
    fn limited_flags_match_the_original() {
        let limited = |p: &str| converter_for(p).map(|c| c.limited());
        assert_eq!(limited("CMI"), Some(true));
        assert_eq!(limited("FutureHolograms"), Some(true));
        assert_eq!(limited("Holograms"), Some(true));
        assert_eq!(limited("GHolo"), Some(false));
        assert_eq!(limited("HolographicDisplays"), Some(false));
    }

    #[test]
    fn default_files() {
        let f = |p: &str| converter_for(p).map(|c| c.default_file());
        assert_eq!(f("CMI"), Some("CMI/Saves/holograms.yml"));
        assert_eq!(f("FutureHolograms"), Some("FutureHolograms/holograms.yml"));
        assert_eq!(f("GHolo"), Some("GHolo/data/h.data"));
        assert_eq!(f("Holograms"), Some("Holograms/holograms.yml"));
        assert_eq!(
            f("HolographicDisplays"),
            Some("HolographicDisplays/database.yml")
        );
        assert_eq!(
            converter_for("CMI").and_then(|c| c.fallback_file()),
            Some("CMI/holograms.yml")
        );
        assert_eq!(converter_for("GHolo").and_then(|c| c.fallback_file()), None);
    }

    #[test]
    fn report_total() {
        assert_eq!(Report::of(2, 1, 3).total, 6);
        assert_eq!(Report::default().total, 0);
    }
}
