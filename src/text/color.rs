//! The colour pass: turns every colour syntax of FEATURES 5.1 into `&`-code text.
//!
//! Output uses only `&0-&f`, `&k-&o`, `&r` and explicit `&#rrggbb` (which `Text::legacy` reads), so
//! there are no gradient or rainbow tags left. Per character colours are written as
//! `&#rrggbb` + the format codes of the body + the character, because a colour code resets the
//! format codes in the legacy reader.
//!
//! Stages, in the order of the original: gradients, solid colours, rainbow, then `&u`.
//! Differences from the original, all deliberate:
//! - gradients interpolate exactly (rounded) so the end colour is reached, and a one character
//!   body gets the start colour (the original made it white);
//! - `<RAINBOW<n>>` / `<RAINBOW:<n>>`: `n` (0..999) is a hue offset in degrees (the wiki calls it
//!   an offset; the original source misuses it as saturation). `<RAINBOW>` without a number is 0;
//! - `§` codes are accepted like `&` codes;
//! - an orphan closing tag `</#rrggbb>` is left as written, as in the original.

use std::fmt::Write as _;
use std::sync::Mutex;

use super::cache::LruCache;
use super::format::ColorPass;

/// Format codes that are re-applied per character, in the order of the original.
const SPECIALS: [char; 5] = ['l', 'n', 'o', 'k', 'm'];

/// Hue change per tick of the animated `&u` rainbow (one cycle in 60 ticks).
const U_TICK_STEP: f64 = 1.0 / 60.0;
/// Hue change per character of the animated `&u` rainbow.
const U_CHAR_STEP: f64 = 0.04;

fn is_hex(c: char) -> bool {
    c.is_ascii_hexdigit()
}

/// A colour or reset code letter (`0-9a-f`, `r`), either case.
fn is_color_code(c: char) -> bool {
    c.is_ascii_hexdigit() || matches!(c, 'r' | 'R')
}

fn is_format_code(c: char) -> bool {
    matches!(c.to_ascii_lowercase(), 'l' | 'n' | 'o' | 'k' | 'm')
}

fn hex6(chars: &[char], at: usize) -> Option<u32> {
    let digits = chars.get(at..at + 6)?;
    if !digits.iter().all(|c| is_hex(*c)) {
        return None;
    }
    let mut v = 0u32;
    for c in digits {
        v = v * 16 + c.to_digit(16)?;
    }
    Some(v)
}

fn push_rgb(out: &mut String, rgb: u32) {
    let _ = write!(
        out,
        "&#{:02x}{:02x}{:02x}",
        (rgb >> 16) & 0xff,
        (rgb >> 8) & 0xff,
        rgb & 0xff
    );
}

/// `§x` to `&x` for valid codes and `§#`; other `§` stay.
fn normalize_section(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for (i, &c) in chars.iter().enumerate() {
        if c == '§'
            && chars.get(i + 1).is_some_and(|n| {
                is_color_code(*n) || is_format_code(*n) || *n == '#' || n.eq_ignore_ascii_case(&'u')
            })
        {
            out.push('&');
        } else {
            out.push(c);
        }
    }
    out
}

/// `[<{]#hex6[}>]` at `i` (start tag) or `[<{]/#hex6[}>]` (closing tag): colour and length.
fn parse_tag(chars: &[char], i: usize, closing: bool) -> Option<(u32, usize)> {
    if !matches!(chars.get(i)?, '<' | '{') {
        return None;
    }
    let mut p = i + 1;
    if closing {
        if *chars.get(p)? != '/' {
            return None;
        }
        p += 1;
    }
    if *chars.get(p)? != '#' {
        return None;
    }
    p += 1;
    let rgb = hex6(chars, p)?;
    p += 6;
    if !matches!(chars.get(p)?, '>' | '}') {
        return None;
    }
    Some((rgb, p + 1 - i))
}

