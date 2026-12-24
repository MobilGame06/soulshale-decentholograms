//! Tests of the dispatcher and of every command against `MemoryRegistry` and recording mocks.

use super::cx::testing::{Fixture, ME, has};
use super::*;
use crate::contracts::{HologramEdit, HologramView};
use crate::model::{Action, ClickType, Facing, Flag};

fn only(node: &'static str) -> impl Fn(&str) -> bool {
    move |n| n == node
}

// ---- dispatcher ----

#[test]
fn bare_root_and_version_show_the_version() {
    let f = Fixture::new();
    for a in ["", "version", "ver", "ABOUT", "  version  "] {
        let out = f.run(a);
        assert_eq!(out.len(), 1, "{a}");
        assert!(out[0].contains("0.1.0"), "{a}: {out:?}");
    }
}

#[test]
fn version_is_available_with_the_default_node_only() {
    let f = Fixture::new();
    let out = f.run_as(&only("dh.default"), "version");
    assert!(out[0].contains("0.1.0"));
    assert!(has(&f.run_as(&|_| false, "version"), "not allowed"));
}

#[test]
fn unknown_words_and_missing_permissions() {
    let f = Fixture::new();
    let out = f.run("frobnicate");
    assert!(out[0].contains("Unknown sub command"));
    assert!(out[1].contains("/dh help"));
    // a non admin only sees the version for a typo
    let out = f.run_as(&|_| false, "frobnicate");
    assert_eq!(out.len(), 1);
    assert!(out[0].contains("version"));
    assert!(has(&f.run_as(&|_| false, "reload"), "not allowed"));
    assert!(has(&f.run("hologram frob"), "Unknown sub command"));
    assert!(has(&f.run_as(&|_| false, "hologram frob"), "not allowed"));
    assert!(has(&f.run("hologram"), "/dh help"));
    assert!(has(&f.run("lines"), "/dh help"));
}

#[test]
fn group_words_and_aliases_all_reach_the_command() {
    let f = Fixture::new().with_holo("a");
    for cmd in [
        "hologram info a",
        "holograms info a",
        "holo info a",
        "h info a",
        "HOLOGRAM INFO a",
        "info a",
    ] {
        assert!(has(&f.run(cmd), "HOLOGRAM INFO"), "{cmd}");
    }
}

#[test]
fn shortcuts_equal_the_hologram_commands() {
    let f = Fixture::new();
    for cmd in [
        "create", "delete", "clone", "enable", "disable", "align", "center", "info", "near",
        "teleport", "move", "movehere",
    ] {
        assert!(
            find_general(cmd).is_some_and(|s| s.group == Group::Hologram),
            "{cmd}"
        );
    }
    assert!(find_general("list").is_some_and(|s| s.group == Group::General));
    assert!(find_general("rename").is_none());
    assert!(has(&f.run("create shop"), "Hologram has been created!"));
    assert!(f.registry.get("shop").is_some());
    assert!(has(&f.run("c shop2"), "Hologram has been created!"));
    assert!(has(&f.run("new shop3"), "Hologram has been created!"));
    assert!(has(&f.run("del shop"), "Hologram has been deleted!"));
}

#[test]
fn too_few_arguments_show_the_usage() {
    let f = Fixture::new();
    let out = f.run("hologram create");
    assert!(
        out[0]
            .contains("Usage: &b/dh hologram create <name> [-l:world:x:y:z] [--center] [content]")
    );
    assert!(
        f.run("lines set a 1 2")[0]
            .contains("Usage: &b/dh lines set <hologram> <page> <line> <content>")
    );
    assert!(f.run("pages swap a 1")[0].contains("/dh pages swap <hologram> <page1> <page2>"));
    assert!(f.run("hologram move a 1 2")[0].contains("<x> <y> <z>"));
}

#[test]
fn console_restrictions() {
    let f = Fixture::new().console().with_holo("a");
    for cmd in [
        "hologram movehere a",
        "hologram teleport a",
        "hologram near 5",
        "lines edit a 1 1",
    ] {
        assert!(has(&f.run(cmd), "can only be executed by player"), "{cmd}");
    }
    // list, info and the line commands work for the console
    assert!(has(&f.run("list"), "HOLOGRAM LIST"));
    assert!(has(&f.run("lines info a 1 1"), "HOLOGRAM LINE INFO"));
    assert!(has(
        &f.run("hologram create x"),
        "can only be executed by player"
    ));
    assert!(has(
        &f.run("hologram create x -l:world:1:2:3"),
        "Hologram has been created!"
    ));
}

#[test]
fn permission_matrix() {
    let f = Fixture::new().with_holo("a");
    let cases: Vec<(&str, &str, bool)> = vec![
        ("dh.admin", "hologram center a", true),
        ("dh.command", "hologram center a", true),
        ("dh.command.holograms", "hologram center a", true),
        ("dh.command.hologram", "hologram center a", true),
        ("dh.command.holograms.center", "hologram center a", true),
        ("dh.command.hologram.center", "hologram center a", true),
        ("dh.command.holograms.move", "hologram center a", false),
        ("dh.command.lines", "hologram center a", false),
        ("dh.command.lines", "lines info a 1 1", true),
        ("dh.command.pages.add", "lines info a 1 1", false),
        ("dh.command.reload", "list", false),
        ("dh.command.list", "list", true),
        ("dh.command.holograms.center", "center a", true),
        ("some.other", "center a", false),
    ];
    for (node, cmd, ok) in cases {
        let out = f.run_as(&move |n| n == node, cmd);
        assert_eq!(!has(&out, "not allowed"), ok, "{node} {cmd}: {out:?}");
    }
}

#[test]
fn the_table_has_no_duplicates_and_every_node_is_registered() {
    let registered: Vec<String> = perms::all_nodes().into_iter().map(|n| n.node).collect();
    for g in Group::ALL {
        let mut words = Vec::new();
        for s in specs().filter(|s| s.group == g) {
            words.push(s.name);
            words.extend(s.aliases);
            assert!(registered.contains(&s.full_node()), "{}", s.full_node());
        }
        let n = words.len();
        words.sort_unstable();
        words.dedup();
        assert_eq!(words.len(), n, "{g:?}");
    }
}

#[test]
fn shortcut_words_do_not_shadow_general_commands_or_groups() {
    for s in spec::SHORTCUTS {
        let spec = find(Group::Hologram, s).unwrap();
        for w in std::iter::once(&spec.name).chain(spec.aliases.iter()) {
            assert!(
                find(Group::General, w).is_none(),
                "{w} is also a general command"
            );
            assert!(Group::of_word(w).is_none(), "{w} is also a group word");
        }
    }
}

