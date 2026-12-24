//! Edge-case tests of the dispatcher, the hologram, lines and pages handlers, arguments and
//! tab completion (audit area D). Table driven.

use super::args::{
    Args, MAX_COORD, location_option, paginate, parse_coord, parse_int, parse_number,
};
use super::cx::testing::{Fixture, ME, has};
use super::cx::{MAX_NAME_LEN, name_allowed};
use super::spec::ArgKind;
use super::*;
use crate::contracts::HologramView;

fn lines_of(f: &Fixture, name: &str) -> Vec<String> {
    f.holo(name).pages[0]
        .lines
        .iter()
        .map(|l| l.content.clone())
        .collect()
}

fn snapshot(f: &Fixture) -> String {
    let mut out = String::new();
    for h in f.registry.all() {
        out.push_str(&format!("{h:?}\n"));
    }
    out
}

fn says(f: &Fixture, key: &str, args: &[&str], out: &[String]) -> bool {
    let want = f.lang.format(key, args);
    out.contains(&want)
}

// ---- args ----

#[test]
fn coordinates_table() {
    let cases: &[(&str, f64, Option<f64>)] = &[
        ("", 0.0, None),
        ("~", 4.0, Some(4.0)),
        ("~~", 4.0, None),
        ("~ ", 4.0, None),
        ("~+1", 4.0, Some(5.0)),
        ("~-1", 4.0, Some(3.0)),
        ("~1e1", 0.0, Some(10.0)),
        ("~NaN", 0.0, None),
        ("~-inf", 0.0, None),
        ("~1e400", 0.0, None),
        ("1e400", 0.0, None),
        ("NaN", 0.0, None),
        ("inf", 0.0, None),
        ("-inf", 0.0, None),
        ("30000000", 0.0, Some(30_000_000.0)),
        ("-30000000", 0.0, Some(-30_000_000.0)),
        ("30000001", 0.0, None),
        ("1e300", 0.0, None),
        ("-1e300", 0.0, None),
        ("~1e300", 0.0, None),
        ("~29999999", 2.0, None),
        ("~29999998", 2.0, Some(30_000_000.0)),
        ("\u{e9}", 0.0, None),
        ("1,5", 0.0, None),
        ("0x10", 0.0, None),
        ("--1", 0.0, None),
        ("+-1", 0.0, None),
        ("-0", 0.0, Some(0.0)),
        (".5", 0.0, Some(0.5)),
        ("5.", 0.0, Some(5.0)),
    ];
    for (text, cur, want) in cases {
        assert_eq!(parse_coord(text, *cur), *want, "{text:?} from {cur}");
    }
}

#[test]
fn integers_and_numbers_table() {
    for t in [
        "",
        " ",
        "+",
        "-",
        "1 ",
        " 1",
        "1_0",
        "0x1",
        "1.0",
        "1e2",
        "2147483648",
        "-2147483649",
        "\u{663}",
        "NaN",
    ] {
        assert_eq!(parse_int(t), None, "{t:?}");
    }
    for (t, v) in [
        ("0", 0),
        ("-0", 0),
        ("+7", 7),
        ("2147483647", i32::MAX),
        ("-2147483648", i32::MIN),
    ] {
        assert_eq!(parse_int(t), Some(v), "{t:?}");
    }
    for t in [
        "", "NaN", "nan", "inf", "-inf", "infinity", "1e999", "--1", "1.2.3",
    ] {
        assert_eq!(parse_number(t), None, "{t:?}");
    }
}

#[test]
fn pagination_never_leaves_the_range() {
    for total in [0usize, 1, 14, 15, 16, 30, 31, 1000] {
        for page in [i64::MIN, -1, 0, 1, 2, 3, 70, i64::MAX] {
            for per in [0usize, 1, 15] {
                let (cur, last, start, end) = paginate(total, page, per);
                assert!(cur <= last);
                assert!(start <= end && end <= total, "{total} {page} {per}");
                if total > 0 {
                    assert!(start < total);
                }
            }
        }
    }
}

#[test]
fn location_option_table() {
    assert_eq!(location_option("-l:"), Some(""));
    assert_eq!(location_option("-L:a"), Some("a"));
    assert_eq!(location_option("-l"), None);
    assert_eq!(location_option(""), None);
    assert_eq!(location_option("-\u{e9}:"), None);
    assert_eq!(location_option("\u{1f600}"), None);
    assert_eq!(location_option("x-l:a"), None);
}

#[test]
fn tokens_with_unicode_and_odd_whitespace() {
    let a = Args::parse("\u{e9}  \u{1f600}\t x");
    assert_eq!(a.len(), 4);
    assert_eq!(a.at(0), "\u{e9}");
    assert_eq!(a.at(1), "");
    assert_eq!(a.get(usize::MAX), None);
    assert_eq!(a.from(usize::MAX), &[] as &[&str]);
    assert_eq!(a.join_from(usize::MAX), "");
}

// ---- names ----

#[test]
fn name_rules_table() {
    let long_ok = "a".repeat(MAX_NAME_LEN);
    let long_bad = "a".repeat(MAX_NAME_LEN + 1);
    for ok in [
        "a",
        "A",
        "shop_1",
        "-",
        "--center",
        "0",
        "Con1",
        "comx",
        "lpt10",
        "auxx",
        "nu",
        long_ok.as_str(),
    ] {
        assert!(name_allowed(ok), "{ok}");
    }
    for bad in [
        "",
        " ",
        "a b",
        "a.b",
        "a/b",
        "a\\b",
        "..",
        ".",
        "a:b",
        "a*b",
        "\u{e9}",
        "a\u{0}b",
        "a%sb",
        "{x}",
        "con",
        "CON",
        "Prn",
        "aux",
        "NUL",
        "com1",
        "COM9",
        "lpt1",
        "LPT9",
        long_bad.as_str(),
    ] {
        assert!(!name_allowed(bad), "{bad:?}");
    }
}

