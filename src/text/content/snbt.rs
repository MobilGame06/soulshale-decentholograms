//! A small, lenient SNBT parser and writer.
//!
//! Item NBT in a hologram line is hand-written (`{display:{color:3847138},CustomModelData:1}`),
//! so the parser accepts unquoted keys and strings, single or double quotes, trailing commas
//! and numeric suffixes. Nothing here panics; nesting is limited to [`MAX_DEPTH`].

/// Deepest nesting the parser follows.
pub const MAX_DEPTH: usize = 32;

/// A parsed SNBT value.
#[derive(Debug, Clone, PartialEq)]
pub enum Snbt {
    /// `{key:value,...}` in written order.
    Compound(Vec<(String, Snbt)>),
    /// `[a,b]`.
    List(Vec<Snbt>),
    /// `[B;1b,2b]`, `[I;1,2]`, `[L;1l]`: the type letter and the elements as written.
    Array(char, Vec<String>),
    /// A string (quoted or bare).
    Str(String),
    /// A number as written, suffix included (`1b`, `2.5f`, `-3`).
    Num(String),
    /// `true` or `false`.
    Bool(bool),
}

impl Snbt {
    /// The value of a key of a compound (exact match, then ignoring ASCII case).
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Snbt> {
        let Snbt::Compound(entries) = self else {
            return None;
        };
        entries
            .iter()
            .find(|(k, _)| k == key)
            .or_else(|| entries.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)))
            .map(|(_, v)| v)
    }

    /// The entries of a compound.
    #[must_use]
    pub fn entries(&self) -> Option<&[(String, Snbt)]> {
        match self {
            Snbt::Compound(e) => Some(e),
            _ => None,
        }
    }

    /// The elements of a list.
    #[must_use]
    pub fn items(&self) -> Option<&[Snbt]> {
        match self {
            Snbt::List(l) => Some(l),
            _ => None,
        }
    }

    /// The string of a string value.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Snbt::Str(s) => Some(s),
            _ => None,
        }
    }

    /// An integer: a number without fraction (suffix dropped), a bool as 0/1.
    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Snbt::Num(n) => {
                let t = strip_suffix(n);
                t.parse::<i64>().ok().or_else(|| {
                    t.parse::<f64>()
                        .ok()
                        .filter(|f| f.is_finite())
                        .map(f64_to_i64)
                })
            }
            Snbt::Bool(b) => Some(i64::from(*b)),
            _ => None,
        }
    }

    /// A float.
    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Snbt::Num(n) => strip_suffix(n)
                .parse::<f64>()
                .ok()
                .filter(|f| f.is_finite()),
            Snbt::Bool(b) => Some(f64::from(u8::from(*b))),
            _ => None,
        }
    }

    /// A flag: `true`, or a number other than zero, or the strings `1`/`true`.
    #[must_use]
    pub fn as_flag(&self) -> Option<bool> {
        match self {
            Snbt::Bool(b) => Some(*b),
            Snbt::Num(_) => self.as_f64().map(|f| f != 0.0),
            Snbt::Str(s) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "1" | "1b" => Some(true),
                "false" | "0" | "0b" => Some(false),
                _ => None,
            },
            _ => None,
        }
    }

    /// Writes the value as SNBT.
    #[must_use]
    pub fn to_snbt(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut String) {
        match self {
            Snbt::Compound(entries) => {
                out.push('{');
                for (i, (k, v)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    if is_bare_key(k) {
                        out.push_str(k);
                    } else {
                        out.push_str(&quote(k));
                    }
                    out.push(':');
                    v.write(out);
                }
                out.push('}');
            }
            Snbt::List(items) => {
                out.push('[');
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    v.write(out);
                }
                out.push(']');
            }
            Snbt::Array(kind, items) => {
                out.push('[');
                out.push(*kind);
                out.push(';');
                out.push_str(&items.join(","));
                out.push(']');
            }
            Snbt::Str(s) => out.push_str(&quote(s)),
            Snbt::Num(n) => out.push_str(n),
            Snbt::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        }
    }
}

fn f64_to_i64(f: f64) -> i64 {
    // Saturating on purpose: `as` clamps out-of-range floats.
    #[allow(clippy::cast_possible_truncation)]
    {
        f as i64
    }
}

fn strip_suffix(n: &str) -> &str {
    let t = n.trim();
    match t.chars().last() {
        Some('b' | 'B' | 's' | 'S' | 'l' | 'L' | 'f' | 'F' | 'd' | 'D') => &t[..t.len() - 1],
        _ => t,
    }
}