#[test]
fn the_usage_of_every_command_names_its_arguments() {
    for s in specs() {
        let u = s.usage();
        assert!(u.starts_with("/dh"), "{u}");
        assert!(u.contains(s.name), "{u}");
        assert!(s.required_args() <= s.args.len());
        // optional arguments are always the last ones
        let first_optional = s.args.iter().position(|a| a.optional);
        if let Some(i) = first_optional {
            assert!(s.args[i..].iter().all(|a| a.optional), "{u}");
        }
    }
}

#[test]
fn lookup_across_files() {
    assert_eq!(
        find(Group::General, "ABOUT").map(|s| s.name),
        Some("version")
    );
    assert_eq!(find(Group::Features, "on").map(|s| s.name), Some("enable"));
    assert_eq!(
        find(Group::General, "convert").map(|s| s.name),
        Some("convert")
    );
    assert!(find(Group::General, "on").is_none());
    assert_eq!(
        find(Group::Hologram, "TP").map(|s| s.name),
        Some("teleport")
    );
}

// ---- general ----

#[test]
fn reload_reports_the_time_and_failures() {
    let f = Fixture::new();
    assert!(has(&f.run("reload"), "Successfully reloaded in"));
    assert!(f.calls().contains(&"reload".to_owned()));
    // the idle engine of the 0.1.0 runtime refuses
    let env = Env {
        engine: &crate::contracts::IdleEngine,
        ..f.env(&|_| true)
    };
    assert!(run(&env, "reload")[0].contains("Could not reload"));
}

#[test]
fn list_is_paginated_by_fifteen() {
    let mut f = Fixture::new();
    assert!(has(&f.run("list"), "There are currently no holograms."));
    for i in 0..16 {
        f = f.with_holo(&format!("h{i:02}"));
    }
    f.registry
        .update("h03", &mut |h| h.enabled = false)
        .unwrap();
    let p1 = f.run("list");
    assert!(has(&p1, "HOLOGRAM LIST - #1"));
    assert_eq!(p1.iter().filter(|l| l.contains("&8• &b")).count(), 15);
    assert!(has(&p1, "&c&ch03".replace("&c&c", "&c").as_str()));
    assert!(has(&p1, "&8| &7world, 1.50, 70.00, 2.50"));
    assert!(!has(&p1, "h15"));
    let p2 = f.run("list 2");
    assert!(has(&p2, "HOLOGRAM LIST - #2"));
    assert!(has(&p2, "h15") && !has(&p2, "h00"));
    assert!(has(&f.run("list 99"), "HOLOGRAM LIST - #2"));
    assert!(has(&f.run("list 0"), "HOLOGRAM LIST - #1"));
    assert!(has(&f.run("list -4"), "HOLOGRAM LIST - #1"));
    assert!(has(&f.run("list x"), "Page must be a valid integer."));
    // players get a pager, the console does not
    let rich = f.rich("list 2");
    let pager = rich.iter().find_map(|r| match r {
        Reply::Pager(p) => Some(p.clone()),
        _ => None,
    });
    let p = pager.expect("pager");
    assert_eq!(p.previous.as_deref(), Some("/dh list 1"));
    assert_eq!(p.next, None);
    assert!(p.middle.contains("Page #2"));
    let rich1 = f.rich("list");
    let p = rich1.iter().find_map(|r| match r {
        Reply::Pager(p) => Some(p.clone()),
        _ => None,
    });
    assert_eq!(p.unwrap().next.as_deref(), Some("/dh list 2"));
    let console = Fixture::new().console().with_holo("a");
    assert!(
        !console
            .rich("list")
            .iter()
            .any(|r| matches!(r, Reply::Pager(_)))
    );
}

// ---- hologram ----

#[test]
fn create_with_defaults_content_and_flags() {
    let f = Fixture::new();
    assert!(has(
        &f.run("hologram create shop Hello World"),
        "Hologram has been created!"
    ));
    let h = f.holo("shop");
    assert_eq!(h.pages[0].lines.len(), 1);
    assert_eq!(h.pages[0].lines[0].content, "Hello World");
    assert_eq!(h.location.world, "world");
    assert!((h.location.x - 10.7).abs() < 1e-9 && (h.location.y - 64.0).abs() < 1e-9);
    assert_eq!(f.saved(), vec!["shop"]);
    assert!(f.calls().contains(&"refresh shop".to_owned()));
    // no content: the configured default text
    f.run("hologram create blank");
    assert_eq!(f.holo("blank").pages[0].lines[0].content, "Blank Line");
    // --center and -l:
    f.run("hologram create c1 --center Hi");
    let c = f.holo("c1");
    assert_eq!((c.location.x, c.location.z), (10.5, -3.5));
    assert_eq!(c.pages[0].lines[0].content, "Hi");
    f.run("hologram create l1 -l:nether:4:5:6 --center a b");
    let l = f.holo("l1");
    assert_eq!(l.location.world, "nether");
    assert_eq!((l.location.x, l.location.y, l.location.z), (4.5, 5.0, 6.5));
    assert_eq!(l.pages[0].lines[0].content, "a b");
    // an invalid -l: option is content, -L: is case insensitive
    f.run("hologram create l2 -l:bad");
    assert_eq!(f.holo("l2").pages[0].lines[0].content, "-l:bad");
    f.run("hologram create l3 -L:world:1:2:3");
    assert_eq!(f.holo("l3").location.y, 2.0);
    // content words are kept with their spacing
    f.run("hologram create sp a  b");
    assert_eq!(f.holo("sp").pages[0].lines[0].content, "a  b");
}

#[test]
fn create_uses_the_eye_level_setting() {
    let mut f = Fixture::new();
    f.config.holograms_eye_level = true;
    f.run("hologram create e");
    assert!((f.holo("e").location.y - 65.62).abs() < 1e-9);
}

#[test]
fn create_errors() {
    let f = Fixture::new().with_holo("a");
    assert!(has(&f.run("hologram create a"), "already exists"));
    for bad in ["bad!", "a.yml", "\u{e9}", "x/y"] {
        let out = f.run(&format!("hologram create {bad}"));
        assert!(has(&out, "Invalid name"), "{bad}: {out:?}");
    }
    assert!(has(
        &f.run("hologram create w -l:mars:1:2:3"),
        "World of hologram 'w' doesn't exist!"
    ));
    assert!(f.registry.get("w").is_none());
    assert_eq!(f.registry.len(), 1);
}

