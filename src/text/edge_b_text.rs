//! Edge-case tests of the text pipeline: colour pass, formatter, replacements, cache.

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::cache::{LruCache, MAX_KEY_BYTES};
use super::color::{
    CachedColors, FullColors, expand_animated_rainbow, has_animated_rainbow, process_at,
};
use super::format::{
    ColorPass, FormatContext, Formatter, HexColors, NoPlaceholders, PlaceholderResolver,
    convert_hex_tags,
};
use super::replace::{
    GuardedResolver, apply_builtins, apply_replacements, contains_placeholders,
    may_hold_host_placeholder,
};
use crate::model::animation::{AnimationSet, NoAnimations};
use crate::model::{FlagSet, PlayerId};

fn within<R>(limit: Duration, name: &str, f: impl FnOnce() -> R) -> R {
    let start = Instant::now();
    let r = f();
    let took = start.elapsed();
    assert!(took < limit, "{name} took {took:?} (limit {limit:?})");
    r
}

fn ctx(name: &str) -> FormatContext {
    FormatContext {
        viewer: None,
        player_name: name.into(),
        page: 1,
        pages: 1,
        flags: FlagSet::empty(),
        tick: 0,
    }
}

const SECS: Duration = Duration::from_secs(8);

// ---- colour pass: hostile structure ----

#[test]
fn colour_pass_never_panics_on_odd_inputs() {
    let pieces = [
        "<",
        ">",
        "{",
        "}",
        "#",
        "&",
        "\u{a7}",
        "/",
        "<#",
        "<#ff",
        "<#ffffff",
        "<#ffffff>",
        "</#",
        "</#ffffff>",
        "{#ffffff}",
        "<RAINBOW",
        "<RAINBOW>",
        "<RAINBOW:9999>",
        "</RAINBOW>",
        "<rainbow:5>",
        "&u",
        "&U",
        "&#",
        "&#12345",
        "&#123456",
        "\u{a7}u",
        "\u{a7}#abcdef",
        "&l",
        "&k&m",
        "x",
        "\u{1f600}",
        "\u{200d}",
        "\u{202e}",
        "\u{0301}",
        "\0",
        "\n",
        "\u{d7ff}",
        "\u{10ffff}",
        "e\u{301}",
        "%",
        "%%",
        "&r",
    ];
    // Every pair and triple of pieces.
    for a in pieces {
        for b in pieces {
            let s = format!("{a}{b}");
            let _ = process_at(&s, 0);
            let _ = process_at(&s, u64::MAX);
            for c in pieces {
                let s = format!("{a}{b}{c}");
                let out = process_at(&s, 12345);
                assert!(
                    !out.contains("&u") || s.contains("&&u") || out.contains("&&"),
                    "{s:?} -> {out:?}"
                );
            }
        }
    }
}

#[test]
fn colour_pass_is_idempotent_on_its_own_output_for_plain_codes() {
    for s in [
        "&aHello &lbold",
        "&#ff0000red",
        "plain",
        "<#ff0000>a</#00ff00>",
    ] {
        let once = process_at(s, 0);
        assert_eq!(process_at(&once, 0), once, "input {s:?}");
    }
}

#[test]
fn unterminated_and_mismatched_tags_stay_text() {
    assert_eq!(process_at("<#ff0000>abc", 0), "&#ff0000abc");
    assert_eq!(process_at("abc</#ff0000>", 0), "abc</#ff0000>");
    // A second opener before the closer ends the search: first opener becomes solid.
    assert_eq!(
        process_at("<#ff0000>a<#00ff00>b</#0000ff>", 0),
        "&#ff0000a&#00ff00b"
    );
    // Mixed bracket styles close each other.
    assert_eq!(
        process_at("<#000000>ab</#ffffff}", 0),
        process_at("{#000000}ab</#ffffff>", 0)
    );
    // Rainbow without a closer is text; a bad number is text.
    assert_eq!(process_at("<RAINBOW>abc", 0), "<RAINBOW>abc");
    assert_eq!(
        process_at("<RAINBOW1234>a</RAINBOW>", 0),
        "<RAINBOW1234>a</RAINBOW>"
    );
    assert_eq!(
        process_at("<RAINBOW:x>a</RAINBOW>", 0),
        "<RAINBOW:x>a</RAINBOW>"
    );
}

