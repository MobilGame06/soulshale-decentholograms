//! Edge-case tests of animations: step math, tag parser, custom files, set and cache.

use std::time::{Duration, Instant};

use super::{
    AnimationSet, AnimationTag, CustomAnimation, FrameSource, NoAnimations, Timing, builtin_timing,
    canonical_name, find_tags, name_from_file, next_due, parse_custom, period_steps, period_ticks,
    same_step, split_args, step_at,
};

fn within<R>(name: &str, f: impl FnOnce() -> R) -> R {
    let start = Instant::now();
    let r = f();
    let took = start.elapsed();
    assert!(took < Duration::from_secs(10), "{name} took {took:?}");
    r
}

fn tag(name: &str, args: &[&str], body: &str) -> AnimationTag {
    AnimationTag {
        name: name.into(),
        args: args.iter().map(|s| (*s).to_owned()).collect(),
        body: body.into(),
    }
}

// ---- step math ----

#[test]
fn step_math_boundary_table() {
    let speeds = [0u32, 1, 2, 3, 7, u32::MAX];
    let pauses = [0u32, 1, 40, u32::MAX];
    let max_steps = [0usize, 1, 2, 5, 1000, usize::MAX];
    let ticks = [
        0u64,
        1,
        2,
        59,
        u64::from(u32::MAX),
        u64::from(u32::MAX) + 1,
        u64::MAX - 1,
        u64::MAX,
    ];
    for speed in speeds {
        for pause in pauses {
            for max_step in max_steps {
                for tick in ticks {
                    let t = Timing { speed, pause };
                    let s = step_at(tick, t, max_step);
                    assert!(s <= max_step, "{t:?} {max_step} {tick}");
                    let _ = period_steps(t, max_step);
                    let _ = period_ticks(t, max_step);
                    if let Some(due) = next_due(tick, t, max_step) {
                        assert!(due > tick, "{t:?} {max_step} {tick} -> {due}");
                    }
                    let _ = same_step(tick, tick.wrapping_add(1), t, max_step);
                }
            }
        }
    }
}