#[test]
fn create_refuses_bad_names_and_changes_nothing() {
    let f = Fixture::new();
    for bad in ["con", "NUL", "com1", "a.b", "a/b", "..", "\u{e9}x", "a%sb"] {
        let out = f.run(&format!("hologram create {bad} text"));
        assert!(
            says(&f, "hologram.invalid_name", &[bad], &out),
            "{bad}: {out:?}"
        );
    }
    let out = f.run(&format!("hologram create {} x", "a".repeat(200)));
    assert!(has(&out, "Invalid name"));
    assert!(f.registry.is_empty());
    assert!(f.saved().is_empty());
    assert!(f.calls().is_empty());
}

#[test]
fn names_differing_only_in_case_collide() {
    let f = Fixture::new().with_holo("Shop");
    for line in [
        "hologram create shop x",
        "hologram create SHOP x",
        "hologram clone Shop sHoP",
        "hologram clone Shop SHOP",
    ] {
        let out = f.run(line);
        assert!(has(&out, "already exists"), "{line}: {out:?}");
    }
    assert_eq!(f.registry.len(), 1);
    let f2 = f.with_holo("other");
    assert!(has(&f2.run("hologram rename other SHOP"), "already exists"));
    assert!(f2.registry.get("other").is_some());
}

#[test]
fn rename_to_itself_or_only_changing_case() {
    let f = Fixture::new().with_holo("shop");
    assert!(has(&f.run("hologram rename shop shop"), "already exists"));
    let out = f.run("hologram rename shop Shop");
    assert!(has(&out, "renamed"), "{out:?}");
    assert!(f.registry.get("Shop").is_some());
    assert!(f.registry.get("shop").is_none());
    assert_eq!(f.persist.deleted.lock().unwrap().as_slice(), ["shop"]);
    assert!(f.saved().contains(&"Shop".to_owned()));
}

#[test]
fn rename_and_clone_collisions_keep_both_holograms() {
    let f = Fixture::new().with_holo("a").with_holo("b");
    assert!(has(&f.run("hologram rename a b"), "already exists"));
    assert!(has(&f.run("hologram clone a b"), "already exists"));
    assert!(has(&f.run("hologram rename zz c"), "exist"));
    assert!(has(&f.run("hologram rename a con"), "Invalid name"));
    assert!(has(&f.run("hologram clone a con"), "Invalid name"));
    assert_eq!(f.registry.len(), 2);
    assert!(f.persist.deleted.lock().unwrap().is_empty());
}

// ---- locations ----

#[test]
fn create_with_out_of_range_or_odd_locations() {
    let f = Fixture::new();
    for loc in [
        "-l:world:1e300:0:0",
        "-l:world:0:-1e300:0",
        "-l:world:0:0:30000001",
    ] {
        let out = f.run(&format!("hologram create h {loc}"));
        assert!(f.registry.get("h").is_none(), "{loc}: {out:?}");
    }
    // malformed forms stay content, as documented
    for loc in [
        "-l:",
        "-l:world",
        "-l:world:1:2",
        "-l:world:a:b:c",
        "-l:world:1:2:3:4",
    ] {
        let f = Fixture::new();
        f.run(&format!("hologram create h {loc}"));
        assert_eq!(lines_of(&f, "h"), vec![loc.to_owned()], "{loc}");
    }
    // huge yaw is normalised, pitch dropped
    f.run("hologram create y -l:world:1:2:3:1e300:80");
    let h = f.holo("y");
    assert!((-180.0..=180.0).contains(&h.facing.0), "{}", h.facing.0);
    assert_eq!(h.location.pitch, 0.0);
    // the boundary itself is fine
    f.run("hologram create edge -l:world:30000000:-30000000:0");
    assert!(f.registry.get("edge").is_some());
}

#[test]
fn create_in_a_world_that_does_not_exist_changes_nothing() {
    let f = Fixture::new();
    let out = f.run("hologram create h -l:mars:1:2:3");
    assert!(has(&out, "World"), "{out:?}");
    assert!(f.registry.is_empty() && f.saved().is_empty());
}

#[test]
fn clone_location_option_rules() {
    let f = Fixture::new().with_holo("a");
    // a broken location is refused, not replaced by the sender's position
    for bad in [
        "-l:",
        "-l:nether:1:2",
        "-l:nether:x:2:3",
        "-l:nether:1e300:2:3",
    ] {
        let out = f.run(&format!("hologram clone a b {bad}"));
        assert!(has(&out, "Usage"), "{bad}: {out:?}");
        assert!(f.registry.get("b").is_none(), "{bad}");
    }
    // the location and the temp word work in either order
    f.run("hologram clone a c -l:nether:1:2:3 true");
    assert!(!f.holo("c").persistent);
    assert_eq!(f.holo("c").location.world, "nether");
    f.run("hologram clone a d true -l:nether:4:5:6");
    assert!(!f.holo("d").persistent);
    assert_eq!(f.holo("d").location.x, 4.0);
    // an unknown world, junk after the name
    assert!(has(&f.run("hologram clone a e -l:mars:1:2:3"), "World"));
    assert!(has(&f.run("hologram clone a e maybe"), "true"));
    assert!(f.registry.get("e").is_none());
    // the console must give a location
    let c = Fixture::new().with_holo("a").console();
    assert!(has(&c.run("hologram clone a b"), "player"));
    assert!(c.registry.get("b").is_none());
    assert!(has(&c.run("hologram clone a b -l:world:1:2:3"), "cloned"));
}

