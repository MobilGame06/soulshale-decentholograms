//! Edge cases of display attribute parsing, files and the pure description (audit area E).

use super::attr::{accepts, hints, parse_value};
use super::meta::{MAX_TEXT_CHARS, RenderInput, describe, view_range};
use super::value::{Chroma, Rgba, parse_chroma, parse_color};
use super::yaml::{decode_attribute, parse_display, serialize_display};
use super::*;
use crate::model::Location;
use crate::render::backend::Meta;

fn words(text: &str) -> Vec<&str> {
    text.split_whitespace().collect()
}

fn parse(attr: &str, text: &str) -> Result<AttributeValue, String> {
    parse_value(attribute(attr).unwrap(), &words(text))
}

fn text_display(lines: &[&str]) -> DisplayHologram {
    let mut d = DisplayHologram::new("t", DisplayKind::Text, Location::new("w", 0.0, 0.0, 0.0));
    d.lines = lines.iter().map(|s| (*s).to_owned()).collect();
    d
}

#[test]
fn numeric_attributes_reject_every_non_finite_spelling() {
    let bad = [
        "NaN",
        "nan",
        "inf",
        "-inf",
        "+inf",
        "Infinity",
        "-Infinity",
        "1e999",
        "-1e999",
        "1e39",
        "",
        "--1",
        "1,5",
        "0x10",
        "1_000",
        "\u{ff11}",
        "1.2.3",
        ".",
        "e5",
    ];
    for attr in ["scale", "yaw", "pitch", "shadow-radius", "shadow-strength"] {
        for b in bad {
            let r = parse_value(attribute(attr).unwrap(), &[b]);
            assert!(r.is_err(), "{attr} accepted {b:?}: {r:?}");
        }
    }
    for b in bad {
        assert!(
            parse_value(attribute("translation").unwrap(), &[b, "0", "0"]).is_err(),
            "{b:?}"
        );
        assert!(
            parse_value(attribute("translation").unwrap(), &["0", b, "0"]).is_err(),
            "{b:?}"
        );
    }
}

#[test]
fn integer_attributes_edges() {
    for t in [
        "0",
        "-1",
        "2147483648",
        "99999999999999999999",
        "1.0",
        "+",
        "",
        "x",
        "\u{ff11}",
    ] {
        if t.is_empty() {
            continue;
        }
        assert!(parse("line-width", t).is_err(), "line-width {t}");
    }
    assert_eq!(
        parse("line-width", "2147483647"),
        Ok(AttributeValue::Integer(i32::MAX))
    );
    assert_eq!(parse("line-width", "+5"), Ok(AttributeValue::Integer(5)));
    for t in ["-1", "256", "2147483648", "1.5", "x"] {
        assert!(parse("text-opacity", t).is_err(), "opacity {t}");
    }
    for t in ["0", "255"] {
        assert!(parse("text-opacity", t).is_ok());
    }
    for t in ["-1 0", "0 16", "16 16", "0.5 0", "x y", "2147483648 0", "1"] {
        assert!(parse("brightness", t).is_err(), "brightness {t}");
    }
}

#[test]
fn no_value_and_extra_words() {
    for def in ATTRIBUTES {
        assert!(parse_value(def, &[]).is_err(), "{}", def.name);
    }
    assert!(parse("billboard", "center vertical").is_err());
    assert!(parse("alignment", "").is_err());
    assert!(parse("see-through", "yes").is_err());
    assert!(parse("see-through", "TRUE").is_ok());
    assert!(parse("enchanted", "True").is_ok());
    assert!(parse("display-type", "gui").is_ok());
    assert!(parse("display-type", "THIRD_PERSON").is_err());
}