fn is_bare_key(k: &str) -> bool {
    !k.is_empty()
        && k.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'))
}

/// Quotes a string for SNBT (double quotes, `\\` and `\"` escaped).
#[must_use]
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Parses SNBT text.
///
/// # Errors
/// A short message with the character position for malformed input.
pub fn parse(text: &str) -> Result<Snbt, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut p = Parser { chars, pos: 0 };
    p.skip_ws();
    let v = p.value(0)?;
    p.skip_ws();
    if p.pos < p.chars.len() {
        return Err(format!("unexpected `{}` at {}", p.chars[p.pos], p.pos));
    }
    Ok(v)
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.pos += 1;
        }
    }

    fn value(&mut self, depth: usize) -> Result<Snbt, String> {
        if depth > MAX_DEPTH {
            return Err("nesting is too deep".to_owned());
        }
        self.skip_ws();
        match self.peek() {
            None => Err("unexpected end".to_owned()),
            Some('{') => self.compound(depth),
            Some('[') => self.list(depth),
            Some(q @ ('"' | '\'')) => Ok(Snbt::Str(self.quoted(q)?)),
            Some(_) => Ok(classify(&self.bare())),
        }
    }

    fn compound(&mut self, depth: usize) -> Result<Snbt, String> {
        self.pos += 1;
        let mut entries = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                None => return Err("unterminated `{`".to_owned()),
                Some('}') => {
                    self.pos += 1;
                    return Ok(Snbt::Compound(entries));
                }
                Some(',') => {
                    self.pos += 1;
                }
                Some(q @ ('"' | '\'')) => {
                    let key = self.quoted(q)?;
                    self.entry(key, depth, &mut entries)?;
                }
                Some(_) => {
                    let key = self.bare();
                    if key.is_empty() {
                        return Err(format!(
                            "unexpected `{}` at {}",
                            self.chars[self.pos], self.pos
                        ));
                    }
                    self.entry(key, depth, &mut entries)?;
                }
            }
        }
    }

    fn entry(
        &mut self,
        key: String,
        depth: usize,
        entries: &mut Vec<(String, Snbt)>,
    ) -> Result<(), String> {
        self.skip_ws();
        if self.peek() != Some(':') {
            return Err(format!("expected `:` after `{key}` at {}", self.pos));
        }
        self.pos += 1;
        let v = self.value(depth + 1)?;
        entries.push((key, v));
        Ok(())
    }

    fn list(&mut self, depth: usize) -> Result<Snbt, String> {
        self.pos += 1;
        self.skip_ws();
        // Typed arrays: `[B;`, `[I;`, `[L;`.
        if let (Some(k @ ('B' | 'I' | 'L')), Some(';')) =
            (self.peek(), self.chars.get(self.pos + 1).copied())
        {
            self.pos += 2;
            let mut items = Vec::new();
            loop {
                self.skip_ws();
                match self.peek() {
                    None => return Err("unterminated `[`".to_owned()),
                    Some(']') => {
                        self.pos += 1;
                        return Ok(Snbt::Array(k, items));
                    }
                    Some(',') => self.pos += 1,
                    Some(_) => {
                        let b = self.bare();
                        if b.is_empty() {
                            return Err(format!(
                                "unexpected `{}` at {}",
                                self.chars[self.pos], self.pos
                            ));
                        }
                        items.push(b);
                    }
                }
            }
        }
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                None => return Err("unterminated `[`".to_owned()),
                Some(']') => {
                    self.pos += 1;
                    return Ok(Snbt::List(items));
                }
                Some(',') => self.pos += 1,
                // `:` and `}` start no value; without this check `[:]` never advances.
                Some(c @ (':' | '}')) => return Err(format!("unexpected `{c}` at {}", self.pos)),
                Some(_) => items.push(self.value(depth + 1)?),
            }
        }
    }

    fn quoted(&mut self, q: char) -> Result<String, String> {
        self.pos += 1;
        let mut out = String::new();
        while let Some(c) = self.peek() {
            self.pos += 1;
            if c == q {
                return Ok(out);
            }
            if c == '\\' {
                match self.peek() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') => out.push('\r'),
                    Some(o) => out.push(o),
                    None => break,
                }
                self.pos += 1;
            } else {
                out.push(c);
            }
        }
        Err("unterminated string".to_owned())
    }

    fn bare(&mut self) -> String {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if matches!(c, ',' | ':' | ']' | '}' | '[' | '{') {
                break;
            }
            self.pos += 1;
        }
        self.chars[start..self.pos]
            .iter()
            .collect::<String>()
            .trim()
            .to_owned()
    }
}

