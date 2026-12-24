//! Edge-case tests of the phrase table and the permission expansion (audit area D).

use crate::lang::{Lang, fill};
use crate::perms::{self, ADMIN, COMMAND, grants, has};

#[test]
fn fill_table() {
    let cases: &[(&str, &[&str], &str)] = &[
        ("", &[], ""),
        ("%", &["a"], "%"),
        ("%%s", &["a"], "%a"),
        ("%s%s%s", &["a", "b"], "ab%s"),
        ("%1$s%1$s", &["ab"], "abab"),
        ("%0$s", &["a"], "%0$s"),
        ("%$s", &["a"], "%$s"),
        ("%1$", &["a"], "%1$"),
        ("%1$x", &["a"], "%1$x"),
        ("%99999999999999999999$s", &["a"], "%99999999999999999999$s"),
        ("%2$s %1$s", &["a", "b"], "b a"),
        ("\u{e9}%s\u{1f600}", &["\u{e9}"], "\u{e9}\u{e9}\u{1f600}"),
        ("%s", &["%s"], "%s"),
        ("%1$s %s", &["%2$s", "x"], "%2$s %2$s"),
        ("100% sure %s", &["x"], "100% sure x"),
        ("{prefix}", &["x"], "{prefix}"),
    ];
    for (text, args, want) in cases {
        assert_eq!(fill(text, args), *want, "{text:?}");
    }
}

#[test]
fn arguments_are_never_expanded_again() {
    let lang = Lang::default();
    for hostile in ["%1$s", "%s", "{prefix}", "&c%2$s", "\u{a7}4x"] {
        let out = lang.format("hologram.invalid_name", &[hostile]);
        assert_eq!(out.matches(hostile).count(), 1, "{hostile}: {out}");
    }
    // a missing key shows itself, with no panic for odd keys
    assert_eq!(lang.format("no.such.key", &["a"]), "no.such.key");
    assert_eq!(lang.format("", &[]), "");
}

#[test]
fn a_hostile_lang_file_cannot_panic_the_formatter() {
    for text in [
        "",
        "prefix: '%s %1$s {prefix}'",
        "'hologram.created': '%1$s%2$s%3$s%99$s'",
        "- a\n- b",
        "just text",
        "hologram:\n  created: 5\n  deleted: ~",
        "prefix: \"\\u00e9\"",
    ] {
        let (lang, _) = Lang::from_yaml(text);
        for key in [
            "hologram.created",
            "hologram.deleted",
            "no_perm",
            "command.usage",
        ] {
            let _ = lang.format(key, &["x"]);
            let _ = lang.format(key, &[]);
        }
    }
    let (lang, warnings) = Lang::from_yaml("prefix: '{prefix}'\nno_perm: '{prefix}x'");
    assert!(warnings.is_empty());
    // the prefix is not expanded recursively
    assert_eq!(lang.format("no_perm", &[]), "{prefix}x");
}

#[test]
fn permission_expansion_never_grants_across_groups_or_by_prefix() {
    let only = |n: &'static str| move |x: &str| x == n;
    let nodes: Vec<String> = perms::all_nodes().into_iter().map(|n| n.node).collect();
    for node in nodes.iter().filter(|n| n.starts_with("dh.command.")) {
        assert!(has(&only("dh.admin"), node), "{node}");
        assert!(has(&only("dh.command"), node), "{node}");
        // the node itself always grants it, and the grant list ends with the admin node
        let g = grants(node);
        assert_eq!(g.first().map(String::as_str), Some(node.as_str()));
        assert!(g.iter().any(|n| n == ADMIN));
        assert!(g.iter().any(|n| n == COMMAND));
        // a sibling leaf never grants it
        for other in nodes
            .iter()
            .filter(|o| o.starts_with("dh.command.") && *o != node)
        {
            let is_ancestor = node.starts_with(&format!("{other}."))
                || (other.starts_with("dh.command.hologram")
                    && node.starts_with("dh.command.hologram")
                    && node
                        .replacen(".holograms", ".hologram", 1)
                        .starts_with(&format!("{other}."))
                    || node
                        .replacen(".hologram.", ".holograms.", 1)
                        .starts_with(&format!("{other}.")))
                || node.replacen(".holograms.", ".hologram.", 1) == **other
                || node.replacen(".hologram.", ".holograms.", 1) == **other;
            if !is_ancestor && !g.contains(other) {
                assert!(
                    !has(&|x: &str| x == other, node),
                    "{other} must not grant {node}"
                );
            }
        }
    }
    // look-alikes
    for bad in [
        "dh.command.holograms2",
        "dh.command.hologram.",
        "dh.command.holograms.create.x",
        "dh.commandx",
        "DH.COMMAND",
    ] {
        for node in [
            "dh.command.holograms.create",
            "dh.command.reload",
            "dh.command.lines.add",
        ] {
            assert!(!has(&|x: &str| x == bad, node), "{bad} grants {node}");
        }
    }
}

#[test]
fn nodes_outside_dh_only_grant_themselves() {
    for node in [
        "",
        "x",
        "dh",
        "dh.admin.x",
        "other.dh.command.reload",
        "dh.default",
    ] {
        let g = grants(node);
        assert!(g.contains(&node.to_owned()));
        assert!(!g.iter().any(|n| n == COMMAND && node != COMMAND), "{node}");
    }
}