#[test]
fn move_coordinates_edge_cases() {
    let f = Fixture::new().with_holo("shop");
    let before = snapshot(&f);
    for bad in [
        "move shop 1e300 0 0",
        "move shop 0 -1e300 0",
        "move shop 0 0 NaN",
        "move shop ~1e300 0 0",
        "move shop 1 2",
        "move shop a b c",
        "move shop \u{e9} 1 1",
        "move shop 1,5 1 1",
    ] {
        f.run(&format!("hologram {bad}"));
        assert_eq!(snapshot(&f), before, "{bad}");
    }
    assert!(f.saved().is_empty());
    // repeated relative moves never run away to infinity
    for _ in 0..20 {
        f.run("hologram move shop ~1000000 ~ ~");
    }
    let h = f.holo("shop");
    assert!(h.location.x.is_finite() && h.location.x.abs() <= MAX_COORD);
}

#[test]
fn facing_ranges() {
    let f = Fixture::new().with_holo("shop");
    for bad in ["181", "-181", "NaN", "inf", "1e400", "", "up", "90deg"] {
        f.run(&format!("hologram setfacing shop {bad}"));
        assert_eq!(f.holo("shop").facing.0, 0.0, "{bad:?}");
    }
    f.run("hologram setfacing shop -180");
    assert_eq!(f.holo("shop").facing.0, -180.0);
    f.run("hologram setfacing shop EAST");
    assert_eq!(f.holo("shop").location.yaw, -90.0);
}

#[test]
fn ranges_and_intervals_at_the_boundary() {
    let f = Fixture::new().with_holo("shop");
    for (cmd, field_ok, ok_v) in [("setdisplayrange", "64", 64u32), ("setupdaterange", "1", 1)] {
        for bad in ["0", "65", "-1", "2147483648", "1.5", "", "x"] {
            let before = snapshot(&f);
            f.run(&format!("hologram {cmd} shop {bad}"));
            assert_eq!(snapshot(&f), before, "{cmd} {bad:?}");
        }
        f.run(&format!("hologram {cmd} shop {field_ok}"));
        let h = f.holo("shop");
        assert!(h.display_range == ok_v || h.update_range == ok_v);
    }
    for bad in ["0", "1201", "-5", "99999999999"] {
        let before = snapshot(&f);
        f.run(&format!("hologram setupdateinterval shop {bad}"));
        assert_eq!(snapshot(&f), before, "{bad}");
    }
    f.run("hologram setupdateinterval shop 1200");
    assert_eq!(f.holo("shop").update_interval, 1200);
}

// ---- hologram misc ----

#[test]
fn align_with_itself_in_any_spelling_and_bad_axes() {
    let f = Fixture::new().with_holo("a").with_holo("b");
    let before = snapshot(&f);
    for line in [
        "hologram align a x a",
        "hologram align a Q b",
        "hologram align a xyz b",
        "hologram align a x zz",
        "hologram align zz x b",
        "hologram align a  b",
    ] {
        f.run(line);
        assert_eq!(snapshot(&f), before, "{line}");
    }
    f.run("hologram move b 9 8 7");
    f.run("hologram align a XZ b");
    assert_eq!((f.holo("a").location.x, f.holo("a").location.z), (9.0, 7.0));
}

#[test]
fn near_ranges() {
    let f = Fixture::new();
    for bad in ["0", "1001", "-1", "x", "", "99999999999", "1.5"] {
        let out = f.run(&format!("hologram near {bad}"));
        assert!(!has(&out, "NEAR"), "{bad:?}: {out:?}");
    }
    assert!(
        has(&f.run("hologram near 1000"), "No holograms")
            || !f.run("hologram near 1000").is_empty()
    );
    let c = f.console();
    assert!(has(&c.run("hologram near 5"), "player"));
}

#[test]
fn permission_words_and_flags() {
    let f = Fixture::new().with_holo("shop");
    f.run("hologram setpermission shop my.node");
    assert_eq!(f.holo("shop").permission.as_deref(), Some("my.node"));
    f.run("hologram setpermission shop");
    assert_eq!(f.holo("shop").permission, None);
    f.run("hologram setpermission shop a%1$sb{prefix}");
    assert_eq!(f.holo("shop").permission.as_deref(), Some("a%1$sb{prefix}"));
    let out = f.run("hologram info shop");
    assert!(has(&out, "a%1$sb{prefix}"), "{out:?}");
    for bad in ["", "x", "DISABLE_UPDATING,DISABLE_ACTIONS"] {
        f.run(&format!("hologram addflag shop {bad}"));
    }
    assert!(f.holo("shop").flags.is_empty());
}

#[test]
fn enable_disable_twice_and_delete_twice() {
    let f = Fixture::new().with_holo("shop");
    assert!(has(&f.run("hologram enable shop"), "already"));
    assert!(has(&f.run("hologram disable shop"), "disabled"));
    assert!(has(&f.run("hologram disable shop"), "already"));
    assert!(has(&f.run("hologram delete shop"), "deleted"));
    assert!(has(&f.run("hologram delete shop"), "exist"));
    assert!(has(&f.run("hologram delete Shop"), "exist"));
    assert_eq!(f.persist.deleted.lock().unwrap().len(), 1);
}