fn classify(token: &str) -> Snbt {
    match token {
        "true" => Snbt::Bool(true),
        "false" => Snbt::Bool(false),
        t if is_number(t) => Snbt::Num(t.to_owned()),
        t => Snbt::Str(t.to_owned()),
    }
}

fn is_number(t: &str) -> bool {
    let body = strip_suffix(t);
    let body = body.strip_prefix(['-', '+']).unwrap_or(body);
    if body.is_empty() {
        return false;
    }
    let mut dots = 0;
    let mut digits = 0;
    for c in body.chars() {
        match c {
            '0'..='9' => digits += 1,
            '.' => dots += 1,
            _ => return false,
        }
    }
    digits > 0 && dots <= 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_compounds() {
        let v = parse("{display:{color:3847138},CustomModelData:1}").unwrap();
        assert_eq!(
            v.get("display").unwrap().get("color").unwrap().as_i64(),
            Some(3_847_138)
        );
        assert_eq!(v.get("CustomModelData").unwrap().as_i64(), Some(1));
    }

    #[test]
    fn keys_are_case_insensitive_as_a_fallback() {
        let v = parse("{custommodeldata:5}").unwrap();
        assert_eq!(v.get("CustomModelData").unwrap().as_i64(), Some(5));
    }

    #[test]
    fn numbers_with_suffixes() {
        let v = parse("{a:1b,b:2.5f,c:-3,d:7L,e:1.0d}").unwrap();
        assert_eq!(v.get("a").unwrap().as_i64(), Some(1));
        assert_eq!(v.get("b").unwrap().as_f64(), Some(2.5));
        assert_eq!(v.get("c").unwrap().as_i64(), Some(-3));
        assert_eq!(v.get("d").unwrap().as_i64(), Some(7));
        assert_eq!(v.get("e").unwrap().as_i64(), Some(1));
    }

    #[test]
    fn strings_quotes_and_escapes() {
        let v = parse(r#"{a:"x\"y",b:'it\'s',c:bare words}"#).unwrap();
        assert_eq!(v.get("a").unwrap().as_str(), Some("x\"y"));
        assert_eq!(v.get("b").unwrap().as_str(), Some("it's"));
        assert_eq!(v.get("c").unwrap().as_str(), Some("bare words"));
    }

    #[test]
    fn lists_arrays_and_trailing_commas() {
        let v = parse("{l:[1,2,],a:[I;1,2,3],e:[]}").unwrap();
        assert_eq!(v.get("l").unwrap().items().unwrap().len(), 2);
        assert_eq!(
            v.get("a").unwrap(),
            &Snbt::Array('I', vec!["1".into(), "2".into(), "3".into()])
        );
        assert_eq!(v.get("e").unwrap().items().unwrap().len(), 0);
    }

    #[test]
    fn flags() {
        let v = parse("{a:1b,b:true,c:0,d:\"true\",e:x}").unwrap();
        assert_eq!(v.get("a").unwrap().as_flag(), Some(true));
        assert_eq!(v.get("b").unwrap().as_flag(), Some(true));
        assert_eq!(v.get("c").unwrap().as_flag(), Some(false));
        assert_eq!(v.get("d").unwrap().as_flag(), Some(true));
        assert_eq!(v.get("e").unwrap().as_flag(), None);
    }

    #[test]
    fn writer_round_trips() {
        let src = r#"{"minecraft:a":{x:1b,y:[1,2]},b:"q\"r",c:[I;1,2],d:true}"#;
        let v = parse(src).unwrap();
        assert_eq!(parse(&v.to_snbt()).unwrap(), v);
    }

    #[test]
    fn malformed_input_is_an_error_not_a_panic() {
        for bad in [
            "", "{", "}", "{a", "{a:", "{a:1", "[1,2", "{a:'x}", "{:1}", "{a 1}", "{a:1}}", "[I;1",
            "{a:{b:{",
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn deep_nesting_is_refused() {
        let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
        assert!(parse(&deep).is_err());
        let ok = format!("{}{}", "[".repeat(10), "]".repeat(10));
        assert!(parse(&ok).is_ok());
    }

    #[test]
    fn unicode_values() {
        let v = parse("{n:\"Schwert \u{00e4}\u{1f600}\"}").unwrap();
        assert_eq!(
            v.get("n").unwrap().as_str(),
            Some("Schwert \u{00e4}\u{1f600}")
        );
    }

    #[test]
    fn huge_numbers_do_not_overflow() {
        let v = parse("{a:99999999999999999999999}").unwrap();
        assert!(v.get("a").unwrap().as_i64().is_some());
    }
}
