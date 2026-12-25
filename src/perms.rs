//! Permission nodes (FEATURES 2) and the permission rule of the original.
//!
//! The host has no parent/child inheritance for nodes registered by plugins, so [`has`]
//! expands it: `dh.admin`, then `dh.command`, then the group node, then the node itself. The
//! wiki spells the group `hologram`, the plugin file `holograms`; both spellings are accepted
//! and both are registered.

/// Default of a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeDefault {
    /// Everybody.
    True,
    /// Operators only.
    Op,
}

/// A permission node to register.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermNode {
    /// The node.
    pub node: String,
    /// Its default.
    pub default: NodeDefault,
}

/// Everything allowed.
pub const ADMIN: &str = "dh.admin";
/// Default permission, children `dh.command.decentholograms` and `dh.command.version`.
pub const DEFAULT: &str = "dh.default";
/// All command nodes.
pub const COMMAND: &str = "dh.command";
/// The node that opens the web editor (Soul2Web checks it too).
pub const EDITOR_NODE: &str = "dh.command.editor";

/// Single command nodes below `dh.command`.
const SINGLE: &[&str] = &["reload", "list", "help", "convert", "editor"];

/// `(group, sub nodes)` below `dh.command`.
pub const GROUPS: &[(&str, &[&str])] = &[
    (
        "features",
        &["list", "info", "enable", "disable", "reload", "help"],
    ),
    (
        "holograms",
        &[
            "update",
            "align",
            "center",
            "clone",
            "create",
            "delete",
            "disable",
            "setdisplayrange",
            "downorigin",
            "enable",
            "setfacing",
            "addflag",
            "removeflag",
            "help",
            "info",
            "lines",
            "movehere",
            "move",
            "near",
            "setpermission",
            "teleport",
            "setupdateinterval",
            "setupdaterange",
            "rename",
        ],
    ),
    (
        "lines",
        &[
            "add",
            "align",
            "edit",
            "addflag",
            "removeflag",
            "height",
            "help",
            "info",
            "insert",
            "offsetx",
            "offsetz",
            "setpermission",
            "remove",
            "set",
            "swap",
            "setfacing",
        ],
    ),
    (
        "pages",
        &[
            "help",
            "add",
            "insert",
            "remove",
            "swap",
            "switch",
            "actions",
            "clearactions",
            "addaction",
            "removeaction",
        ],
    ),
    (
        "displays",
        &[
            "help",
            "create",
            "delete",
            "move",
            "rename",
            "clone",
            "enable",
            "disable",
            "displayrange",
            "updateinterval",
            "attribute",
            "resetattribute",
            "listattributes",
            "center",
            "movehere",
            "teleport",
            "facing",
            "list",
            "nearby",
            "setblock",
            "setitem",
            "text.addline",
            "text.insertline",
            "text.removeline",
            "text.setline",
            "text.swaplines",
        ],
    ),
    ("profiler", &["help", "start", "stop", "reset", "stats"]),
];

/// The wiki spelling of the hologram group.
const WIKI_HOLOGRAM: &str = "hologram";
const SOURCE_HOLOGRAM: &str = "holograms";

/// Every node to register, in a stable order, without duplicates.
#[must_use]
pub fn all_nodes() -> Vec<PermNode> {
    let op = |n: String| PermNode {
        node: n,
        default: NodeDefault::Op,
    };
    let mut out = vec![
        op(ADMIN.to_owned()),
        PermNode {
            node: DEFAULT.to_owned(),
            default: NodeDefault::True,
        },
        op(COMMAND.to_owned()),
        PermNode {
            node: "dh.command.decentholograms".to_owned(),
            default: NodeDefault::True,
        },
        PermNode {
            node: "dh.command.version".to_owned(),
            default: NodeDefault::True,
        },
    ];
    out.extend(SINGLE.iter().map(|s| op(format!("{COMMAND}.{s}"))));
    for (group, subs) in GROUPS {
        out.push(op(format!("{COMMAND}.{group}")));
        out.extend(subs.iter().map(|s| op(format!("{COMMAND}.{group}.{s}"))));
        if *group == SOURCE_HOLOGRAM {
            out.push(op(format!("{COMMAND}.{WIKI_HOLOGRAM}")));
            out.extend(
                subs.iter()
                    .map(|s| op(format!("{COMMAND}.{WIKI_HOLOGRAM}.{s}"))),
            );
        }
    }
    out
}