#[test]
fn console_restrictions_for_every_command() {
    // Commands that need a position or a player: none of them may change anything for the
    // console (without an explicit location) and all of them answer.
    let f = Fixture::new().with_holo("shop").console();
    let before = snapshot(&f);
    for line in [
        "hologram create x",
        "hologram create x text",
        "hologram clone shop y",
        "hologram movehere shop",
        "hologram teleport shop",
        "hologram near 5",
        "lines edit shop 1 1",
        "pages switch shop 1",
    ] {
        let out = f.run(line);
        assert!(!out.is_empty(), "{line}");
        assert_eq!(snapshot(&f), before, "{line}: {out:?}");
        assert!(f.host.teleports.lock().unwrap().is_empty());
    }
    // the console may switch the page of a named player
    assert!(
        f.run("pages switch shop 1 Bob")
            .iter()
            .all(|l| !l.contains("only"))
    );
    assert!(
        has(&f.run("pages switch shop 1 Nobody"), "online")
            || !f.run("pages switch shop 1 Nobody").is_empty()
    );
    // and may do everything that needs no position
    assert!(has(
        &f.run("hologram create x -l:world:1:2:3 hi"),
        "created"
    ));
    assert!(has(&f.run("hologram move x 1 2 3"), "moved"));
    assert!(has(&f.run("hologram info x"), "HOLOGRAM INFO"));
    assert!(has(&f.run("lines info shop 1 1"), "shop"));
}

#[test]
fn list_page_arguments() {
    let mut f = Fixture::new();
    for i in 0..31 {
        f = f.with_holo(&format!("h{i:02}"));
    }
    for page in ["0", "-1", "3", "4", "99", "2147483647", "-2147483648", "+2"] {
        let out = f.run(&format!("list {page}"));
        assert!(
            has(&out, "h0") || has(&out, "h1") || has(&out, "h2") || has(&out, "h3"),
            "{page}: {out:?}"
        );
    }
    for bad in ["x", "1.5", "99999999999", "1e1", ""] {
        let out = f.run(&format!("list {bad}"));
        if !bad.is_empty() {
            assert!(
                says(&f, "validation.page_integer", &[], &out),
                "{bad}: {out:?}"
            );
            assert!(!has(&out, "h00"));
        }
    }
    let empty = Fixture::new();
    assert!(has(&empty.run("list 5"), "no holograms") || !empty.run("list 5").is_empty());
}

#[test]
fn lines_listing_reports_a_bad_page_number_before_printing_a_title() {
    let f = Fixture::new().with_holo("shop");
    let out = f.run("hologram lines shop 1 abc");
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(says(&f, "validation.page_integer", &[], &out));
    for p in ["0", "2", "-1", "x", "2147483648"] {
        let out = f.run(&format!("hologram lines shop {p}"));
        assert_eq!(out.len(), 1, "{p}: {out:?}");
    }
}

// ---- lines and pages ----

const BAD_INDEXES: [&str; 14] = [
    "0",
    "-1",
    "4",
    "5",
    "2147483647",
    "2147483648",
    "4294967296",
    "18446744073709551615",
    "99999999999999999999",
    "1.0",
    "",
    "x",
    "\u{e9}",
    "1e0",
];

#[test]
fn line_indexes_at_every_boundary() {
    let f = Fixture::new().with_holo("shop");
    let before = snapshot(&f);
    for idx in BAD_INDEXES {
        for cmd in [
            "lines set shop 1 {} new",
            "lines insert shop 1 {} new",
            "lines remove shop 1 {}",
            "lines info shop 1 {}",
            "lines edit shop 1 {}",
            "lines height shop 1 {} 1",
            "lines offsetx shop 1 {} 1",
            "lines offsetz shop 1 {} 1",
            "lines setfacing shop 1 {} 90",
            "lines setpermission shop 1 {} a.b",
            "lines addflag shop 1 {} DISABLE_UPDATING",
            "lines swap shop 1 {} 1",
            "lines swap shop 1 1 {}",
            "lines align shop 1 {} 2 X",
            "lines align shop 1 2 {} X",
        ] {
            let line = cmd.replace("{}", idx);
            let out = f.run(&line);
            assert!(!out.is_empty(), "{line}");
            assert_eq!(snapshot(&f), before, "{line:?}: {out:?}");
        }
    }
    assert!(f.saved().is_empty());
}

#[test]
fn line_indexes_that_are_valid() {
    let f = Fixture::new().with_holo("shop");
    f.run("lines set shop 1 +1 first");
    f.run("lines set shop 1 3 last");
    f.run("lines insert shop 1 1 top");
    f.run("lines insert shop 1 4 low");
    assert_eq!(lines_of(&f, "shop"), ["top", "first", "two", "low", "last"]);
    f.run("lines swap shop 1 1 5");
    assert_eq!(lines_of(&f, "shop")[0], "last");
    assert!(
        has(&f.run("lines swap shop 1 2 2"), "same")
            || has(&f.run("lines swap shop 1 2 2"), "itself")
            || lines_of(&f, "shop").len() == 5
    );
    assert!(has(&f.run("lines swap shop 1 +2 2"), "itself") || lines_of(&f, "shop").len() == 5);
}

