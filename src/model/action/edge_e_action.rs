//! Edge cases of action string parsing (audit area E).

use crate::model::{Action, ActionError, ClickType};

fn ok(s: &str) -> Action {
    Action::parse(s).unwrap_or_else(|e| panic!("`{s}` should parse: {e}"))
}

#[test]
fn empty_and_colon_only_strings() {
    assert_eq!(
        Action::parse(""),
        Err(ActionError::UnknownType(String::new()))
    );
    assert_eq!(
        Action::parse(":"),
        Err(ActionError::UnknownType(String::new()))
    );
    assert_eq!(
        Action::parse("::"),
        Err(ActionError::UnknownType(String::new()))
    );
    assert!(Action::parse(":::").is_err());
    assert!(Action::parse("   ").is_err());
    assert!(Action::parse(":MESSAGE:hi").is_err());
}

#[test]
fn colons_inside_data_are_kept() {
    assert_eq!(ok("MESSAGE:a:b:c"), Action::Message("a:b:c".into()));
    assert_eq!(ok("MESSAGE::"), Action::Message(":".into()));
    assert_eq!(
        ok("COMMAND:/say 12:30"),
        Action::Command("/say 12:30".into())
    );
    assert_eq!(ok("CONSOLE:say a::b"), Action::Console("say a::b".into()));
    assert_eq!(ok("MESSAGE:"), Action::Message(String::new()));
    assert_eq!(ok("MESSAGE"), Action::Message(String::new()));
}

#[test]
fn type_is_case_insensitive_and_trimmed_data_is_not() {
    assert_eq!(ok("message: hi "), Action::Message(" hi ".into()));
    assert_eq!(ok(" Message :x"), Action::Message("x".into()));
    assert_eq!(ok("nOnE"), Action::None);
    assert_eq!(ok("NONE:ignored:data"), Action::None);
}

#[test]
fn unknown_types_are_reported_with_the_word() {
    for t in [
        "FOO",
        "MESSAGES",
        "MESSAGE2",
        "\u{1f600}",
        "SHIFT_LEFT",
        "ＭＥＳＳＡＧＥ",
    ] {
        match Action::parse(&format!("{t}:x")) {
            Err(ActionError::UnknownType(w)) => assert_eq!(w, t),
            other => panic!("{t}: {other:?}"),
        }
    }
}

#[test]
fn turkish_and_unicode_case_does_not_alias_types() {
    // `to_ascii_uppercase` only: the dotless i must not turn into a valid word.
    assert!(Action::parse("MESSAGE\u{131}:x").is_err());
    assert!(Action::parse("\u{17f}OUND:a").is_err());
}

#[test]
fn unicode_and_long_data_round_trip() {
    let long = "x".repeat(1_000_000);
    let a = ok(&format!("MESSAGE:{long}"));
    assert_eq!(Action::parse(&a.to_string()), Ok(a));
    for s in [
        "MESSAGE:\u{e9}\u{4e2d}\u{1f600}",
        "COMMAND:/\u{0}x",
        "CONSOLE:line\nbreak",
        "MESSAGE:\u{202e}rtl",
    ] {
        let a = ok(s);
        assert_eq!(Action::parse(&a.to_string()), Ok(a));
    }
}

#[test]
fn connect_needs_a_name() {
    assert!(Action::parse("CONNECT").is_err());
    assert!(Action::parse("CONNECT:").is_err());
    assert!(Action::parse("CONNECT:   ").is_err());
    assert_eq!(ok("CONNECT: lobby "), Action::Connect("lobby".into()));
    // Colons stay in the name (it is the proxy's problem, not a parse error).
    assert_eq!(ok("CONNECT:a:b"), Action::Connect("a:b".into()));
}

#[test]
fn teleport_shapes() {
    for bad in [
        "TELEPORT",
        "TELEPORT:",
        "TELEPORT:1",
        "TELEPORT:1:2",
        "TELEPORT:1:2:3:4:5:6:7",
        "TELEPORT::1:2:3",
        "TELEPORT:w::2:3",
        "TELEPORT:1:2:x",
        "TELEPORT:NaN:2:3",
        "TELEPORT:inf:2:3",
        "TELEPORT:-inf:2:3",
        "TELEPORT:1e400:2:3",
        "TELEPORT:w:1:2:3:nan:0",
        "TELEPORT:0x10:2:3",
        "TELEPORT:1,5:2:3",
    ] {
        assert!(Action::parse(bad).is_err(), "{bad}");
    }
    match ok("TELEPORT: w : 1 : -2.5 : 3e2 : 90 : -45") {
        Action::Teleport(t) => {
            assert_eq!(t.world.as_deref(), Some("w"));
            assert_eq!((t.x, t.y, t.z), (1.0, -2.5, 300.0));
            assert_eq!((t.yaw, t.pitch), (Some(90.0), Some(-45.0)));
        }
        other => panic!("{other:?}"),
    }
    // Five parts are read as x y z yaw pitch without a world.
    match ok("TELEPORT:1:2:3:4:5") {
        Action::Teleport(t) => assert_eq!((t.world, t.yaw, t.pitch), (None, Some(4.0), Some(5.0))),
        other => panic!("{other:?}"),
    }
    // Huge finite numbers parse (the executor refuses them).
    assert!(Action::parse("TELEPORT:1e300:0:0").is_ok());
}

