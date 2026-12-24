//! `lang.yml`: the phrase table and message formatting.
//!
//! Keys are the dotted keys of the original (`hologram.created`). A file may nest them
//! (`hologram:` then `created:`) or write them flat; both are read. Text uses `&` colour codes,
//! `{prefix}` for the prefix and `%1$s` (or `%s`) for arguments.

use std::collections::HashMap;

use serde_yaml_ng::Value;

/// The default phrases: `(key, text)`. WP6 may add keys; the existing ones keep their meaning.
pub const PHRASES: &[(&str, &str)] = &[
    ("prefix", "&8[&3DecentHolograms&8] &7"),
    ("no_perm", "{prefix}&cYou are not allowed to use this."),
    (
        "only_player",
        "{prefix}&cThis action can only be executed by player.",
    ),
    ("reloaded", "{prefix}&aSuccessfully reloaded in %1$s ms!"),
    (
        "new_version_available",
        "{prefix}A new version is available: &b%1$s&7.",
    ),
    (
        "not_implemented",
        "{prefix}&cThis command is not implemented yet: &f%1$s",
    ),
    ("reload_failed", "{prefix}&cCould not reload: &f%1$s"),
    (
        "save_failed",
        "{prefix}&cCould not save hologram &f%1$s&c: %2$s",
    ),
    (
        "command.use_help",
        "{prefix}Use &b/dh help&7 to view possible commands.",
    ),
    ("command.usage", "{prefix}Usage: &b%1$s"),
    (
        "command.position_unknown",
        "{prefix}&cCould not read your position.",
    ),
    (
        "command.unknown_sub_command",
        "{prefix}Unknown sub command.",
    ),
    (
        "command.version",
        "{prefix}&b%1$s&7 version &b%2$s&7 for Soulshale.",
    ),
    (
        "editor.disabled",
        "{prefix}&cThe web editor is switched off (editor.enabled in config.yml).",
    ),
    ("editor.link", "{prefix}Open the editor: &b&n%1$s"),
    (
        "editor.link_hover",
        "&7Click to open the hologram editor in your browser.",
    ),
    ("editor.closed", "{prefix}Closed %1$s editor session(s)."),
    (
        "editor.limit",
        "{prefix}&cToo many editor sessions are open (limit %1$s). Close yours with &f/dh editor close&c or wait until one expires.",
    ),
    (
        "editor.port_in_use",
        "{prefix}&cThe editor could not start: port %1$s is already in use. Change editor.port in config.yml.",
    ),
    (
        "editor.bind_failed",
        "{prefix}&cThe editor could not start: %1$s",
    ),
    ("command.help_header", " &3&lDECENT HOLOGRAMS HELP"),
    ("command.help_line", " &8• &b%1$s &8- &7%2$s"),
    ("command.help_aliases", " &7Aliases: &b%1$s"),
    ("command.help_general", " All general commands."),
    (
        "command.help_holograms_title",
        " &3&lDECENT HOLOGRAMS HELP (HOLOGRAMS)",
    ),
    (
        "command.help_holograms",
        " All commands for editing holograms.",
    ),
    (
        "command.help_lines_title",
        " &3&lDECENT HOLOGRAMS HELP (LINES)",
    ),
    (
        "command.help_lines",
        " All commands for editing hologram lines.",
    ),
    ("command.help_pages_title", " &3&lHOLOGRAM PAGES HELP"),
    ("command.help_pages", " All page commands."),
    (
        "validation.not_a_number",
        "{prefix}&c'%1$s' is not a valid number.",
    ),
    (
        "validation.page_integer",
        "{prefix}&cPage must be a valid integer.",
    ),
    (
        "validation.range",
        "{prefix}&cRange must be a valid number between %1$s and %2$s.",
    ),
    (
        "validation.interval",
        "{prefix}&cInterval must be a valid number between %1$s and %2$s.",
    ),
    (
        "validation.facing",
        "{prefix}&cFacing must be a valid number between -180 and 180.",
    ),
    (
        "validation.near_integer",
        "{prefix}&cRange must be a valid integer.",
    ),
    (
        "validation.near_range",
        "{prefix}&cRange must be a valid integer between %1$s and %2$s.",
    ),
    (
        "validation.temp",
        "{prefix}&cValue of temp must be true or false.",
    ),
    ("validation.flag", "{prefix}&cFlag \"%1$s\" wasn't found."),
    (
        "validation.number_range",
        "{prefix}&c%1$s must be a valid number in range. (Min: %2$s, Max: %3$s)",
    ),
    (
        "hologram.does_not_exist",
        "{prefix}&cHologram with that name doesn't exist.",
    ),
    (
        "hologram.already_exists",
        "{prefix}&cHologram with that name already exists.",
    ),
    (
        "hologram.invalid_name",
        "{prefix}&cInvalid name '%1$s', only use alphanumerical characters, underscore and dash.",
    ),
    ("hologram.created", "{prefix}Hologram has been created!"),
    ("hologram.cloned", "{prefix}Hologram has been cloned!"),
    ("hologram.deleted", "{prefix}Hologram has been deleted!"),
    ("hologram.updated", "{prefix}Hologram has been updated!"),
    (
        "hologram.renamed",
        "{prefix}Hologram has been renamed! &7(&b%1$s&7 -> &b%2$s&7)",
    ),
    ("hologram.teleported", "{prefix}Teleported!"),
    (
        "hologram.world_does_not_exist",
        "{prefix}&cWorld of hologram '%1$s' doesn't exist!",
    ),
    ("hologram.moved", "{prefix}Hologram has been moved!"),
    ("hologram.aligned", "{prefix}Hologram has been aligned!"),
    (
        "hologram.align_self",
        "{prefix}Cannot align a Hologram to itself!",
    ),
    ("hologram.align_axis", "{prefix}That axis does not exist!"),
    (
        "hologram.down_origin_set",
        "{prefix}Origin has been set to &b'%1$s'&7!",
    ),
    (
        "hologram.down_origin_does_not_exist",
        "{prefix}Down origin value must be either true or false!",
    ),
    ("hologram.facing_set", "{prefix}Facing has been set!"),
    (
        "hologram.flag_add",
        "{prefix}Flag &b\"%1$s\"&7 has been added!",
    ),
    (
        "hologram.flag_remove",
        "{prefix}Flag &b\"%1$s\"&7 has been removed!",
    ),
    (
        "hologram.permission_set",
        "{prefix}Permission has been set!",
    ),
    (
        "hologram.permission_removed",
        "{prefix}Permission has been removed!",
    ),
    (
        "hologram.display_range_set",
        "{prefix}Display range has been set!",
    ),
    (
        "hologram.update_range_set",
        "{prefix}Update range has been set!",
    ),
    (
        "hologram.update_interval_set",
        "{prefix}Update interval has been set!",
    ),
    ("hologram.disabled", "{prefix}Hologram has been disabled!"),
    (
        "hologram.already_disabled",
        "{prefix}Hologram is already disabled!",
    ),
    ("hologram.enabled", "{prefix}Hologram has been enabled!"),
    (
        "hologram.already_enabled",
        "{prefix}Hologram is already enabled!",
    ),
    (
        "hologram.list_empty",
        "{prefix}There are currently no holograms.",
    ),
    ("hologram.list_title", " &3&lHOLOGRAM LIST - #%1$s"),
    (
        "hologram.list_subtitle",
        " &fList of all existing holograms.",
    ),
    (
        "hologram.list_item",
        " &8• &b%1$s &8| &7%2$s, %3$s, %4$s, %5$s",
    ),
    (
        "hologram.near_none",
        "{prefix}There are no holograms near you.",
    ),
    ("hologram.near_title", " &3&lNEAR HOLOGRAMS"),
    ("hologram.near_subtitle", " &fList of holograms near you."),
    (
        "hologram.near_item",
        " &8• &7%1$s &8| &b%2$s, %3$s, %4$s, %5$s",
    ),
    ("hologram.info_title", " &3&lHOLOGRAM INFO"),
    ("hologram.info_subtitle", " &fInformation about hologram."),
    ("hologram.info_name", " &8• &7Name: &b%1$s"),
    (
        "hologram.info_location",
        " &8• &7Location: &b%1$s, %2$s, %3$s, %4$s",
    ),
    ("hologram.info_enabled", " &8• &7Enabled: &b%1$s"),
    ("hologram.info_permission", " &8• &7Permission: &b%1$s"),
    ("hologram.info_pages", " &8• &7Pages: &b%1$s"),
    ("hologram.info_facing", " &8• &7Facing: &b%1$s deg"),
    ("hologram.info_down_origin", " &8• &7Down Origin: &b%1$s"),
    (
        "hologram.info_update_interval",
        " &8• &7Update Interval: &b%1$s ticks",
    ),
    ("hologram.info_update_range", " &8• &7Update Range: &b%1$s"),
    (
        "hologram.info_display_range",
        " &8• &7Display Range: &b%1$s",
    ),
    ("hologram.info_flags", " &8• &7Flags: &b%1$s"),
    ("hologram.lines_title", " &3&lHOLOGRAM LINES"),
    ("hologram.lines_subtitle", " &fLines in a page."),
    ("hologram.lines_item", "   %1$s. %2$s"),
    ("pager.previous", "&b«««"),
    ("pager.next", "&b»»»"),
    ("pager.previous_hover", "Previous page"),
    ("pager.next_hover", "Next page"),
    ("pager.page", " &8| &3Page #%1$s &8| "),
    ("page.added", "{prefix}Page has been added!"),
    ("page.add_failed", "{prefix}&cFailed to add page."),
    ("page.inserted", "{prefix}Page has been inserted!"),
    ("page.insert_failed", "{prefix}&cFailed to insert page."),
    ("page.deleted", "{prefix}Page has been deleted!"),
    (
        "page.remove_last",
        "{prefix}&cCannot remove the only page of a hologram. Delete the hologram instead.",
    ),
    ("page.swapped", "{prefix}Pages swapped!"),
    (
        "page.swap_self",
        "{prefix}&cCannot swap a page with itself!",
    ),
    ("page.swap_failed", "{prefix}&cFailed to swap pages."),
    ("page.does_not_exist", "{prefix}&cThat page doesn't exist."),
    (
        "page.switch_no_player",
        "{prefix}&cPlayer &f%1$s&c is not online.",
    ),
    (
        "page.switch_console",
        "{prefix}&cThe console has to name a player to switch.",
    ),
    (
        "action.click_type_does_not_exist",
        "{prefix}&cThat click type doesn't exist.",
    ),
    (
        "action.does_not_exist",
        "{prefix}&cThat action doesn't exist.",
    ),
    ("action.added", "{prefix}Action has been added."),
    ("action.removed", "{prefix}Action has been removed."),
    ("action.cleared", "{prefix}Actions have been cleared."),
    (
        "action.no_actions",
        "{prefix}There are no actions set on that click type.",
    ),
    ("action.list_title", " &3&lACTIONS LIST - #%1$s"),
    ("action.list_subtitle", " &fList of all actions on a page."),
    ("action.list_item", " &8• &b%1$s"),
    ("line.added", "{prefix}Line has been added!"),
    ("line.add_failed", "{prefix}&cFailed to add line."),
    ("line.set", "{prefix}Line has been set!"),
    ("line.edit", "{prefix}&a&l&nClick to edit the line!"),
    ("line.edit_hover", "&r%1$s"),
    ("line.inserted", "{prefix}Line has been inserted!"),
    ("line.insert_failed", "{prefix}&cFailed to insert line."),
    ("line.removed", "{prefix}Line has been removed!"),
    ("line.swapped", "{prefix}Lines has been swapped!"),
    (
        "line.swap_self",
        "{prefix}&cCannot swap a line with itself!",
    ),
    ("line.swap_failed", "{prefix}&cFailed to swap lines."),
    ("line.aligned", "{prefix}Line has been aligned!"),
    ("line.align_self", "{prefix}Cannot align a Line to itself!"),
    ("line.align_axis", "{prefix}That axis does not exist!"),
    ("line.height_set", "{prefix}Line height has been set!"),
    ("line.offsetx_set", "{prefix}Line OffsetX has been set!"),
    ("line.offsetz_set", "{prefix}Line OffsetZ has been set!"),
    (
        "line.flag_added",
        "{prefix}Flag &b\"%1$s\"&7 has been added!",
    ),
    (
        "line.flag_removed",
        "{prefix}Flag &b\"%1$s\"&7 has been removed!",
    ),
    ("line.does_not_exist", "{prefix}&cThat line doesn't exist."),
    ("line.permission_set", "{prefix}Permission has been set!"),
    (
        "line.permission_removed",
        "{prefix}Permission has been removed!",
    ),
    ("line.facing_set", "{prefix}Facing has been set!"),
    ("line.info_title", " &3&lHOLOGRAM LINE INFO"),
    ("line.info_subtitle", " General information about a line"),
    ("line.info_hologram", " &8• &7Hologram: &b%1$s"),
    ("line.info_index", " &8• &7Index: &b%1$s"),
    (
        "line.info_location",
        " &8• &7Location: &b%1$s, %2$s, %3$s, %4$s",
    ),
    ("line.info_content", " &8• &7Content: &b%1$s"),
    ("line.info_height", " &8• &7Height: &b%1$s"),
    ("line.info_offset_x", " &8• &7OffsetX: &b%1$s"),
    ("line.info_offset_y", " &8• &7OffsetY: &b%1$s"),
    ("line.info_offset_z", " &8• &7OffsetZ: &b%1$s"),
    (
        "feature.does_not_exist",
        "{prefix}&cFeature &f%1$s&c does not exist.",
    ),
    ("feature.enabled", "{prefix}Enabled feature &b%1$s&7."),
    (
        "feature.already_enabled",
        "{prefix}&cFeature &f%1$s&c is already enabled.",
    ),
    ("feature.disabled", "{prefix}Disabled feature &b%1$s&7."),
    (
        "feature.already_disabled",
        "{prefix}&cFeature &f%1$s&c is already disabled.",
    ),
    (
        "display.does_not_exist",
        "{prefix}&cDisplay &f%1$s&c does not exist.",
    ),
    (
        "display.already_exists",
        "{prefix}&cDisplay &f%1$s&c already exists.",
    ),
    (
        "display.invalid_type",
        "{prefix}&cInvalid type. Valid types: &f%1$s",
    ),
    (
        "display.invalid_name",
        "{prefix}&cA display name may only contain letters, digits, _ and -.",
    ),
    ("display.created", "{prefix}Created display &b%1$s&7."),
    ("display.deleted", "{prefix}Deleted display &b%1$s&7."),
    ("display.moved", "{prefix}Moved display &b%1$s&7."),
    (
        "display.renamed",
        "{prefix}Renamed display &b%1$s&7 to &b%2$s&7.",
    ),
    (
        "display.cloned",
        "{prefix}Cloned display &b%1$s&7 to &b%2$s&7.",
    ),
    ("display.enabled", "{prefix}Enabled display &b%1$s&7."),
    ("display.disabled", "{prefix}Disabled display &b%1$s&7."),
    (
        "display.display_range_set",
        "{prefix}Display range of &b%1$s&7 is now &b%2$s&7.",
    ),
    (
        "display.update_interval_set",
        "{prefix}Update interval of &b%1$s&7 is now &b%2$s&7.",
    ),
    (
        "display.facing.set",
        "{prefix}Facing of &b%1$s&7 is now &b%2$s&7.",
    ),
    (
        "display.facing.invalid_yaw",
        "{prefix}&cYaw must be between -180 and 180.",
    ),
    (
        "display.facing.invalid_pitch",
        "{prefix}&cPitch must be between -90 and 90.",
    ),
    (
        "display.attribute.does_not_exist",
        "{prefix}&cAttribute &f%1$s&c does not exist.",
    ),
    (
        "display.attribute.invalid_value",
        "{prefix}&cInvalid value: &f%1$s",
    ),
    (
        "display.attribute.set",
        "{prefix}Attribute &b%2$s&7 of &b%1$s&7 is now &b%3$s&7.",
    ),
    (
        "display.attribute.reset",
        "{prefix}Reset attribute &b%2$s&7 of &b%1$s&7.",
    ),
    (
        "display.attribute.get",
        "{prefix}Attribute &b%2$s&7 of &b%1$s&7 is &b%3$s&7.",
    ),
    (
        "display.attribute.get_not_set",
        "{prefix}Attribute &b%2$s&7 of &b%1$s&7 is not set.",
    ),
    (
        "display.attribute.list.header",
        "{prefix}Attributes of &b%1$s&7:",
    ),
    ("display.attribute.list.entry", "&8 - &b%1$s&7: %2$s"),
    (
        "display.teleported",
        "{prefix}Teleported to display &b%1$s&7.",
    ),
    (
        "display.world_does_not_exist",
        "{prefix}&cThe world of this display does not exist.",
    ),
    (
        "display.list.no_displays",
        "{prefix}&cThere are no displays.",
    ),
    (
        "display.nearby.no_displays",
        "{prefix}&cThere are no displays nearby.",
    ),
    (
        "display.wrong_type",
        "{prefix}&cThis display has the wrong type for that command.",
    ),
    (
        "display.invalid_block_type",
        "{prefix}&cInvalid block type: &f%1$s",
    ),
    (
        "display.missing_block_content",
        "{prefix}&cA block display needs a block type.",
    ),
    (
        "display.block_set",
        "{prefix}Block of &b%1$s&7 is now &b%2$s&7.",
    ),
    (
        "display.invalid_item_type",
        "{prefix}&cInvalid item type: &f%1$s",
    ),
    (
        "display.missing_item_content",
        "{prefix}&cAn item display needs an item.",
    ),
    (
        "display.item_set",
        "{prefix}Item of &b%1$s&7 is now &b%2$s&7.",
    ),
    (
        "display.text.line.added",
        "{prefix}Added a line to &b%1$s&7.",
    ),
    (
        "display.text.line.inserted",
        "{prefix}Inserted a line into &b%1$s&7.",
    ),
    (
        "display.text.line.removed",
        "{prefix}Removed a line of &b%1$s&7.",
    ),
    (
        "display.text.line.set",
        "{prefix}Changed a line of &b%1$s&7.",
    ),
    (
        "display.text.line.swapped",
        "{prefix}Swapped two lines of &b%1$s&7.",
    ),
    (
        "display.text.line.cannot_swap_self",
        "{prefix}&cA line cannot be swapped with itself.",
    ),
    ("profiler.started", "{prefix}Profiler started."),
    ("profiler.stopped", "{prefix}Profiler stopped."),
    ("profiler.reset", "{prefix}Profiler reset."),
    (
        "feature.reloaded",
        "{prefix}Feature &b\"%1$s\"&7 has been reloaded!",
    ),
    (
        "profiler.already_running",
        "{prefix}&cProfiler is already running!",
    ),
    ("profiler.not_running", "{prefix}&cProfiler is not running!"),
    ("profiler.stats_header", "{prefix}Profiler stats:"),
    (
        "profiler.timer_not_found",
        "{prefix}Timer with id &b'%1$s'&7 not found!",
    ),
    (
        "profiler.timer_reset",
        "{prefix}Timer &b'%1$s'&7 has been reset!",
    ),
    ("convert.start", "{prefix}Converting holograms from %1$s..."),
    (
        "convert.result",
        "{prefix}Converted %1$s hologram(s) in %2$s ms!",
    ),
    ("convert.successful", "{prefix}- &a%1$s successful"),
    ("convert.skipped", "{prefix}- &e%1$s skipped"),
    ("convert.failed", "{prefix}- &c%1$s failed"),
    (
        "convert.limited",
        "{prefix}&6NOTE: %1$s support is limited!",
    ),
    (
        "convert.unknown_plugin",
        "{prefix}&cCannot convert Holograms! Unknown plugin '%1$s' provided",
    ),
    (
        "convert.invalid_file",
        "{prefix}&cInvalid file! Need '%1$s': %2$s",
    ),
    (
        "display.save_failed",
        "{prefix}&cCould not save display &f%1$s&c: %2$s",
    ),
    (
        "display.position_unknown",
        "{prefix}&cCould not read your position.",
    ),
    (
        "display.teleport_failed",
        "{prefix}&cCould not teleport: %1$s",
    ),
    (
        "display.invalid_number",
        "{prefix}&c%1$s is not a valid number.",
    ),
    (
        "display.invalid_range",
        "{prefix}&cRange must be a valid number between 1 and 256.",
    ),
    (
        "display.invalid_interval",
        "{prefix}&cInterval must be between 1 and 1200.",
    ),
    (
        "display.invalid_page",
        "{prefix}&cPage must be a valid integer between 1 and %1$s.",
    ),
    (
        "display.text.line.out_of_bounds",
        "{prefix}&c%1$s out of bounds.",
    ),
    (
        "display.attribute.list.empty",
        "{prefix}&cDisplay &f%1$s&c has no attributes set.",
    ),
];

