//! Text substitution steps of the line pipeline: custom replacements, the built-in tokens
//! (`{player}`, `{page}`, `{pages}`) and a guard around the host placeholder call.

use super::format::PlaceholderResolver;
use crate::model::PlayerId;

/// Applies `custom-replacements` in order (plain string replace; an empty token is skipped).
#[must_use]
pub fn apply_replacements(text: &str, replacements: &[(String, String)]) -> String {
    let mut out = text.to_owned();
    for (from, to) in replacements {
        if !from.is_empty() && out.contains(from.as_str()) {
            out = out.replace(from.as_str(), to);
        }
    }
    out
}

/// Replaces `{player}`, `{page}` and `{pages}`.
#[must_use]
pub fn apply_builtins(text: &str, player_name: &str, page: usize, pages: usize) -> String {
    if !text.contains('{') {
        return text.to_owned();
    }
    // One pass, so a player name that looks like a token is not expanded again.
    let mut out = String::with_capacity(text.len() + 8);
    let mut rest = text;
    while let Some(pos) = rest.find('{') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        if let Some(t) = tail.strip_prefix("{player}") {
            out.push_str(player_name);
            rest = t;
        } else if let Some(t) = tail.strip_prefix("{pages}") {
            out.push_str(&pages.to_string());
            rest = t;
        } else if let Some(t) = tail.strip_prefix("{page}") {
            out.push_str(&page.to_string());
            rest = t;
        } else {
            out.push('{');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Whether the text has a host placeholder (`%...%`) or a built-in token.
#[must_use]
pub fn contains_placeholders(text: &str) -> bool {
    text.contains("{player}")
        || text.contains("{page}")
        || text.contains("{pages}")
        || text.match_indices('%').nth(1).is_some()
}

/// Whether the text could hold a host placeholder (two `%`).
#[must_use]
pub fn may_hold_host_placeholder(text: &str) -> bool {
    text.match_indices('%').nth(1).is_some()
}

/// A [`PlaceholderResolver`] over a function. The function gets only text with two or more `%`
/// and returns `None` when the host call failed; the original text is kept then (like the
/// original, which logs the exception and keeps the string).
pub struct GuardedResolver<F> {
    call: F,
}

impl<F> GuardedResolver<F>
where
    F: Fn(Option<PlayerId>, &str) -> Option<String> + Send + Sync,
{
    /// Wraps `call`.
    #[must_use]
    pub fn new(call: F) -> GuardedResolver<F> {
        GuardedResolver { call }
    }
}

impl<F> std::fmt::Debug for GuardedResolver<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GuardedResolver")
    }
}

impl<F> PlaceholderResolver for GuardedResolver<F>
where
    F: Fn(Option<PlayerId>, &str) -> Option<String> + Send + Sync,
{
    fn resolve(&self, viewer: Option<PlayerId>, text: &str) -> String {
        if !may_hold_host_placeholder(text) {
            return text.to_owned();
        }
        (self.call)(viewer, text).unwrap_or_else(|| text.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn r(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    }

    #[test]
    fn replacements_in_order() {
        let t = r(&[("[x]", "#"), ("#", "!")]);
        assert_eq!(apply_replacements("a[x]", &t), "a!");
        assert_eq!(apply_replacements("", &t), "");
        assert_eq!(apply_replacements("plain", &[]), "plain");
    }

    #[test]
    fn default_style_tokens() {
        let t = r(&[("[x]", "█"), ("[,,]", "▒"), ("[,]", "░")]);
        assert_eq!(apply_replacements("[x][x][,,][,]", &t), "██▒░");
    }

    #[test]
    fn empty_token_and_self_containing_value() {
        let t = r(&[("", "boom"), ("a", "aa")]);
        assert_eq!(apply_replacements("ab", &t), "aab");
    }

    #[test]
    fn unicode_and_huge() {
        let t = r(&[("é", "e")]);
        assert_eq!(apply_replacements("éé€", &t), "ee€");
        let big = "[x]".repeat(100_000);
        let out = apply_replacements(&big, &r(&[("[x]", "█")]));
        assert_eq!(out.chars().count(), 100_000);
    }

    #[test]
    fn builtins() {
        assert_eq!(
            apply_builtins("{player} {page}/{pages} {other}", "Steve", 2, 10),
            "Steve 2/10 {other}"
        );
        assert_eq!(apply_builtins("no braces", "S", 1, 1), "no braces");
        assert_eq!(apply_builtins("{player}{player}", "é", 1, 1), "éé");
        // A name that looks like a token is not expanded again.
        assert_eq!(
            apply_builtins("{player} {page}", "{page}", 3, 4),
            "{page} 3"
        );
    }

    #[test]
    fn detection() {
        assert!(contains_placeholders("%a_b%"));
        assert!(contains_placeholders("hi {player}"));
        assert!(contains_placeholders("{page}"));
        assert!(!contains_placeholders("100% sure"));
        assert!(!contains_placeholders(""));
        assert!(may_hold_host_placeholder("%a%"));
        assert!(!may_hold_host_placeholder("{player}"));
    }

    #[test]
    fn guarded_resolver() {
        let calls = AtomicUsize::new(0);
        let g = GuardedResolver::new(|_, t: &str| {
            calls.fetch_add(1, Ordering::SeqCst);
            if t.contains("boom") {
                None
            } else {
                Some(t.replace("%x%", "X"))
            }
        });
        assert_eq!(g.resolve(None, "plain"), "plain");
        assert_eq!(g.resolve(None, "50% off"), "50% off");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(g.resolve(Some(PlayerId(1)), "a %x% b"), "a X b");
        assert_eq!(g.resolve(None, "%boom% %x%"), "%boom% %x%");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
}
