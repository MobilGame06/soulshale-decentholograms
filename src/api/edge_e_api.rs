//! Edge cases of the `%dh_*%` placeholders and the API events (audit area E).

use std::collections::BTreeMap;

use super::*;

#[derive(Default)]
struct Src {
    holos: BTreeMap<String, HologramFacts>,
}

impl Src {
    fn with(names: &[&str]) -> Self {
        let mut s = Src::default();
        for n in names {
            s.holos.insert(
                (*n).to_owned(),
                HologramFacts {
                    enabled: true,
                    pages: 3,
                    lines: 7,
                    world: "w".into(),
                },
            );
        }
        s
    }
}

impl PlaceholderSource for Src {
    fn version(&self) -> String {
        "1.0.0".into()
    }
    fn count(&self) -> usize {
        self.holos.len()
    }
    fn enabled_count(&self) -> usize {
        self.holos.len()
    }
    fn hologram(&self, name: &str) -> Option<HologramFacts> {
        self.holos
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    }
    fn page_of(&self, _: PlayerId, _: &str) -> usize {
        usize::MAX
    }
}

#[test]
fn odd_parameters_never_panic() {
    let s = Src::with(&["a", "my_shop"]);
    let long = "x".repeat(100_000);
    for p in [
        "",
        " ",
        "_",
        "__",
        "exists_",
        "exists__",
        "exists_ ",
        "page_",
        "world_\u{e9}",
        "\u{e9}",
        "\u{130}xists_a",
        "EXISTS_\u{e9}",
        "exists_\0",
        "pages_\n",
        "%",
        "%%",
        "dh_count",
        "count_",
        "count ",
        "COUNT\0",
        "\u{1f600}",
        "enabled_count_",
        &long,
    ] {
        let _ = resolve(p, &s, None);
        let _ = resolve(p, &s, Some(PlayerId(1)));
        let _ = resolve_placeholder(p, &Stats::default());
    }
    let long_name = format!("exists_{long}");
    assert_eq!(resolve(&long_name, &s, None).as_deref(), Some("false"));
}

#[test]
fn names_with_underscores_and_case_resolve_by_the_rest_after_the_keyword() {
    let s = Src::with(&["my_shop"]);
    assert_eq!(resolve("exists_my_shop", &s, None).as_deref(), Some("true"));
    assert_eq!(resolve("EXISTS_MY_SHOP", &s, None).as_deref(), Some("true"));
    assert_eq!(resolve("pages_ my_shop ", &s, None).as_deref(), Some("3"));
    assert_eq!(resolve("exists_my", &s, None).as_deref(), Some("false"));
    // A hologram whose name starts with a keyword still works through its own prefix.
    let s = Src::with(&["pages_x"]);
    assert_eq!(resolve("pages_pages_x", &s, None).as_deref(), Some("3"));
    assert_eq!(resolve("lines_pages_x", &s, None).as_deref(), Some("7"));
    assert_eq!(resolve("pages_x", &s, None), None);
}

#[test]
fn the_page_placeholder_never_overflows() {
    let s = Src::with(&["a"]);
    // `page_of` returns usize::MAX here: +1 must not panic in debug builds.
    let r = std::panic::catch_unwind(|| resolve("page_a", &s, Some(PlayerId(1))));
    assert!(r.is_ok());
}

#[test]
fn placeholder_keywords_and_table_agree() {
    for (form, meaning) in PLACEHOLDERS {
        assert!(!meaning.is_empty());
        assert_eq!(form.matches('%').count(), 2, "{form}");
    }
}

#[test]
fn event_fields_keep_hostile_names_as_plain_text() {
    let name = "a\nb\0c\u{1f600}".to_owned();
    for e in [
        ApiEvent::Enable {
            hologram: name.clone(),
        },
        ApiEvent::Disable {
            hologram: name.clone(),
        },
        ApiEvent::Register {
            hologram: name.clone(),
        },
        ApiEvent::Unregister {
            hologram: name.clone(),
        },
    ] {
        assert_eq!(e.fields(), vec![("hologram", name.clone())]);
        assert!(ApiEvent::NAMES.contains(&e.name()));
    }
    let click = ApiEvent::Click {
        hologram: name.clone(),
        page: usize::MAX,
        click: "SHIFT_LEFT".into(),
        entity_id: i32::MIN,
    };
    let f = click.fields();
    assert_eq!(f[1].1, usize::MAX.to_string());
    assert_eq!(f[3].1, i32::MIN.to_string());
    assert_eq!(f.len(), 4);
}

#[test]
fn event_names_are_namespaced_and_unique() {
    let mut names = ApiEvent::NAMES.to_vec();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 6);
    assert!(names.iter().all(|n| n.starts_with("decentholograms:")));
    assert!(!ApiEvent::Reload.name().is_empty());
    assert_eq!(PLACEHOLDER_NAMESPACE, "dh");
}
