//! Head texture values: player name, UUID, Base64 texture, texture URL, `HEADDATABASE_<id>`.
//!
//! The value in `#ICON: PLAYER_HEAD (<value>)` is classified here and turned into the SNBT of a
//! `minecraft:profile` component. `HEADDATABASE_<id>` is answered from an optional `heads.yml`
//! (the host has no HeadDatabase plugin): a mapping of id to Base64 texture value.

use std::collections::HashMap;

use super::snbt::quote;

/// The prefix of a HeadDatabase value.
pub const HEADDATABASE_PREFIX: &str = "HEADDATABASE_";

/// The longest player name the original treats as a name rather than a texture.
pub const MAX_NAME_LEN: usize = 16;

/// What a head value is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadValue {
    /// No value (a plain head).
    Empty,
    /// A player name; the server completes the skin.
    Name(String),
    /// A player UUID (canonical lower-case dashed form); the server completes the skin.
    Uuid(String),
    /// A Base64 `textures` value.
    Textures(String),
    /// `HEADDATABASE_<id>`: the id.
    HeadDb(String),
    /// Not usable as any of the above.
    Invalid(String),
}

/// Classifies a head value (placeholders are already replaced).
#[must_use]
pub fn classify(value: &str) -> HeadValue {
    let v = value.trim();
    if v.is_empty() {
        return HeadValue::Empty;
    }
    if v.len() >= HEADDATABASE_PREFIX.len()
        && v.is_char_boundary(HEADDATABASE_PREFIX.len())
        && v[..HEADDATABASE_PREFIX.len()].eq_ignore_ascii_case(HEADDATABASE_PREFIX)
    {
        let id = v[HEADDATABASE_PREFIX.len()..].trim();
        return if id.is_empty() {
            HeadValue::Invalid(v.to_owned())
        } else {
            HeadValue::HeadDb(id.to_owned())
        };
    }
    if let Some(u) = parse_uuid(v) {
        return HeadValue::Uuid(u);
    }
    if let Some(hash) = texture_url_hash(v) {
        return HeadValue::Textures(textures_from_hash(&hash));
    }
    if v.chars().count() <= MAX_NAME_LEN {
        return if v.chars().any(char::is_whitespace) {
            HeadValue::Invalid(v.to_owned())
        } else {
            HeadValue::Name(v.to_owned())
        };
    }
    if is_base64(v) {
        return HeadValue::Textures(v.to_owned());
    }
    HeadValue::Invalid(v.to_owned())
}

fn is_base64(v: &str) -> bool {
    v.len() >= 16
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | '-' | '_'))
}

/// Parses a dashed UUID (`8-4-4-4-12` hex digits) into its lower-case form.
#[must_use]
pub fn parse_uuid(v: &str) -> Option<String> {
    let b = v.as_bytes();
    if b.len() != 36 {
        return None;
    }
    for (i, c) in b.iter().enumerate() {
        let dash = matches!(i, 8 | 13 | 18 | 23);
        if dash != (*c == b'-') || (!dash && !c.is_ascii_hexdigit()) {
            return None;
        }
    }
    Some(v.to_ascii_lowercase())
}

/// The four signed 32-bit parts of a canonical UUID (the `[I;a,b,c,d]` form).
#[must_use]
pub fn uuid_ints(uuid: &str) -> Option<[i32; 4]> {
    let hex: String = parse_uuid(uuid)?.chars().filter(|c| *c != '-').collect();
    let mut out = [0i32; 4];
    for (i, o) in out.iter_mut().enumerate() {
        let part = u32::from_str_radix(&hex[i * 8..i * 8 + 8], 16).ok()?;
        *o = part.cast_signed();
    }
    Some(out)
}

/// The texture hash of a `textures.minecraft.net` URL.
fn texture_url_hash(v: &str) -> Option<String> {
    let rest = v
        .strip_prefix("http://")
        .or_else(|| v.strip_prefix("https://"))?;
    let hash = rest.strip_prefix("textures.minecraft.net/texture/")?;
    (!hash.is_empty() && hash.chars().all(|c| c.is_ascii_alphanumeric())).then(|| hash.to_owned())
}

/// The Base64 `textures` value for a texture hash (the JSON a skin site gives).
#[must_use]
pub fn textures_from_hash(hash: &str) -> String {
    let json = format!(
        "{{\"textures\":{{\"SKIN\":{{\"url\":\"http://textures.minecraft.net/texture/{hash}\"}}}}}}"
    );
    base64_encode(json.as_bytes())
}