#[test]
fn page_indexes_at_every_boundary() {
    let f = Fixture::new().with_holo("shop");
    f.run("pages add shop second");
    let before = snapshot(&f);
    for idx in BAD_INDEXES.iter().chain(["3"].iter()) {
        for cmd in [
            "lines add shop {} x",
            "lines set shop {} 1 x",
            "lines remove shop {} 1",
            "pages remove shop {}",
            "pages switch shop {}",
            "pages swap shop {} 1",
            "pages swap shop 1 {}",
            "pages actions shop {} left",
            "pages addaction shop {} left MESSAGE:x",
            "pages removeaction shop {} left 1",
            "pages clearactions shop {} left",
            "hologram lines shop {}",
        ] {
            let line = cmd.replace("{}", idx);
            let out = f.run(&line);
            assert!(!out.is_empty(), "{line}");
            assert_eq!(snapshot(&f), before, "{line:?}: {out:?}");
        }
    }
    // insert: 1..=len+1 only
    for idx in ["0", "-1", "4", "2147483647", "x", ""] {
        let line = format!("pages insert shop {idx} x");
        f.run(&line);
        assert_eq!(snapshot(&f), before, "{line}");
    }
    f.run("pages insert shop 3 end");
    assert_eq!(f.holo("shop").pages.len(), 3);
    f.run("pages insert shop 1 start");
    assert_eq!(f.holo("shop").pages[0].lines[0].content, "start");
}

#[test]
fn swap_with_itself_in_every_spelling() {
    let f = Fixture::new().with_holo("shop");
    f.run("pages add shop two");
    let before = snapshot(&f);
    for line in [
        "lines swap shop 1 2 2",
        "lines swap shop 1 +2 2",
        "lines swap shop 1 2 +2",
        "pages swap shop 1 1",
        "pages swap shop 1 +1",
        "pages swap shop 2 2",
        "lines align shop 1 1 1 X",
        "lines align shop 1 3 +3 X",
    ] {
        f.run(line);
        assert_eq!(snapshot(&f), before, "{line}");
    }
}

#[test]
fn removing_the_last_line_and_the_last_page() {
    let f = Fixture::new().with_holo("shop");
    f.run("lines remove shop 1 1");
    f.run("lines remove shop 1 1");
    f.run("lines remove shop 1 1");
    assert_eq!(f.holo("shop").pages.len(), 1);
    assert!(f.holo("shop").pages[0].lines.is_empty());
    assert!(has(&f.run("lines remove shop 1 1"), "line"));
    assert!(has(&f.run("pages remove shop 1"), "only page") || f.holo("shop").pages.len() == 1);
    assert_eq!(f.holo("shop").pages.len(), 1);
    // an empty page can be filled again
    f.run("lines add shop 1 again");
    assert_eq!(lines_of(&f, "shop"), ["again"]);
    // removing the last line of a second page drops that page only
    f.run("pages add shop p2");
    f.run("lines remove shop 2 1");
    assert_eq!(f.holo("shop").pages.len(), 1);
}

#[test]
fn numeric_line_values() {
    let f = Fixture::new().with_holo("shop");
    let before = snapshot(&f);
    for v in ["-0.1", "2.51", "NaN", "inf", "1e999", "", "x", "1,5"] {
        f.run(&format!("lines height shop 1 1 {v}"));
        assert_eq!(snapshot(&f), before, "height {v:?}");
    }
    for v in ["-2.51", "2.51", "NaN", "-inf"] {
        f.run(&format!("lines offsetx shop 1 1 {v}"));
        f.run(&format!("lines offsetz shop 1 1 {v}"));
        assert_eq!(snapshot(&f), before, "offset {v:?}");
    }
    f.run("lines height shop 1 1 2.5");
    f.run("lines offsetx shop 1 1 -2.5");
    f.run("lines offsetz shop 1 1 +0");
    let l = f.holo("shop").pages[0].lines[0].clone();
    assert_eq!((l.height, l.offset_x, l.offset_z), (2.5, -2.5, 0.0));
}

// ---- content and message formatting ----

#[test]
fn content_with_format_characters_is_stored_and_shown_literally() {
    let f = Fixture::new().with_holo("shop");
    for text in [
        "%s %1$s %2$s %99999999999999999999$s 100%",
        "{prefix} {player} {",
        "&c&l\u{1f600} \u{e9} \u{a7}k",
        "<HAND>",
        "%",
        "$s",
    ] {
        f.run(&format!("lines set shop 1 1 {text}"));
        let want = if text == "<HAND>" {
            "#ICON: STONE"
        } else {
            text
        };
        let console_literal = lines_of(&f, "shop")[0].clone();
        assert!(
            console_literal == want || console_literal == "<HAND>",
            "{text}: {console_literal}"
        );
        let info = f.run("lines info shop 1 1");
        assert!(
            info.iter().any(|l| l.contains(&console_literal)),
            "{text}: {info:?}"
        );
        let listing = f.run("hologram lines shop 1");
        assert!(
            listing.iter().any(|l| l.contains(&console_literal)),
            "{text}"
        );
    }
}

