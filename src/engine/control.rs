//! The engine: executes visibility passes, page switches, refreshes and text updates against a
//! [`ViewerBackend`], keeping the per (hologram, viewer) sessions.
//!
//! Everything here is plain Rust over the contracts: [`HologramView`] (the registry),
//! [`PlayerDirectory`], [`ViewerBackend`] and a permission function, so the scenarios are tested
//! with [`crate::render::backend::RecordingBackend`] and a fake directory (see
//! `control_tests.rs`).
//!
//! # Threading
//!
//! * Operations that talk to the backend (`tick`, `refresh`, `show_page`, `hide_everywhere`,
//!   `reload`, the viewer list API) take the engine-wide `op` lock, so they never interleave.
//!   Nothing inside them calls back into the engine.
//! * The event entry points (`on_join`, `on_quit`, `on_respawn`, `on_change_world`,
//!   `on_teleport`) are safe to call from event handlers: they never take `op`, never touch the
//!   backend, never call the SDK, and only update state under short locks. The packets and the
//!   respawn happen in the next `tick`. Forgetting a viewer only tells the backend to drop its
//!   own bookkeeping of the entity ids (`ViewerBackend::forget`, no packets).
//! * A (hologram, viewer) pair whose spawn failed is not tried again before an exponential
//!   back-off (40 ticks doubling up to five minutes) is over; explicit requests (`refresh`,
//!   `respawn`, `show_page`, `reload`) and a rejoin skip it.
//! * Lock order is the runtime's (`sessions`, `cooldown`, `tick`), then the engine's own state
//!   lock last. No lock is held across a backend, directory, permission or composer call.
//! * A per-viewer epoch guards the race "the client dropped its entities while a pass was
//!   spawning them": a spawn whose viewer was forgotten meanwhile is not recorded.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::click::{ClickCooldown, ClickIndex, ClickTarget};
use super::compose::{
    BasicComposer, ComposeInput, PageComposer, PageProfile, line_is_animated, line_is_dynamic,
    profile_of,
};
use super::diff::{self, DiffPlan};
use super::resync::{Pending, ResyncQueue, delay_for};
use super::tick::TickState;
use super::visibility::{
    CachedPerms, Change, PlayerSnapshot, ResyncReason, ViewerRules, forgets_sessions, in_range,
    plan_pass,
};
use crate::contracts::{EngineControl, EngineError, HologramEdit, PlayerDirectory};
use crate::model::animation::FrameSource;
use crate::model::{Hologram, PlayerId};
use crate::plugin::Core;
use crate::render::backend::{BackendError, EntityId, EntitySpawn, ViewerBackend};
use crate::render::session::{LineEntity, SessionTable};
use crate::runtime::{Runtime, Slot};
use crate::text::content::ItemResolver;
use crate::text::format::{ColorPass, PlaceholderResolver};

/// A permission function: does the player have the node (checked on the host).
pub type PermFn = Arc<dyn Fn(PlayerId, &str) -> bool + Send + Sync>;

/// Re-reads everything from disk into the registry (`/dh reload`); installed by the store
/// adapter. The engine calls it with all entities removed and re-syncs afterwards.
pub type ReloadHook = Arc<dyn Fn() -> Result<(), String> + Send + Sync>;

/// How many distinct error messages one report keeps.
const MAX_REPORTED_ERRORS: usize = 8;

/// The shared objects the engine works on (clones of the runtime's `Arc`s).
#[derive(Clone)]
pub struct EngineDeps {
    /// Loaded configuration.
    pub core: Arc<Slot<Core>>,
    /// The hologram registry.
    pub registry: Arc<dyn HologramEdit>,
    /// The render backend slot.
    pub backend: Arc<Slot<dyn ViewerBackend>>,
    /// The player directory slot.
    pub players: Arc<Slot<dyn PlayerDirectory>>,
    /// Host placeholder resolution slot.
    pub resolver: Arc<Slot<dyn PlaceholderResolver>>,
    /// Colour pass slot.
    pub colors: Arc<Slot<dyn ColorPass>>,
    /// Animation frame slot.
    pub animations: Arc<Slot<dyn FrameSource>>,
    /// Item resolution slot.
    pub items: Arc<Slot<dyn ItemResolver>>,
    /// Sessions.
    pub sessions: Arc<Mutex<SessionTable>>,
    /// Clickable entity ids.
    pub clicks: ClickIndex,
    /// Click cooldowns (forgotten on quit).
    pub cooldown: Arc<Mutex<ClickCooldown>>,
    /// The tick clock.
    pub tick: Arc<Mutex<TickState>>,
}

impl EngineDeps {
    /// The runtime's shared objects.
    #[must_use]
    pub fn from_runtime(rt: &Runtime) -> Self {
        Self {
            core: rt.core.clone(),
            registry: rt.registry.clone(),
            backend: rt.backend.clone(),
            players: rt.players.clone(),
            resolver: rt.resolver.clone(),
            colors: rt.colors.clone(),
            animations: rt.animations.clone(),
            items: rt.items.clone(),
            sessions: rt.sessions.clone(),
            clicks: rt.clicks.clone(),
            cooldown: rt.cooldown.clone(),
            tick: rt.tick.clone(),
        }
    }
}

/// What one operation did; the adapter logs `errors` (deduplicated by the engine).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TickReport {
    /// The tick (0 for operations outside the tick task).
    pub tick: u64,
    /// Holograms spawned for a viewer.
    pub shown: usize,
    /// Holograms removed from a viewer.
    pub hidden: usize,
    /// Holograms re-rendered in place or respawned.
    pub rerendered: usize,
    /// Text updates sent.
    pub text_updates: usize,
    /// Distinct backend error messages.
    pub errors: Vec<String>,
}

