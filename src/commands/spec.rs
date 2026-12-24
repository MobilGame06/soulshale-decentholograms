//! The static command table: one entry per sub command with its aliases, arguments, permission
//! node and a one-line summary. The table drives registration, help, tab completion and the
//! tests. WP6 completes it with the hologram, lines, pages and displays groups.

/// Root words that start the command (all share one tree).
pub const ROOTS: [&str; 5] = ["dh", "holo", "hologram", "holograms", "decentholograms"];

/// A command group (the first word after the root, or none for general commands).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    /// `/dh <sub>`.
    General,
    /// `/dh features <sub>`.
    Features,
    /// `/dh hologram <sub>`.
    Hologram,
    /// `/dh lines <sub>`.
    Lines,
    /// `/dh pages <sub>`.
    Pages,
    /// `/dh displays <sub>`.
    Displays,
    /// `/dh profiler <sub>`.
    Profiler,
}

impl Group {
    /// Every group.
    pub const ALL: [Group; 7] = [
        Group::General,
        Group::Features,
        Group::Hologram,
        Group::Lines,
        Group::Pages,
        Group::Displays,
        Group::Profiler,
    ];

    /// The group's words: the first is the canonical one. `General` has none.
    #[must_use]
    pub const fn words(self) -> &'static [&'static str] {
        match self {
            Group::General => &[],
            Group::Features => &["features", "feature", "f"],
            Group::Hologram => &["hologram", "holograms", "holo", "h"],
            Group::Lines => &["lines", "line", "l"],
            Group::Pages => &["pages", "page", "p"],
            Group::Displays => &["displays", "display", "d"],
            Group::Profiler => &["profiler"],
        }
    }

    /// The group named by `word`.
    #[must_use]
    pub fn of_word(word: &str) -> Option<Group> {
        Group::ALL
            .into_iter()
            .find(|g| g.words().iter().any(|w| w.eq_ignore_ascii_case(word)))
    }

    /// The node prefix of the group (`dh.command.holograms`; the source spelling).
    #[must_use]
    pub const fn node_prefix(self) -> &'static str {
        match self {
            Group::General => "dh.command",
            Group::Features => "dh.command.features",
            Group::Hologram => "dh.command.holograms",
            Group::Lines => "dh.command.lines",
            Group::Pages => "dh.command.pages",
            Group::Displays => "dh.command.displays",
            Group::Profiler => "dh.command.profiler",
        }
    }
}

/// What an argument is. The tree builder maps it to an SDK `ArgType` and to a suggestion source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ArgKind {
    /// One word.
    Word,
    /// The rest of the line.
    Text,
    /// An integer in a range.
    Int(i32, i32),
    /// A decimal number.
    Number,
    /// `true` or `false`.
    Bool,
    /// An existing hologram name (suggest from the registry).
    Hologram,
    /// An existing display name.
    Display,
    /// An online player.
    Player,
    /// One of fixed words.
    Choice(&'static [&'static str]),
    /// A page number (1-based) of the hologram named by the earlier `Hologram` argument.
    Page,
    /// A line number (1-based) of the page named by the earlier `Page` argument.
    Line,
    /// An action number (1-based) of the page and click type named by the earlier arguments.
    ActionIndex,
    /// Line content: the rest of the line, with `#ICON:` style completion.
    Content,
    /// A coordinate (0 = x, 1 = y, 2 = z) of the hologram named by the earlier argument.
    Coord(u8),
}

/// One argument.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArgSpec {
    /// Name shown in usage.
    pub name: &'static str,
    /// Kind.
    pub kind: ArgKind,
    /// Whether it can be left out.
    pub optional: bool,
}

/// One sub command.
#[derive(Debug, Clone, Copy)]
pub struct CommandSpec {
    /// Group.
    pub group: Group,
    /// Canonical name.
    pub name: &'static str,
    /// Other accepted words.
    pub aliases: &'static [&'static str],
    /// Arguments in order.
    pub args: &'static [ArgSpec],
    /// Last part of the permission node (empty for commands without one).
    pub node: &'static str,
    /// Only players may run it.
    pub player_only: bool,
    /// One line for `/dh help`.
    pub summary: &'static str,
}

