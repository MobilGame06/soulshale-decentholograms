//! `/dh displays ...` (work package WP9): the display hologram commands (FEATURES 1.6).
//!
//! The spec table is owned here; the dispatcher calls [`run`] with the words after the sub
//! command name. Replies are `&` colour lines. Messages that the shared phrase table does not
//! have yet use the default text given at the call site (a `lang.yml` key overrides it).

use std::sync::Arc;

use super::spec::{ArgKind, CommandSpec, Group, arg};
use super::{Env, Sender};
use crate::lang::fill;
use crate::model::display::attr;
use crate::model::display::hub::HubError;
use crate::model::display::meta::normalize_id;
use crate::model::display::{AttributeDef, DisplayHologram, DisplayKind, attribute, attributes_of};
use crate::model::is_valid_name;
use crate::model::location::{Location, format_coord};

const DISPLAY: crate::commands::spec::ArgSpec = arg("name", ArgKind::Display, false);

macro_rules! cmd {
    ($name:literal, [$($alias:literal),*], [$($arg:expr),*], $node:literal, $player:literal, $summary:literal) => {
        CommandSpec {
            group: Group::Displays,
            name: $name,
            aliases: &[$($alias),*],
            args: &[$($arg),*],
            node: $node,
            player_only: $player,
            summary: $summary,
        }
    };
}

/// The displays group.
pub static SPECS: &[CommandSpec] = &[
    cmd!(
        "help",
        ["?"],
        [],
        "help",
        false,
        "Lists the display commands."
    ),
    cmd!(
        "create",
        ["new", "c"],
        [
            arg("type", ArgKind::Choice(&["TEXT", "ITEM", "BLOCK"]), false),
            arg("name", ArgKind::Word, false),
            arg("content", ArgKind::Text, true)
        ],
        "create",
        true,
        "Creates a display at your position."
    ),
    cmd!(
        "delete",
        ["del"],
        [DISPLAY],
        "delete",
        false,
        "Deletes a display."
    ),
    cmd!(
        "rename",
        [],
        [DISPLAY, arg("new", ArgKind::Word, false)],
        "rename",
        false,
        "Renames a display."
    ),
    cmd!(
        "clone",
        [],
        [DISPLAY, arg("new", ArgKind::Word, false)],
        "clone",
        true,
        "Clones a display to your position."
    ),
    cmd!(
        "enable",
        [],
        [DISPLAY],
        "enable",
        false,
        "Enables a display."
    ),
    cmd!(
        "disable",
        [],
        [DISPLAY],
        "disable",
        false,
        "Disables a display."
    ),
    cmd!(
        "move",
        ["mv"],
        [
            DISPLAY,
            arg("x", ArgKind::Word, false),
            arg("y", ArgKind::Word, false),
            arg("z", ArgKind::Word, false)
        ],
        "move",
        false,
        "Moves a display (use ~ for the current value)."
    ),
    cmd!(
        "movehere",
        ["mvhr"],
        [DISPLAY],
        "movehere",
        true,
        "Moves a display to you."
    ),
    cmd!(
        "teleport",
        ["tp", "tele"],
        [DISPLAY],
        "teleport",
        true,
        "Teleports you to a display."
    ),
    cmd!(
        "center",
        [],
        [DISPLAY],
        "center",
        false,
        "Centers a display on its block."
    ),
    cmd!(
        "set-facing",
        ["setfacing", "facing", "face"],
        [
            DISPLAY,
            arg("yaw", ArgKind::Number, false),
            arg("pitch", ArgKind::Number, true)
        ],
        "facing",
        false,
        "Sets yaw (-180..180) and pitch (-90..90)."
    ),
    cmd!(
        "display-range",
        ["displayrange"],
        [DISPLAY, arg("range", ArgKind::Number, false)],
        "displayrange",
        false,
        "Sets the display range (1..256)."
    ),
    cmd!(
        "update-interval",
        ["updateinterval"],
        [DISPLAY, arg("ticks", ArgKind::Int(1, 1200), false)],
        "updateinterval",
        false,
        "Sets the update interval in ticks."
    ),
    cmd!(
        "list",
        [],
        [arg("page", ArgKind::Int(1, i32::MAX), true)],
        "list",
        true,
        "Lists all displays."
    ),
    cmd!(
        "nearby",
        ["near"],
        [
            arg("range", ArgKind::Number, false),
            arg("page", ArgKind::Int(1, i32::MAX), true)
        ],
        "nearby",
        true,
        "Lists displays near you."
    ),
    cmd!(
        "attribute",
        [],
        [
            DISPLAY,
            arg("attribute", ArgKind::Word, false),
            arg("value", ArgKind::Text, true)
        ],
        "attribute",
        false,
        "Shows or sets an attribute."
    ),
    cmd!(
        "reset-attribute",
        ["resetattribute"],
        [DISPLAY, arg("attribute", ArgKind::Word, false)],
        "resetattribute",
        false,
        "Resets an attribute to its default."
    ),
    cmd!(
        "list-attributes",
        ["listattributes"],
        [DISPLAY],
        "listattributes",
        false,
        "Lists the attributes of a display."
    ),
    cmd!(
        "set-block",
        ["setblock", "block"],
        [DISPLAY, arg("block", ArgKind::Word, false)],
        "setblock",
        false,
        "Sets the block of a block display."
    ),
    cmd!(
        "set-item",
        ["setitem", "item"],
        [DISPLAY, arg("item", ArgKind::Word, false)],
        "setitem",
        false,
        "Sets the item of an item display."
    ),
    cmd!(
        "addline",
        ["appendline"],
        [DISPLAY, arg("text", ArgKind::Text, false)],
        "text.addline",
        false,
        "Adds a line to a text display."
    ),
    cmd!(
        "insertline",
        [],
        [
            DISPLAY,
            arg("index", ArgKind::Int(1, i32::MAX), false),
            arg("text", ArgKind::Text, false)
        ],
        "text.insertline",
        false,
        "Inserts a line before a line."
    ),
    cmd!(
        "removeline",
        ["remline"],
        [DISPLAY, arg("index", ArgKind::Int(1, i32::MAX), false)],
        "text.removeline",
        false,
        "Removes a line."
    ),
    cmd!(
        "setline",
        [],
        [
            DISPLAY,
            arg("index", ArgKind::Int(1, i32::MAX), false),
            arg("text", ArgKind::Text, false)
        ],
        "text.setline",
        false,
        "Replaces a line."
    ),
    cmd!(
        "swap-lines",
        ["swaplines"],
        [
            DISPLAY,
            arg("line1", ArgKind::Int(1, i32::MAX), false),
            arg("line2", ArgKind::Int(1, i32::MAX), false)
        ],
        "text.swaplines",
        false,
        "Swaps two lines."
    ),
];

/// Lines per page of `list` and `nearby`.
const PAGE_SIZE: usize = 15;

fn say(env: &Env<'_>, key: &str, default: &str, args: &[&str]) -> String {
    match env.lang.raw(key) {
        Some(_) => env.lang.format(key, args),
        None => fill(&default.replace("{prefix}", env.lang.prefix()), args),
    }
}

fn hub_error(env: &Env<'_>, name: &str, e: &HubError) -> Vec<String> {
    vec![match e {
        HubError::AlreadyExists(n) => env.lang.format("display.already_exists", &[n]),
        HubError::NotFound(n) => env.lang.format("display.does_not_exist", &[n]),
        HubError::InvalidName(n) => env.lang.format("display.invalid_name", &[n]),
        HubError::Store(m) => say(
            env,
            "display.save_failed",
            "{prefix}&cCould not save display &f%1$s&c: %2$s",
            &[name, m],
        ),
    }]
}

