//! Attribute value types: enums, colours (RGBA, HSV, chroma), brightness, and their text forms.
//!
//! Everything here is pure data with parsers for the command syntax (`/dh displays attribute
//! <name> <attribute> <value...>`) and a text form that the same parsers read back.

/// Defines a fieldless enum whose variants have fixed upper case names.
macro_rules! string_enum {
    ($(#[$meta:meta])* $name:ident { $($var:ident => $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $(
                #[doc = $text]
                $var
            ),+
        }

        impl $name {
            /// Every variant in declaration order.
            pub const ALL: &'static [$name] = &[$($name::$var),+];
            /// The names of [`Self::ALL`].
            pub const NAMES: &'static [&'static str] = &[$($text),+];

            /// The upper case name.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self { $($name::$var => $text),+ }
            }

            /// Parses a name, ignoring case and surrounding spaces.
            #[must_use]
            pub fn parse(s: &str) -> Option<$name> {
                let t = s.trim();
                $(if t.eq_ignore_ascii_case($text) { return Some($name::$var); })+
                None
            }
        }
    };
}

string_enum! {
    /// How a display faces the viewer.
    Billboard {
        Center => "CENTER",
        Vertical => "VERTICAL",
        Horizontal => "HORIZONTAL",
        Fixed => "FIXED",
    }
}

impl Billboard {
    /// The entity metadata byte (0 fixed, 1 vertical, 2 horizontal, 3 center).
    #[must_use]
    pub const fn meta_id(self) -> u8 {
        match self {
            Billboard::Fixed => 0,
            Billboard::Vertical => 1,
            Billboard::Horizontal => 2,
            Billboard::Center => 3,
        }
    }
}

string_enum! {
    /// Text alignment of a text display.
    Alignment {
        Left => "LEFT",
        Center => "CENTER",
        Right => "RIGHT",
    }
}

string_enum! {
    /// How an item display renders its item (the item display context).
    ItemDisplayType {
        None => "NONE",
        ThirdPersonLeftHand => "THIRD_PERSON_LEFT_HAND",
        ThirdPersonRightHand => "THIRD_PERSON_RIGHT_HAND",
        FirstPersonLeftHand => "FIRST_PERSON_LEFT_HAND",
        FirstPersonRightHand => "FIRST_PERSON_RIGHT_HAND",
        Head => "HEAD",
        Gui => "GUI",
        Ground => "GROUND",
        Fixed => "FIXED",
    }
}

impl ItemDisplayType {
    /// The entity metadata byte (the declaration order is the protocol order).
    #[must_use]
    pub const fn meta_id(self) -> u8 {
        match self {
            ItemDisplayType::None => 0,
            ItemDisplayType::ThirdPersonLeftHand => 1,
            ItemDisplayType::ThirdPersonRightHand => 2,
            ItemDisplayType::FirstPersonLeftHand => 3,
            ItemDisplayType::FirstPersonRightHand => 4,
            ItemDisplayType::Head => 5,
            ItemDisplayType::Gui => 6,
            ItemDisplayType::Ground => 7,
            ItemDisplayType::Fixed => 8,
        }
    }
}

/// A colour with alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgba {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Alpha.
    pub a: u8,
}

