//! Argument tokens and number parsing shared by the command handlers.
//!
//! Tokens are the words of the line split at single spaces, as the original's host splits them:
//! an empty word between two spaces stays an (empty) argument, so a content that was typed with
//! two spaces keeps them when it is joined again. Empty words at the start and the end of the
//! line are dropped.

/// The words of one command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args<'a> {
    toks: Vec<&'a str>,
}

impl<'a> Args<'a> {
    /// Splits a line at single spaces and trims the empty words at both ends.
    #[must_use]
    pub fn parse(text: &'a str) -> Args<'a> {
        let mut toks: Vec<&str> = text.split(' ').collect();
        while toks.last().is_some_and(|t| t.is_empty()) {
            toks.pop();
        }
        let lead = toks.iter().take_while(|t| t.is_empty()).count();
        toks.drain(..lead);
        Args { toks }
    }

    /// Builds from words that are already split.
    #[must_use]
    pub fn from_words(words: &[&'a str]) -> Args<'a> {
        Args {
            toks: words.to_vec(),
        }
    }

    /// Number of words.
    #[must_use]
    pub fn len(&self) -> usize {
        self.toks.len()
    }

    /// Whether there are no words.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.toks.is_empty()
    }

    /// Word `i`.
    #[must_use]
    pub fn get(&self, i: usize) -> Option<&'a str> {
        self.toks.get(i).copied()
    }

    /// Word `i` or the empty string.
    #[must_use]
    pub fn at(&self, i: usize) -> &'a str {
        self.get(i).unwrap_or("")
    }

    /// The words from `i` on.
    #[must_use]
    pub fn from(&self, i: usize) -> &[&'a str] {
        self.toks.get(i..).unwrap_or(&[])
    }

    /// The words from `i` on joined with single spaces (empty when there are none).
    #[must_use]
    pub fn join_from(&self, i: usize) -> String {
        self.from(i).join(" ")
    }
}

/// Parses an integer the way Java's `Integer.parseInt` does (optional sign, digits only).
#[must_use]
pub fn parse_int(text: &str) -> Option<i32> {
    text.parse::<i32>().ok()
}

/// Parses a finite decimal number.
#[must_use]
pub fn parse_number(text: &str) -> Option<f64> {
    match text.trim().parse::<f64>() {
        Ok(v) if v.is_finite() => Some(v),
        _ => None,
    }
}