fn usage(env: &Env<'_>, spec: &CommandSpec) -> Vec<String> {
    vec![env.lang.format("command.usage", &[&spec.usage()])]
}

fn get(env: &Env<'_>, name: &str) -> Result<Arc<DisplayHologram>, Vec<String>> {
    env.displays
        .get(name)
        .ok_or_else(|| vec![env.lang.format("display.does_not_exist", &[name])])
}

fn of_kind(
    env: &Env<'_>,
    name: &str,
    kind: DisplayKind,
) -> Result<Arc<DisplayHologram>, Vec<String>> {
    let d = get(env, name)?;
    if d.kind == kind {
        Ok(d)
    } else {
        Err(vec![env.lang.format("display.wrong_type", &[])])
    }
}

fn player_location(env: &Env<'_>, eye: bool) -> Result<Location, Vec<String>> {
    let Sender::Player(id) = env.sender else {
        return Err(vec![env.lang.format("only_player", &[])]);
    };
    env.displays.host().player_location(id, eye).ok_or_else(|| {
        vec![say(
            env,
            "display.position_unknown",
            "{prefix}&cCould not read your position.",
            &[],
        )]
    })
}

fn number_error(env: &Env<'_>, text: &str) -> Vec<String> {
    vec![say(
        env,
        "display.invalid_number",
        "{prefix}&c%1$s is not a valid number.",
        &[text],
    )]
}

fn parse_number(env: &Env<'_>, text: &str) -> Result<f64, Vec<String>> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| number_error(env, text))
}

/// A coordinate argument: a number, `~` (keep) or `~n` (offset from the current value).
fn coordinate(env: &Env<'_>, text: &str, current: f64) -> Result<f64, Vec<String>> {
    match text.strip_prefix('~') {
        Some("") => Ok(current),
        Some(offset) => {
            let v = current + parse_number(env, offset)?;
            // Two huge finite numbers can add up to infinity.
            if v.is_finite() {
                Ok(v)
            } else {
                Err(number_error(env, text))
            }
        }
        None => parse_number(env, text),
    }
}

/// Runs one displays sub command (`spec` is already permission checked).
#[must_use]
pub fn run(env: &Env<'_>, spec: &CommandSpec, args: &[&str]) -> Vec<String> {
    let needed = spec.args.iter().filter(|a| !a.optional).count();
    if args.len() < needed {
        return usage(env, spec);
    }
    let result = match spec.name {
        "help" => Ok(help(env)),
        "create" => create(env, args),
        "delete" => delete(env, args[0]),
        "rename" => rename(env, args[0], args[1]),
        "clone" => clone(env, args[0], args[1]),
        "enable" => set_enabled(env, args[0], true),
        "disable" => set_enabled(env, args[0], false),
        "move" => move_to(env, args),
        "movehere" => move_here(env, args[0]),
        "teleport" => teleport(env, args[0]),
        "center" => center(env, args[0]),
        "set-facing" => facing(env, args),
        "display-range" => display_range(env, args[0], args[1]),
        "update-interval" => update_interval(env, args[0], args[1]),
        "list" => list(env, args.first().copied()),
        "nearby" => nearby(env, args),
        "attribute" => attribute_cmd(env, args),
        "reset-attribute" => reset_attribute(env, args[0], args[1]),
        "list-attributes" => list_attributes(env, args[0]),
        "set-block" => set_content(env, args[0], args[1], DisplayKind::Block),
        "set-item" => set_content(env, args[0], args[1], DisplayKind::Item),
        "addline" | "insertline" | "removeline" | "setline" | "swap-lines" => {
            lines(env, spec.name, args)
        }
        _ => Ok(vec![env.lang.format("not_implemented", &[&spec.usage()])]),
    };
    result.unwrap_or_else(|e| e)
}

type Reply = Result<Vec<String>, Vec<String>>;

fn help(env: &Env<'_>) -> Vec<String> {
    let mut out = vec![env.lang.format("command.help_header", &[])];
    out.extend(
        super::specs()
            .filter(|s| s.group == Group::Displays && env.allowed(s))
            .map(|s| {
                env.lang
                    .format("command.help_line", &[&s.usage(), s.summary])
            }),
    );
    out
}

fn valid_name(env: &Env<'_>, name: &str) -> Result<(), Vec<String>> {
    if is_valid_name(name) {
        Ok(())
    } else {
        Err(vec![env.lang.format("display.invalid_name", &[name])])
    }
}

fn ensure_free(env: &Env<'_>, name: &str) -> Result<(), Vec<String>> {
    valid_name(env, name)?;
    if env.displays.get(name).is_some() {
        Err(vec![env.lang.format("display.already_exists", &[name])])
    } else {
        Ok(())
    }
}

fn check_item(env: &Env<'_>, raw: &str) -> Result<String, Vec<String>> {
    let host = env.displays.host();
    match normalize_id(raw, false) {
        Some(id) if host.is_item(&id) => Ok(id),
        _ => Err(vec![env.lang.format("display.invalid_item_type", &[raw])]),
    }
}

fn check_block(env: &Env<'_>, raw: &str) -> Result<String, Vec<String>> {
    let host = env.displays.host();
    match normalize_id(raw, true) {
        Some(id) if host.is_block(id.split('[').next().unwrap_or(&id)) => Ok(id),
        _ => Err(vec![env.lang.format("display.invalid_block_type", &[raw])]),
    }
}

fn create(env: &Env<'_>, args: &[&str]) -> Reply {
    let Some(kind) = DisplayKind::parse(args[0]) else {
        let names: Vec<&str> = DisplayKind::ALL.iter().map(|k| k.name()).collect();
        return Err(vec![
            env.lang
                .format("display.invalid_type", &[&names.join(", ")]),
        ]);
    };
    if args.len() < 2 {
        return Err(usage(
            env,
            super::find(Group::Displays, "create").unwrap_or(&SPECS[1]),
        ));
    }
    let name = args[1];
    ensure_free(env, name)?;
    let location = player_location(env, env.config.displays_eye_level)?;
    let content = args[2..].join(" ");
    let mut display = DisplayHologram::new(name, kind, location);
    match kind {
        DisplayKind::Text => {
            let text = if content.is_empty() {
                "Default Line".to_owned()
            } else {
                content
            };
            display.lines = text.split("\\n").map(str::to_owned).collect();
        }
        DisplayKind::Item => {
            if args.len() < 3 {
                return Err(vec![env.lang.format("display.missing_item_content", &[])]);
            }
            display.item = Some(check_item(env, args[2])?);
        }
        DisplayKind::Block => {
            if args.len() < 3 {
                return Err(vec![env.lang.format("display.missing_block_content", &[])]);
            }
            display.block = Some(check_block(env, args[2])?);
        }
    }
    match env.displays.insert(display, true) {
        Ok(_) => Ok(vec![env.lang.format("display.created", &[name])]),
        Err(e) => Err(hub_error(env, name, &e)),
    }
}

fn delete(env: &Env<'_>, name: &str) -> Reply {
    match env.displays.remove(name) {
        Ok(true) => Ok(vec![env.lang.format("display.deleted", &[name])]),
        Ok(false) => Err(vec![env.lang.format("display.does_not_exist", &[name])]),
        Err(e) => Err(hub_error(env, name, &e)),
    }
}

