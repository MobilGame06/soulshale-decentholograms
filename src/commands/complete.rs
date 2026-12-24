//! Tab completion: what to suggest for one argument of one command. Pure over the registry and
//! the player directory; the SDK adapter calls [`arg`] from the suggestion callback of each node.

use super::spec::{ArgKind, CommandSpec, Group};
use super::{Env, find, find_general};
use crate::model::ClickType;

/// Action types offered after `addaction <hologram> <page> <type>`.
const ACTION_TYPES: [&str; 11] = [
    "MESSAGE:",
    "COMMAND:",
    "CONSOLE:",
    "CONNECT:",
    "TELEPORT:",
    "SOUND:",
    "PERMISSION:",
    "NEXT_PAGE",
    "PREV_PAGE",
    "PAGE:",
    "NONE",
];
const CONTENT_PREFIXES: [&str; 4] = ["#ICON:", "#HEAD:", "#SMALLHEAD:", "#ENTITY:"];

fn starting_with<I: IntoIterator<Item = String>>(items: I, partial: &str) -> Vec<String> {
    let p = partial.to_ascii_lowercase();
    let mut out: Vec<String> = items
        .into_iter()
        .filter(|i| i.to_ascii_lowercase().starts_with(&p))
        .collect();
    out.sort();
    out.dedup();
    out
}

fn numbers(n: usize, partial: &str) -> Vec<String> {
    let mut out: Vec<String> = (1..=n.min(10_000)).map(|i| i.to_string()).collect();
    out.retain(|i| i.starts_with(partial));
    out
}

/// The earlier argument of the kind `kind_of` (by position in `spec.args`).
fn earlier<'p>(
    spec: &CommandSpec,
    prior: &[&'p str],
    index: usize,
    pick: fn(&ArgKind) -> bool,
) -> Option<&'p str> {
    spec.args
        .iter()
        .take(index)
        .position(|a| pick(&a.kind))
        .and_then(|i| prior.get(i).copied())
}

/// Suggestions for argument `index` of `spec` given the words typed before it (`prior`) and
/// what is typed of it so far (`partial`; for a greedy argument the whole rest of the line).
/// Returns nothing when the sender may not use the command.
#[must_use]
pub fn arg(
    env: &Env<'_>,
    spec: &CommandSpec,
    index: usize,
    prior: &[&str],
    partial: &str,
) -> Vec<String> {
    if !env.allowed(spec) {
        return Vec::new();
    }
    if spec.group == Group::Displays {
        return display_words(env, spec, prior, partial);
    }
    let Some(a) = spec.args.get(index) else {
        return Vec::new();
    };
    let holo = || {
        earlier(spec, prior, index, |k| matches!(k, ArgKind::Hologram))
            .and_then(|n| env.registry.get(n))
    };
    let page = || {
        let h = holo()?;
        let tok = earlier(spec, prior, index, |k| matches!(k, ArgKind::Page))?;
        let n = tok.parse::<usize>().ok().filter(|n| *n >= 1)?;
        h.pages.get(n - 1).map(|_| (h.clone(), n - 1))
    };
    match a.kind {
        ArgKind::Hologram => starting_with(env.registry.names(), partial),
        // Only an admin can switch the page of another player; nobody else learns who is online.
        ArgKind::Player if !env.is_admin() => Vec::new(),
        ArgKind::Player => starting_with(env.players.online_names(), partial),
        ArgKind::Bool => starting_with(["true".to_owned(), "false".to_owned()], partial),
        ArgKind::Choice(list) => starting_with(list.iter().map(|s| (*s).to_owned()), partial),
        ArgKind::Int(..) if spec.name == "list" || a.name == "listPage" => {
            let total = match (spec.group, spec.name) {
                (Group::General, _) => env.registry.len(),
                (Group::Hologram, _) => page().map_or(0, |(h, p)| h.pages[p].lines.len()),
                _ => page().map_or(0, |(h, p)| {
                    let ct = earlier(spec, prior, index, |k| matches!(k, ArgKind::Choice(_)))
                        .and_then(ClickType::parse);
                    ct.and_then(|c| h.pages[p].actions.get(&c).map(Vec::len))
                        .unwrap_or(0)
                }),
            };
            numbers(total.div_ceil(super::cx::PER_PAGE), partial)
        }
        ArgKind::Page => holo().map_or_else(Vec::new, |h| numbers(h.pages.len(), partial)),
        ArgKind::Line => {
            page().map_or_else(Vec::new, |(h, p)| numbers(h.pages[p].lines.len(), partial))
        }
        ArgKind::ActionIndex => {
            let ct = earlier(spec, prior, index, |k| matches!(k, ArgKind::Choice(_)))
                .and_then(ClickType::parse);
            match (page(), ct) {
                (Some((h, p)), Some(c)) => {
                    numbers(h.pages[p].actions.get(&c).map_or(0, Vec::len), partial)
                }
                _ => Vec::new(),
            }
        }
        ArgKind::Coord(i) => holo().map_or_else(Vec::new, |h| {
            let v = [h.location.x, h.location.y, h.location.z][usize::from(i).min(2)];
            starting_with([v.to_string(), "~".to_owned()], partial)
        }),
        ArgKind::Content => content(env, partial),
        ArgKind::Text if spec.name == "addaction" => {
            if partial.contains(' ') || partial.contains(':') {
                Vec::new()
            } else {
                starting_with(ACTION_TYPES.iter().map(|s| (*s).to_owned()), partial)
            }
        }
        _ => Vec::new(),
    }
}