/// Parses `true` or `false` (any case); everything else is refused.
#[must_use]
pub fn parse_bool(text: &str) -> Option<bool> {
    if text.eq_ignore_ascii_case("true") {
        Some(true)
    } else if text.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

/// The largest coordinate a command accepts (the world border limit). Larger values would be
/// written as `inf` into the hologram file and make it unreadable.
pub const MAX_COORD: f64 = 30_000_000.0;

/// A coordinate: a number, or `~` / `~<offset>` relative to `current`; at most [`MAX_COORD`]
/// away from zero.
#[must_use]
pub fn parse_coord(text: &str, current: f64) -> Option<f64> {
    let value = match text.strip_prefix('~') {
        Some("") => Some(current),
        Some(rest) => parse_number(rest).map(|d| current + d),
        None => parse_number(text),
    };
    value.filter(|v| v.is_finite() && v.abs() <= MAX_COORD)
}

/// The part after a `-l:` prefix (any case), if the word starts with it.
#[must_use]
pub fn location_option(word: &str) -> Option<&str> {
    let head = word.get(..3)?;
    if head.eq_ignore_ascii_case("-l:") {
        word.get(3..)
    } else {
        None
    }
}

/// `value` formatted with two decimals (`%.2f`).
#[must_use]
pub fn f2(value: f64) -> String {
    format!("{value:.2}")
}

/// A number the way Java prints a float or double (`90.0`, `-12.5`).
#[must_use]
pub fn java_float(value: f64) -> String {
    let t = format!("{value}");
    if t.contains('.') || t.contains('e') || t.contains("inf") || t.contains("NaN") {
        t
    } else {
        format!("{t}.0")
    }
}

/// Items of page `page` (1-based, clamped into range) of a list of `total` entries.
///
/// Returns `(page_index, last_page_index, start, end)`, all 0-based, `end` exclusive.
#[must_use]
pub fn paginate(total: usize, page: i64, per_page: usize) -> (usize, usize, usize, usize) {
    let per = per_page.max(1);
    let last = if total == 0 { 0 } else { (total - 1) / per };
    let wanted = usize::try_from(page.saturating_sub(1).max(0)).unwrap_or(usize::MAX);
    let cur = wanted.min(last);
    let start = cur * per;
    (cur, last, start, (start + per).min(total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_keep_inner_empty_words() {
        let a = Args::parse("  create  shop a  b ");
        assert_eq!(a.len(), 6);
        assert_eq!(a.get(0), Some("create"));
        assert_eq!(a.at(1), "");
        assert_eq!(a.join_from(2), "shop a  b");
        assert_eq!(Args::parse("").len(), 0);
        assert_eq!(Args::parse("   ").len(), 0);
        assert_eq!(Args::parse("a").from(5), &[] as &[&str]);
        assert_eq!(Args::parse("a b c").join_from(1), "b c");
        assert_eq!(Args::parse("a").at(3), "");
    }

    #[test]
    fn integers_booleans_numbers() {
        assert_eq!(parse_int("12"), Some(12));
        assert_eq!(parse_int("-3"), Some(-3));
        assert_eq!(parse_int("+3"), Some(3));
        assert_eq!(parse_int("1.5"), None);
        assert_eq!(parse_int(""), None);
        assert_eq!(parse_int("99999999999"), None);
        assert_eq!(parse_bool("TRUE"), Some(true));
        assert_eq!(parse_bool("false"), Some(false));
        assert_eq!(parse_bool("yes"), None);
        assert_eq!(parse_number("1e2"), Some(100.0));
        assert_eq!(parse_number("NaN"), None);
        assert_eq!(parse_number("inf"), None);
        assert_eq!(parse_number("x"), None);
    }

    #[test]
    fn relative_coordinates() {
        assert_eq!(parse_coord("~", 5.5), Some(5.5));
        assert_eq!(parse_coord("~2", 5.5), Some(7.5));
        assert_eq!(parse_coord("~-0.5", 1.0), Some(0.5));
        assert_eq!(parse_coord("12.25", 5.5), Some(12.25));
        assert_eq!(parse_coord("~x", 5.0), None);
        assert_eq!(parse_coord("abc", 5.0), None);
        assert_eq!(parse_coord("~inf", 5.0), None);
    }

    #[test]
    fn location_option_is_case_insensitive_and_unicode_safe() {
        assert_eq!(location_option("-l:w:1:2:3"), Some("w:1:2:3"));
        assert_eq!(location_option("-L:w:1:2:3"), Some("w:1:2:3"));
        assert_eq!(location_option("-l"), None);
        assert_eq!(location_option("\u{e9}\u{e9}x"), None);
        assert_eq!(location_option("hello"), None);
    }

    #[test]
    fn number_formats() {
        assert_eq!(f2(1.0), "1.00");
        assert_eq!(f2(2.345_678), "2.35");
        assert_eq!(java_float(90.0), "90.0");
        assert_eq!(java_float(-12.5), "-12.5");
    }

    #[test]
    fn pagination_bounds() {
        assert_eq!(paginate(0, 1, 15), (0, 0, 0, 0));
        assert_eq!(paginate(15, 1, 15), (0, 0, 0, 15));
        assert_eq!(paginate(16, 1, 15), (0, 1, 0, 15));
        assert_eq!(paginate(16, 2, 15), (1, 1, 15, 16));
        assert_eq!(paginate(16, 99, 15), (1, 1, 15, 16));
        assert_eq!(paginate(16, 0, 15), (0, 1, 0, 15));
        assert_eq!(paginate(16, -5, 15), (0, 1, 0, 15));
        assert_eq!(paginate(16, i64::MAX, 15), (1, 1, 15, 16));
        assert_eq!(paginate(5, 1, 0), (0, 4, 0, 1));
    }
}
