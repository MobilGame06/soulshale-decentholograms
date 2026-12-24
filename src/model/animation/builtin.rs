//! The five built-in text animations: exact frame math of the original.
//!
//! Every animation is a pure function of `(body, args, step)`. The step comes from
//! [`step_at`](super::step_at) with the animation's [`Timing`] and the `max_step` returned by
//! [`Builtin::max_step`]. Lengths are counted in Unicode scalar values.

use super::Timing;
use super::strip::{extract_special_formatting, strip_legacy_color_codes};

/// Colours of `colors` when no argument is given.
pub const DEFAULT_COLORS: [&str; 6] = ["&c", "&6", "&e", "&a", "&b", "&d"];

/// Default primary colour of `wave` and `burn` when the tag has no argument (the original
/// fails on a missing argument; this is the documented fallback).
pub const DEFAULT_PRIMARY: &str = "&7";
/// Default secondary colour: `wave` uses it when a single argument is given (as the original),
/// `burn` also when none is given.
pub const DEFAULT_SECONDARY: &str = "&f";

/// A built-in animation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Builtin {
    /// Cycles the prefix colour.
    Colors,
    /// A window of the secondary colour sweeps over the text.
    Wave,
    /// The text changes colour from left to right.
    Burn,
    /// Reveals one character per step.
    Typewriter,
    /// Scrolls a window over the text.
    Scroll,
}

/// The body with colour codes removed, plus the special format codes found in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plain {
    chars: Vec<char>,
    special: String,
}

impl Plain {
    /// Strips `body`.
    #[must_use]
    pub fn new(body: &str) -> Self {
        Self {
            chars: strip_legacy_color_codes(body).chars().collect(),
            special: extract_special_formatting(body),
        }
    }

    /// Number of characters left after stripping.
    #[must_use]
    pub fn len(&self) -> usize {
        self.chars.len()
    }

    /// Whether nothing is left after stripping.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    /// `chars[a..b]` with both ends clamped to the text.
    fn slice(&self, a: usize, b: usize) -> String {
        let end = b.min(self.chars.len());
        let start = a.min(end);
        self.chars[start..end].iter().collect()
    }
}

impl Builtin {
    /// Looks up a built-in by name or alias (`colours`), ignoring case.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match super::canonical_name(name)? {
            "colors" => Some(Self::Colors),
            "wave" => Some(Self::Wave),
            "burn" => Some(Self::Burn),
            "typewriter" => Some(Self::Typewriter),
            "scroll" => Some(Self::Scroll),
            _ => None,
        }
    }

    /// The canonical name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Colors => "colors",
            Self::Wave => "wave",
            Self::Burn => "burn",
            Self::Typewriter => "typewriter",
            Self::Scroll => "scroll",
        }
    }

    /// Default timing: speed in ticks per step and the pause at the end.
    #[must_use]
    pub fn timing(self) -> Timing {
        let (speed, pause) = match self {
            Self::Colors => (4, 0),
            Self::Wave | Self::Burn => (2, 40),
            Self::Typewriter => (3, 20),
            Self::Scroll => (3, 0),
        };
        Timing { speed, pause }
    }

    /// The `maxSteps` value of the original for this body and these arguments.
    #[must_use]
    pub fn max_step(self, plain: &Plain, args: &[String]) -> usize {
        match self {
            Self::Colors => colors(args).len(),
            Self::Wave => plain.len() + plain.len() / 4,
            Self::Burn | Self::Typewriter | Self::Scroll => plain.len(),
        }
    }

    /// The frame for `step` (the clamped result of `step_at`). `raw_body` is the body as written
    /// (only `colors` uses it unstripped); `plain` is [`Plain::new`] of the same body.
    #[must_use]
    pub fn render(self, raw_body: &str, plain: &Plain, args: &[String], step: usize) -> String {
        match self {
            Self::Colors => {
                let list = colors(args);
                let i = step.min(list.len().saturating_sub(1));
                format!("{}{raw_body}", list.get(i).map_or("", String::as_str))
            }
            Self::Wave => wave(plain, args, step),
            Self::Burn => burn(plain, args, step),
            Self::Typewriter => format!("{}{}", plain.special, plain.slice(0, step)),
            Self::Scroll => scroll(plain, step),
        }
    }
}

