//! Parsing, validation and tab completion of attribute values (the "handlers" of the original).
//!
//! `parse_value(def, args)` reads the words after `/dh displays attribute <name> <attribute>`.
//! The error text is meant for the `display.attribute.invalid_value` message.

use super::value::{Alignment, Billboard, ItemDisplayType, parse_chroma, parse_color, parse_float};
use super::{AttributeDef, AttributeValue, ValueType};

/// Parses the value words of one attribute.
///
/// # Errors
/// A message for the user describing what is wrong with the words.
pub fn parse_value(def: &AttributeDef, args: &[&str]) -> Result<AttributeValue, String> {
    if args.is_empty() {
        return Err("No value specified.".to_owned());
    }
    match def.name {
        "scale" => parse_scale(args),
        "translation" => parse_translation(args),
        "brightness" => parse_brightness(args),
        "yaw" => single(args, |a| {
            parse_float(a, "Yaw", -180.0, 180.0).map(AttributeValue::Float)
        }),
        "pitch" => single(args, |a| {
            parse_float(a, "Pitch", -90.0, 90.0).map(AttributeValue::Float)
        }),
        "shadow-radius" => single(args, |a| {
            parse_float(a, "Shadow radius", 0.0, 32.0).map(AttributeValue::Float)
        }),
        "shadow-strength" => single(args, |a| {
            parse_float(a, "Shadow strength", 0.0, 32.0).map(AttributeValue::Float)
        }),
        "line-width" => single(args, |a| match a.trim().parse::<i32>() {
            Ok(v) if v >= 1 => Ok(AttributeValue::Integer(v)),
            Ok(_) => Err("Line width must be higher than 0.".to_owned()),
            Err(_) => Err("Line width must be a positive integer.".to_owned()),
        }),
        "text-opacity" => single(args, |a| match a.trim().parse::<i32>() {
            Ok(v) if (0..=255).contains(&v) => Ok(AttributeValue::Integer(v)),
            Ok(_) => Err("Opacity must be between 0 and 255.".to_owned()),
            Err(_) => Err("Opacity must be an integer between 0 and 255.".to_owned()),
        }),
        "see-through" | "text-shadow" | "enchanted" => single(args, parse_bool),
        "billboard" => single(args, |a| {
            Billboard::parse(a)
                .map(AttributeValue::Billboard)
                .ok_or_else(|| options(Billboard::NAMES))
        }),
        "alignment" => single(args, |a| {
            Alignment::parse(a)
                .map(AttributeValue::TextAlignment)
                .ok_or_else(|| options(Alignment::NAMES))
        }),
        "display-type" => single(args, |a| {
            ItemDisplayType::parse(a)
                .map(AttributeValue::ItemDisplayType)
                .ok_or_else(|| options(ItemDisplayType::NAMES))
        }),
        "skull-texture" => single(args, |a| {
            if a.trim().is_empty() {
                Err("The skull texture must not be empty.".to_owned())
            } else {
                Ok(AttributeValue::Text(a.to_owned()))
            }
        }),
        _ if def.value_type == ValueType::Rgba => parse_colour_value(def, args),
        _ => Err("This attribute cannot be set.".to_owned()),
    }
}

fn options(names: &[&str]) -> String {
    format!("Valid options are: {}", names.join(", "))
}

fn single(
    args: &[&str],
    f: impl FnOnce(&str) -> Result<AttributeValue, String>,
) -> Result<AttributeValue, String> {
    match args {
        [one] => f(one),
        [] => Err("No value specified.".to_owned()),
        _ => Err("Expected a single value.".to_owned()),
    }
}

fn parse_bool(a: &str) -> Result<AttributeValue, String> {
    match a.trim().to_ascii_lowercase().as_str() {
        "true" => Ok(AttributeValue::Boolean(true)),
        "false" => Ok(AttributeValue::Boolean(false)),
        _ => Err("Valid options are: true, false".to_owned()),
    }
}