#[test]
fn colour_edge_cases() {
    for bad in [
        "RGB",
        "RGB 1 2",
        "RGB 1 2 3 4",
        "RGB 256 0 0",
        "RGB -1 0 0",
        "RGB 1.5 0 0",
        "RGB NaN 0 0",
        "RGBA 1 2 3",
        "RGBA 1 2 3 256",
        "HEX",
        "HEX fff",
        "HEX #ggggggg",
        "HEX ffffff00",
        "HEXA ffffff",
        "HEX \u{e9}\u{e9}\u{e9}",
        "HEX ++++++",
        "HEX -fffff",
        "NAMED",
        "NAMED nope",
        "NAMED red red",
        "HSV 361 0 0",
        "HSV 0 101 0",
        "HSV 0 0 101",
        "HSV NaN 0 0",
        "HSV inf 0 0",
        "HSV -1 0 0",
        "HSVA 0 0 0",
        "HSVA 0 0 0 256",
        "nope",
        "#12345",
        "#1234567",
        "\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}",
    ] {
        assert!(parse_color(&words(bad)).is_err(), "{bad}");
    }
    assert_eq!(
        parse_color(&words("HEX #FF00ff")),
        Ok(Rgba::new(255, 0, 255, 255))
    );
    assert_eq!(parse_color(&words("hexa 00000000")), Ok(Rgba::TRANSPARENT));
    assert_eq!(
        parse_color(&words("hsv 360 100 100")),
        Ok(Rgba::new(255, 0, 0, 255))
    );
    assert_eq!(
        parse_color(&words("hsv 0 0 0")),
        Ok(Rgba::new(0, 0, 0, 255))
    );
    assert_eq!(parse_color(&[]), Err("No color specified.".to_owned()));
}

#[test]
fn hsv_conversion_never_panics() {
    for h in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -1e30,
        1e30,
        0.0,
        359.99,
        360.0,
    ] {
        for s in [f32::NAN, -5.0, 0.0, 100.0, 500.0, f32::INFINITY] {
            for v in [f32::NAN, -5.0, 100.0, 1e30] {
                let _ = Rgba::from_hsva(h, s, v, 255);
            }
        }
    }
}

#[test]
fn chroma_edges() {
    assert!(parse_chroma(&[]).is_ok());
    for bad in ["0", "201", "-1", "x", "NaN", "1.5"] {
        assert!(parse_chroma(&[bad]).is_err(), "period {bad}");
    }
    assert!(parse_chroma(&["1", "256"]).is_err());
    assert!(parse_chroma(&["1", "0", "101"]).is_err());
    assert!(parse_chroma(&["1", "0", "0", "101"]).is_err());
    assert!(parse_chroma(&["1", "0", "0", "0", "0"]).is_err());
    // A period of 0 stored by hand never divides by zero.
    let c = Chroma {
        period: 0,
        alpha: None,
        saturation: None,
        value: None,
    };
    let _ = c.color_at(0);
    let _ = c.color_at(u64::MAX);
    let c = Chroma {
        period: u32::MAX,
        ..c
    };
    let _ = c.color_at(u64::MAX);
    let _ = Chroma::default().color_at(u64::MAX);
}

#[test]
fn chroma_keyword_only_on_colour_attributes() {
    assert!(matches!(
        parse("background-color", "chroma 10"),
        Ok(AttributeValue::Chroma(_))
    ));
    assert!(parse("background-color", "CHROMA 0").is_err());
    assert!(parse("background-color", "CHROMA 10 1 2 3 4").is_err());
    assert!(parse("alignment", "chroma").is_err());
    assert!(parse("scale", "chroma").is_err());
}

#[test]
fn hints_never_panic_for_any_argument_shape() {
    let players = vec!["Steve".to_owned()];
    for def in ATTRIBUTES {
        for n in 0..8 {
            let args: Vec<&str> = std::iter::repeat_n("x", n).collect();
            let _ = hints(def, &args, &players);
            let args: Vec<&str> = std::iter::repeat_n("chroma", n).collect();
            let _ = hints(def, &args, &players);
            let args: Vec<&str> = std::iter::repeat_n("HSVA", n).collect();
            let _ = hints(def, &args, &players);
        }
    }
}

#[test]
fn skull_texture_keeps_the_text_unchanged() {
    assert_eq!(
        parse("skull-texture", "{player}"),
        Ok(AttributeValue::Text("{player}".into()))
    );
    assert!(parse_value(attribute("skull-texture").unwrap(), &[" "]).is_err());
    assert!(parse_value(attribute("skull-texture").unwrap(), &["a", "b"]).is_err());
}

#[test]
fn accepts_only_matching_types() {
    let scale = attribute("scale").unwrap();
    assert!(!accepts(scale, &AttributeValue::Float(1.0)));
    let bg = attribute("background-color").unwrap();
    assert!(accepts(bg, &AttributeValue::Chroma(Chroma::default())));
    let tshadow = attribute("text-shadow").unwrap();
    assert!(!accepts(
        tshadow,
        &AttributeValue::Chroma(Chroma::default())
    ));
}