fn colors(args: &[String]) -> Vec<String> {
    if args.is_empty() {
        DEFAULT_COLORS.iter().map(|c| (*c).to_owned()).collect()
    } else {
        args.to_vec()
    }
}

fn wave(plain: &Plain, args: &[String], step: usize) -> String {
    let len = plain.len();
    let size = len / 4;
    let index1 = step.saturating_sub(size);
    let index2 = step;
    let primary = args.first().map_or(DEFAULT_PRIMARY, String::as_str);
    let secondary = args.get(1).map_or(DEFAULT_SECONDARY, String::as_str);
    let start = if index1 == 0 {
        String::new()
    } else {
        plain.slice(0, index1)
    };
    let (mid, end) = if len > index2 {
        (plain.slice(index1, index2), plain.slice(index2, len))
    } else {
        (plain.slice(index1, len), String::new())
    };
    let sp = &plain.special;
    format!("{primary}{sp}{start}{secondary}{sp}{mid}{primary}{sp}{end}")
}

fn burn(plain: &Plain, args: &[String], step: usize) -> String {
    let after = args.first().map_or(DEFAULT_PRIMARY, String::as_str);
    let before = args.get(1).map_or(DEFAULT_SECONDARY, String::as_str);
    let sp = &plain.special;
    let start = plain.slice(0, step);
    let end = plain.slice(step, plain.len());
    format!("{before}{sp}{start}{after}{sp}{end}")
}

fn scroll(plain: &Plain, step: usize) -> String {
    let len = plain.len();
    let size = len / 3 * 2;
    let index2 = step + size;
    let sp = &plain.special;
    if index2 > len {
        format!(
            "{sp}{} {sp}{}",
            plain.slice(step, len),
            plain.slice(0, index2 - len)
        )
    } else {
        format!("{sp}{}", plain.slice(step, index2))
    }
}

#[cfg(test)]
mod tests {
    use super::super::step_at;
    use super::*;

    fn frame(kind: Builtin, body: &str, args: &[&str], tick: u64) -> String {
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        let plain = Plain::new(body);
        let step = step_at(tick, kind.timing(), kind.max_step(&plain, &args));
        kind.render(body, &plain, &args, step)
    }

    fn seq(
        kind: Builtin,
        body: &str,
        args: &[&str],
        ticks: impl Iterator<Item = u64>,
    ) -> Vec<String> {
        ticks.map(|t| frame(kind, body, args, t)).collect()
    }

    #[test]
    fn names_and_aliases() {
        assert_eq!(Builtin::from_name("colours"), Some(Builtin::Colors));
        assert_eq!(Builtin::from_name("WAVE"), Some(Builtin::Wave));
        assert_eq!(Builtin::from_name("nope"), None);
        for b in [
            Builtin::Colors,
            Builtin::Wave,
            Builtin::Burn,
            Builtin::Typewriter,
            Builtin::Scroll,
        ] {
            assert_eq!(Builtin::from_name(b.name()), Some(b));
            assert_eq!(super::super::builtin_timing(b.name()), Some(b.timing()));
        }
    }

    #[test]
    fn colors_default_cycle_every_four_ticks() {
        // speed 4, pause 0, period 6 steps = 24 ticks.
        let got = seq(Builtin::Colors, "Hi", &[], (0..28).step_by(4));
        let want = ["&cHi", "&6Hi", "&eHi", "&aHi", "&bHi", "&dHi", "&cHi"];
        assert_eq!(got, want);
        // No change inside a step.
        assert_eq!(frame(Builtin::Colors, "Hi", &[], 3), "&cHi");
        assert_eq!(frame(Builtin::Colors, "Hi", &[], 4), "&6Hi");
    }