#[test]
fn gradient_bodies_edge_cases() {
    // Empty body: nothing to colour, tags vanish.
    assert_eq!(process_at("<#ff0000></#00ff00>", 0), "");
    // Body that is only codes.
    assert_eq!(process_at("<#ff0000>&a&l</#00ff00>", 0), "");
    // One char gets the start colour.
    assert_eq!(process_at("<#123456>x</#abcdef>", 0), "&#123456x");
    // Two chars reach both ends exactly.
    assert_eq!(process_at("<#000000>ab</#ffffff>", 0), "&#000000a&#ffffffb");
    // Wide chars count as one.
    let out = process_at("<#000000>\u{1f600}\u{1f600}</#ffffff>", 0);
    assert_eq!(out, "&#000000\u{1f600}&#ffffff\u{1f600}");
    // Format codes are re-applied to each char.
    let out = process_at("<#000000>&lab</#ffffff>", 0);
    assert_eq!(out, "&#000000&la&#ffffff&lb");
}

#[test]
fn section_sign_handling() {
    assert_eq!(process_at("\u{a7}aHi", 0), "&aHi");
    assert_eq!(process_at("\u{a7}", 0), "\u{a7}");
    assert_eq!(process_at("\u{a7}\u{a7}a", 0), "\u{a7}&a");
    assert_eq!(process_at("\u{a7}zq", 0), "\u{a7}zq");
    assert_eq!(process_at("\u{a7}#ff0000x", 0), "&#ff0000x");
    assert_eq!(process_at("\u{a7}Ru", 0), "&Ru");
    assert!(has_animated_rainbow("\u{a7}uabc"));
    assert!(!has_animated_rainbow("\u{a7}"));
    assert!(!has_animated_rainbow("&"));
    assert_eq!(expand_animated_rainbow("no code", 5), "no code");
    assert!(!expand_animated_rainbow("&uabc", 5).contains("&u"));
}

#[test]
fn animated_rainbow_tick_bounds() {
    for tick in [0u64, 1, 59, 60, 61, u64::MAX, u64::MAX - 1, 1 << 63] {
        let out = process_at("&uHello", tick);
        assert!(!out.contains("&u"), "tick {tick}");
        assert_eq!(out.matches("&#").count(), 5);
    }
    // The cycle is 60 ticks.
    assert_eq!(process_at("&uab", 3), process_at("&uab", 63));
    // A bare &u at the end and doubled ones.
    assert_eq!(process_at("&u", 0), "");
    assert_eq!(process_at("&u&u&u", 0), "");
    let out = process_at("&u&aa", 0);
    assert_eq!(out, "&aa");
}

#[test]
fn rainbow_offset_boundaries() {
    for tag in [
        "<RAINBOW0>",
        "<RAINBOW999>",
        "<RAINBOW:360>",
        "<rainbow:5>",
        "<RAINBOW>",
    ] {
        let out = process_at(&format!("{tag}abc</RAINBOW>"), 0);
        assert_eq!(out.matches("&#").count(), 3, "{tag}");
        assert!(!out.contains("RAINBOW"));
    }
    // Empty body.
    assert_eq!(process_at("<RAINBOW></RAINBOW>", 0), "");
}

// ---- performance ----

#[test]
fn many_unclosed_rainbow_tags_are_linear() {
    let s = "<RAINBOW>a".repeat(100_000);
    let out = within(SECS, "unclosed rainbow", || process_at(&s, 0));
    assert_eq!(out, s);
}

#[test]
fn rainbow_with_late_closer_still_works() {
    let s = format!("{}</RAINBOW>", "<RAINBOW>a".repeat(1000));
    let out = process_at(&s, 0);
    assert!(!out.contains("</RAINBOW>"));
}