/// Standard Base64 with padding.
#[must_use]
pub fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The SNBT of a `minecraft:profile` component for a value; `None` for [`HeadValue::Empty`],
/// [`HeadValue::HeadDb`] and [`HeadValue::Invalid`] (the caller resolves or reports those).
#[must_use]
pub fn profile_snbt(value: &HeadValue) -> Option<String> {
    match value {
        HeadValue::Name(n) => Some(format!("{{name:{}}}", quote(n))),
        HeadValue::Uuid(u) => {
            let p = uuid_ints(u)?;
            Some(format!("{{id:[I;{},{},{},{}]}}", p[0], p[1], p[2], p[3]))
        }
        HeadValue::Textures(t) => Some(format!(
            "{{properties:[{{name:\"textures\",value:{}}}]}}",
            quote(t)
        )),
        _ => None,
    }
}

/// The ids of a `heads.yml`: HeadDatabase id to Base64 texture value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeadTable {
    heads: HashMap<String, String>,
}

impl HeadTable {
    /// An empty table.
    #[must_use]
    pub fn empty() -> HeadTable {
        HeadTable::default()
    }

    /// Reads a `heads.yml`: a mapping `<id>: <value>`, optionally below a `heads:` key. A value
    /// may also be a texture URL. Returns the table and warnings for entries that were skipped.
    #[must_use]
    pub fn from_yaml(text: &str) -> (HeadTable, Vec<String>) {
        let mut warnings = Vec::new();
        let mut table = HeadTable::default();
        let doc: serde_yaml_ng::Value = match serde_yaml_ng::from_str(text) {
            Ok(d) => d,
            Err(e) => {
                warnings.push(format!(
                    "heads.yml is not valid YAML ({e}); no heads loaded"
                ));
                return (table, warnings);
            }
        };
        let serde_yaml_ng::Value::Mapping(top) = doc else {
            if !doc_is_null(&text) {
                warnings.push("heads.yml must be a mapping of id to texture value".to_owned());
            }
            return (table, warnings);
        };
        let map = match top.get("heads") {
            Some(serde_yaml_ng::Value::Mapping(m)) => m.clone(),
            _ => top,
        };
        for (k, v) in &map {
            let id = match k {
                serde_yaml_ng::Value::String(s) => s.trim().to_owned(),
                serde_yaml_ng::Value::Number(n) => n.to_string(),
                _ => {
                    warnings.push("heads.yml: skipped an entry with an unusable id".to_owned());
                    continue;
                }
            };
            let serde_yaml_ng::Value::String(value) = v else {
                warnings.push(format!("heads.yml: the value of `{id}` is not text"));
                continue;
            };
            match classify(value) {
                HeadValue::Textures(t) => {
                    table.heads.insert(id.to_ascii_lowercase(), t);
                }
                _ => warnings.push(format!(
                    "heads.yml: the value of `{id}` is not a Base64 texture or texture URL"
                )),
            }
        }
        (table, warnings)
    }

    /// The texture value of an id.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&str> {
        self.heads
            .get(&id.trim().to_ascii_lowercase())
            .map(String::as_str)
    }

    /// Number of known heads.
    #[must_use]
    pub fn len(&self) -> usize {
        self.heads.len()
    }

    /// Whether no head is known.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.heads.is_empty()
    }
}

