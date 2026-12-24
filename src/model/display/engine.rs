//! The display engine: per viewer, which displays are spawned, with which metadata, and when
//! they are updated or removed. Pure over [`ViewerBackend`], the hub and a text renderer; the
//! adapter calls [`DisplayEngine::tick`] once per game tick with the player positions.
//!
//! Rules (FEATURES 11, display row): a display is shown when it is enabled and the viewer is in
//! its world within `display-range`. The visibility pass runs every 20 ticks and at once for
//! displays that were edited; a display with placeholders is re-rendered every `update-interval`
//! ticks, one with animations or a chroma colour every tick; unchanged metadata is not resent.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use super::hub::{DisplayHub, ViewerEvent};
use super::meta::{self, Change, Described, RenderInput};
use super::{AttributeValue, DisplayHologram, DisplayKind};
use crate::engine::visibility::PlayerSnapshot;
use crate::model::PlayerId;
use crate::render::backend::{EntityId, EntitySpawn, ViewerBackend};

/// Ticks between visibility passes.
pub const VISIBILITY_PERIOD: u64 = 20;
/// Ticks to wait after a join before the first spawn (the client must be in play state).
pub const JOIN_DELAY: u64 = 10;
/// Ticks to wait after a respawn or world change.
pub const RESPAWN_DELAY: u64 = 3;

/// One formatted line.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RenderedLine {
    /// Text in `&` colour syntax.
    pub text: String,
    /// The source has placeholders (refresh every update interval).
    pub placeholders: bool,
    /// The source has animations (refresh every tick).
    pub animations: bool,
}

/// Formats display text for one viewer (the adapter runs the text pipeline).
pub trait DisplayText: Send + Sync {
    /// Formats `line` for `viewer`.
    fn render(&self, viewer: PlayerId, viewer_name: &str, line: &str, tick: u64) -> RenderedLine;
}

/// A renderer that returns the text unchanged.
#[derive(Debug, Default, Clone, Copy)]
pub struct PlainText;

impl DisplayText for PlainText {
    fn render(&self, _: PlayerId, _: &str, line: &str, _: u64) -> RenderedLine {
        RenderedLine {
            text: line.to_owned(),
            ..RenderedLine::default()
        }
    }
}

/// What one pass needs from the outside.
pub struct PassCtx<'a> {
    /// The display registry.
    pub hub: &'a DisplayHub,
    /// Where entities go.
    pub backend: &'a dyn ViewerBackend,
    /// The text pipeline.
    pub text: &'a dyn DisplayText,
    /// Player names for `{player}`.
    pub names: &'a dyn Fn(PlayerId) -> String,
    /// Maps the world text of a display (name or UUID) to the key used in [`PlayerSnapshot`].
    pub canon: &'a dyn Fn(&str) -> String,
    /// The game tick.
    pub tick: u64,
    /// Milliseconds since the epoch (chroma).
    pub now_ms: u64,
}

/// What a pass did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Entities spawned.
    pub spawned: usize,
    /// Entities removed.
    pub removed: usize,
    /// Metadata updates sent.
    pub updated: usize,
    /// Teleports sent.
    pub moved: usize,
    /// Distinct backend error texts (at most 5).
    pub errors: Vec<String>,
}

impl Report {
    fn error(&mut self, e: impl ToString) {
        let e = e.to_string();
        if self.errors.len() < 5 && !self.errors.contains(&e) {
            self.errors.push(e);
        }
    }
}

#[derive(Debug, Clone)]
struct Session {
    id: EntityId,
    shown: Arc<DisplayHologram>,
    last: Described,
    placeholders: bool,
    animations: bool,
    chroma: bool,
    last_update: u64,
}

#[derive(Debug, Default)]
struct State {
    sessions: HashMap<PlayerId, HashMap<String, Session>>,
    pending: BTreeMap<PlayerId, u64>,
}

/// The engine. All methods take `&self`; the state is behind one mutex that is never held across
/// a backend call.
#[derive(Debug, Default)]
pub struct DisplayEngine {
    state: Mutex<State>,
}