// ---- description ---------------------------------------------------------------------------

fn describe_text(d: &DisplayHologram, text: &str) -> Vec<Meta> {
    describe(
        d,
        &RenderInput {
            text: text.to_owned(),
            ..RenderInput::default()
        },
    )
    .meta
}

#[test]
fn a_huge_display_range_gives_a_finite_view_range() {
    for r in [1e300, f64::MAX, 1e30, 4096.0, 1e9] {
        let v = view_range(r);
        assert!(v.is_finite() && v <= 64.0, "{r}: {v}");
    }
    assert_eq!(view_range(f64::NAN), 1.0);
    assert_eq!(view_range(0.0), 1.0);
    assert_eq!(view_range(-5.0), 1.0);
    assert_eq!(view_range(f64::NEG_INFINITY), 1.0);
    assert_eq!(view_range(256.0), 4.0);
    let mut d = text_display(&["x"]);
    d.settings.display_range = 1e300;
    let meta = describe_text(&d, "x");
    assert!(
        meta.iter()
            .any(|m| matches!(m, Meta::ViewRange(v) if v.is_finite()))
    );
}

#[test]
fn a_huge_yaw_or_pitch_in_the_location_does_not_become_infinite() {
    let mut d = text_display(&["x"]);
    d.location.yaw = 1e300;
    d.location.pitch = -1e300;
    let r = describe(&d, &RenderInput::default());
    assert!(r.yaw.is_finite() && r.pitch.is_finite());
    d.location.yaw = f64::NAN;
    let r = describe(&d, &RenderInput::default());
    assert!(r.yaw.is_finite());
    d.location.yaw = 45.0;
    d.location.pitch = 10.0;
    let r = describe(&d, &RenderInput::default());
    assert_eq!((r.yaw, r.pitch), (45.0, 10.0));
}

#[test]
fn non_finite_attribute_values_fall_back_to_defaults() {
    let mut d = text_display(&["x"]);
    d.set_attr(
        "scale",
        AttributeValue::Vector3f([f32::NAN, 1.0, f32::INFINITY]),
    );
    d.set_attr(
        "translation",
        AttributeValue::Vector3f([f32::NEG_INFINITY, 0.0, 0.0]),
    );
    d.set_attr("shadow-radius", AttributeValue::Float(f32::INFINITY));
    d.set_attr("shadow-strength", AttributeValue::Float(f32::NAN));
    d.set_attr("yaw", AttributeValue::Float(f32::NAN));
    d.set_attr("line-width", AttributeValue::Integer(-5));
    d.set_attr("text-opacity", AttributeValue::Integer(i32::MAX));
    d.set_attr(
        "brightness",
        AttributeValue::Brightness {
            block: 255,
            sky: 255,
        },
    );
    let meta = describe_text(&d, "x");
    assert!(meta.contains(&Meta::Scale([1.0; 3])));
    assert!(meta.contains(&Meta::Translation([0.0; 3])));
    assert!(meta.contains(&Meta::Shadow {
        radius: 0.0,
        strength: 1.0
    }));
    assert!(meta.contains(&Meta::LineWidth(200)));
    assert!(meta.contains(&Meta::TextOpacity(255)));
    assert!(meta.contains(&Meta::Brightness(Some((15, 15)))));
}