fn doc_is_null(text: &&str) -> bool {
    text.trim().is_empty()
        || text
            .lines()
            .all(|l| l.trim().is_empty() || l.trim_start().starts_with('#'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXTURE: &str = "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvOTYzNmRlZTgwNmJhNDdhMmM0MGU5NWI1N2ExMmYzN2RlNmMyZTY3N2YyMTYwMTMyYTA3ZTI0ZWVmZmE2In19fQ==";

    #[test]
    fn classification_table() {
        let uuid = "069a79f4-44e9-4726-a5be-fca90e38aaf5";
        let cases: Vec<(&str, HeadValue)> = vec![
            ("", HeadValue::Empty),
            ("   ", HeadValue::Empty),
            ("d0by", HeadValue::Name("d0by".into())),
            (" Notch ", HeadValue::Name("Notch".into())),
            (
                "a_b_c_d_e_f_g_h_",
                HeadValue::Name("a_b_c_d_e_f_g_h_".into()),
            ),
            (uuid, HeadValue::Uuid(uuid.into())),
            (
                "069A79F4-44E9-4726-A5BE-FCA90E38AAF5",
                HeadValue::Uuid(uuid.into()),
            ),
            (TEXTURE, HeadValue::Textures(TEXTURE.into())),
            ("HEADDATABASE_1", HeadValue::HeadDb("1".into())),
            ("headdatabase_4242", HeadValue::HeadDb("4242".into())),
            ("HEADDATABASE_", HeadValue::Invalid("HEADDATABASE_".into())),
            ("two words", HeadValue::Invalid("two words".into())),
            (
                "this is a long sentence, not a texture",
                HeadValue::Invalid("this is a long sentence, not a texture".into()),
            ),
        ];
        for (input, want) in cases {
            assert_eq!(classify(input), want, "{input:?}");
        }
    }

    #[test]
    fn a_texture_url_becomes_a_base64_value() {
        let HeadValue::Textures(t) = classify(
            "http://textures.minecraft.net/texture/9636dee806ba47a2c40e95b57a12f37de6c2e677f2160132a07e24eeffa6",
        ) else {
            panic!("not textures");
        };
        assert_eq!(t, TEXTURE);
    }

    #[test]
    fn base64_encoder_matches_known_vectors() {
        for (i, o) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64_encode(i.as_bytes()), o);
        }
    }

    #[test]
    fn uuid_ints_are_signed_parts() {
        assert_eq!(
            uuid_ints("069a79f4-44e9-4726-a5be-fca90e38aaf5"),
            Some([
                0x069a_79f4,
                0x44e9_4726,
                0xa5be_fca9_u32.cast_signed(),
                0x0e38_aaf5
            ])
        );
        assert_eq!(uuid_ints("nope"), None);
        assert_eq!(parse_uuid("069a79f4-44e9-4726-a5be-fca90e38aaf"), None);
        assert_eq!(parse_uuid("069a79f4x44e9-4726-a5be-fca90e38aaf5"), None);
        assert_eq!(parse_uuid("069a79f4-44e9-4726-a5be-fca90e38aaZ5"), None);
    }

    #[test]
    fn profile_snbt_per_kind() {
        assert_eq!(
            profile_snbt(&HeadValue::Name("d0by".into())).as_deref(),
            Some("{name:\"d0by\"}")
        );
        assert_eq!(
            profile_snbt(&HeadValue::Uuid(
                "00000000-0000-0000-0000-000000000001".into()
            ))
            .as_deref(),
            Some("{id:[I;0,0,0,1]}")
        );
        assert_eq!(
            profile_snbt(&HeadValue::Textures("abc".into())).as_deref(),
            Some("{properties:[{name:\"textures\",value:\"abc\"}]}")
        );
        assert_eq!(profile_snbt(&HeadValue::Empty), None);
        assert_eq!(profile_snbt(&HeadValue::HeadDb("1".into())), None);
        assert_eq!(profile_snbt(&HeadValue::Invalid("x".into())), None);
    }

    #[test]
    fn names_with_quotes_are_escaped() {
        assert_eq!(
            profile_snbt(&HeadValue::Name("a\"b".into())).as_deref(),
            Some("{name:\"a\\\"b\"}")
        );
    }

    #[test]
    fn heads_yml_flat_and_nested() {
        let flat = format!("1: {TEXTURE}\n'2': {TEXTURE}\nbad: short\n");
        let (t, w) = HeadTable::from_yaml(&flat);
        assert_eq!(t.get("1"), Some(TEXTURE));
        assert_eq!(t.get("2"), Some(TEXTURE));
        assert_eq!(t.len(), 2);
        assert_eq!(w.len(), 1);
        let nested = format!("heads:\n  7: {TEXTURE}\n");
        let (t, w) = HeadTable::from_yaml(&nested);
        assert_eq!(t.get(" 7 "), Some(TEXTURE));
        assert!(w.is_empty());
    }

    #[test]
    fn heads_yml_problems_are_warnings() {
        for bad in ["[1, 2]", "a: [1]", ": : :", "\t- x"] {
            let (t, w) = HeadTable::from_yaml(bad);
            assert!(t.is_empty(), "{bad}");
            assert!(!w.is_empty(), "{bad}");
        }
        let (t, w) = HeadTable::from_yaml("");
        assert!(t.is_empty() && w.is_empty());
        let (t, w) = HeadTable::from_yaml("# only a comment\n");
        assert!(t.is_empty() && w.is_empty());
    }

    #[test]
    fn heads_yml_is_case_insensitive_on_ids() {
        let (t, _) = HeadTable::from_yaml(&format!("Abc: {TEXTURE}\n"));
        assert_eq!(t.get("ABC"), Some(TEXTURE));
    }
}