/// The nodes that grant `node`, most specific first: the node, its wiki/source twin, the group
/// nodes above it, `dh.command` and `dh.admin`. Nodes outside `dh.` give only themselves.
#[must_use]
pub fn grants(node: &str) -> Vec<String> {
    let mut out = vec![node.to_owned()];
    if !node.starts_with("dh.command") {
        if node == "dh.command" {
            out.push(ADMIN.to_owned());
        }
        return out;
    }
    let twin = |n: &str| {
        let parts: Vec<&str> = n.split('.').collect();
        match parts.get(2) {
            Some(&WIKI_HOLOGRAM) => Some(n.replacen(".hologram", ".holograms", 1)),
            Some(&SOURCE_HOLOGRAM) => Some(n.replacen(".holograms", ".hologram", 1)),
            _ => None,
        }
    };
    let mut current = node.to_owned();
    loop {
        if let Some(t) = twin(&current) {
            out.push(t);
        }
        match current.rsplit_once('.') {
            Some((parent, _)) if parent.len() >= COMMAND.len() => {
                current = parent.to_owned();
                out.push(current.clone());
            }
            _ => break,
        }
    }
    if node == "dh.command.version" || node == "dh.command.decentholograms" {
        out.push(DEFAULT.to_owned());
    }
    out.push(ADMIN.to_owned());
    let mut seen = std::collections::HashSet::new();
    out.retain(|n| seen.insert(n.clone()));
    out
}

/// Whether the holder has `node` or any node that grants it. `check` answers a single node
/// (`Player::has_permission`).
pub fn has(check: &dyn Fn(&str) -> bool, node: &str) -> bool {
    grants(node).iter().any(|n| check(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_has_no_duplicates_and_the_right_defaults() {
        let nodes = all_nodes();
        let mut names: Vec<_> = nodes.iter().map(|n| n.node.as_str()).collect();
        names.sort_unstable();
        let n = names.len();
        names.dedup();
        assert_eq!(names.len(), n);
        let get = |x: &str| nodes.iter().find(|p| p.node == x).map(|p| p.default);
        assert_eq!(get("dh.default"), Some(NodeDefault::True));
        assert_eq!(get("dh.command.version"), Some(NodeDefault::True));
        assert_eq!(get("dh.command.reload"), Some(NodeDefault::Op));
        assert_eq!(get("dh.command.holograms.create"), Some(NodeDefault::Op));
        assert_eq!(get("dh.command.hologram.create"), Some(NodeDefault::Op));
        assert_eq!(
            get("dh.command.displays.text.addline"),
            Some(NodeDefault::Op)
        );
    }

    #[test]
    fn grants_expand_groups() {
        let g = grants("dh.command.holograms.create");
        assert_eq!(
            g,
            vec![
                "dh.command.holograms.create",
                "dh.command.hologram.create",
                "dh.command.holograms",
                "dh.command.hologram",
                "dh.command",
                "dh.admin",
            ]
        );
        assert_eq!(grants("my.custom.node"), vec!["my.custom.node"]);
        assert_eq!(grants("dh.command"), vec!["dh.command", "dh.admin"]);
    }

    #[test]
    fn has_uses_the_expansion() {
        let only = |n: &'static str| move |x: &str| x == n;
        assert!(has(&only("dh.admin"), "dh.command.reload"));
        assert!(has(&only("dh.command"), "dh.command.reload"));
        assert!(has(&only("dh.command.lines"), "dh.command.lines.add"));
        assert!(has(
            &only("dh.command.hologram"),
            "dh.command.holograms.move"
        ));
        assert!(!has(&only("dh.command.lines"), "dh.command.pages.add"));
        assert!(!has(&only("dh.command.reload"), "dh.command.list"));
    }

    #[test]
    fn default_node_grants_version_and_the_base_command() {
        let only = |n: &'static str| move |x: &str| x == n;
        assert!(has(&only("dh.default"), "dh.command.version"));
        assert!(has(&only("dh.default"), "dh.command.decentholograms"));
        assert!(!has(&only("dh.default"), "dh.command.reload"));
        assert!(!has(&only("dh.default"), "dh.command.holograms.create"));
    }

    #[test]
    fn both_hologram_spellings_grant_each_other() {
        let only = |n: &'static str| move |x: &str| x == n;
        assert!(has(
            &only("dh.command.hologram.create"),
            "dh.command.holograms.create"
        ));
        assert!(has(
            &only("dh.command.holograms.create"),
            "dh.command.hologram.create"
        ));
        assert!(has(
            &only("dh.command.hologram"),
            "dh.command.holograms.near"
        ));
        assert!(!has(
            &only("dh.command.hologram.create"),
            "dh.command.holograms.delete"
        ));
    }

    #[test]
    fn nested_display_text_nodes() {
        assert!(has(
            &|n: &str| n == "dh.command.displays",
            "dh.command.displays.text.addline"
        ));
    }
}
