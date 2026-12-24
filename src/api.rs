//! The plugin API for other plugins: custom event names and payloads, and the `%dh_*%`
//! placeholders. The SDK adapter fires the events with `Ctx::fire` and registers the provider
//! with `services::register_placeholders("dh", ..)`.

use crate::model::PlayerId;

/// Namespace of the placeholders (`%dh_count%`).
pub const PLACEHOLDER_NAMESPACE: &str = "dh";

#[cfg(test)]
mod edge_e_api;

/// Events other plugins can subscribe to (`load.on_custom(name)`). `click` is cancellable.
#[derive(Debug, Clone, PartialEq)]
pub enum ApiEvent {
    /// A player clicked a hologram.
    Click {
        /// Hologram name.
        hologram: String,
        /// 0-based page.
        page: usize,
        /// Click type name (`SHIFT_LEFT`).
        click: String,
        /// The entity id that was hit.
        entity_id: i32,
    },
    /// `/dh reload` ran.
    Reload,
    /// A hologram was enabled.
    Enable {
        /// Hologram name.
        hologram: String,
    },
    /// A hologram was disabled.
    Disable {
        /// Hologram name.
        hologram: String,
    },
    /// A hologram was registered (created or loaded).
    Register {
        /// Hologram name.
        hologram: String,
    },
    /// A hologram was unregistered (deleted or unloaded).
    Unregister {
        /// Hologram name.
        hologram: String,
    },
}

impl ApiEvent {
    /// The custom event name.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Click { .. } => "decentholograms:click",
            Self::Reload => "decentholograms:reload",
            Self::Enable { .. } => "decentholograms:enable",
            Self::Disable { .. } => "decentholograms:disable",
            Self::Register { .. } => "decentholograms:register",
            Self::Unregister { .. } => "decentholograms:unregister",
        }
    }

    /// Every event name.
    pub const NAMES: [&'static str; 6] = [
        "decentholograms:click",
        "decentholograms:reload",
        "decentholograms:enable",
        "decentholograms:disable",
        "decentholograms:register",
        "decentholograms:unregister",
    ];

    /// The payload as key and value text pairs (the adapter writes them as NBT strings).
    #[must_use]
    pub fn fields(&self) -> Vec<(&'static str, String)> {
        match self {
            Self::Click {
                hologram,
                page,
                click,
                entity_id,
            } => vec![
                ("hologram", hologram.clone()),
                ("page", page.to_string()),
                ("click", click.clone()),
                ("entity_id", entity_id.to_string()),
            ],
            Self::Reload => Vec::new(),
            Self::Enable { hologram }
            | Self::Disable { hologram }
            | Self::Register { hologram }
            | Self::Unregister { hologram } => vec![("hologram", hologram.clone())],
        }
    }
}

/// What the placeholder provider can read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stats {
    /// Number of registered holograms.
    pub count: usize,
    /// Plugin version.
    pub version: String,
}

/// Resolves the part after `dh_` (`count`, `version`). Unknown parameters give `None`, so the
/// host leaves the placeholder as written.
#[must_use]
pub fn resolve_placeholder(params: &str, stats: &Stats) -> Option<String> {
    match params.trim().to_ascii_lowercase().as_str() {
        "count" => Some(stats.count.to_string()),
        "version" => Some(stats.version.clone()),
        _ => None,
    }
}

/// What the per-hologram placeholders read about one hologram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HologramFacts {
    /// Whether it is enabled.
    pub enabled: bool,
    /// Number of pages.
    pub pages: usize,
    /// Number of lines on all pages.
    pub lines: usize,
    /// World name.
    pub world: String,
}

/// The data behind the `%dh_*%` placeholders. The adapter implements it over the registry and the
/// viewer sessions; tests use a map.
pub trait PlaceholderSource {
    /// The plugin version.
    fn version(&self) -> String;
    /// Number of holograms.
    fn count(&self) -> usize;
    /// Number of enabled holograms.
    fn enabled_count(&self) -> usize;
    /// Facts about a hologram. The name is matched exactly first, then ignoring case.
    fn hologram(&self, name: &str) -> Option<HologramFacts>;
    /// The 0-based page the viewer sees of a hologram (0 without a session).
    fn page_of(&self, viewer: PlayerId, name: &str) -> usize;
}

/// Every placeholder this plugin provides, for the docs: `(form, meaning)`.
pub const PLACEHOLDERS: &[(&str, &str)] = &[
    ("%dh_count%", "Number of holograms."),
    ("%dh_enabled_count%", "Number of enabled holograms."),
    ("%dh_version%", "Plugin version."),
    (
        "%dh_exists_<hologram>%",
        "true or false: the hologram exists.",
    ),
    (
        "%dh_enabled_<hologram>%",
        "true or false: the hologram is enabled.",
    ),
    ("%dh_pages_<hologram>%", "Number of pages of the hologram."),
    (
        "%dh_lines_<hologram>%",
        "Number of lines on all pages of the hologram.",
    ),
    ("%dh_world_<hologram>%", "World of the hologram."),
    (
        "%dh_page_<hologram>%",
        "The page (1-based) the player currently sees of the hologram.",
    ),
];

