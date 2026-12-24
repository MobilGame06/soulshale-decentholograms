//! Legacy colour code helpers used by the text animations.
//!
//! The built-in animations strip every colour and format code from the tag body, compute on the
//! plain characters and re-apply the "special" format codes (`&k &l &m &n &o`) in front of each
//! piece. Both `&` and the section sign start a code.

fn is_marker(c: char) -> bool {
    c == '&' || c == '\u{a7}'
}

/// `0-9 a-f A-F k-o K-O r R`: characters that form a legacy code after a marker.
fn is_code_char(c: char) -> bool {
    matches!(c, '0'..='9' | 'a'..='f' | 'A'..='F' | 'k'..='o' | 'K'..='O' | 'r' | 'R')
}

/// `k l m n o` in either case: the format codes that survive on each frame.
fn is_special_char(c: char) -> bool {
    matches!(c, 'k'..='o' | 'K'..='O')
}

/// Removes every legacy colour or format code (`&c`, `&l`, `\u{a7}r`, ...); an invalid code such
/// as `&g` stays as written.
#[must_use]
pub fn strip_legacy_color_codes(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if is_marker(c) && chars.get(i + 1).is_some_and(|n| is_code_char(*n)) {
            i += 2;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Collects the special format codes (`&l`, `&O`, ...) of `text` in order of appearance.
#[must_use]
pub fn extract_special_formatting(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if is_marker(c) && chars.get(i + 1).is_some_and(|n| is_special_char(*n)) {
            out.push(c);
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_table() {
        let cases = [
            ("&cRed Text", "Red Text"),
            ("\u{a7}aGreen &lBold", "Green Bold"),
            ("No colors here", "No colors here"),
            ("&gInvalid &cValid", "&gInvalid Valid"),
            ("&a&b&cText", "Text"),
            ("", ""),
            ("&", "&"),
            ("trailing &", "trailing &"),
            ("&&cx", "&x"),
            ("&Rx&Kx", "xx"),
            ("&#ff0000x", "&#ff0000x"),
            (
                "h\u{e9}llo &a\u{4e16}\u{754c}",
                "h\u{e9}llo \u{4e16}\u{754c}",
            ),
        ];
        for (input, want) in cases {
            assert_eq!(strip_legacy_color_codes(input), want, "input {input:?}");
        }
    }

    #[test]
    fn special_table() {
        let cases = [
            ("&lBold", "&l"),
            ("&c&l&nText", "&l&n"),
            ("\u{a7}Ok&Kz", "\u{a7}O&K"),
            ("&rreset &a", ""),
            ("plain", ""),
            ("&", ""),
            ("&&l", "&l"),
            ("&m&o&k", "&m&o&k"),
        ];
        for (input, want) in cases {
            assert_eq!(extract_special_formatting(input), want, "input {input:?}");
        }
    }
}