impl TickReport {
    fn error(&mut self, message: String) {
        if self.errors.len() < MAX_REPORTED_ERRORS && !self.errors.contains(&message) {
            self.errors.push(message);
        }
    }

    fn backend_error(&mut self, what: &str, e: &BackendError) {
        // A viewer that left between the snapshot and the packet is not an error.
        if !matches!(e, BackendError::ViewerGone) {
            self.error(format!("{what}: {e}"));
        }
    }
}

/// What the engine remembers about the entities a viewer has of one hologram.
#[derive(Debug, Clone)]
struct Rendered {
    /// The snapshot the entities were rendered from; a different `Arc` means an edit.
    hologram: Arc<Hologram>,
    page: usize,
    /// Line index of each line entity, in spawn order.
    lines: Vec<usize>,
    /// The spawned entities (with ids): lines, then the hitbox.
    spawns: Vec<EntitySpawn>,
    profile: PageProfile,
    /// Per animated line: the first tick at which its text can change (`u64::MAX`: never).
    anim_due: HashMap<usize, u64>,
    /// The earliest of `anim_due` (0 until the first update computed it).
    next_anim: u64,
    /// A text update changed the blank state (background, flags) of an entity, so `spawns` no
    /// longer describes what the client shows: the next re-render respawns instead of diffing.
    drifted: bool,
}

#[derive(Default)]
struct State {
    rules: HashMap<String, ViewerRules>,
    pages: HashMap<(String, PlayerId), usize>,
    rendered: HashMap<(String, PlayerId), Rendered>,
    scheduled: HashSet<String>,
    resync: ResyncQueue,
    names: HashMap<PlayerId, String>,
    epochs: HashMap<PlayerId, u64>,
    /// Spawns that failed: (hologram, viewer) pairs that are not retried before their time.
    backoff: HashMap<(String, PlayerId), Backoff>,
    /// Passes in a row in which a viewer with sessions was missing from the player list.
    missing: HashMap<PlayerId, u8>,
    errors: Vec<String>,
    reload_hook: Option<ReloadHook>,
}

/// Back-off of a (hologram, viewer) pair whose spawn failed (a retry every pass would be a storm
/// of packets and log lines).
#[derive(Debug, Clone, Copy)]
struct Backoff {
    fails: u32,
    retry_at: u64,
}

/// Ticks to wait after the first failed spawn; doubles with every further failure.
const BACKOFF_BASE: u64 = 40;
/// The longest wait between two attempts (five minutes).
const BACKOFF_MAX: u64 = 6000;

fn backoff_delay(fails: u32) -> u64 {
    BACKOFF_BASE
        .checked_shl(fails.saturating_sub(1).min(16))
        .unwrap_or(BACKOFF_MAX)
        .min(BACKOFF_MAX)
}

/// A (hologram, viewer) pair `run_updates` looks at.
struct Candidate {
    viewer: PlayerId,
    hologram: Arc<Hologram>,
    page: usize,
    is_due: bool,
    anim_due: HashMap<usize, u64>,
}

#[derive(Clone, Copy, Default)]
struct Filter<'a> {
    viewer: Option<PlayerId>,
    hologram: Option<&'a str>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The engine. Create one with [`Engine::new`], install it with `rt.engine.set(..)`, call
/// [`Engine::tick`] every tick and the `on_*` methods from the event handlers.
pub struct Engine {
    deps: EngineDeps,
    composer: Mutex<Arc<dyn PageComposer>>,
    perms: Mutex<PermFn>,
    op: Mutex<()>,
    state: Mutex<State>,
}

impl Engine {
    /// An engine with the built-in composer; permissions deny everything until
    /// [`Engine::set_permissions`] installs the host check.
    #[must_use]
    pub fn new(deps: EngineDeps) -> Engine {
        let composer: Arc<dyn PageComposer> = Arc::new(BasicComposer::new(
            deps.core.clone(),
            deps.resolver.clone(),
            deps.colors.clone(),
            deps.animations.clone(),
        ));
        Engine {
            deps,
            composer: Mutex::new(composer),
            perms: Mutex::new(Arc::new(|_, _| false)),
            op: Mutex::new(()),
            state: Mutex::new(State::default()),
        }
    }

    /// Replaces the page composer (the render work package installs its own).
    pub fn set_composer(&self, composer: Arc<dyn PageComposer>) {
        *lock(&self.composer) = composer;
    }

    /// Installs the permission check (`Player::has_permission` on the host).
    pub fn set_permissions(&self, perms: PermFn) {
        *lock(&self.perms) = perms;
    }

    /// Installs the routine `/dh reload` runs between removing and re-spawning entities.
    pub fn set_reload_hook(&self, hook: ReloadHook) {
        lock(&self.state).reload_hook = Some(hook);
    }

