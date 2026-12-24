//! `/dh hologram ...` (and the `/dh create`-style shortcuts).

use super::args::{
    Args, MAX_COORD, f2, java_float, location_option, parse_bool, parse_coord, parse_int,
};
use super::cx::{Cx, R, edit_guard, name_allowed};
use super::help;
use super::spec::{CommandSpec, Group};
use super::{Reply, TeleportError};
use crate::model::flags::Flag;
use crate::model::{Facing, Hologram, Location};

/// Runs one hologram sub command (`spec` is permission checked, `a` are the words after it).
///
/// # Errors
/// [`super::cx::Stop`] after a message was put into the reply.
pub fn run(cx: &mut Cx<'_, '_>, spec: &CommandSpec, a: &Args<'_>) -> R<()> {
    match spec.name {
        "help" => {
            help::group(cx, Group::Hologram);
            Ok(())
        }
        "create" => create(cx, a),
        "delete" => delete(cx, a),
        "clone" => clone(cx, a),
        "rename" => rename(cx, a),
        "enable" => set_enabled(cx, a, true),
        "disable" => set_enabled(cx, a, false),
        "info" => info(cx, a),
        "lines" => lines(cx, a),
        "move" => move_to(cx, a),
        "movehere" => move_here(cx, a),
        "teleport" => teleport(cx, a),
        "center" => center(cx, a),
        "align" => align(cx, a),
        "near" => near(cx, a),
        "update" => update(cx, a),
        "downorigin" => down_origin(cx, a),
        "setfacing" => set_facing(cx, a),
        "setdisplayrange" => set_range(cx, a, Range::Display),
        "setupdaterange" => set_range(cx, a, Range::Update),
        "setupdateinterval" => set_interval(cx, a),
        "setpermission" => set_permission(cx, a),
        "addflag" => flag(cx, a, true),
        "removeflag" => flag(cx, a, false),
        _ => cx.fail("not_implemented", &[&spec.usage()]),
    }
}

/// The location from a `-l:world:x:y:z` option; `None` when it does not parse.
fn parse_location_option(text: &str) -> Option<Location> {
    text.parse::<Location>().ok()
}

/// Whether every coordinate of a typed location is within [`MAX_COORD`].
fn location_in_range(l: &Location) -> bool {
    [l.x, l.y, l.z].iter().all(|v| v.abs() <= MAX_COORD)
}

fn create(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let name = a.at(0);
    if !name_allowed(name) {
        return cx.fail("hologram.invalid_name", &[name]);
    }
    if cx.name_taken(name, None) {
        return cx.fail("hologram.already_exists", &[name]);
    }
    let mut location: Option<Location> = None;
    let mut center = false;
    let mut content: Vec<&str> = Vec::new();
    for word in a.from(1) {
        if let Some(rest) = location_option(word) {
            if let Some(l) = parse_location_option(rest) {
                if !location_in_range(&l) {
                    return cx.fail("validation.not_a_number", &[word]);
                }
                location = Some(l);
                continue;
            }
        } else if word.eq_ignore_ascii_case("--center") {
            center = true;
            continue;
        }
        content.push(word);
    }
    let mut location = match location {
        Some(l) => {
            if !cx.env.host.world_exists(&l.world) {
                return cx.fail("hologram.world_does_not_exist", &[name]);
            }
            l
        }
        None => cx.sender_location()?,
    };
    if center {
        location = location.centered();
    }
    let facing = Facing::normalized(location.yaw);
    location.pitch = 0.0;
    location.yaw = facing.0;
    let text = cx.content(&content);
    let mut h = Hologram::new(name, location, &cx.env.config.defaults);
    h.facing = facing;
    h.pages[0].lines.clear();
    h.pages[0]
        .lines
        .push(crate::model::Line::new(text, &cx.env.config.defaults));
    let guard = edit_guard();
    if cx.name_taken(name, None) {
        drop(guard);
        return cx.fail("hologram.already_exists", &[name]);
    }
    let inserted = cx.env.registry.insert(h);
    if let Ok(h) = &inserted {
        cx.save(h);
    }
    drop(guard);
    match inserted {
        Ok(_) => {
            cx.env.engine.refresh(name);
            cx.say("hologram.created", &[name]);
            Ok(())
        }
        Err(e) => cx.edit_error(&e),
    }
}

fn delete(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let name = a.at(0);
    let h = cx.hologram(name)?;
    let guard = edit_guard();
    let removed = cx.env.registry.remove(&h.name);
    let deleted = removed.as_ref().map(|r| cx.env.persist.delete(&r.name));
    drop(guard);
    cx.env.engine.hide_everywhere(&h.name);
    if let Some(Err(e)) = deleted {
        let text = e.to_string();
        cx.say("save_failed", &[&h.name, &text]);
    }
    if removed.is_none() {
        return cx.fail("hologram.does_not_exist", &[name]);
    }
    cx.say("hologram.deleted", &[name]);
    Ok(())
}

