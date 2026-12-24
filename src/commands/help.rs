//! The help pages: `/dh help` and `/dh <group> help`. They list the commands the sender may
//! use, each with its usage and a one-line description, then the aliases of the command word.

use super::cx::Cx;
use super::spec::{CommandSpec, Group, ROOTS, SHORTCUTS};
use super::{find, specs};

fn entry(cx: &mut Cx<'_, '_>, spec: &CommandSpec) {
    cx.say("command.help_line", &[&spec.usage(), spec.summary]);
}

fn footer(cx: &mut Cx<'_, '_>, words: &[&str]) {
    cx.blank();
    cx.say("command.help_aliases", &[&words.join(", ")]);
    cx.blank();
}

/// `/dh help`: the general commands, the shortcuts and the help command of each group.
pub fn general(cx: &mut Cx<'_, '_>) {
    cx.blank();
    cx.say("command.help_header", &[]);
    cx.say("command.help_general", &[]);
    cx.blank();
    let env = cx.env;
    for s in specs().filter(|s| s.group == Group::General && env.allowed(s)) {
        entry(cx, s);
    }
    for name in SHORTCUTS {
        if let Some(s) = find(Group::Hologram, name).filter(|s| env.allowed(s)) {
            entry(cx, s);
        }
    }
    for g in [Group::Lines, Group::Pages] {
        if let Some(s) = find(g, "help").filter(|s| env.allowed(s)) {
            entry(cx, s);
        }
    }
    if let Some(s) = find(Group::Hologram, "help").filter(|s| env.allowed(s)) {
        entry(cx, s);
    }
    footer(cx, &ROOTS.iter().rev().copied().collect::<Vec<_>>());
}

/// `/dh hologram help`, `/dh lines help`, `/dh pages help`.
pub fn group(cx: &mut Cx<'_, '_>, group: Group) {
    let (title, subtitle) = match group {
        Group::Lines => ("command.help_lines_title", "command.help_lines"),
        Group::Pages => ("command.help_pages_title", "command.help_pages"),
        _ => ("command.help_holograms_title", "command.help_holograms"),
    };
    cx.blank();
    cx.say(title, &[]);
    cx.say(subtitle, &[]);
    cx.blank();
    let env = cx.env;
    for s in specs().filter(|s| s.group == group && env.allowed(s)) {
        entry(cx, s);
    }
    footer(cx, group.words());
}

#[cfg(test)]
mod tests {
    use crate::commands::cx::testing::{Fixture, has};

    #[test]
    fn general_help_lists_what_the_sender_may_use() {
        let f = Fixture::new();
        let only_help = f.run_as(&|n| n == "dh.command.help", "help");
        assert!(has(&only_help, "/dh help"));
        assert!(!has(&only_help, "/dh reload"));
        assert!(!has(&only_help, "/dh create"));
        let admin = f.run_as(&|n| n == "dh.admin", "help");
        for needle in [
            "/dh reload",
            "/dh list",
            "/dh hologram create",
            "/dh lines help",
            "/dh pages help",
            "/dh version",
        ] {
            assert!(has(&admin, needle), "{needle}");
        }
        assert!(has(
            &admin,
            "Aliases: &bdecentholograms, holograms, hologram, holo, dh"
        ));
    }

    #[test]
    fn group_help_lists_the_group() {
        let f = Fixture::new();
        let lines = f.run("lines help");
        assert!(has(&lines, "HELP (LINES)"));
        assert!(has(&lines, "/dh lines add <hologram> <page> [content]"));
        assert!(!has(&lines, "/dh pages add"));
        let pages = f.run("p ?");
        assert!(has(&pages, "HOLOGRAM PAGES HELP"));
        assert!(has(&pages, "/dh pages addaction"));
        let holo = f.run("hologram help");
        assert!(has(
            &holo,
            "/dh hologram create <name> [-l:world:x:y:z] [--center] [content]"
        ));
        assert!(has(&holo, "Aliases: &bhologram, holograms, holo, h"));
    }

    #[test]
    fn group_help_respects_permissions() {
        let f = Fixture::new();
        let out = f.run_as(
            &|n| n == "dh.command.lines.help" || n == "dh.command.lines.add",
            "lines help",
        );
        assert!(has(&out, "/dh lines add"));
        assert!(!has(&out, "/dh lines set"));
    }
}