impl CommandSpec {
    /// The full permission node, `dh.command.<group>.<node>` or `dh.command.<node>`.
    #[must_use]
    pub fn full_node(&self) -> String {
        format!("{}.{}", self.group.node_prefix(), self.node)
    }

    /// Whether `word` names this command (ignores case).
    #[must_use]
    pub fn matches(&self, word: &str) -> bool {
        self.name.eq_ignore_ascii_case(word)
            || self.aliases.iter().any(|a| a.eq_ignore_ascii_case(word))
    }

    /// The usage text: `/dh features info <feature>`.
    #[must_use]
    pub fn usage(&self) -> String {
        if let Some(text) = self.usage_override() {
            return text.to_owned();
        }
        let mut s = String::from("/dh");
        if let Some(w) = self.group.words().first() {
            s.push(' ');
            s.push_str(w);
        }
        s.push(' ');
        s.push_str(self.name);
        for a in self.args {
            if a.optional {
                s.push_str(&format!(" [{}]", a.name));
            } else {
                s.push_str(&format!(" <{}>", a.name));
            }
        }
        s
    }
}

impl CommandSpec {
    /// Commands whose usage mentions option words that are not positional arguments.
    fn usage_override(&self) -> Option<&'static str> {
        match (self.group, self.name) {
            (Group::Hologram, "create") => {
                Some("/dh hologram create <name> [-l:world:x:y:z] [--center] [content]")
            }
            (Group::Hologram, "clone") => {
                Some("/dh hologram clone <hologram> <name> [temp] [-l:world:x:y:z]")
            }
            _ => None,
        }
    }

    /// How many arguments must be given.
    #[must_use]
    pub fn required_args(&self) -> usize {
        self.args.iter().filter(|a| !a.optional).count()
    }
}

/// Builds an [`ArgSpec`] (usable in statics).
pub const fn arg(name: &'static str, kind: ArgKind, optional: bool) -> ArgSpec {
    ArgSpec {
        name,
        kind,
        optional,
    }
}

/// Builds a [`CommandSpec`] (usable in statics).
const fn cmd(
    group: Group,
    name: &'static str,
    aliases: &'static [&'static str],
    args: &'static [ArgSpec],
    node: &'static str,
    player_only: bool,
    summary: &'static str,
) -> CommandSpec {
    CommandSpec {
        group,
        name,
        aliases,
        args,
        node,
        player_only,
        summary,
    }
}

const HOLOGRAM: ArgSpec = arg("hologram", ArgKind::Hologram, false);
const PAGE: ArgSpec = arg("page", ArgKind::Page, false);
const LINE: ArgSpec = arg("line", ArgKind::Line, false);
const CONTENT: ArgSpec = arg("content", ArgKind::Content, true);
const FACING: ArgSpec = arg(
    "facing",
    ArgKind::Choice(&[
        "NORTH", "EAST", "SOUTH", "WEST", "0", "45", "90", "135", "180", "-45", "-90", "-135",
    ]),
    false,
);
const CLICK_TYPE: ArgSpec = arg(
    "click_type",
    ArgKind::Choice(&["LEFT", "RIGHT", "SHIFT_LEFT", "SHIFT_RIGHT"]),
    false,
);
const FLAG: ArgSpec = arg(
    "flag",
    ArgKind::Choice(&[
        "DISABLE_UPDATING",
        "DISABLE_PLACEHOLDERS",
        "DISABLE_ANIMATIONS",
        "DISABLE_ACTIONS",
    ]),
    false,
);
const PERMISSION: ArgSpec = arg("permission", ArgKind::Word, true);

/// The words that `/dh <word>` also accepts as a shortcut for the hologram command of the same
/// name (`/dh create` is `/dh hologram create`).
pub const SHORTCUTS: [&str; 12] = [
    "create", "delete", "clone", "enable", "disable", "align", "center", "info", "near",
    "teleport", "move", "movehere",
];