fn in_world_range(d: &DisplayHologram, p: &PlayerSnapshot, canon: &dyn Fn(&str) -> String) -> bool {
    if !d.settings.enabled || canon(&d.location.world) != p.world {
        return false;
    }
    let (dx, dy, dz) = (
        d.location.x - p.pos.x,
        d.location.y - p.pos.y,
        d.location.z - p.pos.z,
    );
    dx * dx + dy * dy + dz * dz <= d.settings.display_range * d.settings.display_range
}

struct Rendered {
    described: Described,
    placeholders: bool,
    animations: bool,
}

fn render(ctx: &PassCtx<'_>, viewer: PlayerId, name: &str, d: &DisplayHologram) -> Rendered {
    let (mut placeholders, mut animations) = (false, false);
    let mut input = RenderInput {
        now_ms: ctx.now_ms,
        ..RenderInput::default()
    };
    match d.kind {
        DisplayKind::Text => {
            let mut lines = Vec::with_capacity(d.lines.len());
            for l in &d.lines {
                let r = ctx.text.render(viewer, name, l, ctx.tick);
                placeholders |= r.placeholders;
                animations |= r.animations;
                lines.push(r.text);
            }
            input.text = lines.join("\n");
        }
        DisplayKind::Item => {
            if let Some(AttributeValue::Text(raw)) = d.attr("skull-texture") {
                let r = ctx.text.render(viewer, name, raw, ctx.tick);
                placeholders |= r.placeholders;
                input.skull = Some(r.text);
            }
        }
        DisplayKind::Block => {}
    }
    Rendered {
        described: meta::describe(d, &input),
        placeholders,
        animations,
    }
}

impl DisplayEngine {
    /// A new engine with no sessions.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Forgets a viewer's entities without sending anything (the client already lost them).
    pub fn forget_viewer(&self, viewer: PlayerId) {
        let mut s = self.state();
        s.sessions.remove(&viewer);
        s.pending.remove(&viewer);
    }

    /// The entity id of a display for a viewer, when it is spawned.
    #[must_use]
    pub fn entity_of(&self, viewer: PlayerId, display: &str) -> Option<EntityId> {
        self.state()
            .sessions
            .get(&viewer)
            .and_then(|m| m.get(display))
            .map(|s| s.id)
    }

    /// Number of spawned display entities over all viewers.
    #[must_use]
    pub fn spawned(&self) -> usize {
        self.state().sessions.values().map(HashMap::len).sum()
    }

    /// Removes every entity from every viewer (shutdown, disable) and forgets all sessions.
    pub fn remove_all(&self, backend: &dyn ViewerBackend) -> Report {
        let all: Vec<(PlayerId, Vec<EntityId>)> = {
            let mut s = self.state();
            s.pending.clear();
            s.sessions
                .drain()
                .map(|(p, m)| (p, m.values().map(|x| x.id).collect()))
                .collect()
        };
        let mut report = Report::default();
        for (p, ids) in all {
            if ids.is_empty() {
                continue;
            }
            match backend.remove(p, &ids) {
                Ok(()) => report.removed += ids.len(),
                Err(e) => report.error(e),
            }
        }
        report
    }

    fn take(&self, viewer: PlayerId, name: &str) -> Option<Session> {
        self.state().sessions.get_mut(&viewer)?.remove(name)
    }

    fn put(&self, viewer: PlayerId, name: &str, s: Session) {
        self.state()
            .sessions
            .entry(viewer)
            .or_default()
            .insert(name.to_owned(), s);
    }

    fn session_names(&self, viewer: PlayerId) -> Vec<String> {
        self.state()
            .sessions
            .get(&viewer)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    }

    fn spawn(
        &self,
        ctx: &PassCtx<'_>,
        viewer: &PlayerSnapshot,
        name: &str,
        d: &Arc<DisplayHologram>,
        report: &mut Report,
    ) {
        let r = render(ctx, viewer.id, &(ctx.names)(viewer.id), d);
        let id = ctx.backend.next_entity_id();
        let spawn = EntitySpawn {
            id,
            kind: r.described.kind.clone(),
            pos: r.described.pos,
            yaw: r.described.yaw,
            pitch: r.described.pitch,
            meta: r.described.meta.clone(),
        };
        match ctx.backend.spawn(viewer.id, &spawn) {
            Ok(()) => {
                report.spawned += 1;
                self.put(
                    viewer.id,
                    name,
                    Session {
                        id,
                        shown: d.clone(),
                        placeholders: r.placeholders,
                        animations: r.animations,
                        chroma: meta::has_chroma(d),
                        last_update: ctx.tick,
                        last: r.described,
                    },
                );
            }
            Err(e) => report.error(e),
        }
    }