    #[test]
    fn colors_custom_list_and_body_stays_raw() {
        let got = seq(Builtin::Colors, "&lX", &["&1", "&2"], (0..12).step_by(4));
        assert_eq!(got, ["&1&lX", "&2&lX", "&1&lX"]);
        // A single colour is constant.
        assert_eq!(frame(Builtin::Colors, "x", &["&9"], 400), "&9x");
        // The default list is not changed by a custom list (the original had that bug).
        assert_eq!(frame(Builtin::Colors, "x", &[], 0), "&cx");
    }

    #[test]
    fn colors_empty_body_is_just_the_code() {
        assert_eq!(frame(Builtin::Colors, "", &[], 4), "&6");
    }

    #[test]
    fn typewriter_reveals_then_pauses() {
        // speed 3, pause 20 -> 6 steps of pause; len 3 -> max 3, period 3 + 6 = 9 steps.
        let got = seq(Builtin::Typewriter, "abc", &[], (0..30).step_by(3));
        let want = ["", "a", "ab", "abc", "abc", "abc", "abc", "abc", "abc", ""];
        assert_eq!(got, want);
        assert_eq!(frame(Builtin::Typewriter, "abc", &[], 2), "");
    }

    #[test]
    fn typewriter_keeps_special_codes_and_drops_colours() {
        assert_eq!(frame(Builtin::Typewriter, "&c&lHey", &[], 6), "&lHe");
        assert_eq!(frame(Builtin::Typewriter, "&c&l&nHey", &[], 3), "&l&nH");
    }

    #[test]
    fn typewriter_empty_and_unicode() {
        assert_eq!(frame(Builtin::Typewriter, "", &[], 123), "");
        assert_eq!(
            frame(Builtin::Typewriter, "\u{4e16}\u{754c}x", &[], 6),
            "\u{4e16}\u{754c}"
        );
        assert_eq!(
            frame(Builtin::Typewriter, "\u{1f600}ab", &[], 3),
            "\u{1f600}"
        );
    }

    #[test]
    fn scroll_window_wraps_with_a_space() {
        // len 6 -> window 4, speed 3, pause 0, period 6.
        let got = seq(Builtin::Scroll, "abcdef", &[], (0..21).step_by(3));
        assert_eq!(got[0], "abcd");
        assert_eq!(got[1], "bcde");
        assert_eq!(got[2], "cdef");
        assert_eq!(got[3], "def a");
        assert_eq!(got[4], "ef ab");
        assert_eq!(got[5], "f abc");
        assert_eq!(got[6], "abcd");
    }

    #[test]
    fn scroll_special_codes_prefix_both_halves() {
        // "&labcdef": special "&l", plain abcdef.
        assert_eq!(frame(Builtin::Scroll, "&c&labcdef", &[], 9), "&ldef &la");
        assert_eq!(frame(Builtin::Scroll, "&lab", &[], 0), "&l");
    }

    #[test]
    fn scroll_short_texts_are_empty() {
        // len 1 and 2: window = len / 3 * 2 = 0.
        assert_eq!(frame(Builtin::Scroll, "a", &[], 0), "");
        assert_eq!(frame(Builtin::Scroll, "ab", &[], 3), "");
        assert_eq!(frame(Builtin::Scroll, "", &[], 99), "");
        // len 3 -> window 2.
        assert_eq!(frame(Builtin::Scroll, "abc", &[], 0), "ab");
        assert_eq!(frame(Builtin::Scroll, "abc", &[], 3), "bc");
        assert_eq!(frame(Builtin::Scroll, "abc", &[], 6), "c a");
    }