    fn st(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    fn composer(&self) -> Arc<dyn PageComposer> {
        lock(&self.composer).clone()
    }

    fn perm_fn(&self) -> PermFn {
        lock(&self.perms).clone()
    }

    fn now(&self) -> u64 {
        lock(&self.deps.tick).tick()
    }

    fn viewer_name(&self, viewer: PlayerId) -> String {
        if let Some(n) = self.st().names.get(&viewer) {
            return n.clone();
        }
        let name = self.deps.players.get().name_of(viewer).unwrap_or_default();
        if !name.is_empty() {
            self.st().names.insert(viewer, name.clone());
        }
        name
    }

    // ---- sessions and entities -------------------------------------------------------------

    fn epoch(&self, viewer: PlayerId) -> u64 {
        self.st().epochs.get(&viewer).copied().unwrap_or(0)
    }

    /// Forgets everything of a viewer without sending packets (the client lost its entities, or
    /// the viewer is gone). Returns how many sessions were dropped.
    fn forget_viewer(&self, viewer: PlayerId) -> usize {
        {
            let mut st = self.st();
            *st.epochs.entry(viewer).or_insert(0) += 1;
            st.rendered.retain(|(_, v), _| *v != viewer);
            st.backoff.retain(|(_, v), _| *v != viewer);
        }
        let dropped = lock(&self.deps.sessions).remove_viewer(viewer);
        let backend = self.deps.backend.get();
        for (_, s) in &dropped {
            let ids = s.entity_ids();
            self.deps.clicks.unregister(&ids);
            // No packets (the client lost the entities): only the backend's own bookkeeping.
            backend.forget(&ids);
        }
        dropped.len()
    }

    /// Removes one hologram from one viewer; `send` also removes the entities on the client.
    fn despawn(&self, hologram: &str, viewer: PlayerId, send: bool, report: &mut TickReport) {
        self.st().rendered.remove(&(hologram.to_owned(), viewer));
        let session = lock(&self.deps.sessions).remove(hologram, viewer);
        let Some(session) = session else { return };
        let ids = session.entity_ids();
        self.deps.clicks.unregister(&ids);
        if send
            && !ids.is_empty()
            && let Err(e) = self.deps.backend.get().remove(viewer, &ids)
        {
            report.backend_error("remove", &e);
        }
        report.hidden += 1;
    }

    fn ensure_scheduled(&self, h: &Hologram, profile: PageProfile) {
        if !profile.dynamic {
            return;
        }
        let first = self.st().scheduled.insert(h.name.clone());
        if first {
            lock(&self.deps.tick).reschedule(&h.name, h.update_interval);
        }
    }

    /// Notes a failed spawn: the pair is not tried again before its back-off is over.
    fn note_spawn_failure(&self, hologram: &str, viewer: PlayerId) {
        let now = self.now();
        let mut st = self.st();
        let b = st
            .backoff
            .entry((hologram.to_owned(), viewer))
            .or_insert(Backoff {
                fails: 0,
                retry_at: 0,
            });
        b.fails = b.fails.saturating_add(1);
        b.retry_at = now.saturating_add(backoff_delay(b.fails));
    }

    /// Whether a failed spawn of the pair is still waiting out its back-off.
    fn backing_off(&self, hologram: &str, viewer: PlayerId, now: u64) -> bool {
        let st = self.st();
        !st.backoff.is_empty()
            && st
                .backoff
                .get(&(hologram.to_owned(), viewer))
                .is_some_and(|b| now < b.retry_at)
    }

    fn input<'a>(
        h: &'a Hologram,
        page: usize,
        viewer: PlayerId,
        name: &'a str,
        tick: u64,
        perms: &'a CachedPerms<'a>,
    ) -> ComposeInput<'a> {
        ComposeInput {
            hologram: h,
            page,
            viewer,
            viewer_name: name,
            tick,
            perms,
        }
    }

    /// Composes the page and spawns it for the viewer (fresh entity ids), replacing any session.
    /// Returns the ids of the entities of a replaced session; the caller removes them from the
    /// client after the new ones exist.
    fn spawn_fresh(
        &self,
        h: &Arc<Hologram>,
        viewer: PlayerId,
        page: usize,
        perms: &CachedPerms<'_>,
        report: &mut TickReport,
    ) -> Vec<EntityId> {
        let epoch = self.epoch(viewer);
        let name = self.viewer_name(viewer);
        let tick = self.now();
        let composed = self
            .composer()
            .compose(&Self::input(h, page, viewer, &name, tick, perms));
        let backend = self.deps.backend.get();
        let mut spawns = composed.spawns();
        let mut done: Vec<EntityId> = Vec::with_capacity(spawns.len());
        for s in &mut spawns {
            s.id = backend.next_entity_id();
            if let Err(e) = backend.spawn(viewer, s) {
                report.backend_error("spawn", &e);
                if !done.is_empty() {
                    let _ = backend.remove(viewer, &done);
                }
                if !matches!(e, BackendError::ViewerGone) {
                    self.note_spawn_failure(&h.name, viewer);
                }
                return Vec::new();
            }
            done.push(s.id);
        }
        let line_count = composed.entities.len();
        let lines: Vec<LineEntity> = composed
            .entities
            .iter()
            .zip(&spawns)
            .map(|(c, s)| LineEntity {
                line: c.line,
                id: s.id,
                last_text: c.text.clone(),
            })
            .collect();
        let hitbox = composed
            .hitbox
            .as_ref()
            .and_then(|_| spawns.get(line_count).map(|s| s.id));
        let profile = profile_of(h, page);
        let rendered = Rendered {
            hologram: h.clone(),
            page,
            lines: composed.entities.iter().map(|c| c.line).collect(),
            spawns,
            profile,
            anim_due: HashMap::new(),
            next_anim: 0,
            drifted: false,
        };
        let key = (h.name.clone(), viewer);
        let mut sessions = lock(&self.deps.sessions);
        let mut st = self.st();
        if st.epochs.get(&viewer).copied().unwrap_or(0) != epoch {
            // The viewer was forgotten while we were spawning: the entities are gone or about
            // to be; record nothing and clean up on a best-effort basis.
            drop(st);
            drop(sessions);
            let _ = backend.remove(viewer, &done);
            return Vec::new();
        }
        st.backoff.remove(&key);
        let old = sessions.remove(&h.name, viewer);
        {
            let s = sessions.ensure(&h.name, viewer);
            s.page = page;
            s.lines = lines;
            s.hitbox = hitbox;
        }
        st.rendered.insert(key, rendered);
        st.pages.insert((h.name.clone(), viewer), page);
        drop(st);
        drop(sessions);
        let old_ids = old.map(|s| s.entity_ids()).unwrap_or_default();
        self.deps.clicks.unregister(&old_ids);
        if let Some(id) = hitbox {
            self.deps.clicks.register(
                &[id],
                &ClickTarget {
                    hologram: h.name.clone(),
                    page,
                    viewer,
                },
            );
        }
        self.ensure_scheduled(h, profile);
        report.shown += usize::from(old_ids.is_empty());
        old_ids
    }

    /// Brings the entities of a viewer in line with the current rendering of a hologram, in
    /// place when possible (no flicker), by respawning otherwise.
    fn rerender(
        &self,
        h: &Arc<Hologram>,
        viewer: PlayerId,
        page_override: Option<usize>,
        perms: &CachedPerms<'_>,
        report: &mut TickReport,
    ) {
        let key = (h.name.clone(), viewer);
        let Some(old) = self.st().rendered.get(&key).cloned() else {
            return;
        };
        let mut page = page_override.unwrap_or(old.page);
        if page >= h.pages.len() {
            page = 0;
        }
        let name = self.viewer_name(viewer);
        let tick = self.now();
        let composed = self
            .composer()
            .compose(&Self::input(h, page, viewer, &name, tick, perms));
        let new_spawns = composed.spawns();
        let same_lines = old.lines.len() == composed.entities.len()
            && old
                .lines
                .iter()
                .zip(&composed.entities)
                .all(|(a, b)| *a == b.line);
        let plan = if same_lines && !old.drifted {
            diff::plan(&old.spawns, &new_spawns)
        } else {
            DiffPlan::Respawn
        };
        let DiffPlan::InPlace(changes) = plan else {
            let old_ids = self.spawn_fresh(h, viewer, page, perms, report);
            if !old_ids.is_empty()
                && let Err(e) = self.deps.backend.get().remove(viewer, &old_ids)
            {
                report.backend_error("remove", &e);
            }
            report.rerendered += 1;
            return;
        };
        let backend = self.deps.backend.get();
        let mut spawns = old.spawns.clone();
        let mut failed = false;
        let mut changed = false;
        for ((slot, new), change) in spawns.iter_mut().zip(&new_spawns).zip(&changes) {
            if change.is_empty() {
                continue;
            }
            changed = true;
            if change.teleport {
                if let Err(e) = backend.teleport(viewer, slot.id, new.pos, new.yaw, new.pitch) {
                    report.backend_error("teleport", &e);
                    failed = true;
                    break;
                }
                slot.pos = new.pos;
                slot.yaw = new.yaw;
                slot.pitch = new.pitch;
            }
            if !change.meta.is_empty() {
                if let Err(e) = backend.update(viewer, slot.id, &change.meta) {
                    report.backend_error("update", &e);
                    failed = true;
                    break;
                }
                slot.meta.clone_from(&new.meta);
            }
        }
        if failed {
            // The client state is unknown: drop the viewer's copy so the next pass respawns it.
            self.despawn(&h.name, viewer, true, report);
            return;
        }
        let profile = profile_of(h, page);
        let hitbox = composed
            .hitbox
            .as_ref()
            .and_then(|_| spawns.get(composed.entities.len()).map(|s| s.id));
        {
            let mut sessions = lock(&self.deps.sessions);
            if sessions.get(&h.name, viewer).is_none() {
                return; // forgotten meanwhile
            }
            let s = sessions.ensure(&h.name, viewer);
            s.page = page;
            for (le, c) in s.lines.iter_mut().zip(&composed.entities) {
                le.last_text.clone_from(&c.text);
            }
        }
        {
            let mut st = self.st();
            st.pages.insert((h.name.clone(), viewer), page);
            if let Some(r) = st.rendered.get_mut(&key) {
                r.hologram = h.clone();
                r.page = page;
                r.spawns = spawns;
                r.profile = profile;
                r.anim_due.clear();
                r.next_anim = 0;
            }
        }
        if let Some(id) = hitbox {
            self.deps.clicks.register(
                &[id],
                &ClickTarget {
                    hologram: h.name.clone(),
                    page,
                    viewer,
                },
            );
        }
        self.ensure_scheduled(h, profile);
        report.rerendered += usize::from(changed);
    }

    // ---- the visibility pass ---------------------------------------------------------------

    fn run_pass(
        &self,
        players_all: &[PlayerSnapshot],
        filter: Filter<'_>,
        force: bool,
        report: &mut TickReport,
    ) {
        let online: HashSet<PlayerId> = players_all.iter().map(|p| p.id).collect();
        if filter.viewer.is_none() && filter.hologram.is_none() {
            // Reconcile: viewers that left without a quit event, holograms that are gone. A
            // viewer must be missing from two passes in a row: a player list that the host
            // failed to deliver (empty or partial) must not make the engine forget entities that
            // are still standing on the clients, since forgetting sends no packets.
            let gone: HashSet<PlayerId> = {
                let mut st = self.st();
                let missing: HashSet<PlayerId> = st
                    .rendered
                    .keys()
                    .map(|(_, v)| *v)
                    .filter(|v| !online.contains(v))
                    .collect();
                st.missing.retain(|v, _| missing.contains(v));
                for v in &missing {
                    *st.missing.entry(*v).or_insert(0) += 1;
                }
                missing
                    .into_iter()
                    .filter(|v| st.missing.get(v).copied().unwrap_or(0) >= 2)
                    .collect()
            };
            for v in gone {
                self.st().missing.remove(&v);
                self.forget_viewer(v);
                let mut st = self.st();
                st.names.remove(&v);
                st.pages.retain(|(_, pv), _| *pv != v);
            }
            // Bookkeeping of viewers that are not online any more (an event may have raced). Not
            // with an empty list: that may be a failed answer, and the viewers come back.
            let mut st = self.st();
            let has_sessions: HashSet<PlayerId> = st.rendered.keys().map(|(_, v)| *v).collect();
            let keep = |v: &PlayerId| online.contains(v) || has_sessions.contains(v);
            // No spawn is in flight here (the operation lock is held), so epochs can go.
            st.epochs.retain(|v, _| keep(v));
            if !online.is_empty() {
                st.names.retain(|v, _| keep(v));
                st.pages.retain(|(_, v), _| keep(v));
                st.backoff.retain(|(_, v), _| keep(v));
            }
        }
        // Players with a resync queued are left to it: their client is still loading (join) or
        // just lost its entities, so a pass in between would spawn into the void.
        let waiting: HashSet<PlayerId> = if filter.viewer.is_none() {
            self.st().resync.viewers()
        } else {
            HashSet::new()
        };
        let players: Vec<PlayerSnapshot> = players_all
            .iter()
            .filter(|p| filter.viewer.is_none_or(|v| v == p.id))
            .filter(|p| !waiting.contains(&p.id))
            .cloned()
            .collect();
        let holograms: Vec<Arc<Hologram>> = self
            .deps
            .registry
            .all()
            .into_iter()
            .filter(|h| filter.hologram.is_none_or(|n| n == h.name))
            .collect();
        {
            // Sessions of holograms that no longer exist.
            let existing: HashSet<String> = self.deps.registry.names().into_iter().collect();
            let orphans: Vec<(String, PlayerId)> = self
                .st()
                .rendered
                .keys()
                .filter(|(n, v)| {
                    !existing.contains(n)
                        && filter.hologram.is_none_or(|f| f == n)
                        && filter.viewer.is_none_or(|fv| fv == *v)
                })
                .cloned()
                .collect();
            for (n, v) in orphans {
                self.despawn(&n, v, true, report);
            }
        }
        let perm_fn = self.perm_fn();
        let perms = CachedPerms::new(&*perm_fn);
        let rules_snapshot = self.st().rules.clone();
        let rules = |n: &str| rules_snapshot.get(n).cloned().unwrap_or_default();
        // One copy of "who has what" instead of a lock and a key allocation per pair.
        let shown_sets: HashMap<String, HashSet<PlayerId>> = {
            let mut m: HashMap<String, HashSet<PlayerId>> = HashMap::new();
            for (h, v) in lock(&self.deps.sessions).keys() {
                m.entry(h).or_default().insert(v);
            }
            m
        };
        let shown = |h: &str, p: PlayerId| shown_sets.get(h).is_some_and(|s| s.contains(&p));
        let plan = plan_pass(
            holograms.iter().map(|h| &**h),
            &rules,
            &players,
            &perms,
            &shown,
        );
        let by_name: HashMap<&str, &Arc<Hologram>> =
            holograms.iter().map(|h| (h.name.as_str(), h)).collect();
        let mut just_shown: HashSet<(String, PlayerId)> = HashSet::new();
        let now = self.now();
        for p in plan {
            match p.change {
                Change::Hide => self.despawn(&p.hologram, p.viewer, true, report),
                Change::Show => {
                    let Some(h) = by_name.get(p.hologram.as_str()) else {
                        continue;
                    };
                    if !force && self.backing_off(&p.hologram, p.viewer, now) {
                        continue;
                    }
                    let mut page = self
                        .st()
                        .pages
                        .get(&(p.hologram.clone(), p.viewer))
                        .copied()
                        .unwrap_or(0);
                    if page >= h.pages.len() {
                        page = 0;
                    }
                    self.spawn_fresh(h, p.viewer, page, &perms, report);
                    just_shown.insert((p.hologram, p.viewer));
                }
            }
        }
        // Re-render what changed since it was spawned (an edit that did not call `refresh`, a
        // permission that changed, or an explicit `refresh`).
        // One walk over the sessions (not over every hologram x player pair).
        let wanted: HashSet<PlayerId> = players.iter().map(|p| p.id).collect();
        let stale: Vec<(Arc<Hologram>, PlayerId)> = {
            let st = self.st();
            st.rendered
                .iter()
                .filter(|((n, v), _)| wanted.contains(v) && !just_shown.contains(&(n.clone(), *v)))
                .filter_map(|((n, v), r)| {
                    let h = by_name.get(n.as_str())?;
                    let stale = force || !Arc::ptr_eq(&r.hologram, h) || r.profile.line_permissions;
                    stale.then(|| ((*h).clone(), *v))
                })
                .collect()
        };
        let mut stale = stale;
        stale.sort_by(|a, b| (&a.0.name, a.1).cmp(&(&b.0.name, b.1)));
        for (h, viewer) in stale {
            if !force && self.backing_off(&h.name, viewer, now) {
                continue;
            }
            self.rerender(&h, viewer, None, &perms, report);
        }
        // Forget page choices and viewer rules of holograms that no longer exist.
        if filter.viewer.is_none() && filter.hologram.is_none() {
            let existing: HashSet<String> = self.deps.registry.names().into_iter().collect();
            let mut st = self.st();
            st.pages.retain(|(n, _), _| existing.contains(n));
            st.rules.retain(|n, _| existing.contains(n));
            st.backoff.retain(|(n, _), _| existing.contains(n));
        }
    }

    fn pass_all(&self, filter: Filter<'_>, force: bool, report: &mut TickReport) {
        let players = self.deps.players.get().snapshots();
        self.run_pass(&players, filter, force, report);
    }

    // ---- updates (placeholders and animations) ---------------------------------------------

    fn run_updates(&self, due: &[String], report: &mut TickReport) {
        let due_set: HashSet<&str> = due.iter().map(String::as_str).collect();
        let now = self.now();
        let candidates: Vec<Candidate> = {
            let st = self.st();
            st.rendered
                .iter()
                .filter_map(|((name, viewer), r)| {
                    let is_due = due_set.contains(name.as_str()) && r.profile.dynamic;
                    let anim = r.profile.animated && now >= r.next_anim;
                    (is_due || anim).then(|| Candidate {
                        viewer: *viewer,
                        hologram: r.hologram.clone(),
                        page: r.page,
                        is_due,
                        anim_due: r.anim_due.clone(),
                    })
                })
                .collect()
        };
        if !candidates.is_empty() {
            let snapshots: HashMap<PlayerId, PlayerSnapshot> = self
                .deps
                .players
                .get()
                .snapshots()
                .into_iter()
                .map(|p| (p.id, p))
                .collect();
            let perm_fn = self.perm_fn();
            let perms = CachedPerms::new(&*perm_fn);
            let composer = self.composer();
            let backend = self.deps.backend.get();
            let animations = self.deps.animations.get();
            let tick = now;
            for Candidate {
                viewer,
                hologram: h,
                page,
                is_due,
                anim_due,
            } in candidates
            {
                let Some(snap) = snapshots.get(&viewer) else {
                    continue;
                };
                if snap.world != h.location.world
                    || !in_range(h.location.pos(), snap.pos, h.update_range)
                {
                    continue;
                }
                let session_lines: Vec<LineEntity> =
                    match lock(&self.deps.sessions).get(&h.name, viewer) {
                        Some(s) if s.page == page => s.lines.clone(),
                        _ => continue,
                    };
                let name = self.viewer_name(viewer);
                let input = Self::input(&h, page, viewer, &name, tick, &perms);
                let mut changed: Vec<(EntityId, String)> = Vec::new();
                let mut flipped = false;
                let mut new_due: Vec<(usize, u64)> = Vec::new();
                for le in &session_lines {
                    let Some(last) = le.last_text.as_deref() else {
                        continue;
                    };
                    let Some(line) = h.pages.get(page).and_then(|p| p.lines.get(le.line)) else {
                        continue;
                    };
                    let animated = line_is_animated(&h, page, line);
                    let anim_now = animated && anim_due.get(&le.line).is_none_or(|d| *d <= tick);
                    let wanted = anim_now || (is_due && line_is_dynamic(&h, page, line));
                    if !wanted {
                        continue;
                    }
                    let Some(text) = composer.render_text(&input, le.line) else {
                        continue;
                    };
                    if animated {
                        let next = animations.next_due(&line.content, tick);
                        new_due.push((le.line, next.unwrap_or(u64::MAX)));
                    }
                    if text == last {
                        continue;
                    }
                    let metas = composer.text_update(last, &text);
                    match backend.update(viewer, le.id, &metas) {
                        Ok(()) => {
                            flipped |= metas.len() > 1;
                            changed.push((le.id, text));
                            report.text_updates += 1;
                        }
                        Err(e) => report.backend_error("update", &e),
                    }
                }
                if !new_due.is_empty() || flipped {
                    let mut st = self.st();
                    if let Some(r) = st.rendered.get_mut(&(h.name.clone(), viewer))
                        && Arc::ptr_eq(&r.hologram, &h)
                    {
                        r.drifted |= flipped;
                        if !new_due.is_empty() {
                            r.anim_due.extend(new_due);
                            r.next_anim = r.anim_due.values().copied().min().unwrap_or(u64::MAX);
                        }
                    }
                }
                if !changed.is_empty() {
                    let mut sessions = lock(&self.deps.sessions);
                    if let Some(_s) = sessions.get(&h.name, viewer) {
                        let s = sessions.ensure(&h.name, viewer);
                        for le in &mut s.lines {
                            if let Some((_, t)) = changed.iter().find(|(id, _)| *id == le.id) {
                                le.last_text = Some(t.clone());
                            }
                        }
                    }
                }
            }
        }
        // Reschedule the holograms that were due and still have a dynamic viewer.
        for name in due {
            let still = {
                let mut st = self.st();
                st.scheduled.remove(name.as_str());
                st.rendered
                    .iter()
                    .any(|((n, _), r)| n == name && r.profile.dynamic)
            };
            if still && let Some(h) = self.deps.registry.get(name) {
                let first = self.st().scheduled.insert(name.clone());
                if first {
                    lock(&self.deps.tick).reschedule(name, h.update_interval);
                }
            }
        }
    }

    // ---- resyncs --------------------------------------------------------------------------

    fn run_resyncs(&self, now: u64, report: &mut TickReport) {
        let due = self.st().resync.take_due(now);
        if due.is_empty() {
            return;
        }
        let snapshots = self.deps.players.get().snapshots();
        for p in due {
            if !snapshots.iter().any(|s| s.id == p.viewer) {
                self.retry(p, now);
                continue;
            }
            if p.hide_first {
                let names: Vec<String> = self
                    .st()
                    .rendered
                    .keys()
                    .filter(|(_, v)| *v == p.viewer)
                    .map(|(n, _)| n.clone())
                    .collect();
                for n in names {
                    self.despawn(&n, p.viewer, true, report);
                }
            }
            let filter = Filter {
                viewer: Some(p.viewer),
                hologram: None,
            };
            self.run_pass(&snapshots, filter, false, report);
        }
    }

    fn retry(&self, p: Pending, now: u64) {
        self.st().resync.retry(p, now);
    }

    // ---- the tick -------------------------------------------------------------------------

    /// One tick of the engine: due resyncs, the 20-tick visibility pass and reconcile, then the
    /// text updates of the holograms that are due and of animated lines.
    pub fn tick(&self) -> TickReport {
        let work = lock(&self.deps.tick).advance();
        let mut report = TickReport {
            tick: work.tick,
            ..TickReport::default()
        };
        {
            let _op = lock(&self.op);
            self.run_resyncs(work.tick, &mut report);
            if work.visibility_pass {
                self.pass_all(Filter::default(), false, &mut report);
            }
            self.run_updates(&work.due, &mut report);
        }
        let carried = std::mem::take(&mut self.st().errors);
        for e in carried {
            report.error(e);
        }
        report
    }

    fn finish(&self, report: TickReport) {
        if report.errors.is_empty() {
            return;
        }
        let mut st = self.st();
        for e in report.errors {
            if st.errors.len() < MAX_REPORTED_ERRORS && !st.errors.contains(&e) {
                st.errors.push(e);
            }
        }
    }

    // ---- events ---------------------------------------------------------------------------

    fn request_resync(&self, viewer: PlayerId, reason: ResyncReason) {
        let update_on_teleport = self.deps.core.get().config.update_visibility_on_teleport;
        if reason == ResyncReason::Teleport && !update_on_teleport {
            return;
        }
        let hide_first = if forgets_sessions(reason, update_on_teleport) {
            if reason == ResyncReason::Teleport {
                // The client still has the entities: remove them with packets in the tick.
                true
            } else {
                // The client lost them: forget without packets.
                self.forget_viewer(viewer);
                false
            }
        } else {
            false
        };
        let due = self.now() + delay_for(reason);
        self.st().resync.push(viewer, due, hide_first);
    }

    /// A player joined (the name saves a directory call later).
    pub fn on_join(&self, viewer: PlayerId, name: &str) {
        if !name.is_empty() {
            self.st().names.insert(viewer, name.to_owned());
        }
        self.request_resync(viewer, ResyncReason::Join);
    }

    /// A player left: forget its sessions (no packets), pages, lists and cooldown.
    pub fn on_quit(&self, viewer: PlayerId) {
        self.forget_viewer(viewer);
        {
            let mut st = self.st();
            st.names.remove(&viewer);
            st.pages.retain(|(_, v), _| *v != viewer);
            st.resync.remove(viewer);
            st.backoff.retain(|(_, v), _| *v != viewer);
            for r in st.rules.values_mut() {
                r.show.remove(&viewer);
                r.hide.remove(&viewer);
            }
        }
        lock(&self.deps.cooldown).forget(viewer);
    }

    /// A player respawned: the client dropped its entities.
    pub fn on_respawn(&self, viewer: PlayerId) {
        self.request_resync(viewer, ResyncReason::Respawn);
    }

    /// A player changed world: the client dropped its entities.
    pub fn on_change_world(&self, viewer: PlayerId) {
        self.request_resync(viewer, ResyncReason::ChangeWorld);
    }

    /// A player teleported (acts only with `update-visibility-on-teleport`).
    pub fn on_teleport(&self, viewer: PlayerId) {
        self.request_resync(viewer, ResyncReason::Teleport);
    }

    // ---- viewer lists (API) ---------------------------------------------------------------

    fn edit_rules(&self, hologram: &str, edit: impl FnOnce(&mut ViewerRules)) {
        {
            let mut st = self.st();
            edit(st.rules.entry(hologram.to_owned()).or_default());
        }
        let _op = lock(&self.op);
        let mut report = TickReport::default();
        self.pass_all(
            Filter {
                viewer: None,
                hologram: Some(hologram),
            },
            false,
            &mut report,
        );
        self.finish(report);
    }

    /// Sets whether everybody sees the hologram unless hidden (`defaultVisibleState`).
    pub fn set_default_visible(&self, hologram: &str, visible: bool) {
        self.edit_rules(hologram, |r| r.default_visible = visible);
    }

    /// Lets a player see the hologram even when the default is hidden.
    pub fn show_player(&self, hologram: &str, viewer: PlayerId) {
        self.edit_rules(hologram, |r| {
            r.hide.remove(&viewer);
            r.show.insert(viewer);
        });
    }

    /// Never shows the hologram to a player.
    pub fn hide_player(&self, hologram: &str, viewer: PlayerId) {
        self.edit_rules(hologram, |r| {
            r.show.remove(&viewer);
            r.hide.insert(viewer);
        });
    }

    /// Removes a player from both lists.
    pub fn reset_player(&self, hologram: &str, viewer: PlayerId) {
        self.edit_rules(hologram, |r| {
            r.show.remove(&viewer);
            r.hide.remove(&viewer);
        });
    }

    /// The viewer rules of a hologram (defaults when none were set).
    #[must_use]
    pub fn rules_of(&self, hologram: &str) -> ViewerRules {
        self.st().rules.get(hologram).cloned().unwrap_or_default()
    }

    /// Hides and shows a hologram again for everybody with fresh entity ids (`/dh update`
    /// semantics of the original; `refresh` is the flicker-free diff).
    pub fn respawn(&self, hologram: &str) {
        let _op = lock(&self.op);
        let mut report = TickReport::default();
        let viewers: Vec<PlayerId> = self
            .st()
            .rendered
            .keys()
            .filter(|(n, _)| n == hologram)
            .map(|(_, v)| *v)
            .collect();
        for v in viewers {
            self.despawn(hologram, v, true, &mut report);
        }
        self.st().backoff.retain(|(n, _), _| n != hologram);
        self.pass_all(
            Filter {
                viewer: None,
                hologram: Some(hologram),
            },
            false,
            &mut report,
        );
        self.finish(report);
    }

    /// The name and enabled flag of every registered hologram (for the API events).
    #[must_use]
    pub fn registry_state(&self) -> Vec<(String, bool)> {
        self.deps
            .registry
            .all()
            .iter()
            .map(|h| (h.name.clone(), h.enabled))
            .collect()
    }

    fn remove_all_locked(&self, report: &mut TickReport) {
        let keys: Vec<(String, PlayerId)> = self.st().rendered.keys().cloned().collect();
        for (n, v) in keys {
            self.despawn(&n, v, true, report);
        }
        // Anything the engine lost track of: sweep by the viewers that are online.
        for p in self.deps.players.get().snapshots() {
            let strays = lock(&self.deps.sessions).remove_viewer(p.id);
            for (_, s) in strays {
                let ids = s.entity_ids();
                self.deps.clicks.unregister(&ids);
                if let Err(e) = self.deps.backend.get().remove(p.id, &ids) {
                    report.backend_error("remove", &e);
                }
            }
        }
    }

    /// Removes every entity from every viewer and forgets all sessions (plugin disable). The
    /// engine keeps working afterwards: the next pass would spawn again.
    pub fn remove_all(&self) -> TickReport {
        let _op = lock(&self.op);
        let mut report = TickReport::default();
        self.remove_all_locked(&mut report);
        lock(&self.deps.tick).reset();
        {
            let mut st = self.st();
            st.scheduled.clear();
            st.backoff.clear();
            st.resync = ResyncQueue::default();
        }
        report
    }

    /// Sizes of the per-viewer and per-pair tables, to test that they stay bounded:
    /// `(rendered, pages, names, epochs, backoff, rules, missing, resync)`.
    #[cfg(test)]
    pub(crate) fn table_sizes(&self) -> [usize; 8] {
        let st = self.st();
        [
            st.rendered.len(),
            st.pages.len(),
            st.names.len(),
            st.epochs.len(),
            st.backoff.len(),
            st.rules.len(),
            st.missing.len(),
            st.resync.len(),
        ]
    }

    /// How many (hologram, viewer) pairs are currently spawned.
    #[must_use]
    pub fn session_count(&self) -> usize {
        lock(&self.deps.sessions).len()
    }

    /// Whether a viewer currently has a hologram spawned.
    #[must_use]
    pub fn is_shown(&self, hologram: &str, viewer: PlayerId) -> bool {
        lock(&self.deps.sessions).is_shown(hologram, viewer)
    }
}