impl Rgba {
    /// Builds a colour.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Rgba {
        Rgba { r, g, b, a }
    }

    /// Fully transparent black.
    pub const TRANSPARENT: Rgba = Rgba::new(0, 0, 0, 0);
    /// The default text background (black, alpha 64).
    pub const DEFAULT_BACKGROUND: Rgba = Rgba::new(0, 0, 0, 64);

    /// The colour as `0xAARRGGBB` in a signed int, the form entity metadata uses.
    #[must_use]
    pub const fn argb(self) -> i32 {
        ((self.a as u32) << 24 | (self.r as u32) << 16 | (self.g as u32) << 8 | self.b as u32)
            as i32
    }

    /// The colour as `0x00RRGGBB`.
    #[must_use]
    pub const fn rgb(self) -> i32 {
        ((self.r as u32) << 16 | (self.g as u32) << 8 | self.b as u32) as i32
    }

    /// From hue (degrees, 0..=360), saturation and value (percent, 0..=100) and alpha.
    #[must_use]
    pub fn from_hsva(h: f32, s: f32, v: f32, a: u8) -> Rgba {
        let h = if h.is_finite() {
            h.rem_euclid(360.0)
        } else {
            0.0
        };
        let s = (s / 100.0).clamp(0.0, 1.0);
        let v = (v / 100.0).clamp(0.0, 1.0);
        let c = v * s;
        let sector = h / 60.0;
        let x = c * (1.0 - (sector % 2.0 - 1.0).abs());
        let (r, g, b) = match sector as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = v - c;
        let byte = |f: f32| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        Rgba::new(byte(r), byte(g), byte(b), a)
    }
}

/// The animated hue cycle. The fields that are `None` fall back to the defaults when evaluated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Chroma {
    /// Milliseconds per degree of hue, 1..=200.
    pub period: u32,
    /// Alpha 0..=255 (default 255).
    pub alpha: Option<u8>,
    /// Saturation 0..=100 (default 100).
    pub saturation: Option<u8>,
    /// Value 0..=100 (default 100).
    pub value: Option<u8>,
}

impl Chroma {
    /// The default period.
    pub const DEFAULT_PERIOD: u32 = 20;

    /// The colour `now_ms` milliseconds after the epoch: the hue advances one degree per
    /// `period` milliseconds.
    #[must_use]
    pub fn color_at(&self, now_ms: u64) -> Rgba {
        let period = u64::from(self.period.max(1));
        let hue = (now_ms / period) % 360;
        Rgba::from_hsva(
            hue as f32,
            f32::from(self.saturation.unwrap_or(100)),
            f32::from(self.value.unwrap_or(100)),
            self.alpha.unwrap_or(255),
        )
    }
}

impl Default for Chroma {
    fn default() -> Self {
        Chroma {
            period: Chroma::DEFAULT_PERIOD,
            alpha: None,
            saturation: None,
            value: None,
        }
    }
}

/// The named colours of the command syntax (`TRANSPARENT` and `DEFAULT` included).
pub const NAMED_COLORS: &[(&str, Rgba)] = &[
    ("TRANSPARENT", Rgba::TRANSPARENT),
    ("DEFAULT", Rgba::DEFAULT_BACKGROUND),
    ("BLACK", Rgba::new(0, 0, 0, 255)),
    ("DARK_BLUE", Rgba::new(0, 0, 170, 255)),
    ("DARK_GREEN", Rgba::new(0, 170, 0, 255)),
    ("DARK_AQUA", Rgba::new(0, 170, 170, 255)),
    ("DARK_RED", Rgba::new(170, 0, 0, 255)),
    ("DARK_PURPLE", Rgba::new(170, 0, 170, 255)),
    ("GOLD", Rgba::new(255, 170, 0, 255)),
    ("GRAY", Rgba::new(170, 170, 170, 255)),
    ("DARK_GRAY", Rgba::new(85, 85, 85, 255)),
    ("BLUE", Rgba::new(85, 85, 255, 255)),
    ("GREEN", Rgba::new(85, 255, 85, 255)),
    ("AQUA", Rgba::new(85, 255, 255, 255)),
    ("RED", Rgba::new(255, 85, 85, 255)),
    ("LIGHT_PURPLE", Rgba::new(255, 85, 255, 255)),
    ("YELLOW", Rgba::new(255, 255, 85, 255)),
    ("WHITE", Rgba::new(255, 255, 255, 255)),
];

/// The colour format keywords with their argument counts.
const COLOR_FORMATS: &[(&str, usize)] = &[
    ("RGB", 3),
    ("RGBA", 4),
    ("HEX", 1),
    ("HEXA", 1),
    ("NAMED", 1),
    ("HSV", 3),
    ("HSVA", 4),
];