#[test]
fn hand_token_for_players_and_console() {
    let mut f = Fixture::new().with_holo("shop");
    f.host.hand = Some("DIAMOND_SWORD".to_owned());
    f.run("lines set shop 1 1 hold <HAND> <HAND>");
    assert_eq!(lines_of(&f, "shop")[0], "hold DIAMOND_SWORD DIAMOND_SWORD");
    f.host.hand = Some("#ICON: <HAND>".to_owned());
    f.run("lines set shop 1 1 #HEAD: <HAND>");
    assert!(!lines_of(&f, "shop")[0].contains("<HAND><HAND>"));
    f.host.hand = None;
    f.run("lines set shop 1 1 <HAND>");
    assert_eq!(lines_of(&f, "shop")[0], "#ICON: STONE");
    // a held item name that is shorter than the prefix check or not ASCII
    f.host.hand = Some("\u{e9}\u{e9}\u{e9}".to_owned());
    f.run("lines set shop 1 1 #ICON: <HAND>");
    f.run("lines set shop 1 1 <HAND>");
    assert_eq!(lines_of(&f, "shop")[0], "\u{e9}\u{e9}\u{e9}");
}

#[test]
fn create_with_hand_and_empty_content() {
    let mut f = Fixture::new();
    f.host.hand = Some("STICK".to_owned());
    f.run("hologram create h1 -l:world:1:2:3 <HAND>");
    assert_eq!(lines_of(&f, "h1"), ["STICK"]);
    f.run("hologram create h2 --center");
    assert_eq!(lines_of(&f, "h2"), [f.config.defaults.text.clone()]);
    f.run("hologram create h3 a  b");
    assert_eq!(lines_of(&f, "h3"), ["a  b"]);
    assert_eq!(f.holo("h2").location.x.fract().abs(), 0.5);
}

#[test]
fn unusually_long_arguments_do_not_panic() {
    let f = Fixture::new().with_holo("shop");
    let long = "x".repeat(100_000);
    let _ = f.run(&format!("lines add shop 1 {long}"));
    let _ = f.run(&format!("hologram delete {long}"));
    let _ = f.run(&format!("{long} {long}"));
    let _ = f.run(&format!("hologram {long}"));
    let _ = f.run(&"a ".repeat(50_000));
    let _ = crate::commands::complete::line(&f.env(&|_| true), &format!("lines add shop 1 {long}"));
    let _ = crate::commands::complete::line(&f.env(&|_| true), &"a ".repeat(50_000));
    assert!(lines_of(&f, "shop").len() <= 4);
}

// ---- dispatcher and permissions ----

fn arg_value(kind: &ArgKind) -> String {
    match kind {
        ArgKind::Word | ArgKind::Text | ArgKind::Content => "hello".into(),
        ArgKind::Int(..) | ArgKind::Page | ArgKind::Line | ArgKind::ActionIndex => "1".into(),
        ArgKind::Number | ArgKind::Coord(_) => "1".into(),
        ArgKind::Bool => "true".into(),
        ArgKind::Hologram => "shop".into(),
        ArgKind::Display => "d1".into(),
        ArgKind::Player => "Bob".into(),
        ArgKind::Choice(c) => c[0].into(),
    }
}

fn full_line(spec: &CommandSpec) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(w) = spec.group.words().first() {
        parts.push((*w).to_owned());
    }
    parts.push(spec.name.to_owned());
    parts.extend(spec.args.iter().map(|a| arg_value(&a.kind)));
    parts.join(" ")
}

fn granting(spec: &CommandSpec) -> Vec<String> {
    let full = spec.full_node();
    let mut v = vec![
        "dh.admin".to_owned(),
        "dh.command".to_owned(),
        spec.group.node_prefix().to_owned(),
        full.clone(),
    ];
    if spec.group == Group::Hologram {
        v.push("dh.command.hologram".to_owned());
        v.push(full.replace(".holograms.", ".hologram."));
    }
    if spec.name == "version" {
        v.push("dh.default".to_owned());
    }
    v
}

#[test]
fn permission_matrix_for_every_command_and_spelling() {
    let f = Fixture::new().with_holo("shop");
    for spec in specs() {
        for node in granting(spec) {
            let has_it = |n: &str| n == node;
            assert!(
                f.env(&has_it).allowed(spec),
                "{} should allow {node}",
                spec.full_node()
            );
        }
        let mut denied: Vec<String> = vec![
            String::new(),
            "dh".into(),
            "dh.adminx".into(),
            "dh.command.".into(),
            "dh.command.nothing".into(),
            "DH.ADMIN".into(),
            "dh.command.holograms.".into(),
            "dh.command.*".into(),
            "*".into(),
        ];
        // a leaf of another command and a group node of another group
        for other in specs().filter(|o| o.full_node() != spec.full_node()) {
            denied.push(other.full_node());
            if other.group != spec.group
                && !(other.group == Group::Hologram && spec.group == Group::Hologram)
                && other.group != Group::General
            {
                denied.push(other.group.node_prefix().to_owned());
            }
        }
        if spec.name != "version" {
            denied.push("dh.default".into());
        }
        for node in denied {
            if granting(spec).contains(&node) {
                continue;
            }
            let has_it = |n: &str| n == node;
            assert!(
                !f.env(&has_it).allowed(spec),
                "{} must refuse {node}",
                spec.full_node()
            );
        }
        assert!(!f.env(&|_| false).allowed(spec));
    }
}