/// The loaded phrase table: defaults overlaid with `lang.yml`.
#[derive(Debug, Clone, PartialEq)]
pub struct Lang {
    map: HashMap<String, String>,
}

impl Default for Lang {
    fn default() -> Self {
        Self {
            map: PHRASES
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        }
    }
}

fn flatten(prefix: &str, v: &Value, out: &mut Vec<(String, String)>) {
    match v {
        Value::Mapping(m) => {
            for (k, v) in m {
                let Some(k) = k.as_str() else { continue };
                let key = if prefix.is_empty() {
                    k.to_owned()
                } else {
                    format!("{prefix}.{k}")
                };
                flatten(&key, v, out);
            }
        }
        Value::String(s) => out.push((prefix.to_owned(), s.clone())),
        Value::Number(n) => out.push((prefix.to_owned(), n.to_string())),
        _ => {}
    }
}

impl Lang {
    /// Overlays a `lang.yml` text on the defaults. Unknown keys are kept (so a later version can
    /// use them); invalid YAML gives the defaults and a warning.
    #[must_use]
    pub fn from_yaml(text: &str) -> (Lang, Vec<String>) {
        let mut lang = Lang::default();
        let root: Value = match serde_yaml_ng::from_str(text) {
            Ok(v) => v,
            Err(e) => {
                return (
                    lang,
                    vec![format!(
                        "lang.yml is not valid YAML ({e}); using the defaults"
                    )],
                );
            }
        };
        let mut entries = Vec::new();
        flatten("", &root, &mut entries);
        for (k, v) in entries {
            lang.map.insert(k, v);
        }
        (lang, Vec::new())
    }

