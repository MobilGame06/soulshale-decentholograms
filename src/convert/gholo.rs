//! GHolo: `plugins/GHolo/data/h.data` (a YAML file).
//!
//! ```yaml
//! H:
//!   name:
//!     l: world-uuid-or-name:x:y:z
//!     c: ['text', 'ICON:DIAMOND', '[#ff0000 Gradient #0000ff]']
//! ```

use super::common::{
    Builder, child, entries, parse_location, parse_yaml, single_page, starts_with_ci, string_at,
    string_list,
};
use super::{ConvertError, Converted, Converter};
use crate::config::Defaults;

/// The GHolo converter.
pub struct GHolo;

fn is_hex(b: u8) -> bool {
    b.is_ascii_hexdigit()
}

/// Matches `[#rrggbb word #rrggbb]` at the start of `s`; returns the length and the three parts.
fn gradient_at(s: &str) -> Option<(usize, &str, &str, &str)> {
    let b = s.as_bytes();
    // [ # 6 hex space word space # 6 hex ]
    if b.len() < 19 || b[0] != b'[' || b[1] != b'#' || !b[2..8].iter().all(|c| is_hex(*c)) {
        return None;
    }
    if b[8] != b' ' {
        return None;
    }
    let word_start = 9;
    let word_len = b[word_start..]
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
        .count();
    if word_len == 0 {
        return None;
    }
    let after = word_start + word_len;
    if b.len() < after + 9
        || b[after] != b' '
        || b[after + 1] != b'#'
        || !b[after + 2..after + 8].iter().all(|c| is_hex(*c))
        || b[after + 8] != b']'
    {
        return None;
    }
    Some((
        after + 9,
        &s[1..8],
        &s[word_start..after],
        &s[after + 1..after + 8],
    ))
}

/// Replaces every `[#a word #b]` by `<#a>word</#b>`.
pub(super) fn convert_gradients(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(i) = rest.find('[') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some((len, from, word, to)) = gradient_at(rest) {
            out.push_str(&format!("<{from}>{word}</{to}>"));
            rest = &rest[len..];
        } else {
            out.push('[');
            rest = &rest['['.len_utf8()..];
        }
    }
    out.push_str(rest);
    out
}

fn prepare(line: &str) -> String {
    let line = line
        .replace("[x]", "\u{2588}")
        .replace("[X]", "\u{2588}")
        .replace("[|]", "\u{23b9}");
    if starts_with_ci(&line, "ICON:") || starts_with_ci(&line, "ENTITY:") {
        return format!("#{line}");
    }
    convert_gradients(&line)
}

impl Converter for GHolo {
    fn plugin(&self) -> &'static str {
        "GHolo"
    }

    fn default_file(&self) -> &'static str {
        "GHolo/data/h.data"
    }

    fn limited(&self) -> bool {
        false
    }

    fn convert(&self, input: &str, defaults: &Defaults) -> Result<Converted, ConvertError> {
        let root = parse_yaml(input)?;
        let mut out = Builder::default();
        let Some(section) = child(&root, "H").filter(|v| v.is_mapping()) else {
            out.info("The file has no 'H' section.");
            return Ok(out.finish());
        };
        for (name, holo) in entries(section) {
            let Some(loc_text) = string_at(holo, &["l"]) else {
                out.fail(&name, "the location (l) is missing");
                continue;
            };
            let loc = match parse_location(&loc_text, ':') {
                Ok(l) => l,
                Err(e) => {
                    out.fail(&name, &format!("invalid location: {e}"));
                    continue;
                }
            };
            let lines: Vec<String> = string_list(child(holo, "c"))
                .iter()
                .map(|l| prepare(l))
                .collect();
            out.add(single_page(&name, loc, &lines, defaults));
        }
        Ok(out.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::Report;

    fn run(input: &str) -> Converted {
        GHolo.convert(input, &Defaults::default()).unwrap()
    }

    #[test]
    fn a_sample_file() {
        let c = run("\
H:
  welcome:
    l: 123e4567-e89b-12d3-a456-426614174000:100.5:70:-20.5
    c:
    - '[x][X][|] bar'
    - 'ICON:DIAMOND_SWORD'
    - 'entity:cow'
    - 'Hello [#ff0000 Rainbow #0000FF] and [#00ff00 Two #00ff00]!'
    - '&aplain'
  spawn:
    l: world:0:64:0
    c: []
  broken:
    c: [x]
  badloc:
    l: nope
    c: [x]
");
        assert_eq!(c.report, Report::of(2, 0, 2));
        let h = &c.holograms[0];
        assert_eq!(h.name, "welcome");
        assert_eq!(h.location.world, "123e4567-e89b-12d3-a456-426614174000");
        assert!(h.location.world_is_uuid());
        let lines: Vec<&str> = h.pages[0]
            .lines
            .iter()
            .map(|l| l.content.as_str())
            .collect();
        assert_eq!(
            lines,
            vec![
                "\u{2588}\u{2588}\u{23b9} bar",
                "#ICON:DIAMOND_SWORD",
                "#entity:cow",
                "Hello <#ff0000>Rainbow</#0000FF> and <#00ff00>Two</#00ff00>!",
                "&aplain",
            ]
        );
        assert!(!h.pages[0].has_actions());
        assert!(c.holograms[1].pages[0].lines.is_empty());
    }

    #[test]
    fn gradient_table() {
        for (input, want) in [
            ("[#ff0000 Hi #00ff00]", "<#ff0000>Hi</#00ff00>"),
            ("[#FF0000 Hi_1 #00FF00]", "<#FF0000>Hi_1</#00FF00>"),
            ("a[#ff0000 Hi #00ff00]b", "a<#ff0000>Hi</#00ff00>b"),
            ("[#ff0000 Hi there #00ff00]", "[#ff0000 Hi there #00ff00]"),
            ("[#ff000 Hi #00ff00]", "[#ff000 Hi #00ff00]"),
            ("[#ff0000  #00ff00]", "[#ff0000  #00ff00]"),
            ("[#ff0000 Hi #00ff0]", "[#ff0000 Hi #00ff0]"),
            ("[#gg0000 Hi #00ff00]", "[#gg0000 Hi #00ff00]"),
            ("[[#ff0000 Hi #00ff00]", "[<#ff0000>Hi</#00ff00>"),
            ("[", "["),
            ("[]", "[]"),
            ("", ""),
            ("[#ff0000 Hi #00ff00", "[#ff0000 Hi #00ff00"),
            (
                "\u{e9}[#ff0000 H\u{ef} #00ff00]",
                "\u{e9}[#ff0000 H\u{ef} #00ff00]",
            ),
        ] {
            assert_eq!(convert_gradients(input), want, "{input}");
        }
    }

    #[test]
    fn replacements_come_before_the_prefix_test() {
        assert_eq!(prepare("[x]"), "\u{2588}");
        assert_eq!(prepare("ICON: [x]"), "#ICON: \u{2588}");
        // The prefix test wins over gradients (the original returns early).
        assert_eq!(
            prepare("ICON:[#ff0000 a #00ff00]"),
            "#ICON:[#ff0000 a #00ff00]"
        );
    }

    #[test]
    fn odd_input() {
        assert!(GHolo.convert("H: [", &Defaults::default()).is_err());
        let c = run("other: 1\n");
        assert_eq!(c.report, Report::default());
        assert!(c.notes[0].contains("'H'"));
        assert_eq!(run("H: 5\n").report, Report::default());
        assert_eq!(run("H:\n  a: 5\n").report, Report::of(0, 0, 1));
    }
}