/// Completion of the display commands: they own the vocabulary of every word (attribute names,
/// values), so the words typed so far go to [`super::displays::suggest`].
fn display_words(env: &Env<'_>, spec: &CommandSpec, prior: &[&str], partial: &str) -> Vec<String> {
    let (head, last) = match partial.rfind(' ') {
        Some(i) => (&partial[..=i], &partial[i + 1..]),
        None => ("", partial),
    };
    let mut words: Vec<&str> = prior.to_vec();
    words.extend(head.split_whitespace());
    words.push(last);
    starting_with(super::displays::suggest(env, spec, &words), last)
        .into_iter()
        .map(|c| format!("{head}{c}"))
        .collect()
}

/// Completion inside line content: `#ICON:` style prefixes, then item or entity names. The
/// result replaces the whole `partial`, so it keeps the words before the last one.
fn content(env: &Env<'_>, partial: &str) -> Vec<String> {
    let (head, last) = match partial.rfind(' ') {
        Some(i) => (&partial[..=i], &partial[i + 1..]),
        None => ("", partial),
    };
    let words: Vec<&str> = head.split_whitespace().collect();
    let candidates: Vec<String> = match words.as_slice() {
        [] if last.starts_with('#') => CONTENT_PREFIXES.iter().map(|s| (*s).to_owned()).collect(),
        [first] => match first.to_ascii_uppercase().as_str() {
            "#ICON:" | "#HEAD:" | "#SMALLHEAD:" => env.host.item_names(),
            "#ENTITY:" => env.host.entity_names(),
            _ => Vec::new(),
        },
        [first, ..]
            if first.eq_ignore_ascii_case("#ICON:")
                && "!ENCHANTED".starts_with(&last.to_ascii_uppercase())
                && !last.is_empty() =>
        {
            vec!["!ENCHANTED".to_owned()]
        }
        _ => Vec::new(),
    };
    starting_with(candidates, last)
        .into_iter()
        .map(|c| format!("{head}{c}"))
        .collect()
}