#[test]
fn huge_lines_are_handled_in_bounded_time() {
    let mb = 1_000_000;
    let cases: Vec<(&str, String)> = vec![
        ("plain", "a".repeat(mb)),
        ("amp", "&".repeat(mb)),
        ("hash", "#".repeat(mb)),
        ("open gradients", "<#ff0000>a".repeat(mb / 10)),
        ("gradient pairs", "<#ff0000>a</#00ff00>".repeat(mb / 20)),
        ("u codes", "&ua".repeat(mb / 3)),
        ("section", "\u{a7}a".repeat(mb / 3)),
        ("angle", "<".repeat(mb)),
        ("brace hash", "{#".repeat(mb / 2)),
        ("emoji", "\u{1f600}".repeat(mb / 4)),
        (
            "one gradient",
            format!("<#000000>{}</#ffffff>", "x".repeat(mb)),
        ),
        (
            "one rainbow",
            format!("<RAINBOW>{}</RAINBOW>", "x".repeat(mb)),
        ),
        ("one &u", format!("&u{}", "x".repeat(mb))),
    ];
    for (name, s) in cases {
        within(Duration::from_secs(20), name, || process_at(&s, 0));
    }
}

#[test]
fn hex_tag_conversion_is_safe() {
    assert_eq!(convert_hex_tags("<#12345"), "<#12345");
    assert_eq!(convert_hex_tags("<#12345\u{e9}>"), "<#12345\u{e9}>");
    assert_eq!(convert_hex_tags("{#ABCDEF>"), "{#ABCDEF>");
    assert_eq!(convert_hex_tags("<#ABCDEF}"), "<#ABCDEF}");
    assert_eq!(convert_hex_tags(""), "");
    assert_eq!(
        convert_hex_tags("\u{1f600}<#000000>\u{1f600}"),
        "\u{1f600}&#000000\u{1f600}"
    );
    let big = "<#000000>".repeat(100_000);
    assert_eq!(convert_hex_tags(&big).len(), 100_000 * 8);
}

// ---- replacements and built-ins ----

