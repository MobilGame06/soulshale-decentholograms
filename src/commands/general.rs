//! `/dh version`, `/dh help`, `/dh reload`, `/dh list`.

use std::time::Instant;

use super::Reply;
use super::args::{Args, f2, parse_int};
use super::cx::{Cx, R};
use super::help;
use super::spec::CommandSpec;

/// Runs one general sub command (`spec` is permission checked, `args` are the words after it).
///
/// # Errors
/// [`super::cx::Stop`] after a message was put into the reply.
pub fn run(cx: &mut Cx<'_, '_>, spec: &CommandSpec, args: &Args<'_>) -> R<()> {
    match spec.name {
        "version" => {
            let line = cx
                .env
                .lang
                .format("command.version", &[cx.env.plugin_name, cx.env.version]);
            cx.out.push(Reply::Text(line));
            Ok(())
        }
        "help" => {
            help::general(cx);
            Ok(())
        }
        "reload" => reload(cx),
        "list" => list(cx, args),
        "editor" => editor(cx, spec, args),
        _ => cx.fail("not_implemented", &[&spec.usage()]),
    }
}

fn editor(cx: &mut Cx<'_, '_>, spec: &CommandSpec, args: &Args<'_>) -> R<()> {
    use crate::editor::{OpenOutcome, Owner};
    let owner = match cx.env.player_id() {
        None => Owner::Console,
        Some(id) => match cx.env.players.name_of(id) {
            Some(name) => Owner::Player(name),
            None => return cx.fail("editor.bind_failed", &["could not read your name"]),
        },
    };
    match args.get(0) {
        None => {}
        Some(w) if w.eq_ignore_ascii_case("close") => {
            let n = cx.env.editor.close(&owner);
            cx.say("editor.closed", &[&n.to_string()]);
            return Ok(());
        }
        Some(_) => return cx.fail("command.usage", &[&spec.usage()]),
    }
    match cx.env.editor.open(&owner) {
        OpenOutcome::Link(url) => {
            let text = cx.env.lang.format("editor.link", &[&url]);
            let hover = cx.env.lang.format("editor.link_hover", &[]);
            cx.out.push(Reply::OpenUrl { text, hover, url });
            Ok(())
        }
        OpenOutcome::Disabled => cx.fail("editor.disabled", &[]),
        OpenOutcome::Limit => {
            let max = cx.env.config.editor.max_sessions.to_string();
            cx.fail("editor.limit", &[&max])
        }
        OpenOutcome::PortInUse(port) => cx.fail("editor.port_in_use", &[&port.to_string()]),
        OpenOutcome::BindFailed(e) => cx.fail("editor.bind_failed", &[&e]),
    }
}

fn reload(cx: &mut Cx<'_, '_>) -> R<()> {
    let start = Instant::now();
    match cx.env.engine.reload() {
        Ok(()) => {
            let ms = start.elapsed().as_millis().to_string();
            cx.say("reloaded", &[&ms]);
            Ok(())
        }
        Err(e) => {
            let text = format!("{e:?}");
            cx.fail("reload_failed", &[&text])
        }
    }
}

fn list(cx: &mut Cx<'_, '_>, args: &Args<'_>) -> R<()> {
    let all = cx.env.registry.all();
    if all.is_empty() {
        cx.say("hologram.list_empty", &[]);
        return Ok(());
    }
    let requested = match args.get(0) {
        None => 1,
        Some(t) => match parse_int(t) {
            Some(n) => i64::from(n),
            None => return cx.fail("validation.page_integer", &[]),
        },
    };
    let (cur, last, start, end) = Cx::window(all.len(), requested);
    cx.blank();
    cx.say("hologram.list_title", &[&(cur + 1).to_string()]);
    cx.say("hologram.list_subtitle", &[]);
    cx.blank();
    for h in &all[start..end] {
        let name = if h.enabled {
            h.name.clone()
        } else {
            format!("&c{}", h.name)
        };
        let l = &h.location;
        cx.say(
            "hologram.list_item",
            &[&name, &l.world, &f2(l.x), &f2(l.y), &f2(l.z)],
        );
    }
    cx.blank();
    if cx.env.is_player() {
        cx.pager(cur, last, "/dh list {page}");
    }
    Ok(())
}