/// Completion of a whole line (the text after the root word, the last word being completed).
/// Command words are offered only when the sender may use the command.
#[must_use]
pub fn line(env: &Env<'_>, text: &str) -> Vec<String> {
    let ends_with_space = text.ends_with(' ');
    let mut words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
    if ends_with_space || words.is_empty() {
        words.push("");
    }
    let partial = words.pop().unwrap_or("");
    let mut group = Group::General;
    let mut rest: &[&str] = &words;
    if let Some(first) = rest.first()
        && let Some(g) = Group::of_word(first).filter(|g| *g != Group::General)
    {
        group = g;
        rest = &rest[1..];
    }
    let Some(word) = rest.first() else {
        // completing the command word itself
        let mut out: Vec<String> = Vec::new();
        for s in super::specs().filter(|s| s.group == group && env.allowed(s)) {
            out.push(s.name.to_owned());
            out.extend(s.aliases.iter().map(|a| (*a).to_owned()));
        }
        if group == Group::General {
            for g in Group::ALL
                .iter()
                .filter(|g| **g != Group::General && env.group_allowed(**g))
            {
                out.extend(g.words().iter().map(|w| (*w).to_owned()));
            }
        }
        return starting_with(out, partial);
    };
    let spec = if group == Group::General {
        find_general(word)
    } else {
        find(group, word)
    };
    let Some(spec) = spec else {
        return Vec::new();
    };
    let prior = &rest[1..];
    if spec.group == Group::Displays {
        return arg(env, spec, prior.len(), prior, partial);
    }
    // A greedy last argument swallows the rest of the line.
    let last_index = spec.args.len().saturating_sub(1);
    let greedy = spec
        .args
        .get(last_index)
        .is_some_and(|a| matches!(a.kind, ArgKind::Text | ArgKind::Content));
    if greedy && prior.len() >= last_index {
        let mut tail = prior[last_index..].join(" ");
        if !tail.is_empty() {
            tail.push(' ');
        }
        tail.push_str(partial);
        return arg(env, spec, last_index, &prior[..last_index], &tail);
    }
    arg(env, spec, prior.len(), prior, partial)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::cx::testing::Fixture;

    fn c(f: &Fixture, text: &str) -> Vec<String> {
        line(&f.env(&|_| true), text)
    }

    #[test]
    fn command_words() {
        let f = Fixture::new();
        let out = c(&f, "hologram cr");
        assert_eq!(out, vec!["create"]);
        assert!(c(&f, "l").contains(&"list".to_owned()));
        assert!(c(&f, "").contains(&"hologram".to_owned()));
        assert!(c(&f, "ho").contains(&"holo".to_owned()));
        // not allowed: nothing but the permitted words
        let env_less = |n: &str| n == "dh.command.list";
        let env = f.env(&env_less);
        assert_eq!(line(&env, "li"), vec!["list"]);
        assert!(line(&env, "re").is_empty());
    }

    #[test]
    fn hologram_names_pages_and_lines() {
        let f = Fixture::new().with_holo("shop").with_holo("spawn");
        assert_eq!(c(&f, "hologram delete s"), vec!["shop", "spawn"]);
        assert_eq!(c(&f, "hologram delete SH"), vec!["shop"]);
        assert_eq!(c(&f, "lines set shop "), vec!["1"]);
        assert_eq!(c(&f, "lines set shop 1 "), vec!["1", "2", "3"]);
        assert_eq!(c(&f, "lines set shop 1 2"), vec!["2"]);
        assert!(c(&f, "lines set nope 1 ").is_empty());
        assert!(c(&f, "lines set shop 9 ").is_empty());
        assert_eq!(c(&f, "lines swap shop 1 1 "), vec!["1", "2", "3"]);
        assert_eq!(c(&f, "hologram align shop x "), vec!["shop", "spawn"]);
        assert_eq!(c(&f, "hologram align shop f"), vec!["FACE", "FACING"]);
    }

    #[test]
    fn fixed_choices_and_booleans() {
        let f = Fixture::new().with_holo("shop");
        assert_eq!(c(&f, "hologram downorigin shop t"), vec!["true"]);
        assert_eq!(c(&f, "hologram addflag shop disable_a").len(), 2);
        assert_eq!(
            c(&f, "pages actions shop 1 sh"),
            vec!["SHIFT_LEFT", "SHIFT_RIGHT"]
        );
        assert_eq!(c(&f, "hologram setfacing shop N"), vec!["NORTH"]);
        assert_eq!(c(&f, "pages switch shop 1 b"), vec!["Bob"]);
    }

    #[test]
    fn coordinates() {
        let f = Fixture::new().with_holo("shop");
        assert_eq!(c(&f, "hologram move shop "), vec!["1.5", "~"]);
        assert_eq!(c(&f, "hologram move shop 1 7"), vec!["70"]);
        assert_eq!(c(&f, "hologram move shop 1 70 ~"), vec!["~"]);
    }

    #[test]
    fn action_indexes_and_types() {
        let f = Fixture::new().with_holo("shop");
        let _ = f.run("pages addaction shop 1 LEFT MESSAGE:a");
        let _ = f.run("pages addaction shop 1 LEFT MESSAGE:b");
        assert_eq!(c(&f, "pages removeaction shop 1 left "), vec!["1", "2"]);
        assert!(c(&f, "pages removeaction shop 1 right ").is_empty());
        assert_eq!(c(&f, "pages addaction shop 1 LEFT ME"), vec!["MESSAGE:"]);
        assert!(c(&f, "pages addaction shop 1 LEFT MESSAGE:h").is_empty());
        assert_eq!(c(&f, "pages actions shop 1 left "), vec!["1"]);
    }

    #[test]
    fn content_completion() {
        let f = Fixture::new().with_holo("shop");
        assert_eq!(
            c(&f, "lines add shop 1 #"),
            vec!["#ENTITY:", "#HEAD:", "#ICON:", "#SMALLHEAD:"]
        );
        assert_eq!(
            c(&f, "lines add shop 1 #ICON: ST"),
            vec!["#ICON: STICK", "#ICON: STONE"]
        );
        assert_eq!(
            c(&f, "lines add shop 1 #entity: c"),
            vec!["#entity: COW", "#entity: CREEPER"]
        );
        assert_eq!(
            c(&f, "lines add shop 1 #ICON: STONE !en"),
            vec!["#ICON: STONE !ENCHANTED"]
        );
        assert!(c(&f, "lines add shop 1 hello wor").is_empty());
    }

    #[test]
    fn list_pages() {
        let mut f = Fixture::new();
        for i in 0..16 {
            f = f.with_holo(&format!("h{i:02}"));
        }
        assert_eq!(c(&f, "list "), vec!["1", "2"]);
        assert_eq!(c(&f, "list 2"), vec!["2"]);
    }

    #[test]
    fn nothing_without_permission() {
        let f = Fixture::new().with_holo("shop");
        let none = |_: &str| false;
        assert!(line(&f.env(&none), "hologram delete ").is_empty());
        let only = |n: &str| n == "dh.command.holograms.delete";
        assert_eq!(line(&f.env(&only), "hologram delete "), vec!["shop"]);
        assert!(line(&f.env(&only), "hologram rename ").is_empty());
    }
}
