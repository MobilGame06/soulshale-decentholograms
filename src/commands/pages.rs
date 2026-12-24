//! `/dh pages ...`.

use super::args::{Args, parse_int};
use super::cx::{Cx, R};
use super::help;
use super::spec::{CommandSpec, Group};
use crate::contracts::EngineError;
use crate::model::{Action, ClickType, Hologram, Line, Page};

/// Runs one pages sub command (`spec` is permission checked, `a` are the words after it).
///
/// # Errors
/// [`super::cx::Stop`] after a message was put into the reply.
pub fn run(cx: &mut Cx<'_, '_>, spec: &CommandSpec, a: &Args<'_>) -> R<()> {
    match spec.name {
        "help" => {
            help::group(cx, Group::Pages);
            Ok(())
        }
        "add" => add(cx, a),
        "insert" => insert(cx, a),
        "remove" => remove(cx, a),
        "swap" => swap(cx, a),
        "switch" => switch(cx, a),
        "actions" => actions(cx, a),
        "addaction" => add_action(cx, a),
        "removeaction" => remove_action(cx, a),
        "clearactions" => clear_actions(cx, a),
        _ => cx.fail("not_implemented", &[&spec.usage()]),
    }
}

fn new_page(cx: &Cx<'_, '_>, words: &[&str]) -> Page {
    let content = cx.content(words);
    Page {
        lines: vec![Line::new(content, &cx.env.config.defaults)],
        ..Page::default()
    }
}

fn add(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let name = a.at(0);
    cx.hologram(name)?;
    let page = new_page(cx, a.from(1));
    cx.commit(name, &mut |h| h.pages.push(page.clone()))?;
    cx.say("page.added", &[name]);
    Ok(())
}

fn insert(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let name = a.at(0);
    let h = cx.hologram(name)?;
    let Some(n) = parse_int(a.at(1)).and_then(|n| usize::try_from(n).ok()) else {
        return cx.fail("page.does_not_exist", &[a.at(1)]);
    };
    if n < 1 || n > h.pages.len() + 1 {
        return cx.fail("page.insert_failed", &[]);
    }
    let page = new_page(cx, a.from(2));
    cx.commit(name, &mut |h| {
        let at = (n - 1).min(h.pages.len());
        h.pages.insert(at, page.clone());
    })?;
    cx.say("page.inserted", &[name, a.at(1)]);
    Ok(())
}

fn remove(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let name = a.at(0);
    let h = cx.hologram(name)?;
    let idx = cx.page_index(&h, a.at(1))?;
    if h.pages.len() == 1 {
        return cx.fail("page.remove_last", &[]);
    }
    cx.commit(name, &mut |h| {
        if idx < h.pages.len() && h.pages.len() > 1 {
            h.pages.remove(idx);
        }
    })?;
    cx.say("page.deleted", &[name, a.at(1)]);
    Ok(())
}

fn swap(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let (Some(i), Some(j)) = (parse_int(a.at(1)), parse_int(a.at(2))) else {
        return cx.fail("page.does_not_exist", &[]);
    };
    if i == j {
        return cx.fail("page.swap_self", &[]);
    }
    let name = a.at(0);
    let h = cx.hologram(name)?;
    let len = h.pages.len();
    let idx = |n: i32| usize::try_from(n).ok().filter(|n| *n >= 1 && *n <= len);
    let (Some(i), Some(j)) = (idx(i), idx(j)) else {
        return cx.fail("page.swap_failed", &[]);
    };
    cx.commit(name, &mut |h| {
        if i <= h.pages.len() && j <= h.pages.len() {
            h.pages.swap(i - 1, j - 1);
        }
    })?;
    cx.say("page.swapped", &[name, a.at(1), a.at(2)]);
    Ok(())
}