/// The general commands except `convert` (which lives in `commands/convert.rs`), and the
/// hologram, lines and pages groups.
pub static SPECS: &[CommandSpec] = &[
    cmd(
        Group::General,
        "version",
        &["ver", "about"],
        &[],
        "version",
        false,
        "Shows some info about your current DecentHolograms version.",
    ),
    cmd(
        Group::General,
        "help",
        &["?"],
        &[],
        "help",
        false,
        "Show general help.",
    ),
    cmd(
        Group::General,
        "reload",
        &[],
        &[],
        "reload",
        false,
        "Reload the plugin.",
    ),
    cmd(
        Group::General,
        "list",
        &[],
        &[arg("page", ArgKind::Int(1, i32::MAX), true)],
        "list",
        false,
        "Show list of all Holograms.",
    ),
    cmd(
        Group::General,
        "editor",
        &[],
        &[arg("action", ArgKind::Choice(&["close"]), true)],
        "editor",
        false,
        "Open the web editor for holograms (close: end your sessions).",
    ),
    // ---- /dh hologram ----
    cmd(
        Group::Hologram,
        "help",
        &["?"],
        &[],
        "help",
        false,
        "Show help for holograms",
    ),
    cmd(
        Group::Hologram,
        "create",
        &["c", "new"],
        &[
            arg("name", ArgKind::Word, false),
            arg("content", ArgKind::Content, true),
        ],
        "create",
        false,
        "Create new Hologram.",
    ),
    cmd(
        Group::Hologram,
        "delete",
        &["del", "remove", "rem"],
        &[HOLOGRAM],
        "delete",
        false,
        "Delete a Hologram.",
    ),
    cmd(
        Group::Hologram,
        "clone",
        &["copy"],
        &[
            HOLOGRAM,
            arg("name", ArgKind::Word, false),
            arg("temp", ArgKind::Bool, true),
        ],
        "clone",
        false,
        "Clone an existing Hologram.",
    ),
    cmd(
        Group::Hologram,
        "rename",
        &[],
        &[HOLOGRAM, arg("new_name", ArgKind::Word, false)],
        "rename",
        false,
        "Rename a hologram.",
    ),
    cmd(
        Group::Hologram,
        "enable",
        &["on"],
        &[HOLOGRAM],
        "enable",
        false,
        "Enable a hologram.",
    ),
    cmd(
        Group::Hologram,
        "disable",
        &["off"],
        &[HOLOGRAM],
        "disable",
        false,
        "Disable a hologram.",
    ),
    cmd(
        Group::Hologram,
        "info",
        &[],
        &[HOLOGRAM],
        "info",
        false,
        "Show info about a Hologram.",
    ),
    cmd(
        Group::Hologram,
        "lines",
        &["line", "l"],
        &[
            HOLOGRAM,
            PAGE,
            arg("listPage", ArgKind::Int(1, i32::MAX), true),
        ],
        "lines",
        false,
        "Lists all lines in a hologram.",
    ),
    cmd(
        Group::Hologram,
        "move",
        &["mv"],
        &[
            HOLOGRAM,
            arg("x", ArgKind::Coord(0), false),
            arg("y", ArgKind::Coord(1), false),
            arg("z", ArgKind::Coord(2), false),
        ],
        "move",
        false,
        "Move Hologram to a Location.",
    ),
    cmd(
        Group::Hologram,
        "movehere",
        &["mvhr"],
        &[HOLOGRAM],
        "movehere",
        true,
        "Move a Hologram to yourself.",
    ),
    cmd(
        Group::Hologram,
        "teleport",
        &["tele", "tp"],
        &[HOLOGRAM],
        "teleport",
        true,
        "Teleport to a Hologram.",
    ),
    cmd(
        Group::Hologram,
        "center",
        &[],
        &[HOLOGRAM],
        "center",
        false,
        "Move a Hologram into the center of a block.",
    ),
    cmd(
        Group::Hologram,
        "align",
        &[],
        &[
            HOLOGRAM,
            arg(
                "axis",
                ArgKind::Choice(&["X", "Y", "Z", "XZ", "FACE", "FACING"]),
                false,
            ),
            arg("otherHologram", ArgKind::Hologram, false),
        ],
        "align",
        false,
        "Align hologram with other hologram on a specified axis or its facing angle.",
    ),
    cmd(
        Group::Hologram,
        "near",
        &[],
        &[arg("range", ArgKind::Int(1, 1000), false)],
        "near",
        true,
        "List of holograms near you.",
    ),
    cmd(
        Group::Hologram,
        "update",
        &[],
        &[HOLOGRAM],
        "update",
        false,
        "Update a Hologram.",
    ),
    cmd(
        Group::Hologram,
        "downorigin",
        &["setdownorigin"],
        &[HOLOGRAM, arg("value", ArgKind::Bool, false)],
        "downorigin",
        false,
        "Set down origin state of the hologram.",
    ),
    cmd(
        Group::Hologram,
        "setfacing",
        &["facing", "setface", "face"],
        &[HOLOGRAM, FACING],
        "setfacing",
        false,
        "Set facing direction of a hologram.",
    ),
    cmd(
        Group::Hologram,
        "setdisplayrange",
        &["displayrange"],
        &[HOLOGRAM, arg("range", ArgKind::Int(1, 64), false)],
        "setdisplayrange",
        false,
        "Set display range of a hologram.",
    ),
    cmd(
        Group::Hologram,
        "setupdaterange",
        &["updaterange"],
        &[HOLOGRAM, arg("range", ArgKind::Int(1, 64), false)],
        "setupdaterange",
        false,
        "Set update range of a hologram.",
    ),
    cmd(
        Group::Hologram,
        "setupdateinterval",
        &["updateinterval"],
        &[HOLOGRAM, arg("interval", ArgKind::Int(1, 1200), false)],
        "setupdateinterval",
        false,
        "Set update interval of a hologram.",
    ),
    cmd(
        Group::Hologram,
        "setpermission",
        &["permission", "setperm", "perm"],
        &[HOLOGRAM, PERMISSION],
        "setpermission",
        false,
        "Set hologram permission.",
    ),
    cmd(
        Group::Hologram,
        "addflag",
        &[],
        &[HOLOGRAM, FLAG],
        "addflag",
        false,
        "Add a flag to Hologram.",
    ),
    cmd(
        Group::Hologram,
        "removeflag",
        &["remflag"],
        &[HOLOGRAM, FLAG],
        "removeflag",
        false,
        "Remove a flag from Hologram.",
    ),
    // ---- /dh lines ----
    cmd(
        Group::Lines,
        "help",
        &["?"],
        &[],
        "help",
        false,
        "Show help for lines.",
    ),
    cmd(
        Group::Lines,
        "add",
        &["append"],
        &[HOLOGRAM, PAGE, CONTENT],
        "add",
        false,
        "Add a line to Hologram.",
    ),
    cmd(
        Group::Lines,
        "insert",
        &[],
        &[HOLOGRAM, PAGE, LINE, CONTENT],
        "insert",
        false,
        "Insert a line into Hologram.",
    ),
    cmd(
        Group::Lines,
        "set",
        &[],
        &[
            HOLOGRAM,
            PAGE,
            LINE,
            arg("content", ArgKind::Content, false),
        ],
        "set",
        false,
        "Set a line in Hologram.",
    ),
    cmd(
        Group::Lines,
        "remove",
        &["rm", "rem", "del", "delete"],
        &[HOLOGRAM, PAGE, LINE],
        "remove",
        false,
        "Remove a line from Hologram.",
    ),
    cmd(
        Group::Lines,
        "swap",
        &[],
        &[
            HOLOGRAM,
            PAGE,
            arg("line1", ArgKind::Line, false),
            arg("line2", ArgKind::Line, false),
        ],
        "swap",
        false,
        "Swap two lines in a Hologram.",
    ),
    cmd(
        Group::Lines,
        "edit",
        &["e"],
        &[HOLOGRAM, PAGE, LINE],
        "edit",
        true,
        "Edit a line.",
    ),
    cmd(
        Group::Lines,
        "info",
        &[],
        &[HOLOGRAM, PAGE, LINE],
        "info",
        false,
        "Show info about line.",
    ),
    cmd(
        Group::Lines,
        "height",
        &["setheight"],
        &[HOLOGRAM, PAGE, LINE, arg("height", ArgKind::Number, false)],
        "height",
        false,
        "Set height of a line.",
    ),
    cmd(
        Group::Lines,
        "offsetx",
        &["xoffset", "offx", "xoff"],
        &[HOLOGRAM, PAGE, LINE, arg("offset", ArgKind::Number, false)],
        "offsetx",
        false,
        "Set an X offset of a line.",
    ),
    cmd(
        Group::Lines,
        "offsetz",
        &["zoffset", "offz", "zoff"],
        &[HOLOGRAM, PAGE, LINE, arg("offset", ArgKind::Number, false)],
        "offsetz",
        false,
        "Set an Z offset of a line.",
    ),
    cmd(
        Group::Lines,
        "setfacing",
        &["facing", "setface", "face"],
        &[HOLOGRAM, PAGE, LINE, FACING],
        "setfacing",
        false,
        "Set facing direction of a line.",
    ),
    cmd(
        Group::Lines,
        "align",
        &[],
        &[
            HOLOGRAM,
            PAGE,
            arg("line1", ArgKind::Line, false),
            arg("line2", ArgKind::Line, false),
            arg(
                "axis",
                ArgKind::Choice(&["X", "Z", "XZ", "FACE", "FACING"]),
                false,
            ),
        ],
        "align",
        false,
        "Align two lines in hologram on a specified axis or its facing angle.",
    ),
    cmd(
        Group::Lines,
        "setpermission",
        &["permission", "setperm", "perm"],
        &[HOLOGRAM, PAGE, LINE, PERMISSION],
        "setpermission",
        false,
        "Set line permission.",
    ),
    cmd(
        Group::Lines,
        "addflag",
        &[],
        &[HOLOGRAM, PAGE, LINE, FLAG],
        "addflag",
        false,
        "Add a flag to line.",
    ),
    cmd(
        Group::Lines,
        "removeflag",
        &[],
        &[HOLOGRAM, PAGE, LINE, FLAG],
        "removeflag",
        false,
        "Remove a flag from line.",
    ),
    // ---- /dh pages ----
    cmd(
        Group::Pages,
        "help",
        &["?"],
        &[],
        "help",
        false,
        "All commands for editing pages.",
    ),
    cmd(
        Group::Pages,
        "add",
        &["append"],
        &[HOLOGRAM, CONTENT],
        "add",
        false,
        "Add a page to Hologram.",
    ),
    cmd(
        Group::Pages,
        "insert",
        &[],
        &[HOLOGRAM, PAGE, CONTENT],
        "insert",
        false,
        "Insert a page into Hologram.",
    ),
    cmd(
        Group::Pages,
        "remove",
        &["rm", "rem", "del", "delete"],
        &[HOLOGRAM, PAGE],
        "remove",
        false,
        "Remove a page from Hologram.",
    ),
    cmd(
        Group::Pages,
        "swap",
        &[],
        &[
            HOLOGRAM,
            arg("page1", ArgKind::Page, false),
            arg("page2", ArgKind::Page, false),
        ],
        "swap",
        false,
        "Swap two pages in a Hologram.",
    ),
    cmd(
        Group::Pages,
        "switch",
        &["go", "view"],
        &[HOLOGRAM, PAGE, arg("player", ArgKind::Player, true)],
        "switch",
        false,
        "Switch to a page in hologram.",
    ),
    cmd(
        Group::Pages,
        "actions",
        &[],
        &[
            HOLOGRAM,
            PAGE,
            CLICK_TYPE,
            arg("listPage", ArgKind::Int(1, i32::MAX), true),
        ],
        "actions",
        false,
        "List of click actions.",
    ),
    cmd(
        Group::Pages,
        "addaction",
        &[],
        &[
            HOLOGRAM,
            PAGE,
            CLICK_TYPE,
            arg("action", ArgKind::Text, false),
        ],
        "addaction",
        false,
        "Add a click action.",
    ),
    cmd(
        Group::Pages,
        "removeaction",
        &["remaction"],
        &[
            HOLOGRAM,
            PAGE,
            CLICK_TYPE,
            arg("index", ArgKind::ActionIndex, false),
        ],
        "removeaction",
        false,
        "Remove a click action.",
    ),
    cmd(
        Group::Pages,
        "clearactions",
        &[],
        &[HOLOGRAM, PAGE, CLICK_TYPE],
        "clearactions",
        false,
        "Clear all click actions.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_by_alias_and_group_words() {
        assert_eq!(Group::of_word("Holo"), Some(Group::Hologram));
        assert_eq!(Group::of_word("f"), Some(Group::Features));
        assert_eq!(Group::of_word("zzz"), None);
        assert!(SPECS[0].matches("ABOUT"));
        assert!(!SPECS[0].matches("on"));
    }

    #[test]
    fn usage_text() {
        let list = SPECS.iter().find(|s| s.name == "list").unwrap();
        assert_eq!(list.usage(), "/dh list [page]");
        assert_eq!(list.full_node(), "dh.command.list");
    }
}