    /// The default phrases as a flat `lang.yml` text, written on the first start.
    #[must_use]
    pub fn default_yaml() -> String {
        let mut out = String::from(
            "# soulshale-decentholograms: lang.yml\n# {prefix} is the prefix, %1$s the first argument.\n",
        );
        for (k, v) in PHRASES {
            out.push_str(&format!("{}: {}\n", yaml_key(k), yaml_quote(v)));
        }
        out
    }

    /// The raw phrase or `None`.
    #[must_use]
    pub fn raw(&self, key: &str) -> Option<&str> {
        self.map.get(key).map(String::as_str)
    }

    /// The prefix.
    #[must_use]
    pub fn prefix(&self) -> &str {
        self.raw("prefix").unwrap_or("")
    }

    /// Formats a phrase: `{prefix}` and `%N$s` / `%s` are replaced. A missing key gives the key
    /// itself so the problem is visible.
    #[must_use]
    pub fn format(&self, key: &str, args: &[&str]) -> String {
        let Some(raw) = self.raw(key) else {
            return key.to_owned();
        };
        fill(&raw.replace("{prefix}", self.prefix()), args)
    }
}

fn yaml_key(k: &str) -> String {
    format!("'{k}'")
}

fn yaml_quote(v: &str) -> String {
    format!("'{}'", v.replace('\'', "''"))
}