#[test]
fn text_is_cut_to_a_size_the_client_accepts() {
    let d = text_display(&["x"]);
    let huge = "\u{1f600}".repeat(MAX_TEXT_CHARS * 3);
    let meta = describe_text(&d, &huge);
    let text = meta
        .iter()
        .find_map(|m| match m {
            Meta::Text(t) => Some(t.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(text.chars().count(), MAX_TEXT_CHARS);
    assert!(text.chars().all(|c| c == '\u{1f600}'));
    let exact = "a".repeat(MAX_TEXT_CHARS);
    assert!(describe_text(&d, &exact).contains(&Meta::Text(exact.clone())));
    let short = "a\nb\n\n";
    assert!(describe_text(&d, short).contains(&Meta::Text(short.to_owned())));
}

#[test]
fn describe_handles_every_kind_without_content() {
    for kind in [DisplayKind::Text, DisplayKind::Item, DisplayKind::Block] {
        let d = DisplayHologram::new("x", kind, Location::new("w", 1e300, -1e300, 0.0));
        let r = describe(&d, &RenderInput::default());
        assert!(!r.meta.is_empty());
    }
}

// ---- files -----------------------------------------------------------------------------------

const BASE: &str = "type: TEXT\nlocation: {world: w, x: 1, y: 2, z: 3}\npages: [{lines: [hi]}]\n";

#[test]
fn hostile_display_files_never_panic() {
    let long = "x".repeat(300_000);
    let deep = "[".repeat(4_000) + &"]".repeat(4_000);
    let inputs = vec![
        String::new(),
        "\u{feff}".to_owned(),
        "[]".to_owned(),
        "42".to_owned(),
        "type: [".to_owned(),
        "type: TEXT\n".to_owned(),
        "type: TEXT\nlocation: 5\n".to_owned(),
        "type: TEXT\nlocation: {world: w, x: .nan, y: 0, z: 0}\npages: [{lines: [a]}]\n".to_owned(),
        "type: TEXT\nlocation: {world: w, x: .inf, y: 0, z: 0}\npages: [{lines: [a]}]\n".to_owned(),
        "type: TEXT\nlocation: {world: w, x: 1e999, y: 0, z: 0}\npages: [{lines: [a]}]\n".to_owned(),
        "type: TEXT\nlocation: {world: '', x: 1, y: 0, z: 0}\npages: [{lines: [a]}]\n".to_owned(),
        "type: TEXT\nlocation: {world: w, x: 1, y: 0, z: 0}\npages: []\n".to_owned(),
        "type: TEXT\nlocation: {world: w, x: 1, y: 0, z: 0}\npages: [5]\n".to_owned(),
        "type: TEXT\nlocation: {world: w, x: 1, y: 0, z: 0}\npages: [{lines: 5}]\n".to_owned(),
        "type: TEXT\nlocation: {world: w, x: 1, y: 0, z: 0}\npages: [{lines: [[a], {b: c}, null, 5, true]}]\n".to_owned(),
        format!("type: TEXT\nlocation: {{world: w, x: 1, y: 0, z: 0}}\npages: [{{lines: [{long}]}}]\n"),
        format!("type: TEXT\nlocation: {{world: w, x: 1, y: 0, z: 0}}\npages: {deep}\n"),
        "type: ITEM\nlocation: {world: w, x: 1, y: 0, z: 0}\n".to_owned(),
        "type: ITEM\nlocation: {world: w, x: 1, y: 0, z: 0}\nitem: ''\n".to_owned(),
        "type: BLOCK\nlocation: {world: w, x: 1, y: 0, z: 0}\nblock: [a]\n".to_owned(),
        "type: NOPE\n".to_owned(),
        "type: 5\n".to_owned(),
        "&a type: *a".to_owned(),
        format!("{BASE}settings: {{display-range: .nan, update-interval: -5}}\n"),
        format!("{BASE}settings: {{display-range: 1e300, update-interval: 99999999999}}\n"),
        format!("{BASE}settings: {{display-range: -1, update-interval: 0, enabled: maybe}}\n"),
        format!("{BASE}settings: 5\n"),
        format!("{BASE}attributes: 5\n"),
        format!("{BASE}attributes: [a]\n"),
        format!("{BASE}attributes: {{5: x, scale: 5, nope: {{}}, yaw: {{value-type: float}}}}\n"),
        format!("{BASE}attributes: {{yaw: {{value-type: float, value: .nan}}}}\n"),
        format!("{BASE}attributes: {{yaw: {{value-type: float, value: 1e999}}}}\n"),
        format!("{BASE}attributes: {{scale: {{value-type: vector3f, value: {{x: .inf, y: 1, z: 1}}}}}}\n"),
        format!("{BASE}attributes: {{scale: {{value-type: vector3f, value: {{x: 1e300}}}}}}\n"),
        format!("{BASE}attributes: {{scale: {{value-type: float, value: 1}}}}\n"),
        format!("{BASE}attributes: {{scale: {{value-type: nope, value: 1}}}}\n"),
        format!("{BASE}attributes: {{line-width: {{value-type: integer, value: 99999999999}}}}\n"),
        format!("{BASE}attributes: {{line-width: {{value-type: integer, value: 1.5}}}}\n"),
        format!("{BASE}attributes: {{line-width: {{value-type: integer, value: -9223372036854775808}}}}\n"),
        format!("{BASE}attributes: {{background-color: {{value-type: rgba, value: {{red: 999, green: -5, blue: x}}}}}}\n"),
        format!("{BASE}attributes: {{background-color: {{value-type: chroma, value: {{period: 0, alpha: 999}}}}}}\n"),
        format!("{BASE}attributes: {{background-color: {{value-type: chroma, value: {{period: .nan}}}}}}\n"),
        format!("{BASE}attributes: {{brightness: {{value-type: brightness, value: {{block-light: 99, sky-light: -9}}}}}}\n"),
        format!("{BASE}attributes: {{item-only: 1, leather-color: {{value-type: rgba, value: {{red: 1, green: 1, blue: 1}}}}}}\n"),
    ];
    for input in &inputs {
        let r = std::panic::catch_unwind(|| parse_display("x", input));
        let r = r.unwrap_or_else(|_| {
            panic!("panic on {:?}", input.chars().take(80).collect::<String>())
        });
        if let Ok(p) = r {
            // Whatever was loaded can be described and written again.
            let _ = describe(&p.display, &RenderInput::default());
            let _ = serialize_display(&p.display).unwrap();
        }
    }
}

#[test]
fn loaded_out_of_range_values_never_reach_the_meta_unbounded() {
    let text = format!(
        "{BASE}settings: {{display-range: 1e300}}\nattributes:\n  yaw: {{value-type: float, value: 1e300}}\n  shadow-radius: {{value-type: float, value: 1e30}}\n  text-opacity: {{value-type: integer, value: 5000}}\n  brightness: {{value-type: brightness, value: {{block-light: 99, sky-light: -9}}}}\n"
    );
    let p = parse_display("x", &text).unwrap();
    let meta = describe(&p.display, &RenderInput::default());
    assert!(meta.yaw.is_finite());
    assert!(
        meta.meta
            .iter()
            .any(|m| matches!(m, Meta::ViewRange(v) if *v <= 64.0))
    );
    assert!(
        meta.meta.contains(&Meta::Shadow {
            radius: 0.0,
            strength: 1.0
        }) || meta
            .meta
            .iter()
            .any(|m| matches!(m, Meta::Shadow { radius, .. } if *radius <= 32.0))
    );
    assert!(meta.meta.contains(&Meta::TextOpacity(255)));
    assert!(meta.meta.contains(&Meta::Brightness(Some((15, 0)))));
}

#[test]
fn f32_overflow_in_a_file_does_not_survive_as_infinity() {
    // 1e300 is a finite f64 but not an f32; the value must not be stored as infinity.
    let node: serde_yaml_ng::Value =
        serde_yaml_ng::from_str("{value-type: float, value: 1e300}").unwrap();
    match decode_attribute("yaw", &node) {
        Ok(Some(AttributeValue::Float(f))) => assert!(f.is_finite(), "{f}"),
        Ok(other) => panic!("{other:?}"),
        Err(_) => {}
    }
    let node: serde_yaml_ng::Value =
        serde_yaml_ng::from_str("{value-type: vector3f, value: {x: 1e300, y: 1, z: 1}}").unwrap();
    match decode_attribute("scale", &node) {
        Ok(Some(AttributeValue::Vector3f(v))) => assert!(v.iter().all(|x| x.is_finite()), "{v:?}"),
        Ok(other) => panic!("{other:?}"),
        Err(_) => {}
    }
}

#[test]
fn text_lines_with_newlines_round_trip() {
    let mut d = text_display(&[
        "a\nb", "", "  lead", "trail  ", "#hash", "'q'", "\"d\"", "- dash", "k: v",
    ]);
    d.location.yaw = 12.5;
    let text = serialize_display(&d).unwrap();
    let back = parse_display("t", &text).unwrap().display;
    assert_eq!(back.lines, d.lines);
}

#[test]
fn many_lines_round_trip() {
    let lines: Vec<String> = (0..20_000).map(|i| format!("line {i}")).collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let d = text_display(&refs);
    let text = serialize_display(&d).unwrap();
    assert_eq!(
        parse_display("t", &text).unwrap().display.lines.len(),
        20_000
    );
}