/// Splits a body into the plain characters (colour, reset and `&u` codes removed) and the set of
/// format codes found, in the fixed order of [`SPECIALS`].
fn strip_body(body: &[char]) -> (Vec<char>, String) {
    let mut plain = Vec::with_capacity(body.len());
    let mut found = [false; 5];
    let mut i = 0;
    while i < body.len() {
        let c = body[i];
        if c == '&'
            && let Some(&n) = body.get(i + 1)
        {
            if n == '#' && hex6(body, i + 2).is_some() {
                i += 8;
                continue;
            }
            if is_color_code(n) || n.eq_ignore_ascii_case(&'u') {
                i += 2;
                continue;
            }
            if is_format_code(n) {
                let lower = n.to_ascii_lowercase();
                if let Some(p) = SPECIALS.iter().position(|s| *s == lower) {
                    found[p] = true;
                }
                i += 2;
                continue;
            }
        }
        plain.push(c);
        i += 1;
    }
    let mut specials = String::new();
    for (k, on) in found.iter().enumerate() {
        if *on {
            specials.push('&');
            specials.push(SPECIALS[k]);
        }
    }
    (plain, specials)
}

/// Writes `plain` with one colour per character.
fn emit_colored(out: &mut String, plain: &[char], specials: &str, color_of: impl Fn(usize) -> u32) {
    for (i, ch) in plain.iter().enumerate() {
        push_rgb(out, color_of(i));
        out.push_str(specials);
        out.push(*ch);
    }
}

fn lerp(a: u32, b: u32, i: usize, n: usize) -> u32 {
    if n <= 1 {
        return a;
    }
    let (a, b) = (i64::from(a), i64::from(b));
    let (i, d) = (i as i64, (n - 1) as i64);
    let v = a * d + (b - a) * i;
    // Rounded division for a possibly negative numerator.
    let r = if v >= 0 {
        (v + d / 2) / d
    } else {
        (v - d / 2) / d
    };
    r.clamp(0, 255) as u32
}