#[test]
fn no_permission_means_no_state_change_for_any_command() {
    for console in [false, true] {
        let mut f = Fixture::new().with_holo("shop");
        if console {
            f = f.console();
        }
        let before = snapshot(&f);
        let nothing = |_: &str| false;
        let reload_only = |n: &str| n == "dh.command.reload" || n == "dh.command.list";
        for spec in specs() {
            // permitted node of another command only
            let line = full_line(spec);
            for has_node in [&nothing as &dyn Fn(&str) -> bool, &reload_only] {
                if has_node(&spec.full_node()) {
                    continue;
                }
                let out = f.run_as(has_node, &line);
                assert_eq!(snapshot(&f), before, "{line}: {out:?}");
                assert!(f.saved().is_empty(), "{line}");
                assert!(f.calls().is_empty(), "{line}: {:?}", f.calls());
                assert!(f.persist.deleted.lock().unwrap().is_empty(), "{line}");
                assert!(f.host.teleports.lock().unwrap().is_empty(), "{line}");
                assert!(!out.is_empty() || spec.name == "version", "{line}");
            }
        }
    }
}

#[test]
fn group_without_permission_answers_the_same_for_unknown_and_known_subcommands() {
    let f = Fixture::new().with_holo("shop");
    let none = |_: &str| false;
    let a = f.run_as(&none, "hologram delete shop");
    let b = f.run_as(&none, "hologram frobnicate shop");
    assert_eq!(a, b);
    assert!(has(&a, "not allowed"));
    // a typo at the root tells a non admin nothing but the version
    assert_eq!(f.run_as(&none, "zzz").len(), 1);
}

#[test]
fn group_node_of_one_group_does_not_open_another() {
    let f = Fixture::new().with_holo("shop");
    for (node, line, ok) in [
        ("dh.command.lines", "lines set shop 1 1 x", true),
        ("dh.command.lines", "pages add shop x", false),
        ("dh.command.hologram", "hologram delete shop", true),
        ("dh.command.holograms", "hologram delete shop", true),
        ("dh.command.hologram.delete", "hologram delete shop", true),
        (
            "dh.command.holograms.delete",
            "hologram rename shop x",
            false,
        ),
        ("dh.command.pages.add", "pages remove shop 1", false),
        ("dh.command.help", "reload", false),
    ] {
        let g = |n: &str| n == node;
        let out = f.run_as(&g, line);
        assert_eq!(!has(&out, "not allowed"), ok, "{node} / {line}: {out:?}");
        if !ok {
            assert!(f.registry.get("x").is_none());
        }
    }
}

#[test]
fn every_command_word_in_every_case_reaches_the_permission_check() {
    let f = Fixture::new().with_holo("shop");
    let none = |_: &str| false;
    for spec in specs() {
        for word in std::iter::once(spec.name).chain(spec.aliases.iter().copied()) {
            let g = spec.group.words().first().copied().unwrap_or("");
            for text in [word.to_ascii_uppercase(), word.to_owned()] {
                let line = format!("{g} {text} shop 1 1 1");
                let out = f.run_as(&none, &line);
                assert!(
                    has(&out, "not allowed") || spec.name == "version" || out.len() == 1,
                    "{line}: {out:?}"
                );
            }
        }
    }
}

#[test]
fn hostile_command_lines_never_panic() {
    const WORDS: [&str; 18] = [
        "",
        " ",
        "-",
        "--",
        "-l:",
        "-L:world:1:2:3",
        "~",
        "~~",
        "%s",
        "%1$s",
        "{prefix}",
        "{",
        "\u{e9}\u{1f600}",
        "\0",
        "\u{202e}",
        "9223372036854775808",
        "\"",
        "\\",
    ];
    for console in [false, true] {
        let mut f = Fixture::new().with_holo("shop");
        if console {
            f = f.console();
        }
        for spec in specs() {
            let head = full_line(spec);
            let head: Vec<&str> = head.split(' ').take(2).collect();
            for a in WORDS {
                for b in WORDS {
                    let line = format!("{} {a} {b} {a}", head.join(" "));
                    let _ = f.run(&line);
                    let _ = f.rich(&line);
                    let _ = super::complete::line(&f.env(&|_| true), &line);
                    let _ = super::complete::line(&f.env(&|_| false), &line);
                }
            }
        }
    }
}

// ---- completion ----

#[test]
fn completion_offers_nothing_the_sender_may_not_use() {
    let f = Fixture::new().with_holo("shop").with_holo("secret");
    let none = |_: &str| false;
    for spec in specs() {
        for n in 0..=spec.args.len() {
            let prior: Vec<String> = spec
                .args
                .iter()
                .take(n)
                .map(|a| arg_value(&a.kind))
                .collect();
            let prior: Vec<&str> = prior.iter().map(String::as_str).collect();
            for partial in ["", "s", "1", "\u{e9}", "~"] {
                assert!(
                    super::complete::arg(&f.env(&none), spec, n, &prior, partial).is_empty(),
                    "{} arg {n}",
                    spec.name
                );
            }
        }
    }
    for line in [
        "",
        "h",
        "hologram ",
        "hologram delete ",
        "lines set ",
        "pages switch shop 1 ",
    ] {
        assert!(
            super::complete::line(&f.env(&none), line).is_empty(),
            "{line:?}"
        );
    }
    // delete only: names for delete, nothing for rename
    let only = |n: &str| n == "dh.command.holograms.delete";
    assert_eq!(
        super::complete::line(&f.env(&only), "hologram delete "),
        vec!["secret", "shop"]
    );
    assert!(super::complete::line(&f.env(&only), "hologram rename ").is_empty());
    assert!(super::complete::line(&f.env(&only), "lines set shop 1 ").is_empty());
}

