//! Parser for `<#ANIM:name[:arg1,arg2]>body</#ANIM>` tags.
//!
//! The grammar is the one of the original, the regular expression
//! `[<{]#?ANIM:(\w+)(:\S+)?[}>](.*?)[<{]/#?ANIM[}>]`: either bracket style may open and close
//! (also mixed), the `#` is optional, the name is ASCII word characters, the arguments are one
//! run of non-whitespace characters after a second `:` and the body ends at the first closing
//! tag on the same line. Two deliberate differences: tags nest (a closing tag belongs to the
//! innermost open tag, so `<#ANIM:colors><#ANIM:wave:&b>x</#ANIM></#ANIM>` is two tags) and the
//! parser never recurses deeper than [`MAX_DEPTH`].

use std::collections::HashMap;
use std::ops::Range;

use super::AnimationTag;

/// Deepest tag nesting the parser follows; deeper opening tags are plain text.
pub const MAX_DEPTH: usize = 16;

/// Scan steps one [`find_tags`] call may spend: this plus [`SCAN_PER_BYTE`] per byte of text.
const SCAN_BASE: usize = 200_000;
const SCAN_PER_BYTE: usize = 32;

/// One tag pair found in a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagMatch {
    /// Byte range of the whole pair (opening tag, body and closing tag) in the source.
    pub range: Range<usize>,
    /// Byte range of the body inside the source.
    pub body_range: Range<usize>,
    /// The parsed tag.
    pub tag: AnimationTag,
}

/// Java `String.split(",")`: splits on commas and drops trailing empty strings.
#[must_use]
pub fn java_split_commas(text: &str) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut parts: Vec<String> = text.split(',').map(str::to_owned).collect();
    while parts.last().is_some_and(String::is_empty) {
        parts.pop();
    }
    parts
}

/// Whether `text` contains a rainbow code or at least one tag pair.
#[must_use]
pub fn contains_animations(text: &str) -> bool {
    text.contains("&u") || !find_tags(text).is_empty()
}

/// Finds all top level tag pairs of `text`, left to right.
#[must_use]
pub fn find_tags(text: &str) -> Vec<TagMatch> {
    if !text.contains(['<', '{']) {
        return Vec::new();
    }
    let mut parser = Parser {
        text,
        max_depth: if text.len() <= 1024 { MAX_DEPTH } else { 2 },
        memo: HashMap::new(),
        budget: SCAN_BASE + SCAN_PER_BYTE.saturating_mul(text.len()),
    };
    let mut found = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let Some(rel) = text[i..].find(['<', '{']) else {
            break;
        };
        let start = i + rel;
        if let Some(m) = parser.match_at(start, 0) {
            let end = m.end;
            found.push(parser.to_match(start, &m));
            i = end;
        } else {
            i = start + 1;
        }
    }
    found
}

#[derive(Debug, Clone)]
struct Raw {
    name: Range<usize>,
    args: Option<Range<usize>>,
    body: Range<usize>,
    end: usize,
}

struct Parser<'a> {
    text: &'a str,
    /// Deepest nesting followed (shallower for long texts to keep the work bounded).
    max_depth: usize,
    /// Result per (start position, depth).
    memo: HashMap<(usize, usize), Option<Raw>>,
    /// Scan steps left; many unclosed tags would otherwise rescan the line for each of them
    /// (quadratic). When it runs out, the remaining tags are plain text.
    budget: usize,
}

fn is_java_whitespace(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r')
}

fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