fn rename(env: &Env<'_>, old: &str, new: &str) -> Reply {
    get(env, old)?;
    ensure_free(env, new)?;
    match env.displays.rename(old, new) {
        Ok(_) => Ok(vec![env.lang.format("display.renamed", &[old, new])]),
        Err(e) => Err(hub_error(env, old, &e)),
    }
}

fn clone(env: &Env<'_>, name: &str, new: &str) -> Reply {
    let source = get(env, name)?;
    ensure_free(env, new)?;
    let here = player_location(env, false)?;
    let mut copy = (*source).clone();
    copy.name = new.to_owned();
    copy.location = Location {
        yaw: source.location.yaw,
        pitch: source.location.pitch,
        ..here
    };
    match env.displays.insert(copy, false) {
        Ok(_) => Ok(vec![env.lang.format("display.cloned", &[name, new])]),
        Err(e) => Err(hub_error(env, new, &e)),
    }
}

fn set_enabled(env: &Env<'_>, name: &str, on: bool) -> Reply {
    get(env, name)?;
    env.displays
        .update(name, &mut |d| d.settings.enabled = on)
        .map_err(|e| hub_error(env, name, &e))?;
    Ok(vec![env.lang.format(
        if on {
            "display.enabled"
        } else {
            "display.disabled"
        },
        &[name],
    )])
}

fn relocate(env: &Env<'_>, name: &str, to: Location) -> Reply {
    env.displays
        .update(name, &mut |d| d.location = to.clone())
        .map_err(|e| hub_error(env, name, &e))?;
    Ok(vec![env.lang.format("display.moved", &[name])])
}

fn move_to(env: &Env<'_>, args: &[&str]) -> Reply {
    let d = get(env, args[0])?;
    let l = &d.location;
    let to = Location {
        x: coordinate(env, args[1], l.x)?,
        y: coordinate(env, args[2], l.y)?,
        z: coordinate(env, args[3], l.z)?,
        ..l.clone()
    };
    relocate(env, args[0], to)
}

fn move_here(env: &Env<'_>, name: &str) -> Reply {
    let d = get(env, name)?;
    let here = player_location(env, env.config.displays_eye_level)?;
    relocate(
        env,
        name,
        Location {
            yaw: d.location.yaw,
            pitch: d.location.pitch,
            ..here
        },
    )
}

fn teleport(env: &Env<'_>, name: &str) -> Reply {
    let d = get(env, name)?;
    let Sender::Player(id) = env.sender else {
        return Err(vec![env.lang.format("only_player", &[])]);
    };
    let host = env.displays.host();
    if !host.world_exists(&d.location.world) {
        return Err(vec![env.lang.format(
            "display.world_does_not_exist",
            &[name, &d.location.world],
        )]);
    }
    host.teleport(id, &d.location).map_err(|e| {
        vec![say(
            env,
            "display.teleport_failed",
            "{prefix}&cCould not teleport: %1$s",
            &[&e],
        )]
    })?;
    Ok(vec![env.lang.format("display.teleported", &[name])])
}

fn center(env: &Env<'_>, name: &str) -> Reply {
    let d = get(env, name)?;
    relocate(env, name, d.location.centered())
}

fn bounded(text: &str, min: f64, max: f64) -> Option<f64> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= min && *v <= max)
}

fn facing(env: &Env<'_>, args: &[&str]) -> Reply {
    let d = get(env, args[0])?;
    let Some(yaw) = bounded(args[1], -180.0, 180.0) else {
        return Err(vec![env.lang.format("display.facing.invalid_yaw", &[])]);
    };
    let pitch = match args.get(2) {
        Some(p) => bounded(p, -90.0, 90.0)
            .ok_or_else(|| vec![env.lang.format("display.facing.invalid_pitch", &[])])?,
        None => d.location.pitch,
    };
    env.displays
        .update(args[0], &mut |d| {
            d.location.yaw = yaw;
            d.location.pitch = pitch;
        })
        .map_err(|e| hub_error(env, args[0], &e))?;
    Ok(vec![env.lang.format(
        "display.facing.set",
        &[
            args[0],
            &format!("{} {}", format_coord(yaw), format_coord(pitch)),
        ],
    )])
}

fn display_range(env: &Env<'_>, name: &str, text: &str) -> Reply {
    get(env, name)?;
    let Some(range) = bounded(text, 1.0, 256.0) else {
        return Err(vec![say(
            env,
            "display.invalid_range",
            "{prefix}&cRange must be a valid number between 1 and 256.",
            &[],
        )]);
    };
    env.displays
        .update(name, &mut |d| d.settings.display_range = range)
        .map_err(|e| hub_error(env, name, &e))?;
    Ok(vec![env.lang.format(
        "display.display_range_set",
        &[name, &format_coord(range)],
    )])
}

fn update_interval(env: &Env<'_>, name: &str, text: &str) -> Reply {
    get(env, name)?;
    let Some(ticks) = text
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|t| (1..=1200).contains(t))
    else {
        return Err(vec![say(
            env,
            "display.invalid_interval",
            "{prefix}&cInterval must be between 1 and 1200.",
            &[],
        )]);
    };
    env.displays
        .update(name, &mut |d| d.settings.update_interval = ticks)
        .map_err(|e| hub_error(env, name, &e))?;
    Ok(vec![env.lang.format(
        "display.update_interval_set",
        &[name, &ticks.to_string()],
    )])
}

fn entry_line(d: &DisplayHologram) -> String {
    format!(
        " &8\u{2022} &b{} &8| &7{}, {:.2}, {:.2}, {:.2}",
        d.name, d.location.world, d.location.x, d.location.y, d.location.z
    )
}

fn paged(
    env: &Env<'_>,
    title: &str,
    subtitle: &str,
    entries: Vec<String>,
    page: Option<&str>,
) -> Reply {
    let pages = entries.len().div_ceil(PAGE_SIZE).max(1);
    let current = match page {
        None => 1,
        Some(p) => match p.trim().parse::<usize>() {
            Ok(n) if (1..=pages).contains(&n) => n,
            _ => {
                return Err(vec![say(
                    env,
                    "display.invalid_page",
                    "{prefix}&cPage must be a valid integer between 1 and %1$s.",
                    &[&pages.to_string()],
                )]);
            }
        },
    };
    let mut out = vec![
        String::new(),
        format!(" &3&l{title} - #{current}"),
        format!(" &f{subtitle}"),
        String::new(),
    ];
    out.extend(
        entries
            .into_iter()
            .skip((current - 1) * PAGE_SIZE)
            .take(PAGE_SIZE),
    );
    if pages > 1 {
        out.push(String::new());
        out.push(format!(" &7Page {current} of {pages}"));
    }
    Ok(out)
}

fn list(env: &Env<'_>, page: Option<&str>) -> Reply {
    let all = env.displays.all();
    if all.is_empty() {
        return Err(vec![env.lang.format("display.list.no_displays", &[])]);
    }
    paged(
        env,
        "DISPLAYS LIST",
        "List of all existing displays.",
        all.iter().map(|d| entry_line(d)).collect(),
        page,
    )
}