/// Usage shown for a clone with an unusable location option.
const CLONE_USAGE: &str = "/dh hologram clone <hologram> <name> [temp] [-l:world:x:y:z]";

fn clone(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let (source, new_name) = (a.at(0), a.at(1));
    if !name_allowed(new_name) {
        return cx.fail("hologram.invalid_name", &[new_name]);
    }
    if cx.name_taken(new_name, None) {
        return cx.fail("hologram.already_exists", &[new_name]);
    }
    let src = cx.hologram(source)?;
    let mut temp = false;
    let mut location: Option<Location> = None;
    for word in a.from(2) {
        if let Some(rest) = location_option(word) {
            match parse_location_option(rest) {
                Some(l) if location_in_range(&l) => location = Some(l),
                _ => return cx.fail("command.usage", &[CLONE_USAGE]),
            }
        } else {
            match parse_bool(word) {
                Some(b) => temp = b,
                None => return cx.fail("validation.temp", &[]),
            }
        }
    }
    let mut location = match location {
        Some(l) => {
            if !cx.env.host.world_exists(&l.world) {
                return cx.fail("hologram.world_does_not_exist", &[new_name]);
            }
            l
        }
        None => cx.sender_location()?,
    };
    location.pitch = 0.0;
    let mut copy = (*src).clone();
    copy.name = new_name.to_owned();
    copy.location = location;
    copy.location.yaw = copy.facing.0;
    copy.persistent = !temp;
    copy.enabled = true;
    let guard = edit_guard();
    if cx.name_taken(new_name, None) {
        drop(guard);
        return cx.fail("hologram.already_exists", &[new_name]);
    }
    let inserted = cx.env.registry.insert(copy);
    if let Ok(h) = &inserted {
        cx.save(h);
    }
    drop(guard);
    match inserted {
        Ok(_) => {
            cx.env.engine.refresh(new_name);
            cx.say("hologram.cloned", &[source, new_name]);
            Ok(())
        }
        Err(e) => cx.edit_error(&e),
    }
}

fn rename(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let (old, new) = (a.at(0), a.at(1));
    cx.hologram(old)?;
    if !name_allowed(new) {
        return cx.fail("hologram.invalid_name", &[new]);
    }
    if cx.name_taken(new, Some(old)) || old == new {
        return cx.fail("hologram.already_exists", &[new]);
    }
    let guard = edit_guard();
    let renamed = cx.env.registry.rename(old, new);
    let mut failed = None;
    if let Ok(h) = &renamed {
        if let Err(e) = cx.env.persist.delete(old) {
            failed = Some(e.to_string());
        }
        cx.save(h);
    }
    drop(guard);
    match renamed {
        Ok(_) => {
            cx.env.engine.hide_everywhere(old);
            if let Some(text) = failed {
                cx.say("save_failed", &[old, &text]);
            }
            cx.env.engine.refresh(new);
            cx.say("hologram.renamed", &[old, new]);
            Ok(())
        }
        Err(e) => cx.edit_error(&e),
    }
}

fn set_enabled(cx: &mut Cx<'_, '_>, a: &Args<'_>, on: bool) -> R<()> {
    let name = a.at(0);
    let h = cx.hologram(name)?;
    if h.enabled == on {
        let key = if on {
            "hologram.already_enabled"
        } else {
            "hologram.already_disabled"
        };
        return cx.fail(key, &[name]);
    }
    cx.commit(name, &mut |h| h.enabled = on)?;
    if !on {
        cx.env.engine.hide_everywhere(name);
    }
    cx.say(
        if on {
            "hologram.enabled"
        } else {
            "hologram.disabled"
        },
        &[name],
    );
    Ok(())
}

fn info(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let h = cx.hologram(a.at(0))?;
    cx.blank();
    cx.say("hologram.info_title", &[]);
    cx.say("hologram.info_subtitle", &[]);
    cx.blank();
    cx.say("hologram.info_name", &[&h.name]);
    let l = &h.location;
    cx.say(
        "hologram.info_location",
        &[&l.world, &f2(l.x), &f2(l.y), &f2(l.z)],
    );
    cx.say("hologram.info_enabled", &[&h.enabled.to_string()]);
    if let Some(p) = h.permission.as_deref().filter(|p| !p.is_empty()) {
        cx.say("hologram.info_permission", &[p]);
    }
    cx.say("hologram.info_pages", &[&h.pages.len().to_string()]);
    cx.say("hologram.info_facing", &[&format!("{:.1}", h.facing.0)]);
    cx.say("hologram.info_down_origin", &[&h.down_origin.to_string()]);
    cx.say(
        "hologram.info_update_interval",
        &[&h.update_interval.to_string()],
    );
    cx.say("hologram.info_update_range", &[&h.update_range.to_string()]);
    cx.say(
        "hologram.info_display_range",
        &[&h.display_range.to_string()],
    );
    if !h.flags.is_empty() {
        cx.say("hologram.info_flags", &[&h.flags.names().join(", ")]);
    }
    cx.blank();
    Ok(())
}

