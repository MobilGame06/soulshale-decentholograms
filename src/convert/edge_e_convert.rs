//! Hostile, huge and malformed input for all five converters (audit area E).

use super::*;
use crate::config::Defaults;
use crate::model::is_valid_name;

fn all() -> Vec<&'static dyn Converter> {
    PLUGINS.iter().map(|p| converter_for(p).unwrap()).collect()
}

fn check(c: &dyn Converter, input: &str) -> Option<Converted> {
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        c.convert(input, &Defaults::default())
    }));
    let r = r.unwrap_or_else(|_| panic!("{} panicked on {:?}", c.plugin(), preview(input)));
    match r {
        Err(_) => None,
        Ok(conv) => {
            let r = conv.report;
            assert_eq!(
                r.total,
                r.successful + r.skipped + r.failed,
                "{}",
                c.plugin()
            );
            assert_eq!(r.successful, conv.holograms.len(), "{}", c.plugin());
            assert!(conv.notes.len() <= MAX_NOTES + 1, "{} notes", c.plugin());
            let mut seen = std::collections::HashSet::new();
            for h in &conv.holograms {
                assert!(is_valid_name(&h.name), "{}: {:?}", c.plugin(), h.name);
                assert!(seen.insert(h.name.clone()), "duplicate {}", h.name);
                assert!(!h.pages.is_empty(), "{}: no page", c.plugin());
                assert!(h.location.x.is_finite());
                assert!(h.location.y.is_finite());
                assert!(h.location.z.is_finite());
                assert!(!h.location.world.trim().is_empty());
                assert!(!h.persistent || h.persistent);
            }
            Some(conv)
        }
    }
}

fn preview(s: &str) -> String {
    s.chars().take(80).collect()
}

#[test]
fn malformed_documents_never_panic() {
    let long = "a".repeat(200_000);
    let deep_seq = "[".repeat(5_000) + &"]".repeat(5_000);
    let deep_map = "{a: ".repeat(2_000) + "1" + &"}".repeat(2_000);
    let inputs: Vec<String> = vec![
        String::new(),
        "\n\n".into(),
        "\u{feff}".into(),
        "\u{feff}a: [".into(),
        "\0".into(),
        "- 1\n- 2\n".into(),
        "just text".into(),
        "42".into(),
        "null".into(),
        "~".into(),
        "[]".into(),
        "{}".into(),
        "a: b".into(),
        "a:\n".into(),
        "a: ~".into(),
        "? [x]\n: y\n".into(),
        "1: {location: w:1:2:3}".into(),
        "true: {location: w:1:2:3}".into(),
        "'': {location: w:1:2:3}".into(),
        "a: {location: , lines: x}".into(),
        "a: {Loc: ';;;;'}".into(),
        "a: {Loc: 'w;1;2'}".into(),
        "a: {Loc: 'w;1;2;3;4;5;6;7;8'}".into(),
        "a: {Loc: 'w;NaN;2;3'}".into(),
        "a: {Loc: 'w;.inf;2;3'}".into(),
        "a: {Loc: 'w;1e999;2;3'}".into(),
        "a: {Loc: 'w;-1e999;2;3'}".into(),
        "a: {Loc: ';1;2;3'}".into(),
        "a: {Loc: 'w;1,5;2,5;3,5'}".into(),
        format!("a: {{Loc: 'w;1;2;3', Lines: [{long}]}}"),
        deep_seq,
        deep_map,
        "&a a: *a".into(),
        "a: &x [*x]".into(),
        "a: &x {b: *x}".into(),
        "a: !!python/object:os.system x".into(),
        "a: !!binary aGVsbG8=".into(),
        "a: |\n  multi\n  line\n".into(),
        "<<: {a: 1}\nb: {location: w:1:2:3}".into(),
        "a: {location: 'w:1:2:3'}\na: {location: 'w:4:5:6'}".into(),
        "a:\tb".into(),
        "\t".into(),
        "a: \u{1f600}\n".into(),
        "a: {Loc: \"w;1;2;3\", Lines: [\"\\u0000\", \"\\x00\", \"\\ud800\"]}".into(),
    ];
    for c in all() {
        for i in &inputs {
            let _ = check(c, i);
        }
    }
}

#[test]
fn an_alias_bomb_is_refused_or_cheap() {
    let mut bomb = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x]\n");
    for i in 1..30 {
        bomb.push_str(&format!(
            "a{i}: &a{i} [*a{}, *a{}, *a{}, *a{}, *a{}, *a{}, *a{}, *a{}, *a{}]\n",
            i - 1,
            i - 1,
            i - 1,
            i - 1,
            i - 1,
            i - 1,
            i - 1,
            i - 1,
            i - 1
        ));
    }
    let started = std::time::Instant::now();
    for c in all() {
        let _ = check(c, &bomb);
    }
    assert!(
        started.elapsed().as_secs() < 20,
        "took {:?}",
        started.elapsed()
    );
}