    fn remove(&self, ctx: &PassCtx<'_>, viewer: PlayerId, s: &Session, report: &mut Report) {
        match ctx.backend.remove(viewer, &[s.id]) {
            Ok(()) => report.removed += 1,
            Err(e) => report.error(e),
        }
    }

    /// Brings one (viewer, display) pair to the wanted state. `forced`: the display was edited.
    fn step(
        &self,
        ctx: &PassCtx<'_>,
        viewer: &PlayerSnapshot,
        name: &str,
        d: &Arc<DisplayHologram>,
        forced: bool,
        report: &mut Report,
    ) {
        let want = in_world_range(d, viewer, ctx.canon);
        let existing = self.take(viewer.id, name);
        match (want, existing) {
            (false, None) => {}
            (false, Some(s)) => self.remove(ctx, viewer.id, &s, report),
            (true, None) => self.spawn(ctx, viewer, name, d, report),
            (true, Some(mut s)) => {
                let interval = u64::from(d.settings.update_interval.max(1));
                let due = s.animations
                    || s.chroma
                    || (s.placeholders && ctx.tick.saturating_sub(s.last_update) >= interval);
                if !forced && Arc::ptr_eq(&s.shown, d) && !due {
                    self.put(viewer.id, name, s);
                    return;
                }
                let r = render(ctx, viewer.id, &(ctx.names)(viewer.id), d);
                match meta::diff(&s.last.meta, &r.described.meta) {
                    Change::Respawn => {
                        self.remove(ctx, viewer.id, &s, report);
                        self.spawn(ctx, viewer, name, d, report);
                        return;
                    }
                    Change::Update(items) => match ctx.backend.update(viewer.id, s.id, &items) {
                        Ok(()) => report.updated += 1,
                        Err(e) => report.error(e),
                    },
                    Change::Same => {}
                }
                let moved = s.last.pos != r.described.pos
                    || s.last.yaw != r.described.yaw
                    || s.last.pitch != r.described.pitch;
                if moved {
                    match ctx.backend.teleport(
                        viewer.id,
                        s.id,
                        r.described.pos,
                        r.described.yaw,
                        r.described.pitch,
                    ) {
                        Ok(()) => report.moved += 1,
                        Err(e) => report.error(e),
                    }
                }
                s.shown = d.clone();
                s.last = r.described;
                s.placeholders = r.placeholders;
                s.animations = r.animations;
                s.chroma = meta::has_chroma(d);
                s.last_update = ctx.tick;
                self.put(viewer.id, name, s);
            }
        }
    }

