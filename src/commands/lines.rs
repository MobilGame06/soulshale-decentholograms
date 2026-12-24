//! `/dh lines ...`.

use super::Reply;
use super::args::{Args, f2, parse_int};
use super::cx::{Cx, R};
use super::help;
use super::spec::{CommandSpec, Group};
use crate::model::flags::Flag;
use crate::model::{Facing, Hologram, Line};
use crate::render::layout::page_offsets;

/// Runs one lines sub command (`spec` is permission checked, `a` are the words after it).
///
/// # Errors
/// [`super::cx::Stop`] after a message was put into the reply.
pub fn run(cx: &mut Cx<'_, '_>, spec: &CommandSpec, a: &Args<'_>) -> R<()> {
    match spec.name {
        "help" => {
            help::group(cx, Group::Lines);
            Ok(())
        }
        "add" => add(cx, a),
        "insert" => insert(cx, a),
        "set" => set(cx, a),
        "remove" => remove(cx, a),
        "swap" => swap(cx, a),
        "edit" => edit(cx, a),
        "info" => info(cx, a),
        "height" => numeric(cx, a, Field::Height),
        "offsetx" => numeric(cx, a, Field::OffsetX),
        "offsetz" => numeric(cx, a, Field::OffsetZ),
        "setfacing" => facing(cx, a),
        "align" => align(cx, a),
        "setpermission" => permission(cx, a),
        "addflag" => flag(cx, a, true),
        "removeflag" => flag(cx, a, false),
        _ => cx.fail("not_implemented", &[&spec.usage()]),
    }
}