impl EngineControl for Engine {
    fn show_page(&self, viewer: PlayerId, hologram: &str, page: usize) -> Result<(), EngineError> {
        let h = self
            .deps
            .registry
            .get(hologram)
            .ok_or_else(|| EngineError::NoSuchHologram(hologram.to_owned()))?;
        if page >= h.pages.len() {
            return Err(EngineError::NoSuchPage(page));
        }
        if self.deps.players.get().name_of(viewer).is_none() {
            return Err(EngineError::ViewerGone);
        }
        let _op = lock(&self.op);
        let mut report = TickReport::default();
        {
            // An explicit request: no back-off.
            let mut st = self.st();
            st.pages.insert((hologram.to_owned(), viewer), page);
            st.backoff.remove(&(hologram.to_owned(), viewer));
        }
        let has_session = self
            .st()
            .rendered
            .contains_key(&(hologram.to_owned(), viewer));
        if has_session {
            let perm_fn = self.perm_fn();
            let perms = CachedPerms::new(&*perm_fn);
            self.rerender(&h, viewer, Some(page), &perms, &mut report);
        } else {
            self.pass_all(
                Filter {
                    viewer: Some(viewer),
                    hologram: Some(hologram),
                },
                false,
                &mut report,
            );
        }
        self.finish(report);
        Ok(())
    }