fn nearby(env: &Env<'_>, args: &[&str]) -> Reply {
    let range = parse_number(env, args[0])?;
    if range < 0.0 {
        return Err(number_error(env, args[0]));
    }
    let here = player_location(env, false)?;
    let mut found: Vec<(f64, Arc<DisplayHologram>)> = env
        .displays
        .all()
        .into_iter()
        .filter(|d| d.location.world == here.world)
        .map(|d| (d.location.pos().distance_squared(&here.pos()), d))
        .filter(|(dist, _)| *dist <= range * range)
        .collect();
    if found.is_empty() {
        return Err(vec![env.lang.format("display.nearby.no_displays", &[])]);
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
    paged(
        env,
        "NEARBY DISPLAYS",
        "List of nearby displays.",
        found.iter().map(|(_, d)| entry_line(d)).collect(),
        args.get(1).copied(),
    )
}

fn applicable(
    env: &Env<'_>,
    d: &DisplayHologram,
    name: &str,
) -> Result<&'static AttributeDef, Vec<String>> {
    attribute(name)
        .filter(|a| a.kinds.contains(&d.kind))
        .ok_or_else(|| vec![env.lang.format("display.attribute.does_not_exist", &[name])])
}

fn attribute_cmd(env: &Env<'_>, args: &[&str]) -> Reply {
    let d = get(env, args[0])?;
    let def = applicable(env, &d, args[1])?;
    if args.len() == 2 {
        return Ok(vec![match d.attr(def.name) {
            Some(v) => env
                .lang
                .format("display.attribute.get", &[&d.name, def.name, &v.text()]),
            None => env
                .lang
                .format("display.attribute.get_not_set", &[&d.name, def.name]),
        }]);
    }
    let value = attr::parse_value(def, &args[2..])
        .map_err(|e| vec![env.lang.format("display.attribute.invalid_value", &[&e])])?;
    let shown = value.text();
    env.displays
        .update(args[0], &mut |d| d.set_attr(def.name, value.clone()))
        .map_err(|e| hub_error(env, args[0], &e))?;
    Ok(vec![env.lang.format(
        "display.attribute.set",
        &[&d.name, def.name, &shown],
    )])
}

fn reset_attribute(env: &Env<'_>, name: &str, attr_name: &str) -> Reply {
    let d = get(env, name)?;
    let def = applicable(env, &d, attr_name)?;
    let defaults = env.displays.defaults();
    env.displays
        .update(name, &mut |d| defaults.reset(d, def))
        .map_err(|e| hub_error(env, name, &e))?;
    Ok(vec![
        env.lang
            .format("display.attribute.reset", &[name, def.name]),
    ])
}

fn list_attributes(env: &Env<'_>, name: &str) -> Reply {
    let d = get(env, name)?;
    if d.attributes.is_empty() {
        return Err(vec![say(
            env,
            "display.attribute.list.empty",
            "{prefix}&cDisplay &f%1$s&c has no attributes set.",
            &[name],
        )]);
    }
    let mut out = vec![env.lang.format("display.attribute.list.header", &[name])];
    for def in attributes_of(d.kind) {
        let shown = d
            .attr(def.name)
            .map_or_else(|| "-".to_owned(), |v| v.text());
        out.push(
            env.lang
                .format("display.attribute.list.entry", &[def.name, &shown]),
        );
    }
    Ok(out)
}

fn set_content(env: &Env<'_>, name: &str, raw: &str, kind: DisplayKind) -> Reply {
    of_kind(env, name, kind)?;
    if kind == DisplayKind::Block {
        let id = check_block(env, raw)?;
        env.displays
            .update(name, &mut |d| d.block = Some(id.clone()))
            .map_err(|e| hub_error(env, name, &e))?;
        Ok(vec![env.lang.format("display.block_set", &[name, &id])])
    } else {
        let id = check_item(env, raw)?;
        env.displays
            .update(name, &mut |d| d.item = Some(id.clone()))
            .map_err(|e| hub_error(env, name, &e))?;
        Ok(vec![env.lang.format("display.item_set", &[name, &id])])
    }
}

fn line_index(env: &Env<'_>, text: &str, len: usize, what: &str) -> Result<usize, Vec<String>> {
    match text.trim().parse::<usize>() {
        Ok(n) if n >= 1 && n <= len => Ok(n - 1),
        _ => Err(vec![say(
            env,
            "display.text.line.out_of_bounds",
            "{prefix}&c%1$s out of bounds.",
            &[what],
        )]),
    }
}

fn lines(env: &Env<'_>, sub: &str, args: &[&str]) -> Reply {
    let d = of_kind(env, args[0], DisplayKind::Text)?;
    let name = args[0];
    let len = d.lines.len();
    let edit = |f: &mut dyn FnMut(&mut Vec<String>)| {
        env.displays
            .update(name, &mut |d| f(&mut d.lines))
            .map_err(|e| hub_error(env, name, &e))
    };
    match sub {
        "addline" => {
            let text = args[1..].join(" ");
            edit(&mut |l| l.push(text.clone()))?;
            Ok(vec![env.lang.format("display.text.line.added", &[name])])
        }
        "insertline" | "setline" => {
            if args.len() < 3 {
                return Err(usage(
                    env,
                    super::find(Group::Displays, sub).unwrap_or(&SPECS[0]),
                ));
            }
            let i = line_index(env, args[1], len, "Line index")?;
            let text = args[2..].join(" ");
            if sub == "insertline" {
                edit(&mut |l| l.insert(i, text.clone()))?;
                Ok(vec![
                    env.lang
                        .format("display.text.line.inserted", &[name, args[1]]),
                ])
            } else {
                edit(&mut |l| l[i] = text.clone())?;
                Ok(vec![
                    env.lang.format("display.text.line.set", &[name, args[1]]),
                ])
            }
        }
        "removeline" => {
            let i = line_index(env, args[1], len, "Line index")?;
            edit(&mut |l| {
                l.remove(i);
            })?;
            Ok(vec![
                env.lang
                    .format("display.text.line.removed", &[name, args[1]]),
            ])
        }
        _ => {
            if args.len() < 3 {
                return Err(usage(
                    env,
                    super::find(Group::Displays, sub).unwrap_or(&SPECS[0]),
                ));
            }
            let a = line_index(env, args[1], len, "Line 1 index")?;
            let b = line_index(env, args[2], len, "Line 2 index")?;
            if a == b {
                return Err(vec![
                    env.lang
                        .format("display.text.line.cannot_swap_self", &[name]),
                ]);
            }
            edit(&mut |l| l.swap(a, b))?;
            Ok(vec![env.lang.format(
                "display.text.line.swapped",
                &[name, args[1], args[2]],
            )])
        }
    }
}