/// Replaces `%1$s` style and bare `%s` arguments. Unknown argument numbers stay as written.
#[must_use]
pub fn fill(text: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(text.len());
    let b = text.as_bytes();
    let (mut i, mut next) = (0, 0);
    while i < b.len() {
        if b[i] == b'%' {
            if b.get(i + 1) == Some(&b's') {
                out.push_str(args.get(next).copied().unwrap_or("%s"));
                next += 1;
                i += 2;
                continue;
            }
            let digits = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0
                && b.get(i + 1 + digits) == Some(&b'$')
                && b.get(i + 2 + digits) == Some(&b's')
            {
                let n: usize = text[i + 1..i + 1 + digits].parse().unwrap_or(0);
                match n.checked_sub(1).and_then(|k| args.get(k)) {
                    Some(a) => out.push_str(a),
                    None => out.push_str(&text[i..i + 3 + digits]),
                }
                i += 3 + digits;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap_or('%');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique() {
        let mut keys: Vec<_> = PHRASES.iter().map(|p| p.0).collect();
        keys.sort_unstable();
        let n = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), n);
    }

    #[test]
    fn fill_handles_positional_and_bare() {
        assert_eq!(fill("a %1$s b %2$s %1$s", &["x", "y"]), "a x b y x");
        assert_eq!(fill("%s-%s", &["1", "2"]), "1-2");
        assert_eq!(fill("%3$s %s 100%", &["a"]), "%3$s a 100%");
        assert_eq!(fill("ünï %1$s", &["é"]), "ünï é");
    }

    #[test]
    fn format_expands_prefix() {
        let l = Lang::default();
        let s = l.format("hologram.created", &["shop"]);
        assert!(
            s.starts_with("&8[&3DecentHolograms&8] ") && s.contains("Hologram has been created!"),
            "{s}"
        );
        assert_eq!(l.format("no.such.key", &[]), "no.such.key");
    }

    #[test]
    fn file_overlays_flat_and_nested_keys() {
        let (l, w) = Lang::from_yaml(
            "prefix: 'P '\nhologram:\n  created: 'made %1$s'\n'page.added': 'pa'\n",
        );
        assert!(w.is_empty());
        assert_eq!(l.format("hologram.created", &["x"]), "made x");
        assert_eq!(l.format("page.added", &[]), "pa");
        assert_eq!(l.prefix(), "P ");
        // untouched keys keep the default
        assert!(
            l.format("hologram.deleted", &["x"])
                .starts_with("P Hologram has been deleted")
        );
    }

    #[test]
    fn the_written_default_file_reads_back_identically() {
        let (l, w) = Lang::from_yaml(&Lang::default_yaml());
        assert!(w.is_empty());
        assert_eq!(l, Lang::default());
    }

    #[test]
    fn broken_yaml_gives_defaults_and_a_warning() {
        let (l, w) = Lang::from_yaml("a: [");
        assert_eq!(l, Lang::default());
        assert_eq!(w.len(), 1);
    }
}