fn component(
    text: &str,
    name: &str,
    min: f32,
    max: f32,
    exclusive_min: bool,
) -> Result<f32, String> {
    let Ok(v) = text.trim().parse::<f32>() else {
        return Err(format!("{name} must be a number."));
    };
    if !v.is_finite() {
        return Err(format!("{name} must be a number."));
    }
    let low = if exclusive_min { v <= min } else { v < min };
    if low || v > max {
        return Err(if exclusive_min && min == 0.0 {
            format!("{name} must be greater than 0 and not exceed {max}.")
        } else {
            format!("{name} must be between {min} and {max}.")
        });
    }
    Ok(v)
}

fn parse_scale(args: &[&str]) -> Result<AttributeValue, String> {
    match args {
        [one] => {
            let v = component(one, "Scale", 0.0, 100.0, true)?;
            Ok(AttributeValue::Vector3f([v, v, v]))
        }
        [x, y, z] => Ok(AttributeValue::Vector3f([
            component(x, "X", 0.0, 100.0, true)?,
            component(y, "Y", 0.0, 100.0, true)?,
            component(z, "Z", 0.0, 100.0, true)?,
        ])),
        _ => Err("Scale must be specified as either a single uniform value or three separate values for X, Y, and Z.".to_owned()),
    }
}

fn parse_translation(args: &[&str]) -> Result<AttributeValue, String> {
    match args {
        [x, y, z] => Ok(AttributeValue::Vector3f([
            component(x, "X", -8.0, 8.0, true)?,
            component(y, "Y", -8.0, 8.0, true)?,
            component(z, "Z", -8.0, 8.0, true)?,
        ])),
        _ => Err(
            "Translation must be specified as three separate values for X, Y, and Z.".to_owned(),
        ),
    }
}

fn parse_brightness(args: &[&str]) -> Result<AttributeValue, String> {
    let [block, sky] = args else {
        return Err(
            "Brightness must be specified as two separate values for block light and sky light."
                .to_owned(),
        );
    };
    let light = |t: &str, name: &str| match t.trim().parse::<i32>() {
        Ok(v) if (0..=15).contains(&v) => Ok(v as u8),
        Ok(_) => Err(format!("{name} must be between 0 and 15.")),
        Err(_) => Err(format!("{name} must be an integer.")),
    };
    Ok(AttributeValue::Brightness {
        block: light(block, "Block Light")?,
        sky: light(sky, "Sky Light")?,
    })
}

fn parse_colour_value(def: &AttributeDef, args: &[&str]) -> Result<AttributeValue, String> {
    if def.chroma && args[0].eq_ignore_ascii_case("CHROMA") {
        return parse_chroma(&args[1..]).map(AttributeValue::Chroma);
    }
    parse_color(args).map(AttributeValue::Rgba)
}

/// Whether a loaded value may be stored for an attribute (type check only; ranges are applied
/// when the value is rendered).
#[must_use]
pub fn accepts(def: &AttributeDef, value: &AttributeValue) -> bool {
    match (def.value_type, value) {
        (ValueType::Rgba, AttributeValue::Chroma(_)) => def.chroma,
        (expected, v) => v.value_type() == expected,
    }
}

const BYTE_HINTS: &[&str] = &["0", "64", "128", "192", "255"];
const PERCENT_HINTS: &[&str] = &["0", "25", "50", "75", "100"];
const HUE_HINTS: &[&str] = &["0", "60", "120", "180", "240", "300", "360"];
const HEX_HINTS: &[&str] = &["000000", "FFFFFF", "FF0000", "00FF00", "0000FF"];
const HEXA_HINTS: &[&str] = &["000000FF", "FFFFFFFF", "FF0000FF", "00FF00FF", "0000FFFF"];