#[test]
fn sound_shapes() {
    for bad in [
        "SOUND",
        "SOUND:",
        "SOUND::1:1",
        "SOUND:   :1",
        "SOUND:a:",
        "SOUND:a:x",
        "SOUND:a:NaN",
        "SOUND:a:1:NaN",
        "SOUND:a:inf",
        "SOUND:a:1:-inf",
        "SOUND:a:1:1:1",
    ] {
        assert!(Action::parse(bad).is_err(), "{bad}");
    }
    // A namespaced id has a colon: it reads as `name:volume`, so the volume is not a number
    // (the original splits on `:` too; the vanilla form uses dots only).
    assert!(Action::parse("SOUND:minecraft:entity.creeper.primed").is_err());
}

#[test]
fn sound_numbers_that_overflow_f32_become_infinite_not_nan() {
    // The parser accepts any finite f64; the executor clamps (see edge_e_click).
    match ok("SOUND:a:1e39:1e-50") {
        Action::Sound { volume, pitch, .. } => {
            assert!(volume.is_infinite() && !volume.is_nan());
            assert_eq!(pitch, 0.0);
        }
        other => panic!("{other:?}"),
    }
    match ok("SOUND:a:-5:-5") {
        Action::Sound { volume, pitch, .. } => assert_eq!((volume, pitch), (-5.0, -5.0)),
        other => panic!("{other:?}"),
    }
}

#[test]
fn page_shapes() {
    for bad in [
        "PAGE",
        "PAGE:",
        "PAGE:0",
        "PAGE:-1",
        "PAGE:1.5",
        "PAGE:x",
        "PAGE:h:",
        "PAGE:h:0",
        "PAGE:h:1:2",
        "PAGE:99999999999999999999999",
        "PAGE::",
    ] {
        assert!(Action::parse(bad).is_err(), "{bad}");
    }
    assert_eq!(
        ok("PAGE:3"),
        Action::Page {
            hologram: None,
            page: 3
        }
    );
    assert_eq!(
        ok("PAGE: shop : 2 "),
        Action::Page {
            hologram: Some("shop".into()),
            page: 2
        }
    );
    assert_eq!(
        ok("PAGE:  :2"),
        Action::Page {
            hologram: None,
            page: 2
        }
    );
    assert_eq!(
        ok("PAGE:18446744073709551615"),
        Action::Page {
            hologram: None,
            page: usize::MAX
        }
    );
}

#[test]
fn next_and_prev_page_take_an_optional_name() {
    assert_eq!(ok("NEXT_PAGE"), Action::NextPage(None));
    assert_eq!(ok("NEXT_PAGE:"), Action::NextPage(None));
    assert_eq!(ok("NEXT_PAGE:   "), Action::NextPage(None));
    assert_eq!(ok("prev_page: x "), Action::PrevPage(Some("x".into())));
    assert_eq!(ok("NEXT_PAGE:a:b"), Action::NextPage(Some("a:b".into())));
}

#[test]
fn permission_node_is_trimmed_and_may_be_empty() {
    assert_eq!(ok("PERMISSION: a.b "), Action::Permission("a.b".into()));
    assert_eq!(ok("PERMISSION"), Action::Permission(String::new()));
}

#[test]
fn display_round_trips_every_shape() {
    for s in [
        "MESSAGE:hi",
        "COMMAND:/x",
        "CONSOLE:y",
        "CONNECT:lobby",
        "TELEPORT:1:2:3",
        "TELEPORT:w:1.5:2:3:90:0",
        "TELEPORT:1e300:-1e-300:0.1",
        "SOUND:a",
        "SOUND:a:0.5",
        "SOUND:a:0.5:1.5",
        "PERMISSION:a.b",
        "NEXT_PAGE",
        "NEXT_PAGE:h",
        "PREV_PAGE",
        "PAGE:2",
        "PAGE:h:2",
        "NONE",
    ] {
        let a = ok(s);
        let again = Action::parse(&a.to_string()).unwrap();
        assert_eq!(a, again, "{s} -> {a}");
    }
}

#[test]
fn click_type_parse_edge_cases() {
    assert_eq!(ClickType::parse(" shift_left "), Some(ClickType::ShiftLeft));
    assert_eq!(ClickType::parse("SHIFT-LEFT"), None);
    assert_eq!(ClickType::parse(""), None);
    assert_eq!(ClickType::parse("LEFT:"), None);
    assert_eq!(ClickType::parse("\u{ff2c}EFT"), None);
    for c in ClickType::ALL {
        assert_eq!(ClickType::parse(&c.to_string()), Some(c));
    }
    assert_eq!(ClickType::from_input(true, true), ClickType::ShiftRight);
    assert_eq!(ClickType::from_input(false, true), ClickType::ShiftLeft);
}