fn lines(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let name = a.at(0);
    let h = cx.hologram(name)?;
    let page = cx.page_index(&h, a.at(1))?;
    let requested = match a.get(2) {
        None => 1,
        Some(t) => match parse_int(t) {
            Some(n) => i64::from(n),
            None => return cx.fail("validation.page_integer", &[]),
        },
    };
    cx.blank();
    cx.say("hologram.lines_title", &[]);
    cx.say("hologram.lines_subtitle", &[]);
    cx.blank();
    let lines = &h.pages[page].lines;
    let (cur, last, start, end) = Cx::window(lines.len(), requested);
    let page_token = (page + 1).to_string();
    let is_player = cx.env.is_player();
    for (i, line) in lines.iter().enumerate().take(end).skip(start) {
        let n = (i + 1).to_string();
        let text = cx
            .env
            .lang
            .format("hologram.lines_item", &[&n, &line.content]);
        if is_player {
            let command = format!("/dh l set {name} {page_token} {n} {}", line.content);
            let hover = cx.env.lang.format("line.edit_hover", &[&command]);
            cx.out.push(Reply::Suggest {
                text,
                hover,
                command,
            });
        } else {
            cx.out.push(Reply::Text(text));
        }
    }
    cx.blank();
    if is_player {
        cx.pager(
            cur,
            last,
            &format!("/dh h lines {name} {page_token} {{page}}"),
        );
    }
    Ok(())
}

fn move_to(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let name = a.at(0);
    let h = cx.hologram(name)?;
    let mut target = [0.0; 3];
    let current = [h.location.x, h.location.y, h.location.z];
    for i in 0..3 {
        let token = a.at(i + 1);
        match parse_coord(token, current[i]) {
            Some(v) => target[i] = v,
            None => return cx.fail("validation.not_a_number", &[token]),
        }
    }
    cx.commit(name, &mut |h| {
        h.location.x = target[0];
        h.location.y = target[1];
        h.location.z = target[2];
    })?;
    cx.say("hologram.moved", &[name]);
    Ok(())
}

fn move_here(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let name = a.at(0);
    cx.hologram(name)?;
    let here = cx.sender_location()?;
    cx.commit(name, &mut |h| {
        h.location.world = here.world.clone();
        h.location.x = here.x;
        h.location.y = here.y;
        h.location.z = here.z;
    })?;
    cx.say("hologram.moved", &[name]);
    Ok(())
}

fn teleport(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let name = a.at(0);
    let h = cx.hologram(name)?;
    let me = cx.player()?;
    if !cx.env.host.world_exists(&h.location.world) {
        return cx.fail("hologram.world_does_not_exist", &[name]);
    }
    let mut target = h.location.clone();
    target.yaw = h.facing.0;
    target.pitch = 0.0;
    match cx.env.host.teleport(me, &target) {
        Ok(()) => {
            cx.say("hologram.teleported", &[name]);
            Ok(())
        }
        Err(TeleportError::NoWorld) => cx.fail("hologram.world_does_not_exist", &[name]),
        Err(TeleportError::Failed(_)) => cx.fail("hologram.world_does_not_exist", &[name]),
    }
}

fn center(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let name = a.at(0);
    cx.hologram(name)?;
    cx.commit(name, &mut |h| {
        let c = h.location.centered();
        h.location.x = c.x;
        h.location.z = c.z;
    })?;
    cx.say("hologram.moved", &[name]);
    Ok(())
}

fn align(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let (name, axis, other) = (a.at(0), a.at(1), a.at(2));
    if name == other {
        return cx.fail("hologram.align_self", &[]);
    }
    cx.hologram(name)?;
    let o = cx.hologram(other)?;
    let axis = axis.to_ascii_uppercase();
    let apply: &mut dyn FnMut(&mut Hologram) = match axis.as_str() {
        "X" => &mut |h| h.location.x = o.location.x,
        "Y" => &mut |h| h.location.y = o.location.y,
        "Z" => &mut |h| h.location.z = o.location.z,
        "XZ" | "ZX" => &mut |h| {
            h.location.x = o.location.x;
            h.location.z = o.location.z;
        },
        "FACE" | "FACING" => &mut |h| {
            h.facing = o.facing;
            h.location.yaw = o.facing.0;
        },
        _ => return cx.fail("hologram.align_axis", &[]),
    };
    cx.commit(name, apply)?;
    cx.say("hologram.aligned", &[name, other]);
    Ok(())
}