#[test]
fn create_replaces_the_hand_token() {
    let mut f = Fixture::new();
    f.host.hand = Some("#ICON: DIAMOND_SWORD".into());
    f.run("hologram create h1 <HAND>");
    assert_eq!(
        f.holo("h1").pages[0].lines[0].content,
        "#ICON: DIAMOND_SWORD"
    );
    f.run("hologram create h2 #HEAD: <HAND>");
    assert_eq!(
        f.holo("h2").pages[0].lines[0].content,
        "#HEAD: DIAMOND_SWORD"
    );
    f.host.hand = None;
    f.run("hologram create h3 <HAND> x");
    assert_eq!(f.holo("h3").pages[0].lines[0].content, "#ICON: STONE x");
    let c = Fixture::new().console();
    c.run("hologram create h4 -l:world:1:2:3 <HAND>");
    assert_eq!(c.holo("h4").pages[0].lines[0].content, "<HAND>");
}

#[test]
fn delete_rename_and_clone() {
    let f = Fixture::new().with_holo("a");
    assert!(has(
        &f.run("hologram clone a b"),
        "Hologram has been cloned!"
    ));
    let b = f.holo("b");
    assert_eq!(b.pages, f.holo("a").pages);
    assert!(b.persistent && b.enabled);
    assert_eq!((b.location.x, b.location.z), (10.7, -3.2));
    assert!(has(&f.run("hologram clone a t true"), "cloned"));
    assert!(!f.holo("t").persistent);
    assert!(!f.saved().contains(&"t".to_owned()));
    assert!(has(&f.run("hologram clone a t2 FALSE"), "cloned"));
    assert!(f.holo("t2").persistent);
    assert!(has(
        &f.run("hologram clone a t3 maybe"),
        "Value of temp must be true or false."
    ));
    assert!(f.registry.get("t3").is_none());
    assert!(has(&f.run("hologram clone a c -l:nether:1:2:3"), "cloned"));
    assert_eq!(f.holo("c").location.world, "nether");
    assert!(has(&f.run("hologram clone a c"), "already exists"));
    assert!(has(&f.run("hologram clone zz d"), "doesn't exist"));
    assert!(has(&f.run("hologram clone a bad!"), "Invalid name"));
    assert!(has(&f.run("hologram copy a e"), "cloned"));
    // clone keeps settings but starts enabled
    f.registry
        .update("a", &mut |h| {
            h.enabled = false;
            h.display_range = 20;
            h.permission = Some("p".into());
        })
        .unwrap();
    f.run("hologram clone a g");
    let g = f.holo("g");
    assert!(g.enabled);
    assert_eq!((g.display_range, g.permission.as_deref()), (20, Some("p")));
    // rename
    let out = f.run("hologram rename a z");
    assert!(has(&out, "renamed! &7(&ba&7 -> &bz&7)"));
    assert!(f.registry.get("a").is_none() && f.registry.get("z").is_some());
    assert!(f.calls().contains(&"hide a".to_owned()));
    assert!(f.persist.deleted.lock().unwrap().contains(&"a".to_owned()));
    assert!(f.saved().contains(&"z".to_owned()));
    assert!(has(&f.run("hologram rename z b"), "already exists"));
    assert!(has(&f.run("hologram rename z x y"), "renamed"));
    assert!(f.registry.get("x").is_some());
    assert!(has(&f.run("hologram rename x bad!"), "Invalid name"));
    f.run("hologram rename x z");
    assert!(has(&f.run("hologram rename nope q"), "doesn't exist"));
    // delete
    assert!(has(
        &f.run("hologram delete z"),
        "Hologram has been deleted!"
    ));
    assert!(f.registry.get("z").is_none());
    assert!(f.persist.deleted.lock().unwrap().contains(&"z".to_owned()));
    assert!(has(&f.run("hologram delete z"), "doesn't exist"));
}

#[test]
fn enable_and_disable() {
    let f = Fixture::new().with_holo("a");
    assert!(has(&f.run("hologram enable a"), "already enabled"));
    assert!(has(
        &f.run("hologram disable a"),
        "Hologram has been disabled!"
    ));
    assert!(!f.holo("a").enabled);
    assert!(f.calls().contains(&"hide a".to_owned()));
    assert!(has(&f.run("hologram off a"), "already disabled"));
    assert!(has(&f.run("hologram on a"), "Hologram has been enabled!"));
    assert!(f.holo("a").enabled);
    assert!(has(&f.run("hologram on zz"), "doesn't exist"));
}

#[test]
fn info_lists_the_properties() {
    let f = Fixture::new().with_holo("a");
    f.registry
        .update("a", &mut |h| {
            h.permission = Some("my.perm".into());
            h.flags.insert(Flag::DisableActions);
            h.facing = Facing(90.0);
        })
        .unwrap();
    let out = f.run("hologram info a");
    for needle in [
        "Name: &ba",
        "Location: &bworld, 1.50, 70.00, 2.50",
        "Enabled: &btrue",
        "Permission: &bmy.perm",
        "Pages: &b1",
        "Facing: &b90.0 deg",
        "Down Origin: &bfalse",
        "Update Interval: &b20 ticks",
        "Update Range: &b48",
        "Display Range: &b48",
        "Flags: &bDISABLE_ACTIONS",
    ] {
        assert!(has(&out, needle), "{needle}");
    }
    let g = Fixture::new().with_holo("b");
    let out = g.run("hologram info b");
    assert!(!has(&out, "Permission:") && !has(&out, "Flags:"));
}

#[test]
fn move_movehere_center_teleport() {
    let f = Fixture::new().with_holo("a");
    assert!(has(
        &f.run("hologram move a 5 6 7"),
        "Hologram has been moved!"
    ));
    let h = f.holo("a");
    assert_eq!((h.location.x, h.location.y, h.location.z), (5.0, 6.0, 7.0));
    f.run("hologram move a ~1 ~-2.5 ~");
    let h = f.holo("a");
    assert_eq!((h.location.x, h.location.y, h.location.z), (6.0, 3.5, 7.0));
    assert!(has(
        &f.run("hologram move a x 1 2"),
        "'x' is not a valid number."
    ));
    assert_eq!(f.holo("a").location.x, 6.0);
    assert!(has(&f.run("hologram mv a 1 2 NaN"), "not a valid number"));
    f.run("hologram movehere a");
    let h = f.holo("a");
    assert_eq!(
        (h.location.x, h.location.y, h.location.z),
        (10.7, 64.0, -3.2)
    );
    f.registry
        .update("a", &mut |h| {
            h.location.x = -3.7;
            h.location.z = 8.1;
        })
        .unwrap();
    assert!(has(&f.run("hologram center a"), "moved"));
    let h = f.holo("a");
    assert_eq!((h.location.x, h.location.z), (-3.5, 8.5));
    assert!(f.calls().iter().filter(|c| *c == "refresh a").count() >= 4);
    // teleport
    assert!(has(&f.run("hologram teleport a"), "Teleported!"));
    let tps = f.host.teleports.lock().unwrap().clone();
    assert_eq!(tps.len(), 1);
    assert_eq!(tps[0].0, ME);
    assert_eq!(tps[0].1.x, -3.5);
    f.registry
        .update("a", &mut |h| h.location.world = "gone".into())
        .unwrap();
    assert!(has(
        &f.run("hologram tp a"),
        "World of hologram 'a' doesn't exist!"
    ));
    assert_eq!(f.host.teleports.lock().unwrap().len(), 1);
}

