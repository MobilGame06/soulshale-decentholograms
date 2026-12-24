//! The update checker, pure part: version comparison, the release URL and reading the answer of
//! the GitHub releases API. The network call itself lives in `host/provider.rs` and only runs
//! when `update-checker: true` is set in `config.yml` (it is off by default).

use std::cmp::Ordering;

/// The repository the checker asks (`owner/name`).
pub const UPDATE_REPO: &str = "MobilGame06/soulshale-decentholograms";

/// The URL of the latest release of [`UPDATE_REPO`].
#[must_use]
pub fn latest_release_url() -> String {
    format!("https://api.github.com/repos/{UPDATE_REPO}/releases/latest")
}

/// The page to download from.
#[must_use]
pub fn releases_page() -> String {
    format!("https://github.com/{UPDATE_REPO}/releases/latest")
}

/// A parsed version: numeric core and an optional pre-release tail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    core: Vec<u64>,
    pre: Vec<String>,
}

impl Version {
    /// Parses `1.2.3`, `v1.2.3`, `1.2.3-beta.4`, `1.2.3+build`. Anything without a leading
    /// number is refused.
    #[must_use]
    pub fn parse(text: &str) -> Option<Version> {
        let t = text.trim();
        let t = t.strip_prefix(['v', 'V']).unwrap_or(t);
        let t = t.split('+').next().unwrap_or(t);
        let (core, pre) = match t.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (t, None),
        };
        let core: Option<Vec<u64>> = core.split('.').map(|p| p.parse().ok()).collect();
        let core = core?;
        if core.is_empty() {
            return None;
        }
        let pre = pre
            .map(|p| p.split('.').map(str::to_owned).collect())
            .unwrap_or_default();
        Some(Version { core, pre })
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let n = self.core.len().max(other.core.len());
        for i in 0..n {
            let a = self.core.get(i).copied().unwrap_or(0);
            let b = other.core.get(i).copied().unwrap_or(0);
            match a.cmp(&b) {
                Ordering::Equal => {}
                o => return o,
            }
        }
        match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => compare_pre(&self.pre, &other.pre),
        }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn compare_pre(a: &[String], b: &[String]) -> Ordering {
    for (x, y) in a.iter().zip(b) {
        let o = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(x), Ok(y)) => x.cmp(&y),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => x.cmp(y),
        };
        if o != Ordering::Equal {
            return o;
        }
    }
    a.len().cmp(&b.len())
}

/// Whether `latest` is a newer version than `current`. Unparsable input is never newer.
#[must_use]
pub fn is_newer(current: &str, latest: &str) -> bool {
    match (Version::parse(current), Version::parse(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

/// Reads the value of `"tag_name"` from the JSON answer of the releases API, without a JSON
/// parser: finds the key, skips `:` and whitespace, reads the string up to its closing quote
/// (handling `\"` and `\\`).
#[must_use]
pub fn tag_name(json: &str) -> Option<String> {
    let key = json.find("\"tag_name\"")?;
    let rest = json[key + "\"tag_name\"".len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return (!out.is_empty()).then_some(out),
            '\\' => out.push(chars.next()?),
            c => out.push(c),
        }
        if out.len() > 64 {
            return None;
        }
    }
    None
}

/// The newer version in an API answer, if there is one.
#[must_use]
pub fn newer_release(current: &str, api_answer: &str) -> Option<String> {
    let tag = tag_name(api_answer)?;
    // The tag is shown to admins and written to the log: only version characters pass, so no
    // colour code, control character or line break of a hostile answer reaches either.
    if !tag
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'))
    {
        return None;
    }
    is_newer(current, &tag).then(|| tag.trim_start_matches(['v', 'V']).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparison_table() {
        for (current, latest, newer) in [
            ("1.0.0", "1.0.1", true),
            ("1.0.0", "1.0.0", false),
            ("1.0.1", "1.0.0", false),
            ("1.9.0", "1.10.0", true),
            ("0.1.0", "v1.0.0", true),
            ("1.0", "1.0.0", false),
            ("1.0", "1.0.1", true),
            ("1.0.0-beta.1", "1.0.0", true),
            ("1.0.0", "1.0.0-beta.1", false),
            ("1.0.0-beta.1", "1.0.0-beta.2", true),
            ("1.0.0-beta.9", "1.0.0-beta.10", true),
            ("1.0.0-alpha", "1.0.0-beta", true),
            ("1.0.0+build5", "1.0.0", false),
            ("1.0.0", "garbage", false),
            ("garbage", "1.0.0", false),
            ("1.0.0", "", false),
            ("1.0.0", "1..0", false),
            ("2.0.0", "1.99.99", false),
        ] {
            assert_eq!(is_newer(current, latest), newer, "{current} -> {latest}");
        }
    }

    #[test]
    fn parse_variants() {
        assert!(Version::parse("v1.2.3").is_some());
        assert!(Version::parse(" V1.2.3-rc.1+x ").is_some());
        assert!(Version::parse("1.x").is_none());
        assert!(Version::parse("").is_none());
        assert!(Version::parse("-1").is_none());
        assert_eq!(
            Version::parse("1.2").cmp(&Version::parse("1.2.0")),
            Ordering::Equal
        );
    }

    #[test]
    fn tag_names_are_read_from_json() {
        let json = r#"{"url":"x","tag_name": "v1.2.0","name":"One"}"#;
        assert_eq!(tag_name(json).as_deref(), Some("v1.2.0"));
        assert_eq!(tag_name(r#"{"tag_name":"a\"b"}"#).as_deref(), Some("a\"b"));
        assert_eq!(tag_name(r#"{"tag_name":null}"#), None);
        assert_eq!(tag_name(r#"{"tag_name":""}"#), None);
        assert_eq!(tag_name(r#"{"tag_name":"unterminated"#), None);
        assert_eq!(tag_name(""), None);
        assert_eq!(tag_name(r#"{"message":"Not Found"}"#), None);
        let long = format!("{{\"tag_name\":\"{}\"}}", "9".repeat(200));
        assert_eq!(tag_name(&long), None);
    }

    #[test]
    fn newer_release_strips_the_v() {
        let json = r#"{"tag_name":"v1.2.0"}"#;
        assert_eq!(newer_release("1.1.0", json).as_deref(), Some("1.2.0"));
        assert_eq!(newer_release("1.2.0", json), None);
        assert_eq!(newer_release("1.3.0", json), None);
        assert_eq!(newer_release("1.0.0", "not json"), None);
    }

    #[test]
    fn urls() {
        assert!(latest_release_url().starts_with("https://api.github.com/repos/"));
        assert!(releases_page().ends_with("/releases/latest"));
    }
}