fn near(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    cx.player()?;
    let Some(range) = parse_int(a.at(0)) else {
        return cx.fail("validation.near_integer", &[]);
    };
    if !(1..=1000).contains(&range) {
        return cx.fail("validation.near_range", &["1", "1000"]);
    }
    let Some((world, pos)) = cx.sender_position() else {
        return cx.fail("command.position_unknown", &[]);
    };
    let limit = f64::from(range) * f64::from(range);
    let near: Vec<_> = cx
        .env
        .registry
        .all()
        .into_iter()
        .filter(|h| h.location.world == world && h.location.pos().distance_squared(&pos) <= limit)
        .collect();
    if near.is_empty() {
        cx.say("hologram.near_none", &[]);
        return Ok(());
    }
    cx.blank();
    cx.say("hologram.near_title", &[]);
    cx.say("hologram.near_subtitle", &[]);
    cx.blank();
    for h in near {
        let l = &h.location;
        cx.say(
            "hologram.near_item",
            &[&h.name, &l.world, &f2(l.x), &f2(l.y), &f2(l.z)],
        );
    }
    cx.blank();
    Ok(())
}

fn update(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let name = a.at(0);
    let h = cx.hologram(name)?;
    if h.enabled {
        cx.env.engine.hide_everywhere(name);
        cx.env.engine.refresh(name);
    }
    cx.say("hologram.updated", &[name]);
    Ok(())
}

fn down_origin(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let Some(value) = parse_bool(a.at(1)) else {
        return cx.fail("hologram.down_origin_does_not_exist", &[]);
    };
    let name = a.at(0);
    cx.hologram(name)?;
    cx.commit(name, &mut |h| h.down_origin = value)?;
    cx.say("hologram.down_origin_set", &[&value.to_string()]);
    Ok(())
}

fn set_facing(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let name = a.at(0);
    cx.hologram(name)?;
    let Ok(facing) = Facing::parse(a.at(1)) else {
        return cx.fail("validation.facing", &[]);
    };
    cx.commit(name, &mut |h| {
        h.facing = facing;
        h.location.yaw = facing.0;
        h.location.pitch = 0.0;
    })?;
    cx.say("hologram.facing_set", &[&java_float(facing.0)]);
    Ok(())
}

enum Range {
    Display,
    Update,
}

fn set_range(cx: &mut Cx<'_, '_>, a: &Args<'_>, which: Range) -> R<()> {
    let range = cx.int_in(a.at(1), 1, 64, "validation.range")?;
    let name = a.at(0);
    cx.hologram(name)?;
    let value = u32::try_from(range).unwrap_or(1);
    match which {
        Range::Display => {
            cx.commit(name, &mut |h| h.display_range = value)?;
            cx.say("hologram.display_range_set", &[&range.to_string()]);
        }
        Range::Update => {
            cx.commit(name, &mut |h| h.update_range = value)?;
            cx.say("hologram.update_range_set", &[&range.to_string()]);
        }
    }
    Ok(())
}

fn set_interval(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let interval = cx.int_in(a.at(1), 1, 1200, "validation.interval")?;
    let name = a.at(0);
    cx.hologram(name)?;
    let value = u32::try_from(interval).unwrap_or(1);
    cx.commit(name, &mut |h| h.update_interval = value)?;
    cx.say("hologram.update_interval_set", &[&interval.to_string()]);
    Ok(())
}

fn set_permission(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let name = a.at(0);
    cx.hologram(name)?;
    let perm = a.get(1).filter(|p| !p.is_empty()).map(str::to_owned);
    let set = perm.is_some();
    let shown = perm.clone().unwrap_or_default();
    cx.commit(name, &mut |h| h.permission = perm.clone())?;
    if set {
        cx.say("hologram.permission_set", &[&shown]);
    } else {
        cx.say("hologram.permission_removed", &[]);
    }
    Ok(())
}

fn flag(cx: &mut Cx<'_, '_>, a: &Args<'_>, add: bool) -> R<()> {
    let token = a.at(1);
    let Some(flag) = Flag::parse(token) else {
        return cx.fail("validation.flag", &[token]);
    };
    let name = a.at(0);
    cx.hologram(name)?;
    cx.commit(name, &mut |h| {
        if add {
            h.flags.insert(flag);
        } else {
            h.flags.remove(flag);
        }
    })?;
    cx.say(
        if add {
            "hologram.flag_add"
        } else {
            "hologram.flag_remove"
        },
        &[flag.name()],
    );
    Ok(())
}