    /// One game tick: drains the hub's events and changes, runs the visibility pass when due and
    /// updates what changed. `players` is every online player (one `Player::positions()` call).
    pub fn tick(&self, ctx: &PassCtx<'_>, players: &[PlayerSnapshot]) -> Report {
        let mut report = Report::default();
        for e in ctx.hub.take_events() {
            let mut s = self.state();
            match e {
                ViewerEvent::Leave(p) => {
                    s.sessions.remove(&p);
                    s.pending.remove(&p);
                }
                ViewerEvent::Join(p) => {
                    s.sessions.remove(&p);
                    s.pending.insert(p, ctx.tick + JOIN_DELAY);
                }
                ViewerEvent::Respawn(p) | ViewerEvent::WorldChange(p) => {
                    s.sessions.remove(&p);
                    s.pending.insert(p, ctx.tick + RESPAWN_DELAY);
                }
            }
        }
        let changes = ctx.hub.take_changes();
        let periodic = ctx.tick.is_multiple_of(VISIBILITY_PERIOD) || changes.everything;
        let (due_viewers, online): (BTreeSet<PlayerId>, BTreeSet<PlayerId>) = {
            let mut s = self.state();
            let due: BTreeSet<PlayerId> = s
                .pending
                .iter()
                .filter(|(_, at)| **at <= ctx.tick)
                .map(|(p, _)| *p)
                .collect();
            for p in &due {
                s.pending.remove(p);
            }
            (due, players.iter().map(|p| p.id).collect())
        };
        if periodic {
            let gone: Vec<PlayerId> = self
                .state()
                .sessions
                .keys()
                .filter(|p| !online.contains(p))
                .copied()
                .collect();
            let mut s = self.state();
            for p in gone {
                s.sessions.remove(&p);
            }
        }
        let displays = ctx.hub.all();
        for viewer in players {
            let pending_later = self.state().pending.contains_key(&viewer.id);
            if pending_later {
                continue; // freshly joined or respawned: wait for the delay
            }
            if periodic || due_viewers.contains(&viewer.id) {
                for d in &displays {
                    let forced = changes.everything || changes.names.contains(&d.name);
                    self.step(ctx, viewer, &d.name, d, forced, &mut report);
                }
                let live: BTreeSet<&str> = displays.iter().map(|d| d.name.as_str()).collect();
                for name in self.session_names(viewer.id) {
                    if !live.contains(name.as_str())
                        && let Some(s) = self.take(viewer.id, &name)
                    {
                        self.remove(ctx, viewer.id, &s, &mut report);
                    }
                }
            } else {
                let mut names: BTreeSet<String> =
                    self.session_names(viewer.id).into_iter().collect();
                names.extend(changes.names.iter().cloned());
                for name in names {
                    match ctx.hub.get(&name) {
                        Some(d) => {
                            let forced = changes.names.contains(&name);
                            self.step(ctx, viewer, &name, &d, forced, &mut report);
                        }
                        None => {
                            if let Some(s) = self.take(viewer.id, &name) {
                                self.remove(ctx, viewer.id, &s, &mut report);
                            }
                        }
                    }
                }
            }
        }
        report
    }
}

#[cfg(test)]
mod edge_e_engine;

#[cfg(test)]
mod tests {
    use super::super::value::Chroma;
    use super::*;
    use crate::model::{Location, Vec3};
    use crate::render::backend::{BackendCall, EntityKind, Meta, RecordingBackend};

    fn snap(id: u128, world: &str, x: f64) -> PlayerSnapshot {
        PlayerSnapshot {
            id: PlayerId(id),
            world: world.into(),
            pos: Vec3::new(x, 0.0, 0.0),
        }
    }

    fn text(name: &str, x: f64, lines: &[&str]) -> DisplayHologram {
        let mut d = DisplayHologram::new(name, DisplayKind::Text, Location::new("w", x, 0.0, 0.0));
        d.lines = lines.iter().map(|s| (*s).to_owned()).collect();
        d
    }