fn gradient_color(start: u32, end: u32, i: usize, n: usize) -> u32 {
    let ch = |shift: u32| lerp((start >> shift) & 0xff, (end >> shift) & 0xff, i, n);
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

/// Fully saturated colour at hue `h` (fraction of a turn, any real number).
fn hue_rgb(h: f64) -> u32 {
    let h = h.rem_euclid(1.0) * 6.0;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    let (r, g, b) = match h as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    let q = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u32;
    (q(r) << 16) | (q(g) << 8) | q(b)
}

/// `<#a>text</#b>` gradients.
fn gradients(chars: &[char]) -> String {
    let n = chars.len();
    let mut out = String::with_capacity(n + 16);
    let mut i = 0;
    while i < n {
        if let Some((start, slen)) = parse_tag(chars, i, false) {
            let mut j = i + slen;
            let mut matched = None;
            while j < n {
                if let Some((end, elen)) = parse_tag(chars, j, true) {
                    matched = Some((end, elen));
                    break;
                }
                if parse_tag(chars, j, false).is_some() {
                    break;
                }
                j += 1;
            }
            if let Some((end, elen)) = matched {
                let (plain, specials) = strip_body(&chars[i + slen..j]);
                let len = plain.len();
                emit_colored(&mut out, &plain, &specials, |k| {
                    gradient_color(start, end, k, len)
                });
                i = j + elen;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// `<#rrggbb>`, `{#rrggbb}`, `&#rrggbb`, `§#rrggbb` and bare `#rrggbb` to `&#rrggbb`.
fn solid(chars: &[char]) -> String {
    let n = chars.len();
    let mut out = String::with_capacity(n);
    let mut i = 0;
    while i < n {
        let c = chars[i];
        if let Some((rgb, len)) = parse_tag(chars, i, false) {
            push_rgb(&mut out, rgb);
            i += len;
            continue;
        }
        if c == '#' || ((c == '&' || c == '§') && chars.get(i + 1) == Some(&'#')) {
            let h = if c == '#' { i + 1 } else { i + 2 };
            // `</#rrggbb>` closes a gradient; do not turn it into a colour.
            let after_slash = c == '#' && i > 0 && chars[i - 1] == '/';
            if !after_slash && let Some(rgb) = hex6(chars, h) {
                push_rgb(&mut out, rgb);
                i = h + 6;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

fn matches_ci(chars: &[char], at: usize, word: &str) -> bool {
    let mut p = at;
    for w in word.chars() {
        match chars.get(p) {
            Some(c) if c.eq_ignore_ascii_case(&w) => p += 1,
            _ => return false,
        }
    }
    true
}

/// `<RAINBOW[:]<n>>text</RAINBOW>`: head length and offset, when `i` starts one.
fn parse_rainbow_open(chars: &[char], i: usize) -> Option<(u32, usize)> {
    if chars.get(i) != Some(&'<') || !matches_ci(chars, i + 1, "RAINBOW") {
        return None;
    }
    let mut p = i + 1 + "RAINBOW".len();
    if chars.get(p) == Some(&':') {
        p += 1;
    }
    let digits_from = p;
    let mut value = 0u32;
    while let Some(d) = chars.get(p).and_then(|c| c.to_digit(10)) {
        if p - digits_from >= 3 {
            return None;
        }
        value = value * 10 + d;
        p += 1;
    }
    if chars.get(p) != Some(&'>') {
        return None;
    }
    Some((value, p + 1 - i))
}

fn rainbow_tags(chars: &[char]) -> String {
    let n = chars.len();
    let mut out = String::with_capacity(n + 16);
    let mut i = 0;
    // Once a search finds no closing tag, no later one can find it either (no rescans).
    let mut no_close_left = false;
    while i < n {
        if !no_close_left && let Some((offset, hlen)) = parse_rainbow_open(chars, i) {
            let body_start = i + hlen;
            let close =
                (body_start..n).find(|&j| chars[j] == '<' && matches_ci(chars, j, "</RAINBOW>"));
            no_close_left = close.is_none();
            if let Some(j) = close {
                let (plain, specials) = strip_body(&chars[body_start..j]);
                let len = plain.len().max(1) as f64;
                let base = f64::from(offset) / 360.0;
                emit_colored(&mut out, &plain, &specials, |k| {
                    hue_rgb(base + k as f64 / len)
                });
                i = j + "</RAINBOW>".len();
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// `&u`: rainbow over the text up to the next colour or reset code, shifted by `tick`.
fn animated_rainbow(chars: &[char], tick: u64) -> String {
    let n = chars.len();
    let mut out = String::with_capacity(n + 16);
    let shift = (tick % 60) as f64 * U_TICK_STEP;
    let mut i = 0;
    while i < n {
        if chars[i] == '&'
            && chars
                .get(i + 1)
                .is_some_and(|c| c.eq_ignore_ascii_case(&'u'))
        {
            let from = i + 2;
            let mut j = from;
            while j < n {
                if chars[j] == '&'
                    && let Some(&nx) = chars.get(j + 1)
                    && (is_color_code(nx) || nx == '#' || nx.eq_ignore_ascii_case(&'u'))
                {
                    break;
                }
                j += 1;
            }
            let (plain, specials) = strip_body(&chars[from..j]);
            emit_colored(&mut out, &plain, &specials, |k| {
                hue_rgb(shift + k as f64 * U_CHAR_STEP)
            });
            i = j;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn needs_work(text: &str) -> bool {
    text.contains(['&', '§', '#', '<', '{'])
}

/// Runs the whole colour pass with the animation clock at `tick` (only `&u` depends on it).
#[must_use]
pub fn process_at(text: &str, tick: u64) -> String {
    if !needs_work(text) {
        return text.to_owned();
    }
    let normalized = normalize_section(text);
    let chars: Vec<char> = normalized.chars().collect();
    let s = gradients(&chars);
    let s = solid(&s.chars().collect::<Vec<_>>());
    let s = rainbow_tags(&s.chars().collect::<Vec<_>>());
    animated_rainbow(&s.chars().collect::<Vec<_>>(), tick)
}

/// Whether the text has an animated rainbow code (`&u`), which the formatter expands per tick.
#[must_use]
pub fn has_animated_rainbow(text: &str) -> bool {
    text.char_indices()
        .any(|(i, c)| (c == '&' || c == '§') && text[i + c.len_utf8()..].starts_with(['u', 'U']))
}

/// Expands every `&u` for the clock `tick` (explicit colours, no `&u` left).
#[must_use]
pub fn expand_animated_rainbow(text: &str, tick: u64) -> String {
    if !has_animated_rainbow(text) {
        return text.to_owned();
    }
    let normalized = normalize_section(text);
    animated_rainbow(&normalized.chars().collect::<Vec<_>>(), tick)
}

/// The full colour pass without a cache. `&u` is rendered at tick 0 here; the formatter expands
/// it per tick before this pass runs.
#[derive(Debug, Clone, Copy, Default)]
pub struct FullColors;

impl ColorPass for FullColors {
    fn process(&self, text: &str) -> String {
        process_at(text, 0)
    }
}

/// [`FullColors`] behind an LRU cache (`defaults.lru-cache-size`).
#[derive(Debug)]
pub struct CachedColors {
    cache: Mutex<LruCache>,
}

impl CachedColors {
    /// A cached colour pass with room for `capacity` distinct inputs.
    #[must_use]
    pub fn new(capacity: usize) -> CachedColors {
        CachedColors {
            cache: Mutex::new(LruCache::new(capacity)),
        }
    }

    /// Entries currently cached.
    #[must_use]
    pub fn cached(&self) -> usize {
        self.cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }
}

impl ColorPass for CachedColors {
    fn process(&self, text: &str) -> String {
        if !needs_work(text) {
            return text.to_owned();
        }
        {
            let mut cache = self
                .cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(hit) = cache.get(text) {
                return hit.to_owned();
            }
        }
        // Computed outside the lock.
        let result = process_at(text, 0);
        self.cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .put(text, result.clone());
        result
    }

    fn process_uncached(&self, text: &str) -> String {
        if needs_work(text) {
            process_at(text, 0)
        } else {
            text.to_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> String {
        process_at(s, 0)
    }

    #[test]
    fn plain_and_legacy_pass_through() {
        for s in [
            "",
            "hello",
            "&aGreen &lBold &r plain &k&m",
            "100% sure & done",
            "ünï €",
        ] {
            assert_eq!(p(s), s);
        }
    }

    #[test]
    fn section_codes_become_ampersand() {
        assert_eq!(p("§aA§lB§rC"), "&aA&lB&rC");
        assert_eq!(p("§zx"), "§zx");
        assert_eq!(p("§#ff0000x"), "&#ff0000x");
    }

    #[test]
    fn solid_forms() {
        let cases = [
            ("<#ff8800>a", "&#ff8800a"),
            ("{#00FF00}b", "&#00ff00b"),
            ("&#123abcc", "&#123abcc"),
            ("#ABCDEFd", "&#abcdefd"),
            ("x #112233 y", "x &#112233 y"),
            ("<#ff88>x", "<#ff88>x"),
            ("<#ff8800}x", "&#ff8800x"),
            ("#12345", "#12345"),
            ("#ICON: stone", "#ICON: stone"),
            ("</#ff8800>", "</#ff8800>"),
        ];
        for (i, o) in cases {
            assert_eq!(p(i), o, "{i}");
        }
    }

    #[test]
    fn solid_is_idempotent() {
        let once = p("<#112233>a #445566b &#778899c");
        assert_eq!(p(&once), once);
    }

    #[test]
    fn gradient_two_colors() {
        assert_eq!(p("<#000000>abc</#ffffff>"), "&#000000a&#808080b&#ffffffc");
        assert_eq!(p("{#ff0000}ab{/#0000ff}"), p("<#ff0000>ab</#0000ff>"));
        assert_eq!(p("<#ff0000>ab</#0000ff>"), "&#ff0000a&#0000ffb");
    }

    #[test]
    fn gradient_edges() {
        assert_eq!(p("<#112233></#445566>"), "");
        assert_eq!(p("<#112233>x</#445566>"), "&#112233x");
        assert_eq!(p("a<#112233>é€</#112233>b"), "a&#112233é&#112233€b");
        // Mixed bracket kinds.
        assert_eq!(p("<#ff0000>a</#00ff00}"), "&#ff0000a");
    }

    #[test]
    fn gradient_unterminated_and_nested() {
        assert_eq!(p("<#ff0000>abc"), "&#ff0000abc");
        // The first start tag is abandoned when another one follows before the end tag.
        assert_eq!(
            p("<#111111>a<#222222>bc</#333333>"),
            "&#111111a&#222222b&#333333c"
        );
        assert_eq!(p("abc</#333333>"), "abc</#333333>");
    }

    #[test]
    fn gradient_formats_and_codes_in_body() {
        assert_eq!(
            p("<#000000>&la&cb&#ffffffc&n</#ffffff>"),
            "&#000000&l&na&#808080&l&nb&#ffffff&l&nc"
        );
        // Only the codes of the body count, not the whole line.
        assert_eq!(p("&l<#000000>a</#000000>"), "&l&#000000a");
    }

    #[test]
    fn gradient_long_line_is_fast_and_exact() {
        let body = "x".repeat(5000);
        let out = p(&format!("<#000000>{body}</#ffffff>"));
        assert!(out.starts_with("&#000000x"));
        assert!(out.ends_with("&#ffffffx"));
        assert_eq!(out.matches("&#").count(), 5000);
    }

    #[test]
    fn many_unterminated_starts_do_not_blow_up() {
        let s = "<#ff0000>a".repeat(3000);
        let out = p(&s);
        assert_eq!(out.matches("&#ff0000").count(), 3000);
    }

    #[test]
    fn rainbow_both_spellings() {
        let a = p("<RAINBOW0>abcd</RAINBOW>");
        let b = p("<RAINBOW:0>abcd</RAINBOW>");
        let c = p("<RAINBOW>abcd</RAINBOW>");
        assert_eq!(a, b);
        assert_eq!(a, c);
        assert_eq!(a, "&#ff0000a&#80ff00b&#00ffffc&#8000ffd");
    }

    #[test]
    fn rainbow_offset_and_case() {
        let zero = p("<RAINBOW0>a</RAINBOW>");
        let shifted = p("<rainbow:120>a</rainbow>");
        assert_eq!(zero, "&#ff0000a");
        assert_eq!(shifted, "&#00ff00a");
        assert_eq!(p("<RAINBOW360>a</RAINBOW>"), zero);
    }

    #[test]
    fn rainbow_malformed() {
        assert_eq!(p("<RAINBOW>abc"), "<RAINBOW>abc");
        assert_eq!(
            p("<RAINBOW1234>abc</RAINBOW>"),
            "<RAINBOW1234>abc</RAINBOW>"
        );
        assert_eq!(p("<RAINBOWx>abc</RAINBOW>"), "<RAINBOWx>abc</RAINBOW>");
        assert_eq!(p("<RAINBOW></RAINBOW>"), "");
    }

    #[test]
    fn rainbow_keeps_format_codes() {
        assert_eq!(p("<RAINBOW>&l&ca</RAINBOW>"), "&#ff0000&la");
    }

    #[test]
    fn animated_u_changes_with_tick_and_is_static_at_zero() {
        let a = expand_animated_rainbow("&uHi", 0);
        let b = expand_animated_rainbow("&uHi", 10);
        assert_ne!(a, b);
        assert!(!a.contains("&u"));
        assert_eq!(p("&uHi"), a);
        assert_eq!(expand_animated_rainbow("&uHi", 60), a);
        assert_eq!(expand_animated_rainbow("no code", 5), "no code");
        assert_eq!(expand_animated_rainbow("§uX", 0), p("&uX"));
    }

    #[test]
    fn animated_u_stops_at_next_color() {
        let out = p("&uab&cd");
        assert!(out.ends_with("&cd"), "{out}");
        assert!(out.starts_with("&#ff0000a&#"), "{out}");
        assert_eq!(p("a &u"), "a ");
        assert_eq!(p("&u&u"), "");
    }

    #[test]
    fn has_animated_rainbow_detection() {
        assert!(has_animated_rainbow("x &uy"));
        assert!(has_animated_rainbow("x §Uy"));
        assert!(!has_animated_rainbow("&a user"));
        assert!(!has_animated_rainbow("u&"));
        assert!(!has_animated_rainbow("plain"));
    }

    #[test]
    fn combined_syntaxes() {
        let out = p("&6A <#000000>bc</#ffffff> #112233d <RAINBOW>e</RAINBOW>");
        assert_eq!(out, "&6A &#000000b&#ffffffc &#112233d &#ff0000e");
    }

    #[test]
    fn unicode_and_boundaries_never_panic() {
        for s in [
            "<#",
            "<#ff",
            "{#ff0000",
            "&#",
            "&#12",
            "#",
            "<",
            "<RAINBOW",
            "<RAINBOW:",
            "</RAINBOW>",
            "§",
            "&",
            "<#ff0000>é</#00",
            "🎉<#ff0000>🎉</#0000ff>🎉",
        ] {
            let _ = p(s);
        }
        assert_eq!(p("🎉<#ff0000>🎉</#0000ff>🎉"), "🎉&#ff0000🎉🎉");
    }

    #[test]
    fn cached_matches_uncached_and_respects_size() {
        let c = CachedColors::new(5);
        for i in 0..50 {
            let s = format!("<#ff0000>{i}</#0000ff> #aabbcc");
            assert_eq!(c.process(&s), p(&s));
            assert_eq!(c.process(&s), p(&s));
            assert!(c.cached() <= 5);
        }
        assert_eq!(c.cached(), 5);
        assert_eq!(c.process("plain"), "plain");
    }

    #[test]
    fn full_colors_is_the_trait_object() {
        let pass: &dyn ColorPass = &FullColors;
        assert_eq!(pass.process("{#112233}x"), "&#112233x");
    }
}