    fn page_of(&self, viewer: PlayerId, hologram: &str) -> usize {
        self.st()
            .pages
            .get(&(hologram.to_owned(), viewer))
            .copied()
            .unwrap_or(0)
    }

    fn refresh(&self, hologram: &str) {
        let _op = lock(&self.op);
        let mut report = TickReport::default();
        // An edit may change the interval: schedule it again from now.
        lock(&self.deps.tick).cancel(hologram);
        {
            let mut st = self.st();
            st.scheduled.remove(hologram);
            st.backoff.retain(|(n, _), _| n != hologram);
        }
        self.pass_all(
            Filter {
                viewer: None,
                hologram: Some(hologram),
            },
            true,
            &mut report,
        );
        self.finish(report);
    }

    fn hide_everywhere(&self, hologram: &str) {
        let _op = lock(&self.op);
        let mut report = TickReport::default();
        let viewers: Vec<PlayerId> = self
            .st()
            .rendered
            .keys()
            .filter(|(n, _)| n == hologram)
            .map(|(_, v)| *v)
            .collect();
        for v in viewers {
            self.despawn(hologram, v, true, &mut report);
        }
        // Sessions the engine lost track of (cannot happen, but cheap to be sure).
        for (v, s) in lock(&self.deps.sessions).remove_hologram(hologram) {
            let ids = s.entity_ids();
            self.deps.clicks.unregister(&ids);
            if let Err(e) = self.deps.backend.get().remove(v, &ids) {
                report.backend_error("remove", &e);
            }
        }
        lock(&self.deps.tick).cancel(hologram);
        self.st().scheduled.remove(hologram);
        self.finish(report);
    }

    fn reload(&self) -> Result<(), EngineError> {
        let _op = lock(&self.op);
        let mut report = TickReport::default();
        // 1. Every entity goes away before the registry changes.
        self.remove_all_locked(&mut report);
        // 2. The registry is re-read.
        let hook = self.st().reload_hook.clone();
        let result = hook.map_or(Ok(()), |h| h());
        // 3. Clock and schedule start over, and everybody is synced again at once.
        lock(&self.deps.tick).reset();
        {
            let mut st = self.st();
            st.scheduled.clear();
            st.rules.clear();
            st.pages.clear();
            st.backoff.clear();
        }
        self.pass_all(Filter::default(), false, &mut report);
        self.finish(report);
        result.map_err(|e| {
            self.st().errors.push(format!("reload: {e}"));
            EngineError::NotImplemented("reload failed (see the log)")
        })
    }
}