#[test]
fn hostile_names_are_refused_not_written() {
    for name in [
        "../evil",
        "a/b",
        "a\\b",
        "a b",
        "CON.txt",
        "name:colon",
        "\u{e9}t\u{e9}",
        "a.b",
        "..",
        "",
        "x\ny",
        "%00",
    ] {
        let hd = format!("\"{name}\": {{location: 'w, 1, 2, 3', lines: [x]}}\n");
        let cmi = format!("\"{name}\": {{Loc: 'w;1;2;3', Lines: [x]}}\n");
        let ft = format!("\"{name}\": {{location: 'w,1,2,3', page1: {{lines: [x]}}}}\n");
        let hs = format!("holograms:\n  \"{name}\": {{location: 'w;1;2;3', lines: [x]}}\n");
        for (c, text) in [
            ("HolographicDisplays", hd),
            ("CMI", cmi),
            ("FutureHolograms", ft),
            ("Holograms", hs),
        ] {
            let conv = check(converter_for(c).unwrap(), &text);
            if let Some(conv) = conv {
                assert!(
                    conv.holograms.iter().all(|h| is_valid_name(&h.name)),
                    "{c} {name:?}"
                );
            }
        }
    }
}

#[test]
fn the_number_of_converted_holograms_is_bounded() {
    let mut text = String::new();
    for i in 0..(MAX_HOLOGRAMS + 500) {
        text.push_str(&format!("h{i}: {{location: 'w, 1, 2, 3', lines: [x]}}\n"));
    }
    let c = converter_for("HolographicDisplays").unwrap();
    let conv = check(c, &text).unwrap();
    assert_eq!(conv.holograms.len(), MAX_HOLOGRAMS);
    assert_eq!(conv.report.failed, 500);
    assert_eq!(conv.report.total, MAX_HOLOGRAMS + 500);
    assert!(conv.notes.len() <= MAX_NOTES + 1);
}

#[test]
fn thousands_of_broken_holograms_keep_the_notes_short() {
    let mut text = String::new();
    for i in 0..5_000 {
        text.push_str(&format!("h{i}: {{lines: [x]}}\n"));
    }
    for c in all() {
        if let Some(conv) = check(c, &text) {
            assert!(conv.notes.len() <= MAX_NOTES + 1, "{}", c.plugin());
        }
    }
}

#[test]
fn a_hologram_with_a_huge_number_of_lines_converts() {
    let mut lines = String::new();
    for i in 0..50_000 {
        lines.push_str(&format!("  - 'line {i}'\n"));
    }
    let hd = format!("big:\n  location: 'w, 1, 2, 3'\n  lines:\n{lines}");
    let conv = check(converter_for("HolographicDisplays").unwrap(), &hd).unwrap();
    assert_eq!(conv.holograms[0].pages[0].lines.len(), 50_000);
}

#[test]
fn locations_with_non_finite_or_overflowing_numbers_fail() {
    for loc in [
        "w, NaN, 1, 1",
        "w, inf, 1, 1",
        "w, -inf, 1, 1",
        "w, 1e999, 1, 1",
        "w, 1, 2",
        ", 1, 2, 3",
        "w, 1, 2, three",
    ] {
        let hd = format!("a:\n  location: \"{loc}\"\n  lines: [x]\n");
        let conv = check(converter_for("HolographicDisplays").unwrap(), &hd).unwrap();
        assert_eq!(conv.report.failed, 1, "{loc}");
        assert!(conv.holograms.is_empty());
    }
}

#[test]
fn hd_position_section_with_odd_values() {
    let c = converter_for("HolographicDisplays").unwrap();
    for pos in [
        "{world: w, x: .nan, y: 0, z: 0}",
        "{world: w, x: .inf, y: 0, z: 0}",
        "{world: '', x: 1, y: 0, z: 0}",
        "{world: '   ', x: 1, y: 0, z: 0}",
        "{x: 1, y: 0, z: 0}",
        "[1, 2, 3]",
        "7",
    ] {
        let conv = check(c, &format!("a:\n  position: {pos}\n  lines: [x]\n")).unwrap();
        assert!(conv.holograms.is_empty(), "{pos}");
    }
    // Missing numbers read as 0, a string number is accepted.
    let conv = check(c, "a:\n  position: {world: w, x: '2.5'}\n  lines: [x]\n").unwrap();
    assert_eq!(conv.holograms[0].location.x, 2.5);
    assert_eq!(conv.holograms[0].location.y, 0.0);
}