/// Tab completion candidates for the last word of `words` (the words after the sub command
/// name, the last one possibly partial; it is not filtered by prefix here).
#[must_use]
pub fn suggest(env: &Env<'_>, spec: &CommandSpec, words: &[&str]) -> Vec<String> {
    let n = words.len();
    if n == 0 {
        return Vec::new();
    }
    let names = || env.displays.names();
    let display = |i: usize| words.get(i).and_then(|w| env.displays.get(w));
    match (spec.name, n) {
        ("create", 1) => DisplayKind::ALL
            .iter()
            .map(|k| k.name().to_owned())
            .collect(),
        ("create", 2) => vec!["<name>".to_owned()],
        ("create", 3) => match DisplayKind::parse(words[0]) {
            Some(DisplayKind::Item) => env.displays.host().item_ids(),
            Some(DisplayKind::Block) => env.displays.host().block_ids(),
            Some(DisplayKind::Text) => vec!["Hello World!".to_owned()],
            None => Vec::new(),
        },
        ("list", 1) => page_numbers(env.displays.len()),
        ("nearby", 1) => vec!["16".to_owned(), "32".to_owned(), "64".to_owned()],
        ("nearby", 2) => page_numbers(env.displays.len()),
        ("move", 2..=4) => display(0).map_or_else(Vec::new, |d| {
            let l = &d.location;
            let v = [l.x, l.y, l.z][n - 2];
            vec![format_coord(v), "~".to_owned()]
        }),
        ("set-facing", 2) => ["0", "45", "90", "135", "180", "-45", "-90", "-135"]
            .map(String::from)
            .to_vec(),
        ("set-facing", 3) => ["0", "45", "90", "-45", "-90"].map(String::from).to_vec(),
        ("display-range", 2) => ["16", "32", "64", "128", "256"].map(String::from).to_vec(),
        ("update-interval", 2) => ["20", "40", "100"].map(String::from).to_vec(),
        ("attribute", 2) | ("reset-attribute", 2) => display(0).map_or_else(Vec::new, |d| {
            attributes_of(d.kind).map(|a| a.name.to_owned()).collect()
        }),
        ("attribute", _) if n >= 3 => display(0)
            .and_then(|d| attribute(words[1]).filter(|a| a.kinds.contains(&d.kind)))
            .map_or_else(Vec::new, |def| {
                attr::hints(def, &words[2..], &env.players.online_names())
            }),
        ("set-block", 2) => env.displays.host().block_ids(),
        ("set-item", 2) => env.displays.host().item_ids(),
        ("insertline" | "removeline" | "setline", 2) | ("swap-lines", 2 | 3) => display(0)
            .map_or_else(Vec::new, |d| {
                (1..=d.lines.len()).map(|i| i.to_string()).collect()
            }),
        (_, 1)
            if spec
                .args
                .first()
                .is_some_and(|a| a.kind == ArgKind::Display) =>
        {
            names()
        }
        _ => Vec::new(),
    }
}

fn page_numbers(count: usize) -> Vec<String> {
    (1..=count.div_ceil(PAGE_SIZE))
        .map(|p| p.to_string())
        .collect()
}