impl Parser<'_> {
    fn to_match(&self, start: usize, raw: &Raw) -> TagMatch {
        let args = raw
            .args
            .clone()
            .map(|r| java_split_commas(&self.text[r]))
            .unwrap_or_default();
        TagMatch {
            range: start..raw.end,
            body_range: raw.body.clone(),
            tag: AnimationTag {
                name: self.text[raw.name.clone()].to_owned(),
                args,
                body: self.text[raw.body.clone()].to_owned(),
            },
        }
    }

    /// Tries to match one complete tag pair starting at the bracket at `start`.
    fn match_at(&mut self, start: usize, depth: usize) -> Option<Raw> {
        if depth > self.max_depth {
            return None;
        }
        if let Some(known) = self.memo.get(&(start, depth)) {
            return known.clone();
        }
        let result = self.compute(start, depth);
        self.memo.insert((start, depth), result.clone());
        result
    }

    fn compute(&mut self, start: usize, depth: usize) -> Option<Raw> {
        let text = self.text;
        let bytes = text.as_bytes();
        let mut j = start + 1;
        if bytes.get(j) == Some(&b'#') {
            j += 1;
        }
        if !text.get(j..)?.starts_with("ANIM:") {
            return None;
        }
        j += 5;
        let name_start = j;
        while bytes
            .get(j)
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        {
            j += 1;
        }
        if j == name_start {
            return None;
        }
        let name = name_start..j;
        match bytes.get(j) {
            Some(b'>' | b'}') => {
                let (body_end, end) = self.find_close(j + 1, depth)?;
                Some(Raw {
                    name,
                    args: None,
                    body: j + 1..body_end,
                    end,
                })
            }
            Some(b':') => {
                // `(:\S+)`: greedy run of non-whitespace, then backtrack to a bracket.
                // The scan stops at the first whitespace or tag boundary, so a text with many
                // unfinished tags is not rescanned to its end for each of them.
                let mut run_end = text.len();
                for (off, ch) in text[j + 1..].char_indices() {
                    let q = j + 1 + off;
                    if is_java_whitespace(ch) || is_tag_boundary(&text[q..]) {
                        run_end = q;
                        break;
                    }
                }
                // The delimiter sits at `p` with at least one argument character before it.
                let mut p = run_end;
                while p > j + 2 {
                    p -= 1;
                    if matches!(bytes[p], b'>' | b'}')
                        && let Some((body_end, end)) = self.find_close(p + 1, depth)
                    {
                        return Some(Raw {
                            name,
                            args: Some(j + 1..p),
                            body: p + 1..body_end,
                            end,
                        });
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// Finds the closing tag for a body starting at `from`: `(body_end, tag_end)`.
    fn find_close(&mut self, from: usize, depth: usize) -> Option<(usize, usize)> {
        let text = self.text;
        let mut q = from;
        while q < text.len() {
            if self.budget == 0 {
                return None;
            }
            self.budget -= 1;
            let c = text[q..].chars().next()?;
            if is_line_terminator(c) {
                return None;
            }
            if c == '<' || c == '{' {
                if let Some(len) = closer_len(&text[q..]) {
                    return Some((q, q + len));
                }
                if let Some(inner) = self.match_at(q, depth + 1) {
                    q = inner.end;
                    continue;
                }
            }
            q += c.len_utf8();
        }
        None
    }
}

/// Whether `s` starts with a closing tag or the head of an opening tag (`[<{]#?ANIM:`).
fn is_tag_boundary(s: &str) -> bool {
    if closer_len(s).is_some() {
        return true;
    }
    let b = s.as_bytes();
    if !matches!(b.first(), Some(b'<' | b'{')) {
        return false;
    }
    let rest = s[1..].strip_prefix('#').unwrap_or(&s[1..]);
    rest.starts_with("ANIM:")
}

/// Length of a closing tag at the start of `s`, if there is one: `[<{]/#?ANIM[}>]`.
fn closer_len(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if !matches!(b.first(), Some(b'<' | b'{')) || b.get(1) != Some(&b'/') {
        return None;
    }
    let mut j = 2;
    if b.get(j) == Some(&b'#') {
        j += 1;
    }
    if !s.get(j..)?.starts_with("ANIM") {
        return None;
    }
    j += 4;
    matches!(b.get(j), Some(b'>' | b'}')).then_some(j + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str) -> TagMatch {
        let mut v = find_tags(text);
        assert_eq!(v.len(), 1, "text {text:?} -> {v:?}");
        v.remove(0)
    }

    #[test]
    fn simple_tag_without_args() {
        let m = one("a <#ANIM:colors>Hi</#ANIM> b");
        assert_eq!(m.tag.name, "colors");
        assert!(m.tag.args.is_empty());
        assert_eq!(m.tag.body, "Hi");
        assert_eq!(
            &"a <#ANIM:colors>Hi</#ANIM> b"[m.range.clone()],
            "<#ANIM:colors>Hi</#ANIM>"
        );
    }

    #[test]
    fn bracket_styles_all_open_and_close() {
        let cases = [
            "<#ANIM:x>b</#ANIM>",
            "<ANIM:x>b</ANIM>",
            "{#ANIM:x}b{/#ANIM}",
            "{ANIM:x}b{/ANIM}",
            "<#ANIM:x>b{/ANIM}",
            "{ANIM:x}b</#ANIM>",
            "<#ANIM:x}b</ANIM>",
        ];
        for c in cases {
            let m = one(c);
            assert_eq!(m.tag.name, "x", "{c}");
            assert_eq!(m.tag.body, "b", "{c}");
            assert_eq!(m.range, 0..c.len(), "{c}");
        }
    }

    #[test]
    fn arguments_split_like_java() {
        let m = one("<#ANIM:wave:&f,&b&l>Hello</#ANIM>");
        assert_eq!(m.tag.args, vec!["&f", "&b&l"]);
        assert_eq!(m.tag.body, "Hello");
        // Trailing empty arguments are dropped, inner empty ones are kept.
        assert_eq!(
            one("<#ANIM:wave:&f,,&a,,>x</#ANIM>").tag.args,
            vec!["&f", "", "&a"]
        );
        assert!(one("<#ANIM:wave:,>x</#ANIM>").tag.args.is_empty());
        assert_eq!(java_split_commas("a"), vec!["a"]);
        assert_eq!(java_split_commas(""), vec![""]);
    }

    #[test]
    fn arguments_end_at_whitespace_and_backtrack_to_the_bracket() {
        // The argument run `&f,&b>Hello` is cut back to the last usable bracket.
        let m = one("<#ANIM:wave:&f,&b>Hello</#ANIM>");
        assert_eq!(m.tag.args, vec!["&f", "&b"]);
        assert_eq!(m.tag.body, "Hello");
        let m = one("<#ANIM:wave:&f,&b>Hello World</#ANIM>");
        assert_eq!(m.tag.body, "Hello World");
        // A space inside the argument run ends it: no bracket before the space.
        assert!(find_tags("<#ANIM:wave:&f, &b>x</#ANIM>").is_empty());
    }

    #[test]
    fn unclosed_or_malformed_tags_do_not_match() {
        for t in [
            "<#ANIM:x>never closed",
            "<#ANIM:>x</#ANIM>",
            "<#ANIM x>x</#ANIM>",
            "<#anim:x>x</#ANIM>",
            "<#ANIM:x>x</#anim>",
            "<#ANIM:x",
            "<#ANIM:",
            "hello {world} <b>",
            "",
            "<",
            "{",
            "<#",
        ] {
            assert!(find_tags(t).is_empty(), "{t:?}");
        }
    }

    #[test]
    fn body_cannot_span_lines() {
        assert!(find_tags("<#ANIM:x>a\nb</#ANIM>").is_empty());
        assert!(find_tags("<#ANIM:x>a\rb</#ANIM>").is_empty());
        assert!(find_tags("<#ANIM:x>a\u{2028}b</#ANIM>").is_empty());
        assert_eq!(one("<#ANIM:x>a b</#ANIM>").tag.body, "a b");
    }

    #[test]
    fn empty_body_is_allowed() {
        let m = one("<#ANIM:colors></#ANIM>");
        assert_eq!(m.tag.body, "");
    }

    #[test]
    fn several_tags_in_one_text() {
        let v = find_tags("<#ANIM:a>1</#ANIM> mid {ANIM:b}2{/ANIM} end");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].tag.body, "1");
        assert_eq!(v[1].tag.name, "b");
        assert!(v[0].range.end <= v[1].range.start);
    }

    #[test]
    fn nested_tags_are_balanced() {
        let t = "<#ANIM:colors><#ANIM:wave:&b>x</#ANIM> y</#ANIM>";
        let v = find_tags(t);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].tag.name, "colors");
        assert_eq!(v[0].tag.body, "<#ANIM:wave:&b>x</#ANIM> y");
        let inner = find_tags(&v[0].tag.body);
        assert_eq!(inner.len(), 1);
        assert_eq!(inner[0].tag.args, vec!["&b"]);
    }

    #[test]
    fn adjacent_tags_without_spaces_are_separate() {
        let v = find_tags("<#ANIM:a:&1>x</#ANIM><#ANIM:b:&2>y</#ANIM>");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].tag.args, vec!["&1"]);
        assert_eq!(v[1].tag.args, vec!["&2"]);
        assert_eq!(v[1].tag.body, "y");
    }

    #[test]
    fn hex_tag_arguments_are_kept() {
        let m = one("<#ANIM:wave:<#ff0000>,<#00ff00>>Text</#ANIM>");
        assert_eq!(m.tag.args, vec!["<#ff0000>", "<#00ff00>"]);
        assert_eq!(m.tag.body, "Text");
    }

    #[test]
    fn unclosed_outer_with_closed_inner_matches_inner_only() {
        let v = find_tags("<#ANIM:a>x <#ANIM:b>y</#ANIM>");
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].tag.name, "b");
    }

    #[test]
    fn names_are_ascii_word_characters() {
        assert_eq!(one("<#ANIM:my_anim>x</#ANIM>").tag.name, "my_anim");
        // `-` ends the name and is not `:` or a bracket: no match.
        assert!(find_tags("<#ANIM:my-anim>x</#ANIM>").is_empty());
        assert_eq!(one("<#ANIM:Abc_9>x</#ANIM>").tag.name, "Abc_9");
    }

    #[test]
    fn unicode_bodies_keep_byte_ranges_valid() {
        let t = "\u{4e16}<#ANIM:x>\u{1f600}\u{e9}</#ANIM>\u{754c}";
        let m = one(t);
        assert_eq!(m.tag.body, "\u{1f600}\u{e9}");
        assert_eq!(&t[m.range.clone()], "<#ANIM:x>\u{1f600}\u{e9}</#ANIM>");
    }

    #[test]
    fn extreme_nesting_does_not_overflow_the_stack() {
        let mut t = String::new();
        for _ in 0..5000 {
            t.push_str("<#ANIM:a>");
        }
        t.push('x');
        for _ in 0..5000 {
            t.push_str("</#ANIM>");
        }
        let _ = find_tags(&t);
        let opens = "<#ANIM:a>".repeat(3000);
        let _ = find_tags(&opens);
    }

    #[test]
    fn contains_animations_includes_rainbow_code() {
        assert!(contains_animations("&uHello"));
        assert!(contains_animations("<#ANIM:x>a</#ANIM>"));
        assert!(!contains_animations("plain &c text"));
        assert!(!contains_animations("<#ANIM:x>open"));
    }
}