#[test]
fn line_values_of_other_types_do_not_break_the_line_lists() {
    let c = converter_for("HolographicDisplays").unwrap();
    let conv = check(
        c,
        "a:\n  location: 'w, 1, 2, 3'\n  lines: [1, true, null, [x], {text: t}, {nope: 1}, 'ICON: STONE', '{empty}', '{papi: a}{papi: }{papi: b']\n",
    )
    .unwrap();
    let lines: Vec<&str> = conv.holograms[0].pages[0]
        .lines
        .iter()
        .map(|l| l.content.as_str())
        .collect();
    assert_eq!(&lines[..3], &["1", "true", "t"]);
    assert!(lines.contains(&"#ICON: STONE"));
    assert!(lines.contains(&""));
}

#[test]
fn papi_conversion_with_edge_text() {
    use super::hd::convert_papi;
    for (i, o) in [
        ("", ""),
        ("{papi: }", "{papi: }"),
        ("{papi: a}", "%a%"),
        ("{papi: a}{papi: b}", "%a%%b%"),
        ("{papi: a", "{papi: a"),
        ("{papi: {papi: a}", "%{papi: a%"),
        ("\u{e9}{papi: x}\u{e9}", "\u{e9}%x%\u{e9}"),
        ("{papi: \u{4e2d}}", "%\u{4e2d}%"),
    ] {
        assert_eq!(convert_papi(i), o, "{i}");
    }
}

#[test]
fn gradient_conversion_never_slices_inside_a_character() {
    use super::gholo::convert_gradients;
    for line in [
        "[",
        "[#",
        "[#ffffff",
        "[#ffffff a #000000]",
        "[#ffffff \u{e9} #000000]",
        "[#ffffff abc #00000\u{e9}]",
        "[#ffffff abc #000000",
        "[#fffff\u{e9} abc #000000]",
        "[[#ffffff a #000000]]",
        "\u{1f600}[#ffffff a #000000]\u{1f600}",
        "[#ffffffabc #000000]",
        "[#gggggg a #000000]",
        &"[".repeat(100_000),
        &"[#ffffff a #000000]".repeat(10_000),
    ] {
        let _ = convert_gradients(line);
    }
    assert_eq!(
        convert_gradients("[#ff0000 Hi #0000ff]!"),
        "<#ff0000>Hi</#0000ff>!"
    );
}

#[test]
fn cmi_page_markers_and_icon_lines() {
    use super::cmi::split_pages;
    let v = |l: &[&str]| split_pages(&l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
    assert_eq!(v(&[]), Vec::<Vec<String>>::new());
    assert_eq!(v(&["!nextpage!"]), vec![Vec::<String>::new()]);
    assert_eq!(v(&["a", "!NEXTPAGE!", "b"]).len(), 2);
    assert_eq!(v(&["a", "!nextpage!", "!nextpage!", "b"]).len(), 3);
    assert_eq!(v(&["icon:STONE"]), vec![vec!["#icon:STONE".to_owned()]]);
}

#[test]
fn files_from_the_other_plugins_use_only_scalar_keys() {
    // Keys that are maps or lists are skipped, not turned into names.
    for c in all() {
        let conv = check(c, "? {a: b}\n: {location: 'w:1:2:3'}\n? [a]\n: x\n");
        if let Some(conv) = conv {
            assert!(conv.holograms.is_empty());
        }
    }
}

#[test]
fn case_variants_in_one_file_are_all_converted_by_the_converter() {
    // The converter keeps exact names; the command layer decides about case collisions.
    let c = converter_for("HolographicDisplays").unwrap();
    let conv = check(
        c,
        "Shop: {location: 'w, 1, 2, 3', lines: [a]}\nshop: {location: 'w, 1, 2, 3', lines: [b]}\n",
    )
    .unwrap();
    assert_eq!(conv.holograms.len(), 2);
}

#[test]
fn aliases_and_names_with_spaces() {
    for (n, p) in [
        ("FH", "FutureHolograms"),
        ("Gh", "GHolo"),
        ("hD", "HolographicDisplays"),
    ] {
        assert_eq!(canonical_plugin(n), Some(p));
    }
    for n in [
        "\0",
        "CMI\0",
        "cmi extra",
        "C M I",
        "CMI/",
        "..",
        "\u{130}MI",
    ] {
        assert_eq!(canonical_plugin(n), None, "{n:?}");
    }
}