fn switch(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let name = a.at(0);
    let h = cx.hologram(name)?;
    let idx = cx.page_index(&h, a.at(1))?;
    // Only an admin may switch the page of somebody else.
    let target = match a.get(2).filter(|_| cx.env.is_admin()) {
        Some(who) => match cx.env.players.find(who) {
            Some(id) => id,
            None => return cx.fail("page.switch_no_player", &[who]),
        },
        None => match cx.env.player_id() {
            Some(id) => id,
            None => return cx.fail("page.switch_console", &[]),
        },
    };
    match cx.env.engine.show_page(target, name, idx) {
        Ok(()) => Ok(()),
        Err(EngineError::NoSuchHologram(_)) => cx.fail("hologram.does_not_exist", &[name]),
        Err(EngineError::NoSuchPage(_)) => cx.fail("page.does_not_exist", &[a.at(1)]),
        Err(EngineError::ViewerGone) => cx.fail("page.switch_no_player", &[a.at(2)]),
        Err(EngineError::NotImplemented(w)) => cx.fail("not_implemented", &[w]),
    }
}

/// Hologram, page index and click type for `<hologram> <page> <click_type>`.
fn target(
    cx: &mut Cx<'_, '_>,
    a: &Args<'_>,
) -> R<(String, usize, ClickType, std::sync::Arc<Hologram>)> {
    let name = a.at(0).to_owned();
    let h = cx.hologram(&name)?;
    let idx = cx.page_index(&h, a.at(1))?;
    let Some(ct) = ClickType::parse(a.at(2)) else {
        return cx.fail("action.click_type_does_not_exist", &[a.at(2)]);
    };
    Ok((name, idx, ct, h))
}

fn actions(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let (name, idx, ct, h) = target(cx, a)?;
    let list = h.pages[idx].actions.get(&ct).cloned().unwrap_or_default();
    if list.is_empty() {
        return cx.fail("action.no_actions", &[]);
    }
    let requested = match a.get(3) {
        None => 1,
        Some(t) => match parse_int(t) {
            Some(n) => i64::from(n),
            None => return cx.fail("validation.page_integer", &[]),
        },
    };
    let (cur, last, start, end) = Cx::window(list.len(), requested);
    cx.blank();
    cx.say("action.list_title", &[&(cur + 1).to_string()]);
    cx.say("action.list_subtitle", &[]);
    cx.blank();
    for action in &list[start..end] {
        cx.say("action.list_item", &[&action.to_string()]);
    }
    cx.blank();
    if cx.env.is_player() {
        let fmt = format!(
            "/dh pages actions {name} {} {} {{page}}",
            a.at(1),
            ct.name()
        );
        cx.pager(cur, last, &fmt);
    }
    Ok(())
}

fn add_action(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let (name, idx, ct, _) = target(cx, a)?;
    let Ok(action) = Action::parse(&a.join_from(3)) else {
        return cx.fail("action.does_not_exist", &[]);
    };
    cx.commit(&name, &mut |h| {
        if let Some(p) = h.pages.get_mut(idx) {
            p.actions.entry(ct).or_default().push(action.clone());
        }
    })?;
    cx.say("action.added", &[]);
    Ok(())
}

fn remove_action(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let (name, idx, ct, h) = target(cx, a)?;
    let len = h.pages[idx].actions.get(&ct).map_or(0, Vec::len);
    let Some(n) = parse_int(a.at(3))
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n >= 1 && *n <= len)
    else {
        return cx.fail("action.does_not_exist", &[]);
    };
    cx.commit(&name, &mut |h| {
        if let Some(p) = h.pages.get_mut(idx)
            && let Some(v) = p.actions.get_mut(&ct)
        {
            if n <= v.len() {
                v.remove(n - 1);
            }
            if v.is_empty() {
                p.actions.remove(&ct);
            }
        }
    })?;
    cx.say("action.removed", &[]);
    Ok(())
}

fn clear_actions(cx: &mut Cx<'_, '_>, a: &Args<'_>) -> R<()> {
    let (name, idx, ct, h) = target(cx, a)?;
    if h.pages[idx].actions.get(&ct).is_none_or(Vec::is_empty) {
        return cx.fail("action.no_actions", &[]);
    }
    cx.commit(&name, &mut |h| {
        if let Some(p) = h.pages.get_mut(idx) {
            p.actions.remove(&ct);
        }
    })?;
    cx.say("action.cleared", &[]);
    Ok(())
}