fn owned(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// Tab completion candidates for the last word of `args` (the words typed after the attribute
/// name, the last one possibly partial). The caller filters by the prefix of the last word.
#[must_use]
pub fn hints(def: &AttributeDef, args: &[&str], online_players: &[String]) -> Vec<String> {
    let n = args.len();
    match def.name {
        "billboard" if n == 1 => owned(Billboard::NAMES),
        "alignment" if n == 1 => owned(Alignment::NAMES),
        "display-type" if n == 1 => owned(ItemDisplayType::NAMES),
        "see-through" | "text-shadow" | "enchanted" if n == 1 => owned(&["true", "false"]),
        "scale" if (1..=3).contains(&n) => {
            owned(&["0.25", "0.5", "0.75", "1", "1.5", "2", "3", "4", "5", "10"])
        }
        "translation" if (1..=3).contains(&n) => owned(&[
            "-0.25", "-0.5", "-0.75", "-1", "-1.5", "-2", "-3", "-4", "-8", "0.25", "0.5", "0.75",
            "1", "1.5", "2", "3", "4", "8",
        ]),
        "yaw" if n == 1 => owned(&["-180", "-135", "-90", "-45", "0", "45", "90", "135", "180"]),
        "pitch" if n == 1 => owned(&["-90", "-45", "0", "45", "90"]),
        "brightness" if n == 1 || n == 2 => (0..16).map(|i| i.to_string()).collect(),
        "shadow-radius" | "shadow-strength" if n == 1 => {
            owned(&["0.0", "1.0", "2.0", "4.0", "8.0", "16.0", "32.0"])
        }
        "line-width" if n == 1 => owned(&["200", "300", "400", "500", "1000"]),
        "text-opacity" if n == 1 => owned(BYTE_HINTS),
        "skull-texture" if n == 1 => {
            let mut v = owned(&["{player}", "HEADDATABASE_<id>"]);
            v.extend(online_players.iter().cloned());
            v
        }
        _ if def.value_type == ValueType::Rgba => colour_hints(def, args),
        _ => Vec::new(),
    }
}

fn colour_hints(def: &AttributeDef, args: &[&str]) -> Vec<String> {
    let n = args.len();
    if n <= 1 {
        let mut v = owned(&["RGB", "RGBA", "HEX", "HEXA", "NAMED", "HSV", "HSVA"]);
        if def.chroma {
            v.push("CHROMA".to_owned());
        }
        v.push("TRANSPARENT".to_owned());
        v.push("DEFAULT".to_owned());
        return v;
    }
    let keyword = args[0].to_ascii_uppercase();
    let index = n - 2;
    if def.chroma && keyword == "CHROMA" {
        return match n {
            2 => owned(&["10", "20", "30"]),
            3 => owned(BYTE_HINTS),
            4 | 5 => owned(PERCENT_HINTS),
            _ => Vec::new(),
        };
    }
    match keyword.as_str() {
        "RGB" if index < 3 => owned(BYTE_HINTS),
        "RGBA" if index < 4 => owned(BYTE_HINTS),
        "HEX" if index < 1 => owned(HEX_HINTS),
        "HEXA" if index < 1 => owned(HEXA_HINTS),
        "NAMED" if index < 1 => super::value::NAMED_COLORS
            .iter()
            .map(|(n, _)| (*n).to_owned())
            .collect(),
        "HSV" | "HSVA" => match index {
            0 => owned(HUE_HINTS),
            1 | 2 => owned(PERCENT_HINTS),
            3 if keyword == "HSVA" => owned(BYTE_HINTS),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::value::{Chroma, Rgba};
    use super::super::{ATTRIBUTES, attribute};
    use super::*;

    fn parse(attr: &str, text: &str) -> Result<AttributeValue, String> {
        let words: Vec<&str> = text.split_whitespace().collect();
        parse_value(attribute(attr).unwrap(), &words)
    }

    fn err(attr: &str, text: &str) -> String {
        parse(attr, text).unwrap_err()
    }

    #[test]
    fn scale_table() {
        assert_eq!(parse("scale", "2"), Ok(AttributeValue::Vector3f([2.0; 3])));
        assert_eq!(
            parse("scale", "1 2 3"),
            Ok(AttributeValue::Vector3f([1.0, 2.0, 3.0]))
        );
        assert_eq!(
            parse("scale", "100"),
            Ok(AttributeValue::Vector3f([100.0; 3]))
        );
        assert_eq!(
            parse("scale", "0.001"),
            Ok(AttributeValue::Vector3f([0.001; 3]))
        );
        assert!(err("scale", "0").contains("greater than 0"));
        assert!(err("scale", "-1").contains("greater than 0"));
        assert!(err("scale", "100.5").contains("not exceed 100"));
        assert!(err("scale", "1 2").contains("single uniform value"));
        assert!(err("scale", "1 2 3 4").contains("single uniform value"));
        assert_eq!(err("scale", "a"), "Scale must be a number.");
        assert_eq!(err("scale", "1 b 3"), "Y must be a number.");
        assert_eq!(err("scale", "NaN"), "Scale must be a number.");
        assert_eq!(err("scale", "inf"), "Scale must be a number.");
    }

    #[test]
    fn translation_table() {
        assert_eq!(
            parse("translation", "0 0 0"),
            Ok(AttributeValue::Vector3f([0.0; 3]))
        );
        assert_eq!(
            parse("translation", "8 -7.99 0.5"),
            Ok(AttributeValue::Vector3f([8.0, -7.99, 0.5]))
        );
        assert_eq!(err("translation", "-8 0 0"), "X must be between -8 and 8.");
        assert_eq!(
            err("translation", "0 8.01 0"),
            "Y must be between -8 and 8."
        );
        assert!(err("translation", "1").contains("three separate values"));
        assert!(err("translation", "1 2").contains("three separate values"));
        assert_eq!(err("translation", "0 0 z"), "Z must be a number.");
    }

    #[test]
    fn brightness_table() {
        assert_eq!(
            parse("brightness", "0 15"),
            Ok(AttributeValue::Brightness { block: 0, sky: 15 })
        );
        assert_eq!(
            err("brightness", "16 0"),
            "Block Light must be between 0 and 15."
        );
        assert_eq!(
            err("brightness", "0 -1"),
            "Sky Light must be between 0 and 15."
        );
        assert_eq!(
            err("brightness", "1.5 0"),
            "Block Light must be an integer."
        );
        assert!(err("brightness", "5").contains("two separate values"));
        assert!(err("brightness", "1 2 3").contains("two separate values"));
    }

    #[test]
    fn float_attributes_table() {
        assert_eq!(parse("yaw", "-180"), Ok(AttributeValue::Float(-180.0)));
        assert_eq!(parse("yaw", "180"), Ok(AttributeValue::Float(180.0)));
        assert_eq!(err("yaw", "181"), "Yaw must be between -180 and 180.");
        assert_eq!(err("yaw", "x"), "Yaw must be a number.");
        assert_eq!(parse("pitch", "-90"), Ok(AttributeValue::Float(-90.0)));
        assert_eq!(err("pitch", "90.1"), "Pitch must be between -90 and 90.");
        assert_eq!(
            parse("shadow-radius", "32"),
            Ok(AttributeValue::Float(32.0))
        );
        assert_eq!(
            err("shadow-radius", "-0.1"),
            "Shadow radius must be between 0 and 32."
        );
        assert_eq!(
            parse("shadow-strength", "7.5"),
            Ok(AttributeValue::Float(7.5))
        );
        assert_eq!(
            err("shadow-strength", "33"),
            "Shadow strength must be between 0 and 32."
        );
        assert_eq!(err("yaw", "1 2"), "Expected a single value.");
    }

    #[test]
    fn integer_attributes_table() {
        assert_eq!(parse("line-width", "1"), Ok(AttributeValue::Integer(1)));
        assert_eq!(
            parse("line-width", "100000"),
            Ok(AttributeValue::Integer(100_000))
        );
        assert_eq!(err("line-width", "0"), "Line width must be higher than 0.");
        assert_eq!(err("line-width", "-5"), "Line width must be higher than 0.");
        assert_eq!(
            err("line-width", "1.5"),
            "Line width must be a positive integer."
        );
        assert_eq!(
            err("line-width", "99999999999"),
            "Line width must be a positive integer."
        );
        assert_eq!(parse("text-opacity", "0"), Ok(AttributeValue::Integer(0)));
        assert_eq!(
            parse("text-opacity", "255"),
            Ok(AttributeValue::Integer(255))
        );
        assert_eq!(
            err("text-opacity", "256"),
            "Opacity must be between 0 and 255."
        );
        assert_eq!(
            err("text-opacity", "-1"),
            "Opacity must be between 0 and 255."
        );
        assert_eq!(
            err("text-opacity", "abc"),
            "Opacity must be an integer between 0 and 255."
        );
    }

    #[test]
    fn boolean_and_enum_attributes() {
        for a in ["see-through", "text-shadow", "enchanted"] {
            assert_eq!(parse(a, "true"), Ok(AttributeValue::Boolean(true)));
            assert_eq!(parse(a, "FALSE"), Ok(AttributeValue::Boolean(false)));
            assert_eq!(err(a, "yes"), "Valid options are: true, false");
        }
        assert_eq!(
            parse("billboard", "fixed"),
            Ok(AttributeValue::Billboard(Billboard::Fixed))
        );
        assert_eq!(
            err("billboard", "x"),
            "Valid options are: CENTER, VERTICAL, HORIZONTAL, FIXED"
        );
        assert_eq!(
            parse("alignment", "Left"),
            Ok(AttributeValue::TextAlignment(Alignment::Left))
        );
        assert_eq!(
            err("alignment", "top"),
            "Valid options are: LEFT, CENTER, RIGHT"
        );
        assert_eq!(
            parse("display-type", "third_person_left_hand"),
            Ok(AttributeValue::ItemDisplayType(
                ItemDisplayType::ThirdPersonLeftHand
            ))
        );
        assert!(err("display-type", "head gui").contains("single value"));
        assert!(err("display-type", "hat").starts_with("Valid options are: NONE, "));
    }

    #[test]
    fn skull_texture_is_one_word() {
        assert_eq!(
            parse("skull-texture", "{player}"),
            Ok(AttributeValue::Text("{player}".into()))
        );
        assert_eq!(
            parse("skull-texture", "Notch"),
            Ok(AttributeValue::Text("Notch".into()))
        );
        assert_eq!(err("skull-texture", "a b"), "Expected a single value.");
        assert_eq!(err("skull-texture", ""), "No value specified.");
        assert_eq!(
            parse_value(attribute("skull-texture").unwrap(), &[""]),
            Err("The skull texture must not be empty.".to_owned())
        );
    }

    #[test]
    fn colour_attributes_take_colours_and_chroma() {
        assert_eq!(
            parse("background-color", "RGBA 1 2 3 4"),
            Ok(AttributeValue::Rgba(Rgba::new(1, 2, 3, 4)))
        );
        assert_eq!(
            parse("glow-color", "red"),
            Ok(AttributeValue::Rgba(Rgba::new(255, 85, 85, 255)))
        );
        assert_eq!(
            parse("leather-color", "HEX 00ff00"),
            Ok(AttributeValue::Rgba(Rgba::new(0, 255, 0, 255)))
        );
        assert_eq!(
            parse("background-color", "CHROMA"),
            Ok(AttributeValue::Chroma(Chroma::default()))
        );
        assert_eq!(
            parse("glow-color", "chroma 10 200"),
            Ok(AttributeValue::Chroma(Chroma {
                period: 10,
                alpha: Some(200),
                saturation: None,
                value: None
            }))
        );
        assert_eq!(
            err("glow-color", "CHROMA 0"),
            "Period must be between 1 and 200."
        );
        assert_eq!(
            err("glow-color", "HSV 1"),
            "HSV expects: HSV <h:0-360> <s:0-100> <v:0-100>"
        );
        assert_eq!(err("glow-color", ""), "No value specified.");
    }

    #[test]
    fn every_attribute_has_a_parser_and_hints_do_not_panic() {
        for def in ATTRIBUTES {
            assert!(parse_value(def, &[]).is_err());
            for n in 1..7 {
                let words: Vec<&str> = vec!["x"; n];
                let _ = hints(def, &words, &[]);
                let _ = parse_value(def, &words);
            }
        }
    }

    #[test]
    fn accepts_checks_types() {
        let bg = attribute("background-color").unwrap();
        let sc = attribute("scale").unwrap();
        assert!(accepts(bg, &AttributeValue::Rgba(Rgba::TRANSPARENT)));
        assert!(accepts(bg, &AttributeValue::Chroma(Chroma::default())));
        assert!(!accepts(sc, &AttributeValue::Float(1.0)));
        assert!(accepts(sc, &AttributeValue::Vector3f([1.0; 3])));
        assert!(!accepts(
            attribute("enchanted").unwrap(),
            &AttributeValue::Chroma(Chroma::default())
        ));
    }

    #[test]
    fn hint_lists() {
        let d = |n| attribute(n).unwrap();
        assert_eq!(hints(d("billboard"), &["c"], &[]).len(), 4);
        assert!(hints(d("billboard"), &["c", "x"], &[]).is_empty());
        assert_eq!(hints(d("brightness"), &[""], &[]).len(), 16);
        assert_eq!(hints(d("brightness"), &["1", ""], &[]).len(), 16);
        assert!(hints(d("brightness"), &["1", "2", ""], &[]).is_empty());
        assert!(hints(d("background-color"), &[""], &[]).contains(&"CHROMA".to_owned()));
        assert!(!hints(d("see-through"), &["t"], &[]).is_empty());
        let first = hints(d("glow-color"), &["x"], &[]);
        assert!(first.contains(&"RGB".to_owned()) && first.contains(&"TRANSPARENT".to_owned()));
        assert_eq!(hints(d("glow-color"), &["RGB", ""], &[]), owned(BYTE_HINTS));
        assert_eq!(
            hints(d("glow-color"), &["RGB", "1", "2", ""], &[]),
            owned(BYTE_HINTS)
        );
        assert!(hints(d("glow-color"), &["RGB", "1", "2", "3", ""], &[]).is_empty());
        assert_eq!(hints(d("glow-color"), &["HSV", ""], &[]), owned(HUE_HINTS));
        assert_eq!(
            hints(d("glow-color"), &["HSV", "1", ""], &[]),
            owned(PERCENT_HINTS)
        );
        assert!(hints(d("glow-color"), &["HSV", "1", "2", "3", ""], &[]).is_empty());
        assert_eq!(
            hints(d("glow-color"), &["HSVA", "1", "2", "3", ""], &[]),
            owned(BYTE_HINTS)
        );
        assert_eq!(hints(d("glow-color"), &["NAMED", ""], &[]).len(), 18);
        assert_eq!(hints(d("glow-color"), &["HEX", ""], &[]), owned(HEX_HINTS));
        assert_eq!(
            hints(d("glow-color"), &["CHROMA", ""], &[]),
            owned(&["10", "20", "30"])
        );
        let skull = hints(d("skull-texture"), &[""], &["Steve".to_owned()]);
        assert!(skull.contains(&"Steve".to_owned()) && skull.contains(&"{player}".to_owned()));
    }
}