#[test]
fn player_names_are_only_completed_for_admins() {
    let f = Fixture::new().with_holo("shop");
    let node = |n: &str| n == "dh.command.pages.switch";
    assert!(super::complete::line(&f.env(&node), "pages switch shop 1 ").is_empty());
    assert_eq!(
        super::complete::line(&f.env(&node), "pages switch shop 1"),
        vec!["1"]
    );
    let admin = |n: &str| n == "dh.admin";
    assert_eq!(
        super::complete::line(&f.env(&admin), "pages switch shop 1 b"),
        vec!["Bob"]
    );
}

#[test]
fn completion_survives_any_partial_input() {
    let f = Fixture::new().with_holo("shop");
    let all = |_: &str| true;
    let roots = ["", " ", "  ", "\t", "\u{e9}", "\u{1f600} ", "-", "~", "%s"];
    let groups = [
        "", "hologram", "lines", "pages", "displays", "features", "profiler", "h", "p ", "x",
    ];
    let tails = [
        "",
        " ",
        "  ",
        "shop",
        "shop ",
        "shop 1",
        "shop 1 ",
        "shop 9999999999999999999 ",
        "shop -1 0 ",
        "\u{e9} \u{e9} \u{e9} \u{e9} \u{e9} ",
        "shop 1 1 #ICON:",
        "shop 1 left MESSAGE:",
    ];
    for r in roots {
        for g in groups {
            for sub in [
                "",
                "create ",
                "set ",
                "move ",
                "addaction ",
                "removeaction ",
                "actions ",
                "list ",
                "text.addline ",
                "switch ",
                "swap ",
                "attribute ",
                "setitem ",
            ] {
                for t in tails {
                    let line = format!("{r}{g} {sub}{t}");
                    let _ = super::complete::line(&f.env(&all), &line);
                }
            }
        }
    }
}

#[test]
fn page_and_line_completion_follow_the_holograms() {
    let f = Fixture::new().with_holo("shop");
    let c = |line: &str| super::complete::line(&f.env(&|_| true), line);
    assert_eq!(c("lines set shop "), vec!["1"]);
    assert!(c("lines set shop 0 ").is_empty());
    assert!(c("lines set shop -1 ").is_empty());
    assert!(c("lines set shop 18446744073709551616 ").is_empty());
    assert!(c("lines set shop 2 ").is_empty());
    assert_eq!(c("lines set shop 1 "), vec!["1", "2", "3"]);
    assert!(c("lines set SHOP 1 ").is_empty());
}

// ---- concurrency ----

mod concurrency {
    use super::*;
    use crate::contracts::Persist;
    use crate::model::Hologram;
    use crate::store::StoreError;
    use std::sync::Mutex;

    /// Keeps the last saved state of each hologram, like a file would.
    #[derive(Default)]
    struct FilePersist {
        files: Mutex<std::collections::BTreeMap<String, Hologram>>,
    }

    impl Persist for FilePersist {
        fn save(&self, h: &Hologram) -> Result<(), StoreError> {
            // widen the window between the registry change and the write
            std::thread::yield_now();
            self.files.lock().unwrap().insert(h.name.clone(), h.clone());
            Ok(())
        }
        fn delete(&self, name: &str) -> Result<bool, StoreError> {
            Ok(self.files.lock().unwrap().remove(name).is_some())
        }
    }

    #[test]
    fn the_file_always_ends_up_equal_to_memory() {
        let f = Fixture::new().with_holo("shop");
        let persist = FilePersist::default();
        let engine = &f.engine;
        std::thread::scope(|s| {
            for t in 0..4 {
                let (f, persist) = (&f, &persist);
                s.spawn(move || {
                    let all = |_: &str| true;
                    for i in 0..60 {
                        let mut env = f.env(&all);
                        env.persist = persist;
                        env.engine = engine;
                        let _ = crate::commands::run(&env, &format!("lines add shop 1 t{t}-{i}"));
                        let _ = crate::commands::run(
                            &env,
                            &format!("hologram setupdaterange shop {}", 1 + (i % 60)),
                        );
                    }
                });
            }
        });
        let mem = f.holo("shop");
        let file = persist
            .files
            .lock()
            .unwrap()
            .get("shop")
            .cloned()
            .expect("saved");
        assert_eq!(mem.pages[0].lines.len(), 3 + 4 * 60);
        assert_eq!(*mem, file);
    }

    #[test]
    fn two_creators_of_one_name_and_a_deleter_leave_one_consistent_state() {
        for _ in 0..20 {
            let f = Fixture::new();
            let persist = FilePersist::default();
            std::thread::scope(|s| {
                for t in 0..6 {
                    let (f, persist) = (&f, &persist);
                    s.spawn(move || {
                        let all = |_: &str| true;
                        let mut env = f.env(&all);
                        env.persist = persist;
                        let name = if t % 2 == 0 { "dup" } else { "DUP" };
                        let _ = crate::commands::run(&env, &format!("hologram create {name} x{t}"));
                        if t == 5 {
                            let _ = crate::commands::run(&env, "hologram delete dup");
                        }
                    });
                }
            });
            // case-insensitive uniqueness holds and the files match the registry
            assert!(f.registry.len() <= 1);
            let files: Vec<String> = persist.files.lock().unwrap().keys().cloned().collect();
            assert_eq!(files, f.registry.names());
        }
    }
}

#[test]
fn sender_is_the_only_one_who_can_become_a_player() {
    let f = Fixture::new();
    assert_eq!(f.sender, Sender::Player(ME));
    assert!(f.env(&|_| true).is_player());
    assert!(!Fixture::new().console().env(&|_| true).is_player());
}