fn named_color(name: &str) -> Option<Rgba> {
    NAMED_COLORS
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, c)| *c)
}

/// Parses an integer in `min..=max`; the error names `what`.
///
/// # Errors
/// A message for the user.
pub fn parse_int(text: &str, what: &str, min: i64, max: i64) -> Result<i64, String> {
    match text.trim().parse::<i64>() {
        Ok(v) if v >= min && v <= max => Ok(v),
        Ok(_) => Err(format!("{what} must be between {min} and {max}.")),
        Err(_) => Err(format!("{what} must be a number.")),
    }
}

/// Parses a finite float in `min..=max`.
///
/// # Errors
/// A message for the user.
pub fn parse_float(text: &str, what: &str, min: f32, max: f32) -> Result<f32, String> {
    match text.trim().parse::<f32>() {
        Ok(v) if v.is_finite() && v >= min && v <= max => Ok(v),
        Ok(v) if v.is_finite() => Err(format!("{what} must be between {min} and {max}.")),
        _ => Err(format!("{what} must be a number.")),
    }
}

fn parse_hex(text: &str, alpha: bool) -> Result<Rgba, String> {
    let kind = if alpha { "HEXA" } else { "HEX" };
    let shape = if alpha { "RRGGBBAA" } else { "RRGGBB" };
    let digits = text.strip_prefix('#').unwrap_or(text);
    let expected = if alpha { 8 } else { 6 };
    if digits.len() != expected {
        return Err(format!("Expected {expected} hex characters."));
    }
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!(
            "Invalid hex value: {text}. {kind} expects: {shape}"
        ));
    }
    let n = u32::from_str_radix(digits, 16)
        .map_err(|_| format!("Invalid hex value: {text}. {kind} expects: {shape}"))?;
    Ok(if alpha {
        Rgba::new((n >> 24) as u8, (n >> 16) as u8, (n >> 8) as u8, n as u8)
    } else {
        Rgba::new((n >> 16) as u8, (n >> 8) as u8, n as u8, 255)
    })
}

/// Parses the colour command syntax: `RGB r g b`, `RGBA r g b a`, `HEX rrggbb`, `HEXA rrggbbaa`,
/// `HSV h s v`, `HSVA h s v a`, `NAMED name`, or a bare name or 6/8 digit hex value.
///
/// # Errors
/// A message for the user.
pub fn parse_color(args: &[&str]) -> Result<Rgba, String> {
    let Some(first) = args.first() else {
        return Err("No color specified.".to_owned());
    };
    let upper = first.to_ascii_uppercase();
    let Some(&(format, count)) = COLOR_FORMATS.iter().find(|(n, _)| *n == upper) else {
        return parse_fallback(first);
    };
    match format {
        "RGB" | "RGBA" => {
            let alpha = format == "RGBA";
            if args.len() != count + 1 {
                return Err(format!(
                    "{format} expects: {}",
                    if alpha { "R G B A" } else { "R G B" }
                ));
            }
            let c = |i: usize, n: &str| parse_int(args[i], n, 0, 255).map(|v| v as u8);
            let a = if alpha { c(4, "Alpha")? } else { 255 };
            Ok(Rgba::new(c(1, "Red")?, c(2, "Green")?, c(3, "Blue")?, a))
        }
        "HEX" | "HEXA" => {
            if args.len() != 2 {
                return Err(format!(
                    "{format} expects: {}",
                    if format == "HEXA" {
                        "RRGGBBAA"
                    } else {
                        "RRGGBB"
                    }
                ));
            }
            parse_hex(args[1], format == "HEXA")
        }
        "NAMED" => {
            if args.len() != 2 {
                return Err("NAMED expects a color name.".to_owned());
            }
            named_color(args[1]).ok_or_else(|| format!("Unknown named color: {}", args[1]))
        }
        _ => {
            let alpha = format == "HSVA";
            if args.len() != count + 1 {
                return Err(if alpha {
                    "HSVA expects: HSVA <h:0-360> <s:0-100> <v:0-100> <a:0-255>".to_owned()
                } else {
                    "HSV expects: HSV <h:0-360> <s:0-100> <v:0-100>".to_owned()
                });
            }
            let h = parse_float(args[1], "Hue", 0.0, 360.0)?;
            let s = parse_float(args[2], "Saturation", 0.0, 100.0)?;
            let v = parse_float(args[3], "Value", 0.0, 100.0)?;
            let a = if alpha {
                parse_int(args[4], "Alpha", 0, 255)? as u8
            } else {
                255
            };
            Ok(Rgba::from_hsva(h, s, v, a))
        }
    }
}