/// Resolves the part after `dh_` for a viewer. Hologram names may contain `_`, so the rest after
/// the keyword is the name. Unknown keywords, unknown holograms and `page_` without a player give
/// `None`, so the host leaves the placeholder as written; `exists_` answers `false` for an
/// unknown hologram.
#[must_use]
pub fn resolve(
    params: &str,
    source: &dyn PlaceholderSource,
    viewer: Option<PlayerId>,
) -> Option<String> {
    let params = params.trim();
    let lower = params.to_ascii_lowercase();
    match lower.as_str() {
        "count" => return Some(source.count().to_string()),
        "enabled_count" => return Some(source.enabled_count().to_string()),
        "version" => return Some(source.version()),
        _ => {}
    }
    // The keywords are ASCII, so their length is a valid split point of `params` too.
    let (keyword, name) = ["exists_", "enabled_", "pages_", "lines_", "world_", "page_"]
        .into_iter()
        .find(|k| lower.starts_with(k))
        .map(|k| (k, params[k.len()..].trim()))?;
    if name.is_empty() {
        return None;
    }
    if keyword == "exists_" {
        return Some(source.hologram(name).is_some().to_string());
    }
    let facts = source.hologram(name)?;
    match keyword {
        "enabled_" => Some(facts.enabled.to_string()),
        "pages_" => Some(facts.pages.to_string()),
        "lines_" => Some(facts.lines.to_string()),
        "world_" => Some(facts.world),
        "page_" => viewer.map(|v| source.page_of(v, name).saturating_add(1).to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_the_table() {
        let events = [
            ApiEvent::Click {
                hologram: "h".into(),
                page: 1,
                click: "LEFT".into(),
                entity_id: 5,
            },
            ApiEvent::Reload,
            ApiEvent::Enable {
                hologram: "h".into(),
            },
            ApiEvent::Disable {
                hologram: "h".into(),
            },
            ApiEvent::Register {
                hologram: "h".into(),
            },
            ApiEvent::Unregister {
                hologram: "h".into(),
            },
        ];
        let names: Vec<_> = events.iter().map(ApiEvent::name).collect();
        assert_eq!(names, ApiEvent::NAMES);
        assert_eq!(events[0].fields().len(), 4);
        assert!(events[1].fields().is_empty());
    }

    #[test]
    fn placeholders() {
        let s = Stats {
            count: 3,
            version: "0.1.0".into(),
        };
        assert_eq!(resolve_placeholder("count", &s).as_deref(), Some("3"));
        assert_eq!(resolve_placeholder("Version", &s).as_deref(), Some("0.1.0"));
        assert_eq!(resolve_placeholder("page_shop", &s), None);
    }

    struct Source;

    impl PlaceholderSource for Source {
        fn version(&self) -> String {
            "1.0.0".into()
        }
        fn count(&self) -> usize {
            3
        }
        fn enabled_count(&self) -> usize {
            2
        }
        fn hologram(&self, name: &str) -> Option<HologramFacts> {
            match name.to_ascii_lowercase().as_str() {
                "shop" => Some(HologramFacts {
                    enabled: true,
                    pages: 2,
                    lines: 5,
                    world: "world".into(),
                }),
                "my_shop_2" => Some(HologramFacts {
                    enabled: false,
                    pages: 1,
                    lines: 1,
                    world: "nether".into(),
                }),
                _ => None,
            }
        }
        fn page_of(&self, viewer: PlayerId, name: &str) -> usize {
            if viewer == PlayerId(7) && name.eq_ignore_ascii_case("shop") {
                1
            } else {
                0
            }
        }
    }

    #[test]
    fn dh_placeholder_table() {
        let me = Some(PlayerId(7));
        let other = Some(PlayerId(8));
        for (params, viewer, want) in [
            ("count", None, Some("3")),
            ("COUNT", None, Some("3")),
            (" version ", None, Some("1.0.0")),
            ("enabled_count", None, Some("2")),
            ("enabled_shop", None, Some("true")),
            ("enabled_my_shop_2", None, Some("false")),
            ("Enabled_SHOP", None, Some("true")),
            ("exists_shop", None, Some("true")),
            ("exists_nope", None, Some("false")),
            ("exists_", None, None),
            ("pages_shop", None, Some("2")),
            ("lines_shop", None, Some("5")),
            ("world_my_shop_2", None, Some("nether")),
            ("page_shop", me, Some("2")),
            ("page_shop", other, Some("1")),
            ("page_shop", None, None),
            ("page_nope", me, None),
            ("page_", me, None),
            ("enabled_nope", None, None),
            ("bogus", None, None),
            ("", None, None),
            ("   ", None, None),
            ("enabled", None, None),
            ("\u{e9}_shop", None, None),
            ("enabled_\u{e9}", None, None),
        ] {
            assert_eq!(
                resolve(params, &Source, viewer).as_deref(),
                want,
                "{params} {viewer:?}"
            );
        }
    }

    #[test]
    fn every_documented_placeholder_resolves_or_is_a_known_form() {
        assert!(PLACEHOLDERS.len() >= 9);
        for (form, _) in PLACEHOLDERS {
            assert!(form.starts_with("%dh_") && form.ends_with('%'), "{form}");
            let params = form
                .trim_start_matches("%dh_")
                .trim_end_matches('%')
                .replace("<hologram>", "shop");
            assert!(
                resolve(&params, &Source, Some(PlayerId(7))).is_some(),
                "{form}"
            );
        }
    }
}