fn pairs(p: &[(&str, &str)]) -> Vec<(String, String)> {
    p.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

#[test]
fn replacement_loops_terminate() {
    // A -> B -> A runs once through the list, in order; no iteration to a fixed point.
    let t = pairs(&[("A", "B"), ("B", "A")]);
    assert_eq!(apply_replacements("AB", &t), "AA");
    let t = pairs(&[("a", "aa")]);
    assert_eq!(apply_replacements("aaa", &t), "aaaaaa");
    let t = pairs(&[("a", "a")]);
    assert_eq!(apply_replacements("aaa", &t), "aaa");
    let t = pairs(&[("a", "")]);
    assert_eq!(apply_replacements("aXa", &t), "X");
    assert_eq!(apply_replacements("", &pairs(&[("", "x")])), "");
}

#[test]
fn builtin_tokens_edge_cases() {
    assert_eq!(apply_builtins("{", "S", 1, 1), "{");
    assert_eq!(apply_builtins("{player", "S", 1, 1), "{player");
    assert_eq!(apply_builtins("{{player}}", "S", 1, 1), "{S}");
    assert_eq!(apply_builtins("{PLAYER}", "S", 1, 1), "{PLAYER}");
    assert_eq!(
        apply_builtins("{page}{pages}", "S", usize::MAX, usize::MAX),
        format!("{0}{0}", usize::MAX)
    );
    assert_eq!(apply_builtins("{pag}", "S", 1, 1), "{pag}");
    assert_eq!(
        apply_builtins("\u{1f600}{player}\u{1f600}", "\u{e9}", 1, 1),
        "\u{1f600}\u{e9}\u{1f600}"
    );
    // A name holding every token is not expanded again.
    assert_eq!(
        apply_builtins("{player}{pages}", "{player}{page}", 7, 8),
        "{player}{page}8"
    );
    // Name with section sign or colour tag stays literal at this step.
    assert_eq!(apply_builtins("{player}", "&c<#fff>", 1, 1), "&c<#fff>");
    let big = "{player}".repeat(100_000);
    assert_eq!(apply_builtins(&big, "ab", 1, 1).len(), 200_000);
}

#[test]
fn placeholder_detection_edges() {
    for (s, want) in [
        ("", false),
        ("%", false),
        ("%%", true),
        ("%a", false),
        ("100% and 50%", true),
        ("{player}", true),
        ("{pages}", true),
        ("{page", false),
        ("a%b%c%", true),
    ] {
        assert_eq!(contains_placeholders(s), want, "{s:?}");
    }
    assert!(!may_hold_host_placeholder("{player}"));
    assert!(may_hold_host_placeholder("%%"));
}

#[test]
fn guarded_resolver_edges() {
    let g = GuardedResolver::new(|_, t: &str| Some(t.replace("%a%", "&c")));
    assert_eq!(g.resolve(None, "%a%"), "&c");
    assert_eq!(g.resolve(None, "%%"), "%%");
    assert_eq!(g.resolve(Some(PlayerId(5)), ""), "");
    let none = GuardedResolver::new(|_, _: &str| None);
    assert_eq!(none.resolve(None, "%a% %b%"), "%a% %b%");
    // Huge result is passed through unchanged (no panic, no truncation).
    let huge = GuardedResolver::new(|_, _: &str| Some("x".repeat(2_000_000)));
    assert_eq!(huge.resolve(None, "%a%").len(), 2_000_000);
}

struct Recurse;
impl PlaceholderResolver for Recurse {
    fn resolve(&self, _: Option<PlayerId>, t: &str) -> String {
        // A placeholder whose value contains itself must not be expanded again.
        t.replace("%loop%", "%loop%%loop%")
    }
}

#[test]
fn placeholder_that_returns_itself_runs_once() {
    let f = Formatter {
        replacements: &[],
        placeholders: &Recurse,
        animations: &NoAnimations,
        colors: &FullColors,
        placeholders_in_animations: false,
    };
    assert_eq!(f.format("%loop%", &ctx("S")).legacy, "%loop%%loop%");
}

struct ColorPh;
impl PlaceholderResolver for ColorPh {
    fn resolve(&self, _: Option<PlayerId>, t: &str) -> String {
        t.replace("%c%", "\u{a7}c&l<#ff0000>x</#00ff00>&u")
    }
}

#[test]
fn placeholder_returning_colour_codes_is_coloured() {
    let f = Formatter {
        replacements: &[],
        placeholders: &ColorPh,
        animations: &AnimationSet::new(),
        colors: &FullColors,
        placeholders_in_animations: false,
    };
    let out = f.format("%c%", &ctx("S"));
    assert!(out.legacy.starts_with("&c&l&#ff0000x"), "{}", out.legacy);
    assert!(!out.legacy.contains('\u{a7}'));
    assert!(!out.legacy.contains("&u"));
}

#[test]
fn player_names_with_special_characters() {
    let f = Formatter {
        replacements: &[],
        placeholders: &NoPlaceholders,
        animations: &NoAnimations,
        colors: &HexColors,
        placeholders_in_animations: false,
    };
    for name in [
        "{player}",
        "{page}",
        "%x%",
        "\u{1f600}",
        "a\"b\\c",
        "<#ffffff>",
        "",
    ] {
        let out = f.format("[{player}] {page}", &ctx(name));
        let expect_prefix = format!("[{}]", convert_hex_tags(name));
        assert!(
            out.legacy.starts_with(&expect_prefix),
            "{name:?} -> {}",
            out.legacy
        );
        assert!(out.legacy.ends_with(" 1"));
    }
}

#[test]
fn formatter_huge_and_empty_lines() {
    let f = Formatter {
        replacements: &[],
        placeholders: &NoPlaceholders,
        animations: &AnimationSet::new(),
        colors: &FullColors,
        placeholders_in_animations: false,
    };
    assert_eq!(f.format("", &ctx("S")).legacy, "");
    let big = "word ".repeat(200_000);
    let out = within(SECS, "huge formatter", || f.format(&big, &ctx("S")));
    assert_eq!(out.legacy.len(), big.len());
    let mut c = ctx("S");
    c.tick = u64::MAX;
    let out = f.format("<#ANIM:wave>hello</#ANIM> &ux", &c);
    assert!(out.dynamic_animations);
    assert!(!out.legacy.contains("ANIM"));
}

// ---- cache ----

#[test]
fn lru_capacity_zero_one_and_huge() {
    let mut c = LruCache::new(0);
    c.put("a", "1".into());
    assert!(c.is_empty() && c.get("a").is_none());

    let mut c = LruCache::new(1);
    c.put("a", "1".into());
    c.put("b", "2".into());
    assert!(c.get("a").is_none());
    assert_eq!(c.get("b"), Some("2"));
    c.put("b", "3".into());
    assert_eq!((c.len(), c.get("b")), (1, Some("3")));

    let mut c = LruCache::new(usize::MAX);
    for i in 0..1000 {
        c.put(&i.to_string(), i.to_string());
    }
    assert_eq!(c.len(), 1000);
    assert_eq!(c.capacity(), usize::MAX);
}

#[test]
fn lru_eviction_order_and_reuse() {
    let mut c = LruCache::new(3);
    for k in ["a", "b", "c"] {
        c.put(k, k.to_uppercase());
    }
    assert_eq!(c.get("a"), Some("A")); // a is now newest
    c.put("d", "D".into()); // evicts b
    assert!(!c.contains("b"));
    assert!(c.contains("a") && c.contains("c") && c.contains("d"));
    c.put("e", "E".into()); // evicts c
    assert!(!c.contains("c"));
    // Heavy churn keeps the size bounded and the slab reused.
    for i in 0..10_000 {
        c.put(&format!("k{i}"), "v".into());
        assert!(c.len() <= 3);
    }
    c.clear();
    assert!(c.is_empty());
    c.put("x", "y".into());
    assert_eq!(c.get("x"), Some("y"));
}

#[test]
fn lru_long_and_odd_keys() {
    let mut c = LruCache::new(4);
    let long = "k".repeat(MAX_KEY_BYTES + 1);
    c.put(&long, "v".into());
    assert!(c.is_empty());
    let edge = "k".repeat(MAX_KEY_BYTES);
    c.put(&edge, "v".into());
    assert_eq!(c.get(&edge), Some("v"));
    c.put("", "empty".into());
    assert_eq!(c.get(""), Some("empty"));
    c.put("\u{1f600}", "e".into());
    assert_eq!(c.get("\u{1f600}"), Some("e"));
}

#[test]
fn cached_colours_capacity_zero_and_concurrent_use() {
    let zero = CachedColors::new(0);
    assert_eq!(
        zero.process("&aHi <#000000>ab</#ffffff>"),
        process_at("&aHi <#000000>ab</#ffffff>", 0)
    );
    assert_eq!(zero.cached(), 0);

    let cache = Arc::new(CachedColors::new(7));
    let mut handles = Vec::new();
    for t in 0..8 {
        let cache = Arc::clone(&cache);
        handles.push(std::thread::spawn(move || {
            for i in 0..2000 {
                let s = format!("<#00{:02x}00>line {}</#ffffff>", i % 256, (i + t) % 40);
                assert_eq!(cache.process(&s), process_at(&s, 0));
                assert_eq!(cache.process_uncached(&s), process_at(&s, 0));
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    assert!(cache.cached() <= 7);
}

#[test]
fn cached_colours_plain_text_is_not_cached() {
    let c = CachedColors::new(10);
    assert_eq!(c.process("plain text"), "plain text");
    assert_eq!(c.cached(), 0);
    let big = "&a".to_owned() + &"x".repeat(MAX_KEY_BYTES * 2);
    assert_eq!(c.process(&big), big);
    assert_eq!(c.cached(), 0);
}