    struct Fixture {
        hub: DisplayHub,
        backend: RecordingBackend,
        engine: DisplayEngine,
        renderer: Box<dyn DisplayText>,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                hub: DisplayHub::new(),
                backend: RecordingBackend::default(),
                engine: DisplayEngine::new(),
                renderer: Box::new(PlainText),
            }
        }

        fn tick(&self, tick: u64, players: &[PlayerSnapshot]) -> Report {
            let names = |p: PlayerId| format!("P{}", p.0);
            let ctx = PassCtx {
                hub: &self.hub,
                backend: &self.backend,
                text: &*self.renderer,
                names: &names,
                canon: &|w: &str| w.to_owned(),
                tick,
                now_ms: tick * 50,
            };
            self.engine.tick(&ctx, players)
        }
    }

    #[test]
    fn spawns_in_range_once_and_removes_out_of_range() {
        let f = Fixture::new();
        f.hub.insert(text("a", 0.0, &["hi"]), true).unwrap();
        let near = [snap(1, "w", 10.0)];
        let r = f.tick(0, &near);
        assert_eq!(r.spawned, 1);
        let calls = f.backend.take();
        assert_eq!(calls.len(), 1);
        let BackendCall::Spawn(v, s) = &calls[0] else {
            panic!("{calls:?}")
        };
        assert_eq!((*v, &s.kind), (PlayerId(1), &EntityKind::TextDisplay));
        assert!(s.meta.contains(&Meta::Text("hi".into())));
        assert_eq!(f.tick(1, &near), Report::default());
        assert_eq!(f.tick(20, &near), Report::default());
        assert!(f.backend.take().is_empty(), "nothing is resent");
        let far = [snap(1, "w", 300.0)];
        assert_eq!(f.tick(40, &far).removed, 1);
        assert_eq!(f.engine.spawned(), 0);
        assert_eq!(f.tick(60, &near).spawned, 1);
    }

    #[test]
    fn other_world_disabled_and_range_setting() {
        let f = Fixture::new();
        f.hub.insert(text("a", 0.0, &["hi"]), false).unwrap();
        assert_eq!(f.tick(0, &[snap(1, "nether", 0.0)]).spawned, 0);
        f.hub
            .update("a", &mut |d| d.settings.display_range = 5.0)
            .unwrap();
        assert_eq!(f.tick(1, &[snap(1, "w", 6.0)]).spawned, 0);
        assert_eq!(f.tick(20, &[snap(1, "w", 5.0)]).spawned, 1);
        f.hub
            .update("a", &mut |d| d.settings.enabled = false)
            .unwrap();
        assert_eq!(f.tick(21, &[snap(1, "w", 5.0)]).removed, 1);
        f.hub
            .update("a", &mut |d| d.settings.enabled = true)
            .unwrap();
        assert_eq!(f.tick(22, &[snap(1, "w", 5.0)]).spawned, 1);
    }

    #[test]
    fn two_viewers_get_their_own_entities() {
        let f = Fixture::new();
        f.hub.insert(text("a", 0.0, &["hi"]), false).unwrap();
        let ps = [snap(1, "w", 0.0), snap(2, "w", 1.0)];
        assert_eq!(f.tick(0, &ps).spawned, 2);
        assert_ne!(
            f.engine.entity_of(PlayerId(1), "a"),
            f.engine.entity_of(PlayerId(2), "a")
        );
        assert!(f.engine.entity_of(PlayerId(3), "a").is_none());
    }

    #[test]
    fn an_edit_sends_only_the_changed_metadata_next_tick() {
        let f = Fixture::new();
        f.hub.insert(text("a", 0.0, &["one"]), true).unwrap();
        let ps = [snap(1, "w", 0.0)];
        f.tick(0, &ps);
        let _ = f.backend.take();
        f.hub
            .update("a", &mut |d| d.lines = vec!["two".into()])
            .unwrap();
        let r = f.tick(1, &ps);
        assert_eq!((r.updated, r.spawned, r.moved), (1, 0, 0));
        let calls = f.backend.take();
        assert_eq!(calls.len(), 1);
        assert!(
            matches!(&calls[0], BackendCall::Update(_, _, m) if m == &vec![Meta::Text("two".into())])
        );
    }

    #[test]
    fn moving_a_display_teleports_it() {
        let f = Fixture::new();
        f.hub.insert(text("a", 0.0, &["x"]), false).unwrap();
        let ps = [snap(1, "w", 0.0)];
        f.tick(0, &ps);
        let _ = f.backend.take();
        f.hub.update("a", &mut |d| d.location.y = 5.0).unwrap();
        assert_eq!(f.tick(1, &ps).moved, 1);
        assert!(matches!(&f.backend.take()[0], BackendCall::Teleport(_, _, p) if p.y == 5.0));
    }

    #[test]
    fn unsetting_glow_respawns_with_a_fresh_id() {
        let f = Fixture::new();
        let mut d =
            DisplayHologram::new("b", DisplayKind::Block, Location::new("w", 0.0, 0.0, 0.0));
        d.block = Some("minecraft:stone".into());
        d.set_attr(
            "glow-color",
            AttributeValue::Rgba(super::super::value::Rgba::new(1, 2, 3, 255)),
        );
        f.hub.insert(d, false).unwrap();
        let ps = [snap(1, "w", 0.0)];
        f.tick(0, &ps);
        let first = f.engine.entity_of(PlayerId(1), "b").unwrap();
        f.hub
            .update("b", &mut |d| {
                d.unset_attr("glow-color");
            })
            .unwrap();
        let r = f.tick(1, &ps);
        assert_eq!((r.removed, r.spawned), (1, 1));
        assert_ne!(f.engine.entity_of(PlayerId(1), "b").unwrap(), first);
    }

    #[test]
    fn delete_and_rename_remove_the_old_entity() {
        let f = Fixture::new();
        f.hub.insert(text("a", 0.0, &["x"]), false).unwrap();
        let ps = [snap(1, "w", 0.0)];
        f.tick(0, &ps);
        f.hub.rename("a", "b").unwrap();
        let r = f.tick(1, &ps);
        assert_eq!((r.removed, r.spawned), (1, 1));
        assert!(f.engine.entity_of(PlayerId(1), "a").is_none());
        f.hub.remove("b").unwrap();
        assert_eq!(f.tick(2, &ps).removed, 1);
        assert_eq!(f.engine.spawned(), 0);
    }

    #[test]
    fn join_waits_and_respawn_takes_fresh_ids() {
        let f = Fixture::new();
        f.hub.insert(text("a", 0.0, &["x"]), false).unwrap();
        let ps = [snap(1, "w", 0.0)];
        f.hub.push_event(ViewerEvent::Join(PlayerId(1)));
        assert_eq!(f.tick(1, &ps).spawned, 0);
        assert_eq!(f.tick(1 + JOIN_DELAY - 1, &ps).spawned, 0);
        assert_eq!(f.tick(1 + JOIN_DELAY, &ps).spawned, 1);
        let first = f.engine.entity_of(PlayerId(1), "a").unwrap();
        f.hub.push_event(ViewerEvent::Respawn(PlayerId(1)));
        let t = 30;
        assert_eq!(f.tick(t, &ps).spawned, 0);
        assert!(
            f.engine.entity_of(PlayerId(1), "a").is_none(),
            "forgotten without a remove"
        );
        assert_eq!(f.tick(t + RESPAWN_DELAY, &ps).spawned, 1);
        assert_ne!(f.engine.entity_of(PlayerId(1), "a").unwrap(), first);
        f.hub.push_event(ViewerEvent::Leave(PlayerId(1)));
        f.tick(100, &[]);
        assert_eq!(f.engine.spawned(), 0);
    }

    #[test]
    fn a_viewer_that_vanished_is_dropped_on_the_next_pass() {
        let f = Fixture::new();
        f.hub.insert(text("a", 0.0, &["x"]), false).unwrap();
        f.tick(0, &[snap(1, "w", 0.0)]);
        let _ = f.backend.take();
        f.tick(20, &[]);
        assert_eq!(f.engine.spawned(), 0);
        assert!(f.backend.take().is_empty());
    }

    struct Dyn;

    impl DisplayText for Dyn {
        fn render(&self, _: PlayerId, name: &str, line: &str, tick: u64) -> RenderedLine {
            RenderedLine {
                text: line
                    .replace("%t%", &tick.to_string())
                    .replace("{player}", name),
                placeholders: line.contains("%t%"),
                animations: line.contains("ANIM"),
            }
        }
    }

    #[test]
    fn placeholders_refresh_every_update_interval_only() {
        let mut f = Fixture::new();
        f.renderer = Box::new(Dyn);
        f.hub
            .insert(text("a", 0.0, &["{player} t=%t%"]), false)
            .unwrap();
        f.hub
            .update("a", &mut |d| d.settings.update_interval = 5)
            .unwrap();
        let ps = [snap(1, "w", 0.0)];
        f.tick(0, &ps);
        let BackendCall::Spawn(_, s) = &f.backend.take()[0] else {
            panic!()
        };
        assert!(s.meta.contains(&Meta::Text("P1 t=0".into())));
        f.tick(1, &ps);
        f.tick(1, &ps);
        // the edit above queued a change: that first tick re-rendered; later ticks wait
        let _ = f.backend.take();
        for t in 2..5 {
            f.tick(t, &ps);
        }
        assert!(f.backend.take().is_empty());
        let r = f.tick(6, &ps);
        assert_eq!(r.updated, 1);
        assert!(
            matches!(&f.backend.take()[0], BackendCall::Update(_, _, m) if m == &vec![Meta::Text("P1 t=6".into())])
        );
    }

    #[test]
    fn animations_and_chroma_update_every_tick() {
        let mut f = Fixture::new();
        f.renderer = Box::new(Dyn);
        let mut anim = text("anim", 0.0, &["<#ANIM:x>"]);
        anim.settings.update_interval = 1000;
        f.hub.insert(anim, false).unwrap();
        let mut chroma = text("chroma", 0.0, &["plain"]);
        chroma.set_attr(
            "background-color",
            AttributeValue::Chroma(Chroma {
                period: 1,
                ..Chroma::default()
            }),
        );
        f.hub.insert(chroma, false).unwrap();
        let ps = [snap(1, "w", 0.0)];
        f.tick(0, &ps);
        let _ = f.backend.take();
        f.tick(1, &ps);
        // The animation text itself does not change in this fake, the chroma colour does.
        let calls = f.backend.take();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert!(
            matches!(&calls[0], BackendCall::Update(_, _, m) if matches!(m[0], Meta::Background(_)))
        );
    }

    #[test]
    fn reload_replaces_everything_without_stale_entities() {
        let f = Fixture::new();
        f.hub.insert(text("a", 0.0, &["x"]), false).unwrap();
        f.hub.insert(text("gone", 0.0, &["x"]), false).unwrap();
        let ps = [snap(1, "w", 0.0)];
        f.tick(0, &ps);
        let _ = f.backend.take();
        f.hub.remove("gone").unwrap();
        f.hub
            .update("a", &mut |d| d.lines = vec!["y".into()])
            .unwrap();
        f.hub.reload();
        let r = f.tick(1, &ps);
        assert_eq!((r.removed, r.updated), (1, 1));
    }

    #[test]
    fn remove_all_sends_one_remove_per_viewer() {
        let f = Fixture::new();
        f.hub.insert(text("a", 0.0, &["x"]), false).unwrap();
        f.hub.insert(text("b", 0.0, &["y"]), false).unwrap();
        f.tick(0, &[snap(1, "w", 0.0), snap(2, "w", 0.0)]);
        let _ = f.backend.take();
        let r = f.engine.remove_all(&f.backend);
        assert_eq!(r.removed, 4);
        assert_eq!(f.backend.take().len(), 2);
        assert_eq!(f.engine.spawned(), 0);
    }

    #[test]
    fn backend_errors_are_reported_once_and_do_not_create_sessions() {
        let hub = DisplayHub::new();
        hub.insert(text("a", 0.0, &["x"]), false).unwrap();
        hub.insert(text("b", 0.0, &["x"]), false).unwrap();
        let backend = crate::render::backend::NotImplementedBackend::default();
        let engine = DisplayEngine::new();
        let names = |_: PlayerId| String::new();
        let ctx = PassCtx {
            hub: &hub,
            backend: &backend,
            text: &PlainText,
            names: &names,
            canon: &|w: &str| w.to_owned(),
            tick: 0,
            now_ms: 0,
        };
        let r = engine.tick(&ctx, &[snap(1, "w", 0.0)]);
        assert_eq!((r.spawned, r.errors.len()), (0, 1));
        assert_eq!(engine.spawned(), 0);
    }

    #[test]
    fn many_displays_and_viewers_stay_consistent() {
        let f = Fixture::new();
        for i in 0..50 {
            f.hub
                .insert(text(&format!("d{i}"), f64::from(i) * 10.0, &["x"]), false)
                .unwrap();
        }
        let ps: Vec<_> = (0..20)
            .map(|i| snap(i, "w", f64::from(i as u32) * 25.0))
            .collect();
        let r = f.tick(0, &ps);
        assert_eq!(f.engine.spawned(), r.spawned);
        assert!(r.spawned > 0);
        let again = f.tick(20, &ps);
        assert_eq!(again, Report::default());
    }
}