fn parse_fallback(input: &str) -> Result<Rgba, String> {
    if let Some(c) = named_color(input) {
        return Ok(c);
    }
    let digits = input.strip_prefix('#').unwrap_or(input);
    match digits.len() {
        6 => parse_hex(input, false),
        8 => parse_hex(input, true),
        _ => Err(format!(
            "Invalid color format: {input}. Try RGB, HEX, HSV, or NAMED."
        )),
    }
}

/// Parses the arguments after `CHROMA`: `[period 1..200] [alpha 0..255] [saturation 0..100]
/// [value 0..100]`.
///
/// # Errors
/// A message for the user.
pub fn parse_chroma(args: &[&str]) -> Result<Chroma, String> {
    if args.len() > 4 {
        return Err("CHROMA expects: CHROMA [period] [alpha] [saturation] [value]".to_owned());
    }
    let mut c = Chroma::default();
    if let Some(p) = args.first() {
        c.period = parse_int(p, "Period", 1, 200)? as u32;
    }
    if let Some(a) = args.get(1) {
        c.alpha = Some(parse_int(a, "Alpha", 0, 255)? as u8);
    }
    if let Some(s) = args.get(2) {
        c.saturation = Some(parse_int(s, "Saturation", 0, 100)? as u8);
    }
    if let Some(v) = args.get(3) {
        c.value = Some(parse_int(v, "Value", 0, 100)? as u8);
    }
    Ok(c)
}

/// Formats a float without a trailing `.0` (`1`, `0.5`).
#[must_use]
pub fn fmt_f32(v: f32) -> String {
    format!("{v}")
}