#[cfg(test)]
mod edge_e_displays_cmd;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{self, Sender};
    use crate::config::Config;
    use crate::contracts::{IdleEngine, MemoryRegistry, NoPersist, NoPlayers};
    use crate::lang::Lang;
    use crate::model::PlayerId;
    use crate::model::display::AttributeValue;
    use crate::model::display::hub::{DisplayHost, DisplayHub};
    use crate::model::display::value::{Alignment, Billboard, Rgba};
    use std::sync::Mutex;

    #[derive(Default)]
    struct World {
        at: Mutex<Option<Location>>,
        teleports: Mutex<Vec<Location>>,
    }

    impl DisplayHost for World {
        fn player_location(&self, _: PlayerId, eye: bool) -> Option<Location> {
            self.at.lock().unwrap().clone().map(|mut l| {
                if eye {
                    l.y += 1.62;
                }
                l
            })
        }

        fn teleport(&self, _: PlayerId, to: &Location) -> Result<(), String> {
            self.teleports.lock().unwrap().push(to.clone());
            Ok(())
        }

        fn world_exists(&self, w: &str) -> bool {
            w != "gone"
        }

        fn is_item(&self, id: &str) -> bool {
            !id.contains("nothing")
        }

        fn is_block(&self, id: &str) -> bool {
            !id.contains("nothing") && !id.contains("sword")
        }

        fn item_ids(&self) -> Vec<String> {
            vec!["minecraft:stone".into()]
        }

        fn block_ids(&self) -> Vec<String> {
            vec!["minecraft:dirt".into()]
        }
    }

    struct Fx {
        lang: Lang,
        config: Config,
        registry: MemoryRegistry,
        hub: DisplayHub,
        world: Arc<World>,
    }

    impl Fx {
        fn new() -> Self {
            let world = Arc::new(World::default());
            *world.at.lock().unwrap() = Some(Location {
                world: "w".into(),
                x: 10.5,
                y: 64.0,
                z: -3.5,
                yaw: 45.0,
                pitch: 10.0,
            });
            let hub = DisplayHub::new();
            hub.set_host(world.clone());
            Self {
                lang: Lang::default(),
                config: Config::default(),
                registry: MemoryRegistry::default(),
                hub,
                world,
            }
        }

        fn env_for<'a>(&'a self, has: &'a dyn Fn(&str) -> bool, sender: Sender) -> Env<'a> {
            Env {
                lang: &self.lang,
                config: &self.config,
                plugin_name: "DH",
                version: "0",
                has_node: has,
                sender,
                registry: &self.registry,
                persist: &NoPersist,
                engine: &IdleEngine,
                players: &NoPlayers,
                displays: &self.hub,
                editor: &crate::editor::NoEditor,
                host: &crate::commands::NoHost,
            }
        }

        fn run_as(&self, sender: Sender, line: &str) -> Vec<String> {
            let all = |_: &str| true;
            commands::run(&self.env_for(&all, sender), line)
        }

        fn run(&self, line: &str) -> Vec<String> {
            self.run_as(Sender::Player(PlayerId(1)), line)
        }

        fn text(&self, line: &str) -> String {
            self.run(line).join("\n")
        }
    }

    fn mk(fx: &Fx) {
        assert!(
            fx.text("displays create TEXT shop Hello world")
                .contains("Created display")
        );
    }

    #[test]
    fn the_table_is_consistent() {
        assert_eq!(SPECS.len(), 26);
        for s in SPECS {
            assert_eq!(s.group, Group::Displays);
            assert!(!s.summary.is_empty());
            let optional_first = s.args.iter().position(|a| a.optional);
            if let Some(i) = optional_first {
                assert!(s.args[i..].iter().all(|a| a.optional), "{}", s.name);
            }
        }
        let find = |w: &str| commands::find(Group::Displays, w).map(|s| s.name);
        for (alias, canon) in [
            ("new", "create"),
            ("c", "create"),
            ("del", "delete"),
            ("mv", "move"),
            ("mvhr", "movehere"),
            ("tp", "teleport"),
            ("tele", "teleport"),
            ("setfacing", "set-facing"),
            ("facing", "set-facing"),
            ("face", "set-facing"),
            ("displayrange", "display-range"),
            ("updateinterval", "update-interval"),
            ("near", "nearby"),
            ("resetattribute", "reset-attribute"),
            ("listattributes", "list-attributes"),
            ("setblock", "set-block"),
            ("setitem", "set-item"),
            ("item", "set-item"),
            ("appendline", "addline"),
            ("remline", "removeline"),
            ("swaplines", "swap-lines"),
            ("?", "help"),
        ] {
            assert_eq!(find(alias), Some(canon), "{alias}");
        }
    }

    #[test]
    fn create_text_item_block() {
        let fx = Fx::new();
        let out = fx.text("displays create TEXT shop Hello world\\nsecond");
        assert!(
            out.contains("Created display") && out.contains("shop"),
            "{out}"
        );
        let d = fx.hub.get("shop").unwrap();
        assert_eq!(d.lines, vec!["Hello world", "second"]);
        assert_eq!(
            (d.location.x, d.location.y, d.location.yaw),
            (10.5, 64.0, 45.0)
        );
        assert!(d.attr("billboard").is_some(), "defaults are applied");
        assert!(
            fx.text("d create item sword minecraft:diamond_sword")
                .contains("Created")
        );
        assert_eq!(
            fx.hub.get("sword").unwrap().item.as_deref(),
            Some("minecraft:diamond_sword")
        );
        assert!(fx.text("d create BLOCK b dirt").contains("Created"));
        assert_eq!(
            fx.hub.get("b").unwrap().block.as_deref(),
            Some("minecraft:dirt")
        );
        assert!(
            fx.text("d create block b2 oak_stairs[facing=east]")
                .contains("Created")
        );
    }

    #[test]
    fn create_errors() {
        let fx = Fx::new();
        assert!(fx.text("d create SPHERE x").contains("TEXT, ITEM, BLOCK"));
        assert!(fx.text("d create TEXT").contains("Usage"));
        assert!(
            fx.text("d create TEXT bad!name hi")
                .contains("may only contain")
        );
        assert!(fx.text("d create ITEM x").contains("needs an item"));
        assert!(fx.text("d create BLOCK x").contains("needs a block type"));
        assert!(
            fx.text("d create ITEM x nothing")
                .contains("Invalid item type")
        );
        assert!(
            fx.text("d create BLOCK x diamond_sword")
                .contains("Invalid block type")
        );
        assert!(
            fx.text("d create BLOCK x a[b]")
                .contains("Invalid block type")
        );
        mk(&fx);
        assert!(
            fx.text("d create TEXT shop again")
                .contains("already exists")
        );
        assert!(
            fx.run_as(Sender::Console, "d create TEXT c hi")[0]
                .contains("can only be executed by player")
        );
        *fx.world.at.lock().unwrap() = None;
        assert!(fx.text("d create TEXT lost hi").contains("position"));
        assert!(fx.hub.get("lost").is_none());
    }

    #[test]
    fn default_text_and_eye_level() {
        let mut fx = Fx::new();
        fx.config.displays_eye_level = true;
        fx.text("d create TEXT a");
        let d = fx.hub.get("a").unwrap();
        assert_eq!(d.lines, vec!["Default Line"]);
        assert!((d.location.y - 65.62).abs() < 1e-9);
    }

    #[test]
    fn delete_rename_clone() {
        let fx = Fx::new();
        mk(&fx);
        assert!(fx.text("d rename shop shop2").contains("Renamed"));
        assert!(fx.hub.get("shop").is_none() && fx.hub.get("shop2").is_some());
        assert!(fx.text("d rename nope x").contains("does not exist"));
        assert!(fx.text("d rename shop2 bad!").contains("may only contain"));
        fx.text("d create TEXT other x");
        assert!(fx.text("d rename shop2 other").contains("already exists"));
        *fx.world.at.lock().unwrap() = Some(Location {
            world: "w".into(),
            x: 1.0,
            y: 2.0,
            z: 3.0,
            yaw: 0.0,
            pitch: 0.0,
        });
        assert!(fx.text("d clone shop2 copy").contains("Cloned"));
        let c = fx.hub.get("copy").unwrap();
        assert_eq!(
            (c.location.x, c.location.y, c.location.z, c.location.yaw),
            (1.0, 2.0, 3.0, 45.0)
        );
        assert_eq!(c.lines, fx.hub.get("shop2").unwrap().lines);
        assert!(fx.text("d clone shop2 copy").contains("already exists"));
        assert!(
            fx.run_as(Sender::Console, "d clone shop2 z")[0]
                .contains("can only be executed by player")
        );
        assert!(fx.text("d delete copy").contains("Deleted"));
        assert!(fx.text("d del copy").contains("does not exist"));
    }

    #[test]
    fn enable_disable_and_move() {
        let fx = Fx::new();
        mk(&fx);
        assert!(fx.text("d disable shop").contains("Disabled"));
        assert!(!fx.hub.get("shop").unwrap().settings.enabled);
        assert!(fx.text("d enable shop").contains("Enabled"));
        assert!(fx.text("d move shop 1 2 3").contains("Moved"));
        let l = fx.hub.get("shop").unwrap().location.clone();
        assert_eq!((l.x, l.y, l.z, l.yaw), (1.0, 2.0, 3.0, 45.0));
        fx.text("d move shop ~ ~5 ~-1.5");
        let l = fx.hub.get("shop").unwrap().location.clone();
        assert_eq!((l.x, l.y, l.z), (1.0, 7.0, 1.5));
        assert!(fx.text("d move shop a 2 3").contains("not a valid number"));
        assert!(fx.text("d move shop ~x 2 3").contains("not a valid number"));
        assert!(
            fx.text("d move shop NaN 2 3")
                .contains("not a valid number")
        );
        assert!(fx.text("d move shop 1 2").contains("Usage"));
        assert!(fx.run_as(Sender::Console, "d move shop 5 5 5")[0].contains("Moved"));
        assert!(fx.text("d move nope 1 2 3").contains("does not exist"));
    }

    #[test]
    fn movehere_teleport_center() {
        let fx = Fx::new();
        mk(&fx);
        fx.text("d move shop 0 0 0");
        assert!(fx.text("d movehere shop").contains("Moved"));
        let l = fx.hub.get("shop").unwrap().location.clone();
        assert_eq!((l.x, l.y, l.z), (10.5, 64.0, -3.5));
        fx.text("d move shop 3.7 5 -2.2");
        fx.text("d center shop");
        let l = fx.hub.get("shop").unwrap().location.clone();
        assert_eq!((l.x, l.y, l.z), (3.5, 5.0, -2.5));
        assert!(fx.text("d tp shop").contains("Teleported"));
        assert_eq!(fx.world.teleports.lock().unwrap().len(), 1);
        fx.hub
            .update("shop", &mut |d| d.location.world = "gone".into())
            .unwrap();
        assert!(fx.text("d teleport shop").contains("world of this display"));
        assert!(
            fx.run_as(Sender::Console, "d tp shop")[0].contains("can only be executed by player")
        );
        assert!(
            fx.run_as(Sender::Console, "d movehere shop")[0]
                .contains("can only be executed by player")
        );
    }

    #[test]
    fn facing_range_interval() {
        let fx = Fx::new();
        mk(&fx);
        assert!(fx.text("d set-facing shop 90").contains("Facing"));
        let l = fx.hub.get("shop").unwrap().location.clone();
        assert_eq!((l.yaw, l.pitch), (90.0, 10.0));
        fx.text("d face shop -180 -90");
        let l = fx.hub.get("shop").unwrap().location.clone();
        assert_eq!((l.yaw, l.pitch), (-180.0, -90.0));
        assert!(fx.text("d facing shop 181").contains("Yaw must be"));
        assert!(fx.text("d facing shop x").contains("Yaw must be"));
        assert!(fx.text("d facing shop 0 91").contains("Pitch must be"));
        assert!(fx.text("d display-range shop 100").contains("is now"));
        assert_eq!(fx.hub.get("shop").unwrap().settings.display_range, 100.0);
        assert!(
            fx.text("d displayrange shop 0.5")
                .contains("between 1 and 256")
        );
        assert!(
            fx.text("d displayrange shop 257")
                .contains("between 1 and 256")
        );
        assert!(
            fx.text("d displayrange shop abc")
                .contains("between 1 and 256")
        );
        assert!(fx.text("d update-interval shop 40").contains("is now"));
        assert_eq!(fx.hub.get("shop").unwrap().settings.update_interval, 40);
        for bad in ["0", "1201", "-3", "x", "1.5"] {
            assert!(
                fx.text(&format!("d updateinterval shop {bad}"))
                    .contains("between 1 and 1200"),
                "{bad}"
            );
        }
    }

    #[test]
    fn list_and_nearby_paginate() {
        let fx = Fx::new();
        assert!(fx.text("d list").contains("no displays"));
        assert!(fx.text("d nearby 10").contains("no displays nearby"));
        for i in 0..20 {
            fx.text(&format!("d create TEXT d{i:02} x"));
            fx.hub
                .update(&format!("d{i:02}"), &mut |d| d.location.x = f64::from(i))
                .unwrap();
        }
        let p1 = fx.run("d list");
        assert_eq!(p1.iter().filter(|l| l.contains('\u{2022}')).count(), 15);
        assert!(p1[1].contains("DISPLAYS LIST - #1") && p1.last().unwrap().contains("Page 1 of 2"));
        let p2 = fx.run("d list 2");
        assert_eq!(p2.iter().filter(|l| l.contains('\u{2022}')).count(), 5);
        assert!(fx.text("d list 3").contains("Page must be"));
        assert!(fx.text("d list 0").contains("Page must be"));
        assert!(fx.text("d list x").contains("Page must be"));
        assert!(fx.run_as(Sender::Console, "d list")[0].contains("can only be executed by player"));
        // the player stands at x = 10.5: d10 is nearest.
        let n = fx.run("d nearby 3");
        let entries: Vec<_> = n.iter().filter(|l| l.contains('\u{2022}')).collect();
        assert_eq!(entries.len(), 6, "{n:?}");
        assert!(entries[0].contains("d10") || entries[0].contains("d11"));
        assert!(fx.text("d nearby abc").contains("not a valid number"));
        assert!(fx.text("d nearby -1").contains("not a valid number"));
        fx.hub
            .update("d00", &mut |d| d.location.world = "other".into())
            .unwrap();
        assert!(!fx.text("d nearby 1000").contains("d00"));
    }

    #[test]
    fn attributes_get_set_reset_list() {
        let fx = Fx::new();
        mk(&fx);
        assert!(fx.text("d attribute shop scale").contains("is &b1 1 1"));
        assert!(fx.text("d attribute shop yaw").contains("not set"));
        assert!(
            fx.text("d attribute shop scale 2")
                .contains("is now &b2 2 2")
        );
        assert_eq!(
            fx.hub.get("shop").unwrap().attr("scale"),
            Some(&AttributeValue::Vector3f([2.0; 3]))
        );
        fx.text("d attribute shop alignment left");
        fx.text("d attribute shop billboard fixed");
        fx.text("d attribute shop background-color RGBA 1 2 3 4");
        fx.text("d attribute shop yaw -45.5");
        let d = fx.hub.get("shop").unwrap();
        assert_eq!(
            d.attr("alignment"),
            Some(&AttributeValue::TextAlignment(Alignment::Left))
        );
        assert_eq!(
            d.attr("billboard"),
            Some(&AttributeValue::Billboard(Billboard::Fixed))
        );
        assert_eq!(
            d.attr("background-color"),
            Some(&AttributeValue::Rgba(Rgba::new(1, 2, 3, 4)))
        );
        assert_eq!(d.attr("yaw"), Some(&AttributeValue::Float(-45.5)));
        assert!(
            fx.text("d attribute shop background-color chroma 10")
                .contains("CHROMA 10")
        );
        assert!(
            fx.text("d attribute shop scale 0")
                .contains("Invalid value")
        );
        assert!(
            fx.text("d attribute shop scale abc")
                .contains("must be a number")
        );
        assert!(
            fx.text("d attribute shop nope 1")
                .contains("does not exist")
        );
        assert!(
            fx.text("d attribute shop enchanted true")
                .contains("does not exist")
        );
        assert!(fx.text("d attribute nope scale").contains("does not exist"));
        assert!(fx.text("d attribute shop").contains("Usage"));
        assert!(
            fx.text("d reset-attribute shop scale")
                .contains("Reset attribute")
        );
        assert_eq!(
            fx.hub.get("shop").unwrap().attr("scale"),
            Some(&AttributeValue::Vector3f([1.0; 3]))
        );
        assert!(fx.text("d resetattribute shop yaw").contains("Reset"));
        assert!(fx.hub.get("shop").unwrap().attr("yaw").is_none());
        let list = fx.run("d list-attributes shop");
        assert!(list[0].contains("Attributes of"));
        assert_eq!(list.len(), 1 + 14);
        assert!(list.iter().any(|l| l.contains("yaw") && l.contains('-')));
        assert!(
            list.iter()
                .any(|l| l.contains("alignment") && l.contains("LEFT"))
        );
        fx.hub
            .update("shop", &mut |d| d.attributes.clear())
            .unwrap();
        assert!(fx.text("d listattributes shop").contains("no attributes"));
    }

    #[test]
    fn reset_uses_the_configured_defaults() {
        let fx = Fx::new();
        let (defaults, _) = crate::model::display::defaults::AttributeDefaults::parse(
            "display:\n  TEXT:\n    scale: {enabled: true, value-type: vector3f, value: {x: 4, y: 4, z: 4}}\n",
        );
        fx.hub.set_defaults(Arc::new(defaults));
        mk(&fx);
        assert_eq!(
            fx.hub.get("shop").unwrap().attr("scale"),
            Some(&AttributeValue::Vector3f([4.0; 3]))
        );
        fx.text("d attribute shop scale 9");
        fx.text("d reset-attribute shop scale");
        assert_eq!(
            fx.hub.get("shop").unwrap().attr("scale"),
            Some(&AttributeValue::Vector3f([4.0; 3]))
        );
    }

    #[test]
    fn set_item_and_block() {
        let fx = Fx::new();
        fx.text("d create ITEM i stone");
        fx.text("d create BLOCK b stone");
        mk(&fx);
        assert!(fx.text("d set-item i diamond").contains("Item of"));
        assert_eq!(
            fx.hub.get("i").unwrap().item.as_deref(),
            Some("minecraft:diamond")
        );
        assert!(fx.text("d setitem i nothing").contains("Invalid item type"));
        assert!(fx.text("d set-item b diamond").contains("wrong type"));
        assert!(fx.text("d set-item shop diamond").contains("wrong type"));
        assert!(fx.text("d set-block b oak_log").contains("Block of"));
        assert_eq!(
            fx.hub.get("b").unwrap().block.as_deref(),
            Some("minecraft:oak_log")
        );
        assert!(
            fx.text("d block b diamond_sword")
                .contains("Invalid block type")
        );
        assert!(fx.text("d set-block i stone").contains("wrong type"));
        assert!(fx.text("d set-block nope stone").contains("does not exist"));
    }

    #[test]
    fn text_line_commands() {
        let fx = Fx::new();
        mk(&fx);
        let lines = |fx: &Fx| fx.hub.get("shop").unwrap().lines.clone();
        assert!(
            fx.text("d addline shop second line")
                .contains("Added a line")
        );
        fx.text("d appendline shop third");
        assert_eq!(lines(&fx), vec!["Hello world", "second line", "third"]);
        assert!(fx.text("d insertline shop 2 inserted").contains("Inserted"));
        assert_eq!(
            lines(&fx),
            vec!["Hello world", "inserted", "second line", "third"]
        );
        assert!(fx.text("d setline shop 1 new first").contains("Changed"));
        assert_eq!(lines(&fx)[0], "new first");
        assert!(fx.text("d removeline shop 2").contains("Removed"));
        assert_eq!(lines(&fx), vec!["new first", "second line", "third"]);
        assert!(fx.text("d remline shop 3").contains("Removed"));
        assert!(fx.text("d swap-lines shop 1 2").contains("Swapped"));
        assert_eq!(lines(&fx), vec!["second line", "new first"]);
        assert!(
            fx.text("d swaplines shop 2 2")
                .contains("cannot be swapped")
        );
        for bad in [
            "d insertline shop 0 x",
            "d insertline shop 3 x",
            "d setline shop -1 x",
            "d setline shop a x",
            "d removeline shop 9",
            "d swap-lines shop 1 5",
            "d swap-lines shop 0 1",
        ] {
            assert!(fx.text(bad).contains("out of bounds"), "{bad}");
        }
        assert!(fx.text("d insertline shop 1").contains("Usage"));
        assert!(fx.text("d swap-lines shop 1").contains("Usage"));
        fx.text("d create BLOCK b stone");
        assert!(fx.text("d addline b x").contains("wrong type"));
        assert!(fx.text("d addline nope x").contains("does not exist"));
        fx.hub.update("shop", &mut |d| d.lines.clear()).unwrap();
        assert!(fx.text("d insertline shop 1 x").contains("out of bounds"));
        assert!(fx.text("d addline shop only").contains("Added"));
    }

    #[test]
    fn permissions_follow_the_nodes() {
        let fx = Fx::new();
        mk(&fx);
        let run = |has: &dyn Fn(&str) -> bool, line: &str| {
            commands::run(&fx.env_for(has, Sender::Player(PlayerId(1))), line)[0].clone()
        };
        assert!(run(&|_| false, "d delete shop").contains("not allowed"));
        assert!(run(&|n| n == "dh.command.displays.delete", "d delete shop").contains("Deleted"));
        mk(&fx);
        assert!(run(&|n| n == "dh.command.displays", "d delete shop").contains("Deleted"));
        mk(&fx);
        assert!(run(&|n| n == "dh.admin", "d delete shop").contains("Deleted"));
        mk(&fx);
        assert!(
            run(
                &|n| n == "dh.command.displays.text.addline",
                "d addline shop x"
            )
            .contains("Added")
        );
        assert!(
            run(&|n| n == "dh.command.displays.addline", "d addline shop x")
                .contains("not allowed")
        );
        assert!(
            run(
                &|n| n == "dh.command.displays.setline",
                "d setline shop 1 x"
            )
            .contains("not allowed")
        );
    }

    #[test]
    fn help_lists_what_the_sender_may_use() {
        let fx = Fx::new();
        let all = fx.run("d help");
        assert_eq!(all.len(), 1 + SPECS.len());
        let some = commands::run(
            &fx.env_for(
                &|n| n == "dh.command.displays.list" || n == "dh.command.displays.help",
                Sender::Console,
            ),
            "displays ?",
        );
        assert_eq!(some.len(), 3, "{some:?}");
    }

    #[test]
    fn persistence_is_called_for_every_mutation() {
        struct Rec(Mutex<Vec<String>>);
        impl crate::model::display::hub::DisplayStore for Rec {
            fn save(&self, d: &DisplayHologram) -> Result<(), String> {
                self.0.lock().unwrap().push(format!("save {}", d.name));
                Ok(())
            }
            fn delete(&self, n: &str) -> Result<bool, String> {
                self.0.lock().unwrap().push(format!("delete {n}"));
                Ok(true)
            }
        }
        let fx = Fx::new();
        let rec = Arc::new(Rec(Mutex::new(Vec::new())));
        fx.hub.set_store(rec.clone());
        mk(&fx);
        for c in [
            "d attribute shop yaw 5",
            "d move shop 1 2 3",
            "d addline shop x",
            "d disable shop",
            "d rename shop s2",
            "d delete s2",
        ] {
            fx.text(c);
        }
        assert_eq!(
            *rec.0.lock().unwrap(),
            vec![
                "save shop",
                "save shop",
                "save shop",
                "save shop",
                "save shop",
                "save s2",
                "delete shop",
                "delete s2"
            ]
        );
    }

    #[test]
    fn a_save_failure_is_reported() {
        struct Bad;
        impl crate::model::display::hub::DisplayStore for Bad {
            fn save(&self, _: &DisplayHologram) -> Result<(), String> {
                Err("disk full".into())
            }
            fn delete(&self, _: &str) -> Result<bool, String> {
                Ok(false)
            }
        }
        let fx = Fx::new();
        fx.hub.set_store(Arc::new(Bad));
        assert!(fx.text("d create TEXT a hi").contains("disk full"));
    }

    #[test]
    fn lang_overrides_apply_to_new_messages() {
        let mut fx = Fx::new();
        let (lang, _) = Lang::from_yaml("'display.invalid_number': 'bad number %1$s'\n");
        fx.lang = lang;
        mk(&fx);
        assert!(fx.text("d move shop x 1 1").contains("bad number x"));
    }

    #[test]
    fn suggestions() {
        let fx = Fx::new();
        mk(&fx);
        fx.text("d create ITEM i stone");
        let all = |_: &str| true;
        let env = fx.env_for(&all, Sender::Console);
        let spec = |n: &str| commands::find(Group::Displays, n).unwrap();
        let s = |cmd: &str, words: &[&str]| suggest(&env, spec(cmd), words);
        assert_eq!(s("create", &[""]), vec!["TEXT", "ITEM", "BLOCK"]);
        assert_eq!(s("create", &["ITEM", "x", ""]), vec!["minecraft:stone"]);
        assert_eq!(s("create", &["BLOCK", "x", ""]), vec!["minecraft:dirt"]);
        assert_eq!(s("create", &["TEXT", "x", ""]), vec!["Hello World!"]);
        assert_eq!(s("delete", &["s"]), vec!["i", "shop"]);
        assert!(s("delete", &["shop", ""]).is_empty());
        assert_eq!(s("attribute", &["shop", ""]).len(), 14);
        assert_eq!(s("attribute", &["i", ""]).len(), 13);
        assert_eq!(s("attribute", &["nope", ""]).len(), 0);
        assert_eq!(s("attribute", &["shop", "billboard", "c"]).len(), 4);
        assert!(s("attribute", &["shop", "enchanted", ""]).is_empty());
        assert!(s("attribute", &["i", "enchanted", ""]).contains(&"true".to_owned()));
        assert!(s("attribute", &["shop", "background-color", ""]).contains(&"CHROMA".to_owned()));
        assert_eq!(s("move", &["shop", ""]), vec!["10.5", "~"]);
        assert_eq!(s("move", &["shop", "1", "2", ""]).len(), 2);
        assert_eq!(s("removeline", &["shop", ""]), vec!["1"]);
        assert_eq!(s("swap-lines", &["shop", "1", ""]), vec!["1"]);
        assert_eq!(s("list", &[""]), vec!["1"]);
        assert_eq!(s("set-item", &["i", ""]), vec!["minecraft:stone"]);
        assert_eq!(s("reset-attribute", &["shop", ""]).len(), 14);
        assert!(s("create", &[]).is_empty());
    }

    #[test]
    fn huge_and_odd_input_never_panics() {
        let fx = Fx::new();
        mk(&fx);
        let long = "x".repeat(10_000);
        for c in [
            format!("d addline shop {long}"),
            format!("d attribute shop skull-texture {long}"),
            format!("d attribute shop scale {long}"),
            format!("d create TEXT {long} y"),
            "d attribute shop background-color HEX \u{1F600}\u{1F600}\u{1F600}".to_owned(),
            "d move shop 1e999 0 0".to_owned(),
            "d create TEXT \u{fc}ber hi".to_owned(),
            "displays".to_owned(),
            "d ".to_owned(),
        ] {
            let _ = fx.run(&c);
        }
        assert!(
            fx.hub
                .get("shop")
                .unwrap()
                .lines
                .iter()
                .any(|l| l.len() == 10_000)
        );
    }
}