#[test]
fn align_axes() {
    let f = Fixture::new().with_holo("a").with_holo("b");
    f.registry
        .update("b", &mut |h| {
            h.location.x = 9.0;
            h.location.y = 8.0;
            h.location.z = 7.0;
            h.facing = Facing(45.0);
        })
        .unwrap();
    assert!(has(
        &f.run("hologram align a x b"),
        "Hologram has been aligned!"
    ));
    assert_eq!(
        (f.holo("a").location.x, f.holo("a").location.y),
        (9.0, 70.0)
    );
    f.run("hologram align a Y b");
    assert_eq!(f.holo("a").location.y, 8.0);
    f.run("hologram align a z b");
    assert_eq!(f.holo("a").location.z, 7.0);
    f.registry
        .update("a", &mut |h| {
            h.location.x = 0.0;
            h.location.z = 0.0;
        })
        .unwrap();
    f.run("hologram align a xz b");
    assert_eq!((f.holo("a").location.x, f.holo("a").location.z), (9.0, 7.0));
    f.run("hologram align a facing b");
    assert_eq!(f.holo("a").facing, Facing(45.0));
    f.registry
        .update("a", &mut |h| h.facing = Facing(0.0))
        .unwrap();
    f.run("hologram align a FACE b");
    assert_eq!(f.holo("a").facing, Facing(45.0));
    assert!(has(
        &f.run("hologram align a x a"),
        "Cannot align a Hologram to itself!"
    ));
    assert!(has(
        &f.run("hologram align a w b"),
        "That axis does not exist!"
    ));
    assert!(has(&f.run("hologram align a x zz"), "doesn't exist"));
    assert!(has(&f.run("hologram align zz x a"), "doesn't exist"));
}

#[test]
fn near_lists_holograms_in_range_and_world() {
    let f = Fixture::new().with_holo("a");
    f.run("hologram create far -l:world:500:64:500");
    f.run("hologram create other -l:nether:10:64:-3");
    f.run("hologram create close -l:world:12:64:-3");
    let out = f.run("hologram near 10");
    assert!(has(&out, "NEAR HOLOGRAMS"));
    assert!(has(&out, "close") && !has(&out, "far") && !has(&out, "other"));
    assert!(
        has(
            &f.run("hologram near 1"),
            "There are no holograms near you."
        ) || has(&f.run("hologram near 1"), "close")
    );
    assert!(has(
        &f.run("hologram near x"),
        "Range must be a valid integer."
    ));
    assert!(has(&f.run("hologram near 0"), "between 1 and 1000"));
    assert!(has(&f.run("hologram near 1001"), "between 1 and 1000"));
    assert!(has(&f.run("hologram near 1.5"), "valid integer."));
    let g = Fixture::new();
    assert!(has(
        &g.run("hologram near 5"),
        "There are no holograms near you."
    ));
}

#[test]
fn update_hides_and_shows_again() {
    let f = Fixture::new().with_holo("a");
    assert!(has(
        &f.run("hologram update a"),
        "Hologram has been updated!"
    ));
    let calls = f.calls();
    assert_eq!(calls, vec!["hide a", "refresh a"]);
    f.run("hologram disable a");
    let before = f.calls().len();
    f.run("hologram update a");
    assert_eq!(f.calls().len(), before);
    assert!(has(&f.run("hologram update zz"), "doesn't exist"));
}

#[test]
fn downorigin_facing_ranges_interval_permission_flags() {
    let f = Fixture::new().with_holo("a");
    assert!(has(
        &f.run("hologram downorigin a TRUE"),
        "Origin has been set to &b'true'"
    ));
    assert!(f.holo("a").down_origin);
    assert!(has(
        &f.run("hologram downorigin a maybe"),
        "Down origin value must be either true or false!"
    ));
    assert!(has(&f.run("hologram downorigin zz true"), "doesn't exist"));
    // facing
    for (arg, want) in [
        ("south", 0.0),
        ("WEST", 90.0),
        ("north", 180.0),
        ("east", -90.0),
        ("-12.5", -12.5),
        ("180", 180.0),
        ("-180", -180.0),
    ] {
        assert!(
            has(
                &f.run(&format!("hologram setfacing a {arg}")),
                "Facing has been set!"
            ),
            "{arg}"
        );
        assert_eq!(f.holo("a").facing, Facing(want), "{arg}");
        assert_eq!(f.holo("a").location.yaw, want);
    }
    for bad in ["181", "-181", "up", "NaN", ""] {
        let out = f.run(&format!("hologram setfacing a {bad}"));
        assert!(
            has(&out, "Facing must be a valid number between -180 and 180.") || has(&out, "Usage"),
            "{bad}"
        );
    }
    // ranges: 1..=64
    for (cmd, field) in [("setdisplayrange", 0), ("setupdaterange", 1)] {
        for ok in [1, 64, 30] {
            f.run(&format!("hologram {cmd} a {ok}"));
            let h = f.holo("a");
            assert_eq!(
                if field == 0 {
                    h.display_range
                } else {
                    h.update_range
                },
                ok
            );
        }
        for bad in ["0", "65", "-1", "x", "1.5", "99999999999"] {
            let out = f.run(&format!("hologram {cmd} a {bad}"));
            assert!(
                has(&out, "Range must be a valid number between 1 and 64."),
                "{cmd} {bad}"
            );
        }
    }
    assert!(has(
        &f.run("hologram displayrange a 5"),
        "Display range has been set!"
    ));
    assert!(has(
        &f.run("hologram updaterange a 5"),
        "Update range has been set!"
    ));
    // interval 1..=1200
    for ok in [1, 1200, 20] {
        f.run(&format!("hologram setupdateinterval a {ok}"));
        assert_eq!(f.holo("a").update_interval, ok);
    }
    for bad in ["0", "1201", "x"] {
        assert!(has(
            &f.run(&format!("hologram updateinterval a {bad}")),
            "Interval must be a valid number between 1 and 1200."
        ));
    }
    assert!(has(
        &f.run("hologram setupdateinterval zz 5"),
        "doesn't exist"
    ));
    // permission
    assert!(has(
        &f.run("hologram setpermission a my.node"),
        "Permission has been set!"
    ));
    assert_eq!(f.holo("a").permission.as_deref(), Some("my.node"));
    assert!(has(
        &f.run("hologram perm a"),
        "Permission has been removed!"
    ));
    assert_eq!(f.holo("a").permission, None);
    // flags
    assert!(has(
        &f.run("hologram addflag a disable_actions"),
        "Flag &b\"DISABLE_ACTIONS\"&7 has been added!"
    ));
    assert!(f.holo("a").flags.contains(Flag::DisableActions));
    assert!(has(
        &f.run("hologram removeflag a DISABLE_ACTIONS"),
        "has been removed!"
    ));
    assert!(f.holo("a").flags.is_empty());
    assert!(has(
        &f.run("hologram addflag a NOPE"),
        "Flag \"NOPE\" wasn't found."
    ));
    assert!(has(&f.run("hologram remflag a NOPE"), "wasn't found"));
}