#[test]
fn step_math_is_periodic_and_consistent_with_next_due() {
    for speed in [1u32, 2, 3, 5] {
        for pause in [0u32, 1, 4, 9] {
            for max_step in [0usize, 1, 2, 4] {
                let t = Timing { speed, pause };
                let period = period_ticks(t, max_step);
                for tick in 0..period * 2 + 3 {
                    assert_eq!(
                        step_at(tick, t, max_step),
                        step_at(tick + period, t, max_step)
                    );
                    match next_due(tick, t, max_step) {
                        Some(due) => {
                            assert_eq!(step_at(due - 1, t, max_step), step_at(tick, t, max_step));
                            assert_ne!(step_at(due, t, max_step), step_at(tick, t, max_step));
                        }
                        None => {
                            assert_eq!(step_at(tick + 1, t, max_step), step_at(tick, t, max_step))
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn default_frame_source_next_due_does_not_overflow() {
    assert_eq!(NoAnimations.next_due("x", u64::MAX), None);
    assert_eq!(NoAnimations.next_due("x", 5), Some(6));
}

#[test]
fn builtin_names_and_files() {
    for (n, want) in [
        ("COLORS", Some("colors")),
        (" colours ", Some("colors")),
        ("Wave", Some("wave")),
        ("", None),
        ("waves", None),
        ("\u{1f600}", None),
    ] {
        assert_eq!(canonical_name(n), want, "{n:?}");
    }
    assert!(builtin_timing("burn").is_some() && builtin_timing("nope").is_none());
    for (f, want) in [
        ("a.yml", Some("a")),
        ("animation_.yml", None),
        (".yml", None),
        ("a.YML", None),
        ("animation_x.yml", Some("x")),
        ("a.yml.yml", Some("a.yml")),
        ("", None),
        ("animation_animation_a.yml", Some("animation_a")),
    ] {
        assert_eq!(name_from_file(f).as_deref(), want, "{f}");
    }
}

// ---- tag parser ----

#[test]
fn find_tags_never_panics_on_fragments() {
    let pieces = [
        "<",
        ">",
        "{",
        "}",
        "#",
        "ANIM",
        ":",
        "/",
        "<#ANIM:",
        "</#ANIM>",
        "{ANIM:a}",
        "{/ANIM}",
        "<ANIM:a>",
        "a",
        ",",
        " ",
        "\n",
        "\r\n",
        "\u{85}",
        "\u{2028}",
        "\u{1f600}",
        "\u{e9}",
        "&u",
        "<#ANIM:a:b,c>",
        "<#ANIM::>",
        "<#ANIM:a:>",
    ];
    for a in pieces {
        for b in pieces {
            for c in pieces {
                let text = format!("{a}{b}{c}");
                for m in find_tags(&text) {
                    assert!(
                        text.is_char_boundary(m.range.start) && text.is_char_boundary(m.range.end)
                    );
                    assert!(m.range.start < m.body_range.start && m.body_range.end < m.range.end);
                    assert_eq!(m.tag.body, text[m.body_range.clone()]);
                }
            }
        }
    }
}

#[test]
fn tag_grammar_table() {
    type Want<'a> = Option<(&'a str, &'a [&'a str], &'a str)>;
    let cases: &[(&str, Want)] = &[
        ("<#ANIM:a>b</#ANIM>", Some(("a", &[], "b"))),
        ("{ANIM:a}b{/ANIM}", Some(("a", &[], "b"))),
        ("<ANIM:a>b</ANIM>", Some(("a", &[], "b"))),
        ("<#ANIM:a>b{/#ANIM}", Some(("a", &[], "b"))),
        ("<#ANIM:a:x,y>b</#ANIM>", Some(("a", &["x", "y"], "b"))),
        ("<#ANIM:a:x,,>b</#ANIM>", Some(("a", &["x"], "b"))),
        ("<#ANIM:a:,x>b</#ANIM>", Some(("a", &["", "x"], "b"))),
        ("<#ANIM:a>\u{1f600}</#ANIM>", Some(("a", &[], "\u{1f600}"))),
        ("<#ANIM:a></#ANIM>", Some(("a", &[], ""))),
        ("<#ANIM:a_1>b</#ANIM>", Some(("a_1", &[], "b"))),
        ("<#ANIM:>b</#ANIM>", None),
        ("<#ANIM:a-b>b</#ANIM>", None),
        ("<#anim:a>b</#ANIM>", None),
        ("<#ANIM:a>b</#anim>", None),
        ("<#ANIM:a>b", None),
        ("<#ANIM:a>b\n</#ANIM>", None),
        ("<#ANIM:a>b\r</#ANIM>", None),
        ("<#ANIM:a>b\u{2028}</#ANIM>", None),
        ("<#ANIM:a:x y>b</#ANIM>", None),
        ("<#ANIM:a b>c</#ANIM>", None),
        ("</#ANIM><#ANIM:a>b</#ANIM>", Some(("a", &[], "b"))),
    ];
    for (text, want) in cases {
        let found = find_tags(text);
        match want {
            Some((name, args, body)) => {
                assert_eq!(found.len(), 1, "{text:?}");
                assert_eq!(found[0].tag.name, *name, "{text:?}");
                let a: Vec<&str> = found[0].tag.args.iter().map(String::as_str).collect();
                assert_eq!(a, *args, "{text:?}");
                assert_eq!(found[0].tag.body, *body, "{text:?}");
            }
            None => assert!(found.is_empty(), "{text:?} -> {found:?}"),
        }
    }
}

#[test]
fn nesting_depth_is_bounded() {
    let deep = format!("{}x{}", "<#ANIM:a>".repeat(200), "</#ANIM>".repeat(200));
    let tags = within("deep nesting", || find_tags(&deep));
    assert!(!tags.is_empty());
    let set = AnimationSet::new();
    let out = within("deep expand", || set.expand(&deep, 3));
    assert!(!out.is_empty() || deep.is_empty());
}

#[test]
fn many_unclosed_tags_are_not_quadratic() {
    within("open no close", || find_tags(&"<#ANIM:a>x".repeat(50_000)));
    within("open args no close", || {
        find_tags(&"<#ANIM:a:b,c>x".repeat(50_000))
    });
    within("args no whitespace", || {
        find_tags(&"<#ANIM:a:".repeat(100_000))
    });
    within("colon run", || {
        find_tags(&format!("<#ANIM:a:{}", ">".repeat(500_000)))
    });
    within("braces", || find_tags(&"{".repeat(1_000_000)));
    within("open then closers late", || {
        find_tags(&format!("{}{}", "<#ANIM:a>x".repeat(30_000), "</#ANIM>"))
    });
    within("nested pairs", || {
        find_tags(&format!(
            "{}{}",
            "<#ANIM:a>".repeat(50_000),
            "</#ANIM>".repeat(50_000)
        ))
    });
    within("many valid", || {
        find_tags(&"<#ANIM:a>x</#ANIM>".repeat(50_000)).len()
    });
}

#[test]
fn many_valid_tags_all_found() {
    let n = 5_000;
    assert_eq!(find_tags(&"<#ANIM:a>x</#ANIM>".repeat(n)).len(), n);
    assert_eq!(find_tags(&"<#ANIM:a:p,q>x</#ANIM>".repeat(n)).len(), n);
}

// ---- set and frames ----

#[test]
fn builtin_frames_with_odd_bodies() {
    let set = AnimationSet::new();
    let bodies = [
        "",
        "a",
        "&a",
        "&l",
        "\u{1f600}\u{1f600}",
        "e\u{301}",
        "\u{202e}abc",
        "x".repeat(500).leak() as &str,
        "&&&&",
        "&",
        "\u{a7}",
    ];
    for name in ["colors", "wave", "burn", "typewriter", "scroll", "COLOURS"] {
        for body in bodies {
            for tick in [0u64, 1, 7, 1000, u64::MAX] {
                let frame = set.tag_frame(&tag(name, &[], body), tick);
                assert!(frame.is_some(), "{name} {body:?}");
            }
        }
    }
    assert!(set.tag_frame(&tag("nope", &[], "x"), 0).is_none());
}

#[test]
fn builtin_args_edge_cases() {
    let set = AnimationSet::new();
    for args in [
        &[][..],
        &[""][..],
        &["", ""][..],
        &["&a"][..],
        &["&a", "&b", "&c", "&d"][..],
        &["\u{1f600}"][..],
    ] {
        for name in ["colors", "wave", "burn"] {
            for tick in 0..50u64 {
                let _ = set.tag_frame(&tag(name, args, "hello"), tick).unwrap();
            }
        }
    }
    // Colours with a huge colour list.
    let many: Vec<String> = (0..10_000).map(|i| format!("&{}", i % 10)).collect();
    let t = AnimationTag {
        name: "colors".into(),
        args: many,
        body: "x".into(),
    };
    assert!(set.tag_frame(&t, 12345).is_some());
}

#[test]
fn typewriter_reveals_monotonically() {
    let set = AnimationSet::new();
    let seq = set.sequence("typewriter", &[], "hello").unwrap();
    let mut last = 0;
    for step in 0..=seq.max_step() {
        let f = seq.frame_at(step as u64 * u64::from(seq.timing().speed));
        let n = f.chars().count();
        assert!(n >= last);
        last = n;
    }
    assert_eq!(last, 5);
}

#[test]
fn frames_are_pure_in_tick_and_cache() {
    let set = AnimationSet::new();
    let t = tag("wave", &["&a", "&b"], "hello world");
    for tick in [0u64, 5, 99, u64::MAX] {
        assert_eq!(set.tag_frame(&t, tick), set.tag_frame(&t, tick));
    }
    assert!(set.cache_len() >= 1);
    set.clear_cache();
    assert_eq!(set.cache_len(), 0);
}

#[test]
fn cache_is_bounded_with_distinct_bodies() {
    let set = AnimationSet::new();
    for i in 0..5000 {
        let _ = set.tag_frame(&tag("burn", &[], &format!("body {i}")), 0);
    }
    assert!(set.cache_len() <= super::set::CACHE_LIMIT);
}

#[test]
fn concurrent_frame_access() {
    use std::sync::Arc;
    let set = Arc::new(AnimationSet::new());
    let handles: Vec<_> = (0..8)
        .map(|t| {
            let set = Arc::clone(&set);
            std::thread::spawn(move || {
                for i in 0..3000u64 {
                    let tg = tag("wave", &[], &format!("text {}", (i + t) % 50));
                    assert!(set.tag_frame(&tg, i).is_some());
                    let _ = set.expand("a <#ANIM:burn>xyz</#ANIM> &u", i);
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
}

#[test]
fn expand_edge_cases() {
    let set = AnimationSet::new();
    assert_eq!(set.expand("", 0), "");
    assert_eq!(set.expand("plain", 0), "plain");
    assert_eq!(
        set.expand("<#ANIM:nope>x</#ANIM>", 0),
        "<#ANIM:nope>x</#ANIM>"
    );
    assert_eq!(set.expand("<#ANIM:colors", 0), "<#ANIM:colors");
    // Nested animations expand inside-out.
    let out = set.expand("<#ANIM:typewriter><#ANIM:colors>abc</#ANIM></#ANIM>", 9);
    assert!(!out.contains("ANIM"), "{out}");
    // `&u` is replaced everywhere, including bodies.
    assert!(!set.expand("&u&u<#ANIM:burn>&u</#ANIM>", 3).contains("&u"));
    // Expansion is stable at the extremes of the clock.
    for tick in [u64::MAX, u64::MAX - 1, 1 << 63] {
        let _ = set.expand("<#ANIM:wave:&a,&b>hello</#ANIM> &u", tick);
        let _ = set.next_due("<#ANIM:wave>hello</#ANIM> &u", tick);
    }
}

#[test]
fn next_due_is_after_tick_and_conservative() {
    let set = AnimationSet::new();
    for text in [
        "plain",
        "&u",
        "<#ANIM:wave>abc</#ANIM>",
        "<#ANIM:typewriter><#ANIM:colors>x</#ANIM></#ANIM>",
        "<#ANIM:nope>x</#ANIM>",
        "<#ANIM:burn></#ANIM>",
    ] {
        for tick in 0..200u64 {
            match set.next_due(text, tick) {
                Some(due) => {
                    assert!(due > tick, "{text} {tick} {due}");
                    // Nothing changes before `due`.
                    for k in tick + 1..due.min(tick + 400) {
                        assert_eq!(
                            set.expand(text, k),
                            set.expand(text, tick),
                            "{text} {tick} {k}"
                        );
                    }
                }
                None => assert_eq!(set.expand(text, tick), set.expand(text, tick + 1000)),
            }
        }
    }
}

#[test]
fn compile_and_apply_match_expand_for_top_level_tags() {
    let set = AnimationSet::new();
    for text in [
        "a <#ANIM:wave>hello</#ANIM> b",
        "&uHello",
        "x<#ANIM:burn>ab</#ANIM>y<#ANIM:colors>z</#ANIM>",
        "<#ANIM:nope>q</#ANIM>",
        "",
        "no tags \u{1f600}",
    ] {
        let line = set.compile(text);
        for tick in [0u64, 3, 10, 77] {
            let applied = line.apply(&set, tick);
            if !text.contains("&u") {
                assert_eq!(applied, set.expand(text, tick), "{text:?} @{tick}");
            }
            assert!(!applied.contains("<#ANIM:colors>"));
        }
        assert_eq!(
            line.is_animated(),
            find_tags(&text.replace("&u", "<#ANIM:colors></#ANIM>"))
                .iter()
                .any(|m| set.knows(&m.tag.name))
        );
    }
}

#[test]
fn split_args_edge_cases() {
    for s in [
        "",
        ",",
        ",,",
        "a,",
        ",a",
        "a,,b",
        "\u{1f600},\u{e9}",
        " a , b ",
    ] {
        let _ = split_args(s);
    }
}

// ---- custom animation files ----

#[test]
fn custom_yaml_junk() {
    for yaml in [
        "",
        "~",
        "null",
        "5",
        "- a\n- b",
        "steps: 5",
        "steps: [[1],[2]]",
        "steps: [~, null, a]",
        "speed: .inf\nsteps: [a]",
        "speed: -5\npause: -5\nsteps: [a]",
        "speed: 99999999999999999999\nsteps: [a]",
        "speed: 1e3\nsteps: [a]",
        "speed: true\nsteps: [a]",
        "speed: [1]\nsteps: [a]",
        "steps: {a: b}",
        "{{{",
        "a: [",
        "\u{feff}steps: [a]",
        "steps:\n  - !!str 5\n  - 1.5\n  - true",
        "SPEED: 3\nsteps: [a]",
        "steps: [a]\nsteps: [b]",
        "&a x: *a",
    ] {
        let _ = parse_custom(yaml);
    }
    // An integer beyond u64 is a YAML error (reported as a warning), never a panic.
    if let Ok(a) =
        parse_custom("speed: 99999999999999999999\npause: 99999999999999999999\nsteps: [a]")
    {
        assert!(a.speed >= 1);
    }
    let a = parse_custom("speed: 18446744073709551615\npause: 18446744073709551615\nsteps: [a]")
        .unwrap();
    assert_eq!((a.speed, a.pause), (u32::MAX, u32::MAX));
    let a = parse_custom("speed: -5\npause: -5\nsteps: [a]").unwrap();
    assert_eq!((a.speed, a.pause), (1, 0));
    let a = parse_custom("steps:\n  - 5\n  - 1.5\n  - true\n  - ~\n  - [x]\n  - ok\n").unwrap();
    assert_eq!(a.steps, vec!["5", "1.5", "true", "ok"]);
}

#[test]
fn custom_animation_frame_math() {
    let a = CustomAnimation {
        speed: u32::MAX,
        pause: u32::MAX,
        steps: vec!["a".into(), "b".into()],
    };
    for tick in [0u64, 1, u64::MAX] {
        assert!(a.frame(tick, "x").is_some());
    }
    let empty = CustomAnimation {
        speed: 1,
        pause: 1,
        steps: vec![],
    };
    assert_eq!(empty.frame(5, "x"), None);
    let z = CustomAnimation {
        speed: 0,
        pause: 0,
        steps: vec!["{text}{text}".into()],
    };
    assert_eq!(z.frame(u64::MAX, "ab").unwrap(), "abab");
    assert_eq!(z.timing().speed, 1);
}

#[test]
fn custom_set_loading_and_shadowing() {
    let files = vec![
        (
            "a.yml".to_owned(),
            "steps: ['one {text}', 'two {text}']\nspeed: 1\npause: 0".to_owned(),
        ),
        ("animation_b.yml".to_owned(), "steps: []".to_owned()),
        ("sub/c.yml".to_owned(), "steps: [c]".to_owned()),
        ("d.txt".to_owned(), "steps: [d]".to_owned()),
        ("e.yml".to_owned(), "{{{".to_owned()),
        ("wave.yml".to_owned(), "steps: [custom wave]".to_owned()),
        ("a.yml".to_owned(), "steps: ['again {text}']".to_owned()),
    ];
    let (set, warnings) = AnimationSet::from_files(files);
    assert!(warnings.len() >= 3, "{warnings:?}");
    for (n, want) in [
        ("a", true),
        ("wave", true),
        ("b", false),
        ("d", false),
        ("e", false),
    ] {
        assert_eq!(set.knows(n), want, "{n}");
    }
    // Later file wins; a custom animation shadows the built-in of the same name.
    assert_eq!(set.expand("<#ANIM:a>x</#ANIM>", 0), "again x");
    assert_eq!(set.expand("<#ANIM:wave>x</#ANIM>", 0), "custom wave");
    // Body containing `{text}` is not expanded twice.
    assert_eq!(set.expand("<#ANIM:a>{text}</#ANIM>", 0), "again {text}");
}

#[test]
fn custom_animation_blowup_is_bounded_by_nesting_limit() {
    let step = "{text}".repeat(16);
    let files = vec![("big.yml".to_owned(), format!("steps: ['{step}']"))];
    let (set, _) = AnimationSet::from_files(files);
    // 8 nested levels of x16 would be 16^8 copies; the body is only expanded to the limit and
    // the call must still return (the result may be large but is finite and quick to build).
    let text = format!("{}x{}", "<#ANIM:big>".repeat(3), "</#ANIM>".repeat(3));
    let out = within("custom nesting", || set.expand(&text, 0));
    assert_eq!(out.len(), 16 * 16 * 16);
}