/// The float as a YAML-friendly f64 without the f32 noise (`0.1f32` gives `0.1`, not
/// `0.10000000149011612`).
#[must_use]
pub fn f32_to_f64(v: f32) -> f64 {
    format!("{v}")
        .parse::<f64>()
        .unwrap_or_else(|_| f64::from(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(s: &str) -> Result<Rgba, String> {
        let words: Vec<&str> = s.split_whitespace().collect();
        parse_color(&words)
    }

    #[test]
    fn enums_parse_ignoring_case_and_round_trip() {
        for b in Billboard::ALL {
            assert_eq!(Billboard::parse(&b.name().to_lowercase()), Some(*b));
        }
        assert_eq!(Billboard::parse(" center "), Some(Billboard::Center));
        assert_eq!(Billboard::parse("diagonal"), None);
        assert_eq!(Billboard::parse(""), None);
        assert_eq!(Billboard::NAMES.len(), 4);
        assert_eq!(Alignment::parse("Right"), Some(Alignment::Right));
        assert_eq!(ItemDisplayType::NAMES.len(), 9);
        assert_eq!(
            ItemDisplayType::parse("gui").map(ItemDisplayType::meta_id),
            Some(6)
        );
    }

    #[test]
    fn billboard_and_item_context_ids() {
        let ids: Vec<u8> = Billboard::ALL.iter().map(|b| b.meta_id()).collect();
        assert_eq!(ids, vec![3, 1, 2, 0]);
        let ctx: Vec<u8> = ItemDisplayType::ALL.iter().map(|b| b.meta_id()).collect();
        assert_eq!(ctx, (0..=8).collect::<Vec<u8>>());
    }

    #[test]
    fn argb_packs_alpha_first() {
        assert_eq!(Rgba::new(1, 2, 3, 4).argb(), 0x0401_0203);
        assert_eq!(Rgba::new(255, 255, 255, 255).argb(), -1);
        assert_eq!(Rgba::new(0, 0, 0, 64).argb(), 0x4000_0000);
        assert_eq!(Rgba::new(255, 128, 255, 255).rgb(), 0x00ff_80ff);
    }

    #[test]
    fn color_formats_table() {
        let cases: &[(&str, Rgba)] = &[
            ("RGB 1 2 3", Rgba::new(1, 2, 3, 255)),
            ("rgb 255 255 255", Rgba::new(255, 255, 255, 255)),
            ("RGBA 1 2 3 4", Rgba::new(1, 2, 3, 4)),
            ("HEX ff8000", Rgba::new(255, 128, 0, 255)),
            ("HEX #FF8000", Rgba::new(255, 128, 0, 255)),
            ("HEXA ff800080", Rgba::new(255, 128, 0, 128)),
            ("NAMED red", Rgba::new(255, 85, 85, 255)),
            ("TRANSPARENT", Rgba::TRANSPARENT),
            ("default", Rgba::DEFAULT_BACKGROUND),
            ("gold", Rgba::new(255, 170, 0, 255)),
            ("00ff00", Rgba::new(0, 255, 0, 255)),
            ("00ff0010", Rgba::new(0, 255, 0, 16)),
            ("HSV 0 100 100", Rgba::new(255, 0, 0, 255)),
            ("HSV 120 100 100", Rgba::new(0, 255, 0, 255)),
            ("HSV 240 100 100", Rgba::new(0, 0, 255, 255)),
            ("HSV 60 100 100", Rgba::new(255, 255, 0, 255)),
            ("HSV 0 0 100", Rgba::new(255, 255, 255, 255)),
            ("HSV 0 0 0", Rgba::new(0, 0, 0, 255)),
            ("HSV 360 100 100", Rgba::new(255, 0, 0, 255)),
            ("HSVA 180 100 100 7", Rgba::new(0, 255, 255, 7)),
        ];
        for (text, want) in cases {
            assert_eq!(color(text).as_ref(), Ok(want), "{text}");
        }
    }

    #[test]
    fn color_errors_table() {
        let cases: &[(&str, &str)] = &[
            ("", "No color specified."),
            ("RGB 1 2", "RGB expects: R G B"),
            ("RGB 1 2 3 4", "RGB expects: R G B"),
            ("RGBA 1 2 3", "RGBA expects: R G B A"),
            ("RGB 256 0 0", "Red must be between 0 and 255."),
            ("RGB 0 -1 0", "Green must be between 0 and 255."),
            ("RGB 0 0 x", "Blue must be a number."),
            ("RGBA 0 0 0 300", "Alpha must be between 0 and 255."),
            ("HEX", "HEX expects: RRGGBB"),
            ("HEX ff", "Expected 6 hex characters."),
            (
                "HEX gggggg",
                "Invalid hex value: gggggg. HEX expects: RRGGBB",
            ),
            ("HEXA ffffff", "Expected 8 hex characters."),
            ("NAMED", "NAMED expects a color name."),
            ("NAMED nope", "Unknown named color: nope"),
            ("HSV 1 2", "HSV expects: HSV <h:0-360> <s:0-100> <v:0-100>"),
            ("HSV 361 0 0", "Hue must be between 0 and 360."),
            ("HSV 0 101 0", "Saturation must be between 0 and 100."),
            ("HSV 0 0 NaN", "Value must be a number."),
            ("HSVA 0 0 0 256", "Alpha must be between 0 and 255."),
            (
                "bananas",
                "Invalid color format: bananas. Try RGB, HEX, HSV, or NAMED.",
            ),
            (
                "12345",
                "Invalid color format: 12345. Try RGB, HEX, HSV, or NAMED.",
            ),
        ];
        for (text, want) in cases {
            assert_eq!(
                color(text).as_ref().err().map(String::as_str),
                Some(*want),
                "{text}"
            );
        }
    }

    #[test]
    fn named_colors_are_unique_and_complete() {
        assert_eq!(NAMED_COLORS.len(), 18);
        let mut names: Vec<_> = NAMED_COLORS.iter().map(|c| c.0).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 18);
    }

    #[test]
    fn chroma_parse_and_defaults() {
        assert_eq!(parse_chroma(&[]), Ok(Chroma::default()));
        assert_eq!(parse_chroma(&["10"]).map(|c| c.period), Ok(10));
        let c = parse_chroma(&["30", "128", "50", "75"]).unwrap();
        assert_eq!(
            (c.period, c.alpha, c.saturation, c.value),
            (30, Some(128), Some(50), Some(75))
        );
        assert!(parse_chroma(&["0"]).is_err());
        assert!(parse_chroma(&["201"]).is_err());
        assert!(parse_chroma(&["20", "256"]).is_err());
        assert!(parse_chroma(&["20", "1", "101"]).is_err());
        assert!(parse_chroma(&["20", "1", "1", "101"]).is_err());
        assert!(parse_chroma(&["1", "2", "3", "4", "5"]).is_err());
        assert!(parse_chroma(&["x"]).is_err());
    }

    #[test]
    fn chroma_steps_through_the_hue_circle() {
        let c = Chroma::default(); // 20 ms per degree
        assert_eq!(c.color_at(0), Rgba::new(255, 0, 0, 255));
        assert_eq!(c.color_at(19), Rgba::new(255, 0, 0, 255));
        assert_eq!(c.color_at(20 * 120), Rgba::new(0, 255, 0, 255));
        assert_eq!(c.color_at(20 * 240), Rgba::new(0, 0, 255, 255));
        assert_eq!(c.color_at(20 * 360), c.color_at(0));
        assert_eq!(c.color_at(20 * 360 * 1000 + 40), c.color_at(40));
        let fast = Chroma {
            period: 1,
            alpha: Some(10),
            saturation: Some(0),
            value: Some(50),
        };
        let grey = fast.color_at(77);
        assert_eq!((grey.r, grey.g, grey.b, grey.a), (128, 128, 128, 10));
        assert_eq!(c.color_at(u64::MAX).a, 255);
    }

    #[test]
    fn hsv_never_panics_on_odd_input() {
        for h in [f32::NAN, f32::INFINITY, -720.0, 1e30, 359.99] {
            let _ = Rgba::from_hsva(h, 150.0, -3.0, 9);
        }
    }

    #[test]
    fn number_helpers() {
        assert_eq!(parse_int("5", "N", 1, 5), Ok(5));
        assert_eq!(
            parse_int("6", "N", 1, 5),
            Err("N must be between 1 and 5.".to_owned())
        );
        assert_eq!(
            parse_int("a", "N", 1, 5),
            Err("N must be a number.".to_owned())
        );
        assert_eq!(
            parse_int("", "N", 1, 5),
            Err("N must be a number.".to_owned())
        );
        assert!(parse_float("inf", "F", 0.0, 1e38).is_err());
        assert!(parse_float("NaN", "F", 0.0, 1.0).is_err());
        assert_eq!(parse_float("0.5", "F", 0.0, 1.0), Ok(0.5));
        assert_eq!(fmt_f32(1.0), "1");
        assert_eq!(fmt_f32(0.25), "0.25");
        assert!((f32_to_f64(0.1) - 0.1).abs() < 1e-15);
    }
}