#[test]
fn hologram_lines_listing_and_paging() {
    let f = Fixture::new().with_holo("a");
    for i in 0..20 {
        f.run(&format!("lines add a 1 line{i}"));
    }
    let out = f.run("hologram lines a 1");
    assert!(has(&out, "HOLOGRAM LINES"));
    assert!(has(&out, "   1. one") && has(&out, "   15. line11"));
    assert!(!has(&out, "line12"));
    assert!(has(&f.run("hologram l a 1 2"), "   16. line12"));
    assert!(has(&f.run("hologram line a 1 9"), "   23. line19"));
    assert!(has(
        &f.run("hologram lines a 1 x"),
        "Page must be a valid integer."
    ));
    assert!(has(
        &f.run("hologram lines a 2"),
        "That page doesn't exist."
    ));
    assert!(has(
        &f.run("hologram lines a x"),
        "That page doesn't exist."
    ));
    assert!(has(&f.run("hologram lines zz 1"), "doesn't exist"));
    // players get click to edit entries and a pager
    let rich = f.rich("hologram lines a 1");
    let first = rich
        .iter()
        .find_map(|r| match r {
            Reply::Suggest {
                command,
                hover,
                text,
            } => Some((command.clone(), hover.clone(), text.clone())),
            _ => None,
        })
        .unwrap();
    assert_eq!(first.0, "/dh l set a 1 1 one");
    assert_eq!(first.1, "&r/dh l set a 1 1 one");
    assert_eq!(first.2, "   1. one");
    let pager = rich
        .iter()
        .find_map(|r| match r {
            Reply::Pager(p) => Some(p.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(pager.next.as_deref(), Some("/dh h lines a 1 2"));
    // the console gets plain text
    let c = Fixture::new().console().with_holo("a");
    assert!(
        !c.rich("hologram lines a 1")
            .iter()
            .any(|r| matches!(r, Reply::Suggest { .. } | Reply::Pager(_)))
    );
}

#[test]
fn a_failing_save_is_reported_but_the_edit_stays() {
    let f = Fixture::new().with_holo("a");
    *f.persist.fail.lock().unwrap() = true;
    let out = f.run("hologram center a");
    assert!(has(&out, "Could not save hologram"));
    assert!(has(&out, "disk full"));
    assert!(has(&out, "moved"));
}

// ---- lines ----

#[test]
fn lines_add_insert_set_remove() {
    let f = Fixture::new().with_holo("a");
    assert!(has(&f.run("lines add a 1 four"), "Line has been added!"));
    assert_eq!(f.holo("a").pages[0].lines[3].content, "four");
    f.run("lines add a 1");
    assert_eq!(f.holo("a").pages[0].lines[4].content, "Blank Line");
    f.run("lines append a 1 #ICON: STONE");
    let l = f.holo("a").pages[0].lines[5].clone();
    assert!((l.height - 0.6).abs() < 1e-9, "icon default height");
    // insert pushes the rest down
    assert!(has(
        &f.run("lines insert a 1 2 new"),
        "Line has been inserted!"
    ));
    let contents: Vec<String> = f.holo("a").pages[0]
        .lines
        .iter()
        .map(|l| l.content.clone())
        .collect();
    assert_eq!(&contents[..4], ["one", "new", "two", "three"]);
    f.run("lines insert a 1 1");
    assert_eq!(f.holo("a").pages[0].lines[0].content, "Blank Line");
    assert!(has(
        &f.run("lines insert a 1 99 x"),
        "That line doesn't exist."
    ));
    // set keeps the height unless the kind changes
    f.run("lines height a 1 2 1.25");
    f.run("lines set a 1 3 changed text");
    assert_eq!(f.holo("a").pages[0].lines[2].content, "changed text");
    f.run("lines set a 1 2 still text");
    assert!((f.holo("a").pages[0].lines[1].height - 1.25).abs() < 1e-9);
    f.run("lines set a 1 2 #HEAD: STONE");
    assert!((f.holo("a").pages[0].lines[1].height - 0.75).abs() < 1e-9);
    assert!(has(
        &f.run("lines set a 1 99 x"),
        "That line doesn't exist."
    ));
    assert!(has(&f.run("lines set a 1 0 x"), "That line doesn't exist."));
    assert!(has(&f.run("lines set a 1 x y"), "That line doesn't exist."));
    assert!(has(&f.run("lines set a 9 1 y"), "That page doesn't exist."));
    assert!(has(&f.run("lines set zz 1 1 y"), "doesn't exist"));
    // remove
    let before = f.holo("a").pages[0].lines.len();
    assert!(has(&f.run("lines remove a 1 1"), "Line has been removed!"));
    assert_eq!(f.holo("a").pages[0].lines.len(), before - 1);
    assert!(has(&f.run("lines del a 1 99"), "That line doesn't exist."));
    assert_eq!(f.holo("a").pages[0].lines.len(), before - 1);
    assert!(has(&f.run("lines rm a 1 1"), "removed"));
    assert!(has(&f.run("lines rem a 1 1"), "removed"));
    assert!(has(&f.run("lines delete a 1 1"), "removed"));
}

#[test]
fn removing_the_last_line_of_a_page_removes_the_page_unless_it_is_the_only_one() {
    let f = Fixture::new().with_holo("a");
    f.run("pages add a second");
    assert_eq!(f.holo("a").pages.len(), 2);
    let out = f.run("lines remove a 2 1");
    assert!(has(&out, "Line has been removed!") && has(&out, "Page has been deleted!"));
    assert_eq!(f.holo("a").pages.len(), 1);
    for _ in 0..3 {
        f.run("lines remove a 1 1");
    }
    assert_eq!(f.holo("a").pages.len(), 1);
    assert!(f.holo("a").pages[0].lines.is_empty());
}

#[test]
fn lines_swap() {
    let f = Fixture::new().with_holo("a");
    assert!(has(&f.run("lines swap a 1 1 3"), "Lines has been swapped!"));
    let c: Vec<String> = f.holo("a").pages[0]
        .lines
        .iter()
        .map(|l| l.content.clone())
        .collect();
    assert_eq!(c, ["three", "two", "one"]);
    assert!(has(
        &f.run("lines swap a 1 2 2"),
        "Cannot swap a line with itself!"
    ));
    assert!(has(&f.run("lines swap a 1 1 9"), "Failed to swap lines."));
    assert!(has(&f.run("lines swap a 1 0 1"), "Failed to swap lines."));
    assert!(has(
        &f.run("lines swap a 1 x 1"),
        "That line doesn't exist."
    ));
    assert!(has(&f.run("lines swap zz 1 1 2"), "doesn't exist"));
}

#[test]
fn lines_edit_suggests_the_set_command() {
    let f = Fixture::new().with_holo("a");
    let rich = f.rich("lines edit a 1 2");
    let r = rich
        .iter()
        .find_map(|r| match r {
            Reply::Suggest {
                text,
                hover,
                command,
            } => Some((text.clone(), hover.clone(), command.clone())),
            _ => None,
        })
        .unwrap();
    assert_eq!(r.2, "/dh l set a 1 2 two");
    assert!(r.0.contains("Click to edit the line!"));
    assert_eq!(r.1, "&r/dh l set a 1 2 two");
    assert!(has(&f.run("lines e a 1 9"), "That line doesn't exist."));
}

#[test]
fn lines_info_shows_the_position_and_sizes() {
    let f = Fixture::new().with_holo("a");
    f.run("lines offsetx a 1 2 0.5");
    let out = f.run("lines info a 1 2");
    for needle in [
        "Hologram: &ba",
        "Index: &b2",
        "Location: &bworld, 2.00, 69.70, 2.50",
        "Content: &btwo",
        "Height: &b0.300000",
        "OffsetX: &b0.500000",
        "OffsetY: &b-0.300000",
        "OffsetZ: &b0.000000",
    ] {
        assert!(has(&out, needle), "{needle}: {out:?}");
    }
    f.run("hologram downorigin a true");
    assert!(has(
        &f.run("lines info a 1 1"),
        "Location: &bworld, 1.50, 70.60, 2.50"
    ));
}

#[test]
fn line_numbers_are_validated() {
    let f = Fixture::new().with_holo("a");
    // height 0..=2.5, offsets -2.5..=2.5, inclusive
    for (cmd, ok, bad) in [
        ("height", ["0", "2.5", "1"], ["-0.1", "2.51", "x"]),
        ("offsetx", ["-2.5", "2.5", "0"], ["-2.51", "3", "NaN"]),
        ("offsetz", ["-2.5", "2.5", "0"], ["2.6", "-3", "inf"]),
    ] {
        for v in ok {
            let out = f.run(&format!("lines {cmd} a 1 1 {v}"));
            assert!(!has(&out, "must be a valid number"), "{cmd} {v}: {out:?}");
        }
        for v in bad {
            let out = f.run(&format!("lines {cmd} a 1 1 {v}"));
            assert!(
                has(&out, "must be a valid number in range."),
                "{cmd} {v}: {out:?}"
            );
        }
    }
    let l = &f.holo("a").pages[0].lines[0];
    assert_eq!((l.height, l.offset_x, l.offset_z), (1.0, 0.0, 0.0));
    assert!(has(
        &f.run("lines height a 1 1 3"),
        "Height must be a valid number in range. (Min: 0.00, Max: 2.50)"
    ));
    assert!(has(
        &f.run("lines offsetx a 1 1 9"),
        "OffsetX must be a valid number in range. (Min: -2.50, Max: 2.50)"
    ));
    assert!(has(
        &f.run("lines setheight a 1 1 0.5"),
        "Line height has been set!"
    ));
    assert!(has(
        &f.run("lines xoff a 1 1 0.5"),
        "Line OffsetX has been set!"
    ));
    assert!(has(
        &f.run("lines zoffset a 1 1 0.5"),
        "Line OffsetZ has been set!"
    ));
}

#[test]
fn line_facing_align_permission_flags() {
    let f = Fixture::new().with_holo("a");
    assert!(has(
        &f.run("lines setfacing a 1 1 north"),
        "Facing has been set!"
    ));
    assert_eq!(f.holo("a").pages[0].lines[0].facing, Some(Facing(180.0)));
    assert!(has(
        &f.run("lines facing a 1 1 200"),
        "Facing must be a valid number"
    ));
    assert_eq!(f.holo("a").pages[0].lines[0].facing, Some(Facing(180.0)));
    // align
    f.run("lines offsetx a 1 3 1.5");
    f.run("lines offsetz a 1 3 -1");
    assert!(has(
        &f.run("lines align a 1 1 3 X"),
        "Line has been aligned!"
    ));
    assert_eq!(f.holo("a").pages[0].lines[0].offset_x, 1.5);
    assert_eq!(f.holo("a").pages[0].lines[0].offset_z, 0.0);
    f.run("lines align a 1 1 3 z");
    assert_eq!(f.holo("a").pages[0].lines[0].offset_z, -1.0);
    f.run("lines offsetx a 1 2 0.25");
    f.run("lines align a 1 1 2 xz");
    assert_eq!(f.holo("a").pages[0].lines[0].offset_x, 0.25);
    f.run("lines align a 1 2 1 FACE");
    assert_eq!(f.holo("a").pages[0].lines[1].facing, Some(Facing(180.0)));
    assert!(has(
        &f.run("lines align a 1 1 1 X"),
        "Cannot align a Line to itself!"
    ));
    assert!(has(
        &f.run("lines align a 1 1 2 Q"),
        "That axis does not exist!"
    ));
    assert!(has(
        &f.run("lines align a 1 1 9 X"),
        "That line doesn't exist."
    ));
    assert!(has(
        &f.run("lines align a 1 x 2 X"),
        "That line doesn't exist."
    ));
    // permission
    assert!(has(
        &f.run("lines setpermission a 1 1 vip"),
        "Permission has been set!"
    ));
    assert_eq!(
        f.holo("a").pages[0].lines[0].permission.as_deref(),
        Some("vip")
    );
    assert!(has(
        &f.run("lines perm a 1 1"),
        "Permission has been removed!"
    ));
    assert_eq!(f.holo("a").pages[0].lines[0].permission, None);
    // flags
    assert!(has(
        &f.run("lines addflag a 1 1 DISABLE_ANIMATIONS"),
        "has been added!"
    ));
    assert!(
        f.holo("a").pages[0].lines[0]
            .flags
            .contains(Flag::DisableAnimations)
    );
    assert!(has(
        &f.run("lines removeflag a 1 1 disable_animations"),
        "has been removed!"
    ));
    assert!(f.holo("a").pages[0].lines[0].flags.is_empty());
    assert!(has(
        &f.run("lines addflag a 1 1 X"),
        "Flag \"X\" wasn't found."
    ));
}

// ---- pages ----

#[test]
fn pages_add_insert_remove_swap() {
    let f = Fixture::new().with_holo("a");
    assert!(has(&f.run("pages add a Page two"), "Page has been added!"));
    assert_eq!(f.holo("a").pages.len(), 2);
    assert_eq!(f.holo("a").pages[1].lines[0].content, "Page two");
    f.run("pages append a");
    assert_eq!(f.holo("a").pages[2].lines[0].content, "Blank Line");
    assert!(has(
        &f.run("pages insert a 1 first"),
        "Page has been inserted!"
    ));
    assert_eq!(f.holo("a").pages[0].lines[0].content, "first");
    assert_eq!(f.holo("a").pages[1].lines[0].content, "one");
    assert!(has(
        &f.run("pages insert a 5 end"),
        "Page has been inserted!"
    ));
    assert_eq!(f.holo("a").pages.len(), 5);
    assert!(has(&f.run("pages insert a 7 x"), "Failed to insert page."));
    assert!(has(&f.run("pages insert a 0 x"), "Failed to insert page."));
    assert!(has(
        &f.run("pages insert a x y"),
        "That page doesn't exist."
    ));
    // swap
    assert!(has(&f.run("pages swap a 1 5"), "Pages swapped!"));
    assert_eq!(f.holo("a").pages[0].lines[0].content, "end");
    assert!(has(
        &f.run("pages swap a 2 2"),
        "Cannot swap a page with itself!"
    ));
    assert!(has(&f.run("pages swap a 1 9"), "Failed to swap pages."));
    assert!(has(&f.run("pages swap a x 1"), "That page doesn't exist."));
    // remove
    assert!(has(&f.run("pages remove a 1"), "Page has been deleted!"));
    assert_eq!(f.holo("a").pages.len(), 4);
    assert!(has(&f.run("pages del a 9"), "That page doesn't exist."));
    assert_eq!(f.holo("a").pages.len(), 4);
    for _ in 0..3 {
        f.run("pages rem a 1");
    }
    assert!(has(
        &f.run("pages remove a 1"),
        "Cannot remove the only page"
    ));
    assert_eq!(f.holo("a").pages.len(), 1);
    assert!(has(&f.run("pages add zz"), "doesn't exist"));
}

#[test]
fn pages_switch() {
    let f = Fixture::new().with_holo("a");
    f.run("pages add a two");
    assert!(f.run("pages switch a 2").is_empty());
    assert_eq!(
        f.engine.pages.lock().unwrap().clone(),
        vec![(ME, "a".to_owned(), 1)]
    );
    // somebody else: admin only, otherwise the sender's own page
    f.run("pages go a 1 bob");
    assert_eq!(
        f.engine.pages.lock().unwrap().last().unwrap().0,
        PlayerId(2)
    );
    f.run_as(&only("dh.command.pages.switch"), "pages view a 1 bob");
    assert_eq!(f.engine.pages.lock().unwrap().last().unwrap().0, ME);
    assert!(has(&f.run("pages switch a 1 nobody"), "is not online"));
    assert!(has(&f.run("pages switch a 3"), "That page doesn't exist."));
    assert!(has(&f.run("pages switch zz 1"), "doesn't exist"));
    let c = Fixture::new().console().with_holo("a");
    assert!(has(&c.run("pages switch a 1"), "has to name a player"));
    c.run("pages switch a 1 Bob");
    assert_eq!(c.engine.pages.lock().unwrap().len(), 1);
}

#[test]
fn page_actions_add_list_remove_clear() {
    let f = Fixture::new().with_holo("a");
    assert!(has(
        &f.run("pages addaction a 1 left MESSAGE:Hello there"),
        "Action has been added."
    ));
    f.run("pages addaction a 1 LEFT SOUND:ENTITY_PLAYER_LEVELUP:1:2");
    f.run("pages addaction a 1 shift_right NEXT_PAGE");
    let page = &f.holo("a").pages[0];
    assert_eq!(page.actions[&ClickType::Left].len(), 2);
    assert_eq!(
        page.actions[&ClickType::Left][0],
        Action::Message("Hello there".into())
    );
    assert_eq!(page.actions[&ClickType::ShiftRight].len(), 1);
    assert!(has(
        &f.run("pages addaction a 1 left NOPE:x"),
        "That action doesn't exist."
    ));
    assert!(has(
        &f.run("pages addaction a 1 up MESSAGE:x"),
        "That click type doesn't exist."
    ));
    assert!(has(
        &f.run("pages addaction a 2 left MESSAGE:x"),
        "That page doesn't exist."
    ));
    // list
    let out = f.run("pages actions a 1 LEFT");
    assert!(has(&out, "ACTIONS LIST - #1") && has(&out, "MESSAGE:Hello there"));
    assert!(has(
        &f.run("pages actions a 1 RIGHT"),
        "There are no actions set on that click type."
    ));
    assert!(has(
        &f.run("pages actions a 1 LEFT x"),
        "Page must be a valid integer."
    ));
    // remove by index
    assert!(has(
        &f.run("pages removeaction a 1 left 1"),
        "Action has been removed."
    ));
    assert_eq!(f.holo("a").pages[0].actions[&ClickType::Left].len(), 1);
    for bad in ["0", "2", "x", "-1"] {
        assert!(
            has(
                &f.run(&format!("pages remaction a 1 left {bad}")),
                "That action doesn't exist."
            ),
            "{bad}"
        );
    }
    f.run("pages removeaction a 1 left 1");
    assert!(!f.holo("a").pages[0].actions.contains_key(&ClickType::Left));
    // clear
    assert!(has(&f.run("pages clearactions a 1 left"), "no actions"));
    assert!(has(
        &f.run("pages clearactions a 1 shift_right"),
        "Actions have been cleared."
    ));
    assert!(f.holo("a").pages[0].actions.is_empty());
}

#[test]
fn many_actions_are_paginated() {
    let f = Fixture::new().with_holo("a");
    for i in 0..17 {
        f.run(&format!("pages addaction a 1 RIGHT MESSAGE:m{i}"));
    }
    let p1 = f.run("pages actions a 1 right");
    assert_eq!(p1.iter().filter(|l| l.contains("&8• &b")).count(), 15);
    let p2 = f.run("pages actions a 1 right 2");
    assert!(has(&p2, "#2") && has(&p2, "MESSAGE:m16") && !has(&p2, "MESSAGE:m0"));
    let rich = f.rich("pages actions a 1 right");
    let p = rich
        .iter()
        .find_map(|r| match r {
            Reply::Pager(p) => Some(p.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(p.next.as_deref(), Some("/dh pages actions a 1 RIGHT 2"));
}

#[test]
fn every_mutation_saves_and_refreshes() {
    let f = Fixture::new().with_holo("a");
    let before = f.saved().len();
    for cmd in [
        "hologram center a",
        "hologram move a 1 1 1",
        "hologram setfacing a 5",
        "hologram setdisplayrange a 5",
        "hologram setupdaterange a 5",
        "hologram setupdateinterval a 5",
        "hologram setpermission a x",
        "hologram addflag a DISABLE_UPDATING",
        "hologram downorigin a true",
        "lines add a 1 x",
        "lines set a 1 1 y",
        "lines height a 1 1 1",
        "pages add a z",
        "pages addaction a 1 left NONE",
    ] {
        let s = f.saved().len();
        let c = f.calls().len();
        f.run(cmd);
        assert_eq!(f.saved().len(), s + 1, "{cmd}");
        assert_eq!(f.calls().len(), c + 1, "{cmd}");
    }
    assert_eq!(f.saved().len(), before + 14);
}

#[test]
fn hostile_input_never_panics() {
    let f = Fixture::new().with_holo("a");
    let long = "x".repeat(10_000);
    let inputs = [
        "\u{0}",
        "\u{e9}\u{e9}\u{e9}",
        "hologram",
        "hologram \u{e9}",
        "lines add",
        "lines set a 1 1",
        "lines set a 99999999999 1 x",
        "pages swap a -1 -2",
        "hologram move a ~ ~ ~",
        "hologram move a 1e999 0 0",
        "hologram create -l:",
        "hologram create x -l:\u{e9}\u{e9}\u{e9}",
        "hologram create y -l:::::",
        "hologram setfacing a \u{e9}",
        "pages addaction a 1 left",
        "pages addaction a 1 left :",
        "a b c d e f g h i j k l m n o p",
        "   ",
        "?",
        "help me",
        "lines edit a 1 1 2 3 4",
        "list \u{e9}",
        "list 99999999999999999999",
        "hologram near -5",
    ];
    for i in inputs {
        let _ = f.run(i);
    }
    let _ = f.run(&format!("hologram create big {long}"));
    assert_eq!(f.holo("big").pages[0].lines[0].content.len(), 10_000);
    let _ = f.run(&format!("hologram create {long}"));
    let _ = f.run(&format!("lines set a 1 1 {long}"));
}

// ---- robustness ----

/// Every sub command with every combination of awkward words must answer, never panic.
#[test]
fn awkward_arguments_never_panic() {
    const WORDS: [&str; 12] = [
        "",
        "0",
        "-1",
        "99999999999999999999",
        "NaN",
        "inf",
        "\u{e9}\u{1f600}",
        "~",
        "shop",
        "1",
        "true",
        "#ICON:",
    ];
    for console in [false, true] {
        let mut f = Fixture::new().with_holo("shop");
        if console {
            f = f.console();
        }
        for spec in specs() {
            let mut line = vec![spec.group.words().first().copied().unwrap_or("")];
            line.push(spec.name);
            for a in WORDS {
                for b in WORDS {
                    for c in WORDS {
                        let text = format!("{} {a} {b} {c}", line.join(" "));
                        // `delete` and friends change the fixture; a fresh run per spec is enough.
                        let _ = f.run(&text);
                        let _ = crate::commands::complete::line(&f.env(&|_| true), &text);
                    }
                }
            }
        }
    }
}

#[test]
fn editor_command_opens_a_session_and_prints_a_clickable_link() {
    use crate::editor::{OpenOutcome, Owner};
    let f = Fixture::new();
    let rich = f.rich("editor");
    assert_eq!(rich.len(), 1);
    match &rich[0] {
        crate::commands::Reply::OpenUrl { text, hover, url } => {
            assert_eq!(url, "http://localhost:8765/e/abc/");
            assert!(text.contains(url.as_str()));
            assert!(hover.contains("Click"));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        f.editor.opened.lock().unwrap().clone(),
        vec![Owner::Player("Me".into())]
    );
    let console = Fixture::new().console();
    console.run("editor");
    assert_eq!(
        console.editor.opened.lock().unwrap().clone(),
        vec![Owner::Console]
    );
    for (outcome, needle) in [
        (OpenOutcome::Disabled, "switched off"),
        (OpenOutcome::Limit, "limit 8"),
        (OpenOutcome::PortInUse(8765), "port 8765 is already in use"),
        (OpenOutcome::BindFailed("denied".into()), "denied"),
    ] {
        let f = Fixture::new();
        *f.editor.outcome.lock().unwrap() = outcome;
        assert!(has(&f.run("editor"), needle), "{needle}");
    }
}

#[test]
fn editor_close_ends_the_senders_sessions() {
    use crate::editor::Owner;
    let f = Fixture::new();
    assert!(has(&f.run("editor close"), "Closed 2 editor session(s)"));
    assert!(has(&f.run("editor CLOSE"), "Closed 2"));
    assert_eq!(
        f.editor.closed.lock().unwrap().clone(),
        vec![Owner::Player("Me".into()); 2]
    );
    assert!(f.editor.opened.lock().unwrap().is_empty());
    assert!(has(&f.run("editor nonsense"), "Usage: "));
}

#[test]
fn editor_command_needs_its_node() {
    let f = Fixture::new();
    assert!(has(&f.run_as(&|_| false, "editor"), "not allowed"));
    assert!(f.editor.opened.lock().unwrap().is_empty());
    assert!(!has(
        &f.run_as(&|n| n == "dh.command.editor", "editor"),
        "not allowed"
    ));
    assert!(!has(
        &f.run_as(&|n| n == "dh.command", "editor"),
        "not allowed"
    ));
    assert!(!has(
        &f.run_as(&|n| n == "dh.admin", "editor"),
        "not allowed"
    ));
    assert!(has(
        &f.run_as(&|n| n == "dh.command.reload", "editor"),
        "not allowed"
    ));
    let nodes = crate::perms::all_nodes();
    let n = nodes
        .iter()
        .find(|n| n.node == "dh.command.editor")
        .unwrap();
    assert_eq!(n.default, crate::perms::NodeDefault::Op);
}

#[test]
fn editor_shows_up_in_the_help_for_those_who_may_use_it() {
    let f = Fixture::new();
    assert!(has(&f.run("help"), "/dh editor"));
    assert!(!has(
        &f.run_as(&|n| n == "dh.command.help", "help"),
        "/dh editor"
    ));
}