/// Hologram name, 0-based page and the hologram snapshot for `<hologram> <page>`.
fn target(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<(String, usize, std::sync::Arc<Hologram>)> {
    let name = a.at(0).to_owned();
    let h = cx.hologram(&name)?;
    let page = cx.page_index(&h, a.at(1))?;
    Ok((name, page, h))
}

fn add(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let (name, page, _) = target(cx, a)?;
    let content = cx.content(a.from(2));
    let line = Line::new(content, &cx.env.config.defaults);
    cx.commit(&name, &mut |h| {
        if let Some(p) = h.pages.get_mut(page) {
            p.lines.push(line.clone());
        }
    })?;
    cx.say("line.added", &[&name, a.at(1)]);
    Ok(())
}

fn insert(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let (name, page, h) = target(cx, a)?;
    let at = cx.line_index(&h, page, a.at(2))?;
    let content = cx.content(a.from(3));
    let line = Line::new(content, &cx.env.config.defaults);
    cx.commit(&name, &mut |h| {
        if let Some(p) = h.pages.get_mut(page) {
            let at = at.min(p.lines.len());
            p.lines.insert(at, line.clone());
        }
    })?;
    cx.say("line.inserted", &[&name, a.at(1)]);
    Ok(())
}

fn set(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let (name, page, h) = target(cx, a)?;
    let at = cx.line_index(&h, page, a.at(2))?;
    let content = cx.content(a.from(3));
    let defaults = cx.env.config.defaults.clone();
    cx.commit(&name, &mut |h| {
        if let Some(l) = h.pages.get_mut(page).and_then(|p| p.lines.get_mut(at)) {
            let before = l.kind();
            l.content = content.clone();
            if l.kind() != before {
                l.height = l.kind().default_height(&defaults);
            }
        }
    })?;
    cx.say("line.set", &[&name, a.at(1), a.at(2)]);
    Ok(())
}

fn remove(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let (name, page, h) = target(cx, a)?;
    let at = cx.line_index(&h, page, a.at(2))?;
    let drop_page = h.pages[page].lines.len() == 1 && h.pages.len() > 1;
    cx.commit(&name, &mut |h| {
        if let Some(p) = h.pages.get_mut(page) {
            if at < p.lines.len() {
                p.lines.remove(at);
            }
            if p.lines.is_empty() && h.pages.len() > 1 {
                h.pages.remove(page);
            }
        }
    })?;
    cx.say("line.removed", &[&name, a.at(1), a.at(2)]);
    if drop_page {
        cx.say("page.deleted", &[&name, a.at(1)]);
    }
    Ok(())
}

fn swap(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let (Some(i), Some(j)) = (parse_int(a.at(2)), parse_int(a.at(3))) else {
        return cx.fail("line.does_not_exist", &[]);
    };
    if i == j {
        return cx.fail("line.swap_self", &[]);
    }
    let (name, page, h) = target(cx, a)?;
    let len = h.pages[page].lines.len();
    let idx = |n: i32| usize::try_from(n).ok().filter(|n| *n >= 1 && *n <= len);
    let (Some(i), Some(j)) = (idx(i), idx(j)) else {
        return cx.fail("line.swap_failed", &[]);
    };
    cx.commit(&name, &mut |h| {
        if let Some(p) = h.pages.get_mut(page)
            && i <= p.lines.len()
            && j <= p.lines.len()
        {
            p.lines.swap(i - 1, j - 1);
        }
    })?;
    cx.say("line.swapped", &[&name, a.at(1), a.at(2), a.at(3)]);
    Ok(())
}

fn edit(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    cx.player()?;
    let (name, page, h) = target(cx, a)?;
    let at = cx.line_index(&h, page, a.at(2))?;
    let command = format!(
        "/dh l set {name} {} {} {}",
        a.at(1),
        a.at(2),
        h.pages[page].lines[at].content
    );
    let text = cx.env.lang.format("line.edit", &[]);
    let hover = cx.env.lang.format("line.edit_hover", &[&command]);
    cx.blank();
    cx.out.push(Reply::Suggest {
        text,
        hover,
        command,
    });
    cx.blank();
    Ok(())
}

fn info(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let (name, page, h) = target(cx, a)?;
    let at = cx.line_index(&h, page, a.at(2))?;
    let p = &h.pages[page];
    let line = &p.lines[at];
    let dy = page_offsets(p, h.down_origin)
        .get(at)
        .copied()
        .unwrap_or(0.0);
    let (x, y, z) = (
        h.location.x + line.offset_x,
        h.location.y + dy,
        h.location.z + line.offset_z,
    );
    cx.blank();
    cx.say("line.info_title", &[]);
    cx.say("line.info_subtitle", &[]);
    cx.blank();
    cx.say("line.info_hologram", &[&name]);
    cx.say("line.info_index", &[a.at(2)]);
    cx.say(
        "line.info_location",
        &[&h.location.world, &f2(x), &f2(y), &f2(z)],
    );
    cx.say("line.info_content", &[&line.content]);
    cx.say("line.info_height", &[&format!("{:.6}", line.height)]);
    cx.say("line.info_offset_x", &[&format!("{:.6}", line.offset_x)]);
    cx.say("line.info_offset_y", &[&format!("{:.6}", dy)]);
    cx.say("line.info_offset_z", &[&format!("{:.6}", line.offset_z)]);
    cx.blank();
    Ok(())
}

enum Field {
    Height,
    OffsetX,
    OffsetZ,
}

fn numeric(cx: &mut Cx<'_, '_>, a: &Args<'_>, field: Field) -> R<()> {
    let (name, page, h) = target(cx, a)?;
    let at = cx.line_index(&h, page, a.at(2))?;
    let (label, min, max, key) = match field {
        Field::Height => ("Height", 0.0, 2.5, "line.height_set"),
        Field::OffsetX => ("OffsetX", -2.5, 2.5, "line.offsetx_set"),
        Field::OffsetZ => ("OffsetZ", -2.5, 2.5, "line.offsetz_set"),
    };
    let v = cx.number_in(a.at(3), min, max, label)?;
    cx.commit(&name, &mut |h| {
        if let Some(l) = h.pages.get_mut(page).and_then(|p| p.lines.get_mut(at)) {
            match field {
                Field::Height => l.height = v,
                Field::OffsetX => l.offset_x = v,
                Field::OffsetZ => l.offset_z = v,
            }
        }
    })?;
    cx.say(key, &[&f2(v)]);
    Ok(())
}

fn facing(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let (name, page, h) = target(cx, a)?;
    let at = cx.line_index(&h, page, a.at(2))?;
    let Ok(f) = Facing::parse(a.at(3)) else {
        return cx.fail("validation.facing", &[]);
    };
    cx.commit(&name, &mut |h| {
        if let Some(l) = h.pages.get_mut(page).and_then(|p| p.lines.get_mut(at)) {
            l.facing = Some(f);
        }
    })?;
    cx.say("line.facing_set", &[&super::args::java_float(f.0)]);
    Ok(())
}

fn align(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let (Some(i), Some(j)) = (parse_int(a.at(2)), parse_int(a.at(3))) else {
        return cx.fail("line.does_not_exist", &[]);
    };
    let (name, page, h) = target(cx, a)?;
    if i == j {
        return cx.fail("line.align_self", &[]);
    }
    let first = cx.line_index(&h, page, a.at(2))?;
    let second = cx.line_index(&h, page, a.at(3))?;
    let src = h.pages[page].lines[second].clone();
    let axis = a.at(4).to_ascii_uppercase();
    if !["X", "Z", "XZ", "ZX", "FACE", "FACING"].contains(&axis.as_str()) {
        return cx.fail("line.align_axis", &[]);
    }
    cx.commit(&name, &mut |h| {
        if let Some(l) = h.pages.get_mut(page).and_then(|p| p.lines.get_mut(first)) {
            match axis.as_str() {
                "X" => l.offset_x = src.offset_x,
                "Z" => l.offset_z = src.offset_z,
                "XZ" | "ZX" => {
                    l.offset_x = src.offset_x;
                    l.offset_z = src.offset_z;
                }
                _ => l.facing = src.facing,
            }
        }
    })?;
    cx.say("line.aligned", &[]);
    Ok(())
}

fn permission(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let (name, page, h) = target(cx, a)?;
    let at = cx.line_index(&h, page, a.at(2))?;
    let perm = a.get(3).filter(|p| !p.is_empty()).map(str::to_owned);
    cx.commit(&name, &mut |h| {
        if let Some(l) = h.pages.get_mut(page).and_then(|p| p.lines.get_mut(at)) {
            l.permission = perm.clone();
        }
    })?;
    match perm {
        Some(p) => cx.say("line.permission_set", &[&p]),
        None => cx.say("line.permission_removed", &[]),
    }
    Ok(())
}

fn flag(cx: &mut Cx<'_, '_>, a: &Args<'_>, add: bool) -> R<()> {
    let (name, page, h) = target(cx, a)?;
    let at = cx.line_index(&h, page, a.at(2))?;
    let Some(flag) = Flag::parse(a.at(3)) else {
        return cx.fail("validation.flag", &[a.at(3)]);
    };
    cx.commit(&name, &mut |h| {
        if let Some(l) = h.pages.get_mut(page).and_then(|p| p.lines.get_mut(at)) {
            if add {
                l.flags.insert(flag);
            } else {
                l.flags.remove(flag);
            }
        }
    })?;
    cx.say(
        if add {
            "line.flag_added"
        } else {
            "line.flag_removed"
        },
        &[flag.name()],
    );
    Ok(())
}