    #[test]
    fn burn_moves_the_cursor_and_swaps_colours() {
        // len 4 -> max 4, speed 2, pause 40 -> 20 steps, period 24.
        let a = ["&f", "&e&l"];
        assert_eq!(frame(Builtin::Burn, "Burn", &a, 0), "&e&l&fBurn");
        assert_eq!(frame(Builtin::Burn, "Burn", &a, 2), "&e&lB&furn");
        assert_eq!(frame(Builtin::Burn, "Burn", &a, 4), "&e&lBu&frn");
        assert_eq!(frame(Builtin::Burn, "Burn", &a, 8), "&e&lBurn&f");
        // Pause plateau, then the cycle restarts.
        assert_eq!(frame(Builtin::Burn, "Burn", &a, 20), "&e&lBurn&f");
        assert_eq!(frame(Builtin::Burn, "Burn", &a, 2 * 24), "&e&l&fBurn");
    }

    #[test]
    fn burn_special_codes_apply_to_both_halves() {
        assert_eq!(
            frame(Builtin::Burn, "&a&lAB", &["&1", "&2"], 2),
            "&2&lA&1&lB"
        );
    }

    #[test]
    fn burn_defaults_without_arguments() {
        assert_eq!(frame(Builtin::Burn, "ab", &[], 2), "&fa&7b");
    }

    #[test]
    fn wave_window_sweeps_left_to_right() {
        // len 8 -> size 2, max 10, speed 2, pause 40 -> period 30.
        let a = ["&7", "&b"];
        let f = |tick| frame(Builtin::Wave, "abcdefgh", &a, tick);
        assert_eq!(f(0), "&7&b&7abcdefgh");
        assert_eq!(f(2), "&7&ba&7bcdefgh");
        assert_eq!(f(4), "&7&bab&7cdefgh");
        assert_eq!(f(6), "&7a&bbc&7defgh");
        assert_eq!(f(12), "&7abcd&bef&7gh");
        // step 10 = len + size: index1 = 8, index2 = 10 > len.
        assert_eq!(f(20), "&7abcdefgh&b&7");
        // Plateau during the pause, then restart.
        assert_eq!(f(40), "&7abcdefgh&b&7");
        assert_eq!(f(60), "&7&b&7abcdefgh");
    }

    #[test]
    fn wave_single_argument_uses_white_secondary() {
        assert_eq!(frame(Builtin::Wave, "abcd", &["&1"], 2), "&1&fa&1bcd");
    }

    #[test]
    fn wave_short_texts() {
        // len 3 -> size 0: the window is empty, the cursor still walks.
        assert_eq!(frame(Builtin::Wave, "abc", &["&1", "&2"], 0), "&1&2&1abc");
        assert_eq!(frame(Builtin::Wave, "abc", &["&1", "&2"], 2), "&1a&2&1bc");
        assert_eq!(frame(Builtin::Wave, "", &["&1", "&2"], 77), "&1&2&1");
    }

    #[test]
    fn wave_keeps_special_codes() {
        assert_eq!(
            frame(Builtin::Wave, "&l&cabcd", &["&7", "&b"], 2),
            "&7&l&b&la&7&lbcd"
        );
    }

    #[test]
    fn frames_never_panic_for_odd_input() {
        let bodies = [
            "",
            "a",
            "&",
            "&&",
            "&c",
            "\u{a7}",
            "\u{1f600}\u{1f600}",
            "&l&l&l",
            "x&",
        ];
        let kinds = [
            Builtin::Colors,
            Builtin::Wave,
            Builtin::Burn,
            Builtin::Typewriter,
            Builtin::Scroll,
        ];
        for kind in kinds {
            for body in bodies {
                for tick in [0, 1, 2, 3, 7, 100, 12_345, u64::MAX] {
                    let _ = frame(kind, body, &[], tick);
                    let _ = frame(kind, body, &["", ""], tick);
                    let _ = frame(kind, body, &["&1"], tick);
                }
            }
        }
    }
}
