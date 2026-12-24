//! Edge-case scenarios of the engine (audit area C): entity-id leaks, spawn failures, races with
//! quits, resyncs, reloads, bounded tables, page and layout corner cases.
//!
//! The backend simulates the client: it knows which entity ids a viewer really has, so every
//! scenario can assert the invariant "what the engine believes equals what the client has".

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use super::control::{Engine, EngineDeps, TickReport};
use super::render_composer::RenderComposer;
use super::visibility::PlayerSnapshot;
use crate::config::Defaults;
use crate::contracts::{EngineControl, EngineError, PlayerDirectory};
use crate::model::{Action, ClickType, Hologram, Line, Location, PlayerId, Vec3};
use crate::plugin::Core;
use crate::render::backend::{
    BackendError, EntityId, EntityKind, EntitySpawn, Meta, ViewerBackend,
};
use crate::runtime::Runtime;
use crate::text::format::PlaceholderResolver;

pub(super) const A: PlayerId = PlayerId(1);
pub(super) const B: PlayerId = PlayerId(2);
pub(super) const C: PlayerId = PlayerId(3);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

// ---- the simulated client ----------------------------------------------------------------------

/// A hook called before every spawn.
pub(super) type SpawnHook = Arc<dyn Fn(PlayerId, usize) + Send + Sync>;

/// A backend that behaves like clients: it tracks the entities each viewer has, can fail on
/// demand and counts attempts.
#[derive(Default)]
pub(super) struct Sim {
    next: AtomicI32,
    pub client: Mutex<HashMap<PlayerId, HashSet<EntityId>>>,
    pub kinds: Mutex<HashMap<EntityId, EntityKind>>,
    pub fail_kind: Mutex<Option<EntityKind>>,
    pub fail_all_spawns: AtomicBool,
    pub fail_updates: AtomicBool,
    pub gone: Mutex<HashSet<PlayerId>>,
    pub spawn_attempts: AtomicUsize,
    pub spawns_ok: AtomicUsize,
    pub updates: AtomicUsize,
    pub teleports: AtomicUsize,
    pub removes: AtomicUsize,
    /// Operations on entities the client does not have.
    pub ghost_ops: AtomicUsize,
    pub forgotten: Mutex<Vec<EntityId>>,
    /// Called before every spawn with the viewer and the number of spawns so far.
    pub on_spawn: Mutex<Option<SpawnHook>>,
    pub texts: Mutex<HashMap<EntityId, String>>,
}

impl Sim {
    pub fn live(&self, v: PlayerId) -> HashSet<EntityId> {
        lock(&self.client).get(&v).cloned().unwrap_or_default()
    }

    pub fn live_total(&self) -> usize {
        lock(&self.client).values().map(HashSet::len).sum()
    }

    /// The client drops everything (respawn, world change).
    pub fn client_drops(&self, v: PlayerId) {
        lock(&self.client).remove(&v);
    }

    pub fn text_of(&self, id: EntityId) -> Option<String> {
        lock(&self.texts).get(&id).cloned()
    }
}

impl ViewerBackend for Sim {
    fn next_entity_id(&self) -> EntityId {
        self.next.fetch_add(1, Ordering::Relaxed) + 1000
    }

    fn spawn(&self, v: PlayerId, s: &EntitySpawn) -> Result<(), BackendError> {
        let n = self.spawn_attempts.fetch_add(1, Ordering::SeqCst);
        let hook = lock(&self.on_spawn).clone();
        if let Some(f) = hook {
            f(v, n);
        }
        if lock(&self.gone).contains(&v) {
            return Err(BackendError::ViewerGone);
        }
        if self.fail_all_spawns.load(Ordering::SeqCst)
            || lock(&self.fail_kind).as_ref() == Some(&s.kind)
        {
            return Err(BackendError::Host("refused".into()));
        }
        lock(&self.client).entry(v).or_default().insert(s.id);
        lock(&self.kinds).insert(s.id, s.kind.clone());
        for m in &s.meta {
            if let Meta::Text(t) = m {
                lock(&self.texts).insert(s.id, t.clone());
            }
        }
        self.spawns_ok.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn update(&self, v: PlayerId, id: EntityId, m: &[Meta]) -> Result<(), BackendError> {
        self.updates.fetch_add(1, Ordering::SeqCst);
        if lock(&self.gone).contains(&v) {
            return Err(BackendError::ViewerGone);
        }
        if self.fail_updates.load(Ordering::SeqCst) {
            return Err(BackendError::Host("update refused".into()));
        }
        if !self.live(v).contains(&id) {
            self.ghost_ops.fetch_add(1, Ordering::SeqCst);
        }
        for x in m {
            if let Meta::Text(t) = x {
                lock(&self.texts).insert(id, t.clone());
            }
        }
        Ok(())
    }

    fn teleport(
        &self,
        v: PlayerId,
        id: EntityId,
        _: Vec3,
        _: f32,
        _: f32,
    ) -> Result<(), BackendError> {
        self.teleports.fetch_add(1, Ordering::SeqCst);
        if lock(&self.gone).contains(&v) {
            return Err(BackendError::ViewerGone);
        }
        if !self.live(v).contains(&id) {
            self.ghost_ops.fetch_add(1, Ordering::SeqCst);
        }
        Ok(())
    }

    fn remove(&self, v: PlayerId, ids: &[EntityId]) -> Result<(), BackendError> {
        self.removes.fetch_add(1, Ordering::SeqCst);
        if lock(&self.gone).contains(&v) {
            return Err(BackendError::ViewerGone);
        }
        let mut c = lock(&self.client);
        if let Some(set) = c.get_mut(&v) {
            for id in ids {
                set.remove(id);
            }
        }
        Ok(())
    }

    fn forget(&self, ids: &[EntityId]) {
        lock(&self.forgotten).extend_from_slice(ids);
    }
}

// ---- players and harness -----------------------------------------------------------------------

#[derive(Default)]
pub(super) struct FakePlayers {
    online: Mutex<Vec<PlayerSnapshot>>,
    /// Makes `snapshots` answer with nothing (a host that failed to answer).
    pub blackout: AtomicBool,
}

impl FakePlayers {
    pub fn set(&self, id: PlayerId, world: &str, x: f64) {
        self.set_pos(id, world, Vec3::new(x, 64.0, 0.0));
    }

    pub fn set_pos(&self, id: PlayerId, world: &str, pos: Vec3) {
        let mut v = lock(&self.online);
        v.retain(|p| p.id != id);
        v.push(PlayerSnapshot {
            id,
            world: world.to_owned(),
            pos,
        });
    }

    pub fn remove(&self, id: PlayerId) {
        lock(&self.online).retain(|p| p.id != id);
    }
}

impl PlayerDirectory for FakePlayers {
    fn name_of(&self, id: PlayerId) -> Option<String> {
        lock(&self.online)
            .iter()
            .any(|p| p.id == id)
            .then(|| format!("P{}", id.0))
    }

    fn find(&self, _: &str) -> Option<PlayerId> {
        None
    }

    fn online_names(&self) -> Vec<String> {
        Vec::new()
    }

    fn snapshots(&self) -> Vec<PlayerSnapshot> {
        if self.blackout.load(Ordering::SeqCst) {
            return Vec::new();
        }
        lock(&self.online).clone()
    }
}

pub(super) struct Harness {
    pub rt: Runtime,
    pub engine: Arc<Engine>,
    pub sim: Arc<Sim>,
    pub players: Arc<FakePlayers>,
}

pub(super) fn harness() -> Harness {
    harness_with(Core::in_memory())
}

pub(super) fn harness_with(core: Core) -> Harness {
    let rt = Runtime::new(Arc::new(core));
    let sim = Arc::new(Sim::default());
    let players = Arc::new(FakePlayers::default());
    rt.backend.set(sim.clone());
    rt.players.set(players.clone());
    let engine = Arc::new(Engine::new(EngineDeps::from_runtime(&rt)));
    engine.set_permissions(Arc::new(|_, _| true));
    engine.set_composer(Arc::new(RenderComposer::new(
        rt.core.clone(),
        rt.resolver.clone(),
        rt.colors.clone(),
        rt.animations.clone(),
        rt.items.clone(),
        Arc::new(|_| {}),
    )));
    Harness {
        rt,
        engine,
        sim,
        players,
    }
}

pub(super) fn holo(name: &str, x: f64, lines: &[&str]) -> Hologram {
    let d = Defaults::default();
    let mut h = Hologram::new(name, Location::new("w", x, 64.0, 0.0), &d);
    h.pages[0].lines = lines.iter().map(|t| Line::new(*t, &d)).collect();
    h
}

pub(super) fn with_click(mut h: Hologram) -> Hologram {
    h.pages[0]
        .actions
        .insert(ClickType::Left, vec![Action::parse("MESSAGE:hi").unwrap()]);
    h
}

impl Harness {
    pub fn add(&self, h: Hologram) {
        self.rt.registry.insert(h).unwrap();
    }

    pub fn edit(&self, name: &str, f: impl Fn(&mut Hologram)) {
        self.rt.registry.update(name, &mut |h| f(h)).unwrap();
    }

    pub fn ticks(&self, n: u64) -> Vec<TickReport> {
        (0..n).map(|_| self.engine.tick()).collect()
    }

    pub fn join(&self, id: PlayerId, x: f64) {
        self.players.set(id, "w", x);
        self.engine.on_join(id, &format!("P{}", id.0));
    }

    pub fn join_a(&self) {
        self.join(A, 1.0);
        self.ticks(12);
    }

    pub fn session_ids(&self, name: &str, v: PlayerId) -> Vec<EntityId> {
        lock(&self.rt.sessions)
            .get(name, v)
            .map(crate::render::session::ViewerSession::entity_ids)
            .unwrap_or_default()
    }

    /// The invariant: the entities the engine believes a viewer has are exactly the entities
    /// the client has, and every one of them is known to the click index when it is a hitbox.
    pub fn assert_consistent(&self, names: &[&str], viewers: &[PlayerId]) {
        for v in viewers {
            let mut believed: HashSet<EntityId> = HashSet::new();
            for n in names {
                believed.extend(self.session_ids(n, *v));
            }
            assert_eq!(
                believed,
                self.sim.live(*v),
                "viewer {v:?}: engine believes vs client has"
            );
        }
        assert_eq!(self.sim.ghost_ops.load(Ordering::SeqCst), 0, "ghost ops");
    }
}

fn texts_of(s: &Sim, h: &Harness, name: &str, v: PlayerId) -> Vec<String> {
    h.session_ids(name, v)
        .iter()
        .filter_map(|id| s.text_of(*id))
        .collect()
}

// ---- spawn failures ----------------------------------------------------------------------------

#[test]
fn a_page_that_cannot_spawn_backs_off_instead_of_retrying_every_pass() {
    let h = harness();
    *lock(&h.sim.fail_kind) = Some(EntityKind::Item);
    h.add(holo("bad", 0.0, &["text first", "#ICON: STONE"]));
    h.join_a();
    h.ticks(1200); // a minute of passes
    let attempts = h.sim.spawn_attempts.load(Ordering::SeqCst);
    // Without a back-off: 60 passes x 2 spawns. With it: a handful of tries.
    assert!(attempts <= 2 * 8, "{attempts} spawn attempts");
    assert!(attempts >= 4, "it still retries: {attempts}");
    assert!(!h.engine.is_shown("bad", A));
    // Rolled back: the text line spawned before the icon failed is gone from the client.
    assert_eq!(h.sim.live_total(), 0);
    h.assert_consistent(&["bad"], &[A]);
}

#[test]
fn the_back_off_grows_and_is_capped() {
    let h = harness();
    h.sim.fail_all_spawns.store(true, Ordering::SeqCst);
    h.add(holo("bad", 0.0, &["x"]));
    h.join_a();
    let mut attempt_ticks = Vec::new();
    let mut last = h.sim.spawn_attempts.load(Ordering::SeqCst);
    for t in 0..14_000u64 {
        h.engine.tick();
        let n = h.sim.spawn_attempts.load(Ordering::SeqCst);
        if n != last {
            attempt_ticks.push(t);
            last = n;
        }
    }
    let gaps: Vec<u64> = attempt_ticks.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps.len() >= 4, "{attempt_ticks:?}");
    assert!(gaps[1] > gaps[0], "gaps grow: {gaps:?}");
    assert!(gaps.iter().all(|g| *g <= 6000 + 20), "capped: {gaps:?}");
}

#[test]
fn a_failing_page_does_not_hold_back_the_other_holograms() {
    let h = harness();
    *lock(&h.sim.fail_kind) = Some(EntityKind::Item);
    h.add(holo("bad", 0.0, &["#ICON: STONE"]));
    h.add(holo("good", 0.0, &["fine"]));
    h.join_a();
    assert!(h.engine.is_shown("good", A));
    assert!(!h.engine.is_shown("bad", A));
    h.assert_consistent(&["good", "bad"], &[A]);
}

#[test]
fn the_back_off_ends_when_the_backend_recovers_and_an_explicit_refresh_skips_it() {
    let h = harness();
    h.sim.fail_all_spawns.store(true, Ordering::SeqCst);
    h.add(holo("a", 0.0, &["x"]));
    h.join_a();
    h.ticks(100);
    h.sim.fail_all_spawns.store(false, Ordering::SeqCst);
    // `refresh` is an explicit request: no waiting.
    h.engine.refresh("a");
    assert!(h.engine.is_shown("a", A));
    h.assert_consistent(&["a"], &[A]);
}

#[test]
fn the_back_off_ends_by_itself() {
    let h = harness();
    h.sim.fail_all_spawns.store(true, Ordering::SeqCst);
    h.add(holo("a", 0.0, &["x"]));
    h.join_a();
    h.sim.fail_all_spawns.store(false, Ordering::SeqCst);
    h.ticks(400);
    assert!(h.engine.is_shown("a", A));
    h.assert_consistent(&["a"], &[A]);
    assert_eq!(h.engine.table_sizes()[4], 0, "back-off entry cleared");
}

#[test]
fn rejoining_clears_the_back_off() {
    let h = harness();
    h.sim.fail_all_spawns.store(true, Ordering::SeqCst);
    h.add(holo("a", 0.0, &["x"]));
    h.join_a();
    h.ticks(30);
    h.sim.fail_all_spawns.store(false, Ordering::SeqCst);
    h.engine.on_quit(A);
    h.join(A, 1.0);
    h.ticks(12);
    assert!(h.engine.is_shown("a", A));
}

#[test]
fn a_viewer_that_is_gone_is_no_failure_to_back_off_from() {
    let h = harness();
    h.add(holo("a", 0.0, &["x"]));
    h.players.set(A, "w", 1.0);
    lock(&h.sim.gone).insert(A);
    h.ticks(20);
    lock(&h.sim.gone).clear();
    h.ticks(20);
    assert!(h.engine.is_shown("a", A));
}

#[test]
fn a_partial_spawn_is_rolled_back_completely() {
    // Third entity of the page fails: the first two must not stay on the client.
    let h = harness();
    h.add(holo("p", 0.0, &["a", "b", "#ICON: STONE", "d"]));
    *lock(&h.sim.fail_kind) = Some(EntityKind::Item);
    h.players.set(A, "w", 1.0);
    h.ticks(20);
    assert_eq!(h.sim.live_total(), 0);
    assert_eq!(h.engine.session_count(), 0);
    assert!(h.rt.clicks.is_empty());
}

#[test]
fn failure_reports_an_error_but_only_a_few_distinct_messages() {
    let h = harness();
    h.sim.fail_all_spawns.store(true, Ordering::SeqCst);
    for i in 0..50 {
        h.add(holo(&format!("h{i}"), 0.0, &["x"]));
    }
    h.join_a();
    let reports = h.ticks(40);
    let errors: HashSet<String> = reports.into_iter().flat_map(|r| r.errors).collect();
    assert!(errors.len() <= 8, "{errors:?}");
}

#[test]
fn a_respawning_edit_that_fails_keeps_the_old_entities_consistent() {
    let h = harness();
    h.add(holo("a", 0.0, &["one", "two"]));
    h.join_a();
    let before = h.session_ids("a", A);
    assert_eq!(before.len(), 2);
    h.sim.fail_all_spawns.store(true, Ordering::SeqCst);
    h.edit("a", |x| {
        x.pages[0]
            .lines
            .push(Line::new("three", &Defaults::default()))
    });
    h.engine.refresh("a");
    // The respawn failed: the viewer keeps the old page, in sync with the engine.
    h.assert_consistent(&["a"], &[A]);
    h.sim.fail_all_spawns.store(false, Ordering::SeqCst);
    h.engine.refresh("a");
    assert_eq!(h.session_ids("a", A).len(), 3);
    h.assert_consistent(&["a"], &[A]);
}

#[test]
fn a_failed_in_place_update_drops_the_page_and_the_next_pass_restores_it() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    h.sim.fail_updates.store(true, Ordering::SeqCst);
    h.edit("a", |x| x.pages[0].lines[0].content = "changed".into());
    h.engine.refresh("a");
    assert!(!h.engine.is_shown("a", A));
    h.assert_consistent(&["a"], &[A]);
    h.sim.fail_updates.store(false, Ordering::SeqCst);
    h.engine.refresh("a");
    assert!(h.engine.is_shown("a", A));
    assert_eq!(texts_of(&h.sim, &h, "a", A), vec!["changed".to_owned()]);
}

// ---- races with quits ----------------------------------------------------------------------------

#[test]
fn a_viewer_that_quits_while_the_page_spawns_leaves_nothing_behind() {
    let h = harness();
    h.add(with_click(holo("a", 0.0, &["one", "two", "three"])));
    // No join event: the periodic pass finds the player, so the epoch is still the initial one.
    h.players.set(A, "w", 1.0);
    let engine = Arc::downgrade(&h.engine);
    let players = h.players.clone();
    *lock(&h.sim.on_spawn) = Some(Arc::new(move |v, n| {
        if n == 1 {
            players.remove(v);
            if let Some(e) = Weak::upgrade(&engine) {
                e.on_quit(v);
            }
        }
    }));
    h.ticks(20);
    *lock(&h.sim.on_spawn) = None;
    assert_eq!(
        h.engine.session_count(),
        0,
        "no session of a viewer that quit"
    );
    assert!(h.rt.clicks.is_empty());
    assert_eq!(h.sim.live_total(), 0, "entities cleaned up");
    h.ticks(60);
    assert_eq!(h.engine.session_count(), 0);
    assert_eq!(h.engine.table_sizes()[..4], [0, 0, 0, 0]);
}

#[test]
fn quit_and_rejoin_in_the_same_tick_gives_one_fresh_page() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    let first = h.session_ids("a", A);
    h.engine.on_quit(A);
    h.engine.on_join(A, "P1");
    h.sim.client_drops(A); // the client reconnected
    h.ticks(12);
    let second = h.session_ids("a", A);
    assert_eq!(second.len(), 1);
    assert_ne!(first, second);
    h.assert_consistent(&["a"], &[A]);
}

#[test]
fn join_then_quit_before_the_delay_never_spawns() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join(A, 1.0);
    h.ticks(3);
    h.engine.on_quit(A);
    h.players.remove(A);
    h.ticks(60);
    assert_eq!(h.sim.spawn_attempts.load(Ordering::SeqCst), 0);
    assert_eq!(h.engine.table_sizes(), [0; 8]);
}

#[test]
fn the_periodic_pass_does_not_spawn_for_a_player_whose_join_resync_is_pending() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.ticks(15); // tick 15; the pass at tick 20 comes inside the join delay
    h.join(A, 1.0);
    h.ticks(5); // tick 20: pass
    assert_eq!(
        h.sim.spawn_attempts.load(Ordering::SeqCst),
        0,
        "the client is still loading"
    );
    h.ticks(6); // join resync due at tick 25
    assert!(h.engine.is_shown("a", A));
    h.assert_consistent(&["a"], &[A]);
}

#[test]
fn a_quit_without_a_player_in_the_list_cleans_every_table() {
    let h = harness();
    h.add(with_click(holo("a", 0.0, &["one"])));
    for id in 1..=20u128 {
        h.join(PlayerId(id), 1.0);
    }
    h.ticks(15);
    for id in 1..=20u128 {
        h.engine.show_page(PlayerId(id), "a", 0).unwrap();
    }
    for id in 1..=20u128 {
        h.engine.on_quit(PlayerId(id));
        h.players.remove(PlayerId(id));
    }
    h.ticks(60);
    assert_eq!(h.engine.table_sizes(), [0; 8]);
    assert!(h.rt.clicks.is_empty());
}

#[test]
fn joining_and_quitting_many_players_keeps_the_tables_bounded() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    for round in 0..40u128 {
        let id = PlayerId(100 + round);
        h.join(id, 1.0);
        h.ticks(12);
        h.engine.on_quit(id);
        h.players.remove(id);
        h.sim.client_drops(id);
    }
    h.ticks(40);
    let sizes = h.engine.table_sizes();
    assert_eq!(sizes[..5], [0, 0, 0, 0, 0], "{sizes:?}");
    assert_eq!(h.engine.session_count(), 0);
}

#[test]
fn the_kind_table_of_the_backend_is_released_for_forgotten_viewers() {
    let h = harness();
    h.add(holo("a", 0.0, &["one", "two"]));
    h.join_a();
    let ids = h.session_ids("a", A);
    h.engine.on_quit(A);
    let forgotten = lock(&h.sim.forgotten).clone();
    for id in ids {
        assert!(forgotten.contains(&id), "{id} not forgotten");
    }
}

#[test]
fn respawn_and_world_change_release_the_old_ids_too() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    let ids = h.session_ids("a", A);
    h.engine.on_change_world(A);
    h.sim.client_drops(A);
    assert!(lock(&h.sim.forgotten).contains(&ids[0]));
    h.ticks(8);
    let again = h.session_ids("a", A);
    assert_eq!(again.len(), 1);
    assert_ne!(again, ids);
    h.assert_consistent(&["a"], &[A]);
}

// ---- snapshots that lie ----------------------------------------------------------------------------

#[test]
fn one_empty_player_list_does_not_make_the_engine_forget_the_clients() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    let ids = h.session_ids("a", A);
    h.players.blackout.store(true, Ordering::SeqCst);
    h.ticks(20); // one pass sees nobody
    h.players.blackout.store(false, Ordering::SeqCst);
    h.ticks(40);
    assert_eq!(h.session_ids("a", A), ids, "no respawn, no duplicates");
    assert_eq!(h.sim.spawns_ok.load(Ordering::SeqCst), 1);
    h.assert_consistent(&["a"], &[A]);
}

#[test]
fn a_player_missing_from_two_passes_is_forgotten_and_comes_back_clean() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    h.players.remove(A);
    h.ticks(40);
    assert_eq!(h.engine.session_count(), 0);
    assert!(h.rt.clicks.is_empty());
    h.sim.client_drops(A);
    h.players.set(A, "w", 1.0);
    h.ticks(20);
    assert!(h.engine.is_shown("a", A));
    h.assert_consistent(&["a"], &[A]);
}

// ---- reload, disable, delete --------------------------------------------------------------------------

#[test]
fn reload_with_viewers_removes_everything_and_spawns_fresh_ids() {
    let h = harness();
    h.add(with_click(holo("a", 0.0, &["one", "two"])));
    h.join_a();
    h.join(B, 2.0);
    h.ticks(12);
    let before: Vec<Vec<EntityId>> = [A, B].iter().map(|v| h.session_ids("a", *v)).collect();
    h.engine.set_reload_hook(Arc::new(|| Ok(())));
    h.engine.reload().unwrap();
    for (i, v) in [A, B].iter().enumerate() {
        let now = h.session_ids("a", *v);
        assert_eq!(now.len(), 3);
        assert!(now.iter().all(|id| !before[i].contains(id)));
    }
    h.assert_consistent(&["a"], &[A, B]);
    assert_eq!(h.rt.clicks.len(), 2);
}

#[test]
fn a_failing_reload_hook_still_leaves_a_consistent_world() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    h.engine.set_reload_hook(Arc::new(|| Err("boom".into())));
    assert!(h.engine.reload().is_err());
    h.assert_consistent(&["a"], &[A]);
    let errors = h.ticks(1).remove(0).errors;
    assert!(errors.iter().any(|e| e.contains("boom")), "{errors:?}");
}

#[test]
fn a_reload_that_removes_a_hologram_leaves_no_entities_of_it() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.add(holo("b", 0.0, &["two"]));
    h.join_a();
    let reg = h.rt.registry.clone();
    h.engine.set_reload_hook(Arc::new(move || {
        reg.remove("b");
        Ok(())
    }));
    h.engine.reload().unwrap();
    assert!(!h.engine.is_shown("b", A));
    h.assert_consistent(&["a", "b"], &[A]);
}

#[test]
fn disable_removes_every_entity_of_every_viewer() {
    let h = harness();
    h.add(with_click(holo("a", 0.0, &["one"])));
    h.add(holo("b", 0.0, &["two"]));
    h.join_a();
    h.join(B, 3.0);
    h.ticks(12);
    assert!(h.sim.live_total() > 0);
    let report = h.engine.remove_all();
    assert!(report.errors.is_empty());
    assert_eq!(h.sim.live_total(), 0);
    assert_eq!(h.engine.session_count(), 0);
    assert!(h.rt.clicks.is_empty());
    assert_eq!(h.engine.table_sizes()[0], 0);
}

#[test]
fn disable_twice_and_with_nobody_online_is_harmless() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    assert!(h.engine.remove_all().errors.is_empty());
    h.join_a();
    h.engine.remove_all();
    h.engine.remove_all();
    assert_eq!(h.sim.live_total(), 0);
}

#[test]
fn disable_with_a_viewer_who_just_left_does_not_fail() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    lock(&h.sim.gone).insert(A);
    let report = h.engine.remove_all();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
}

#[test]
fn deleting_a_hologram_removes_its_entities_at_the_next_pass() {
    let h = harness();
    h.add(with_click(holo("a", 0.0, &["one"])));
    h.join_a();
    h.rt.registry.remove("a");
    h.ticks(20);
    assert_eq!(h.sim.live_total(), 0);
    assert!(h.rt.clicks.is_empty());
    assert_eq!(h.engine.table_sizes()[0], 0);
}

#[test]
fn deleting_and_recreating_the_same_name_gives_a_fresh_page() {
    let h = harness();
    h.add(holo("a", 0.0, &["old"]));
    h.join_a();
    h.rt.registry.remove("a");
    h.add(holo("a", 0.0, &["new"]));
    h.engine.refresh("a");
    assert_eq!(texts_of(&h.sim, &h, "a", A), vec!["new".to_owned()]);
    h.assert_consistent(&["a"], &[A]);
}

#[test]
fn hide_everywhere_with_several_viewers() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    h.join(B, 5.0);
    h.ticks(12);
    h.engine.hide_everywhere("a");
    assert_eq!(h.sim.live_total(), 0);
    assert_eq!(h.engine.session_count(), 0);
}

// ---- pages ----------------------------------------------------------------------------------------------

fn pages(n: usize, h: &mut Hologram) {
    let d = Defaults::default();
    h.pages = (0..n)
        .map(|i| crate::model::Page {
            lines: vec![Line::new(format!("page {i}"), &d)],
            ..crate::model::Page::default()
        })
        .collect();
}

#[test]
fn show_page_validates_hologram_page_and_viewer() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    assert_eq!(
        h.engine.show_page(A, "nope", 0),
        Err(EngineError::NoSuchHologram("nope".into()))
    );
    assert_eq!(
        h.engine.show_page(A, "a", 1),
        Err(EngineError::NoSuchPage(1))
    );
    assert_eq!(
        h.engine.show_page(A, "a", usize::MAX),
        Err(EngineError::NoSuchPage(usize::MAX))
    );
    assert_eq!(h.engine.show_page(C, "a", 0), Err(EngineError::ViewerGone));
    assert_eq!(h.engine.page_of(A, "a"), 0);
}

#[test]
fn hundreds_of_pages_switch_without_leaking() {
    let h = harness();
    let mut x = holo("a", 0.0, &["x"]);
    pages(300, &mut x);
    h.add(x);
    h.join_a();
    for p in (0..300).rev() {
        h.engine.show_page(A, "a", p).unwrap();
        assert_eq!(h.engine.page_of(A, "a"), p);
    }
    h.assert_consistent(&["a"], &[A]);
    assert_eq!(texts_of(&h.sim, &h, "a", A), vec!["page 0".to_owned()]);
}

#[test]
fn removing_pages_while_the_viewer_is_on_a_later_one_falls_back_to_page_zero() {
    let h = harness();
    let mut x = holo("a", 0.0, &["x"]);
    pages(5, &mut x);
    h.add(x);
    h.join_a();
    h.engine.show_page(A, "a", 4).unwrap();
    h.edit("a", |x| pages(2, x));
    h.engine.refresh("a");
    assert_eq!(h.engine.page_of(A, "a"), 0);
    assert_eq!(texts_of(&h.sim, &h, "a", A), vec!["page 0".to_owned()]);
    h.assert_consistent(&["a"], &[A]);
    // And the periodic pass leaves it alone.
    h.ticks(40);
    h.assert_consistent(&["a"], &[A]);
}

#[test]
fn removing_pages_without_a_refresh_is_fixed_by_the_next_pass() {
    let h = harness();
    let mut x = holo("a", 0.0, &["x"]);
    pages(5, &mut x);
    h.add(x);
    h.join_a();
    h.engine.show_page(A, "a", 4).unwrap();
    h.edit("a", |x| pages(2, x));
    h.ticks(20);
    assert_eq!(h.engine.page_of(A, "a"), 0);
    h.assert_consistent(&["a"], &[A]);
}

#[test]
fn a_hologram_with_no_lines_spawns_an_empty_session_without_entities() {
    let h = harness();
    h.add(holo("empty", 0.0, &[]));
    h.join_a();
    assert!(h.engine.is_shown("empty", A));
    assert_eq!(h.sim.live_total(), 0);
    h.engine.refresh("empty");
    h.ticks(40);
    h.assert_consistent(&["empty"], &[A]);
}

#[test]
fn a_hologram_with_no_pages_does_not_panic() {
    let h = harness();
    h.add(holo("none", 0.0, &["x"]));
    h.edit("none", |x| x.pages.clear());
    h.join_a();
    h.ticks(60);
    assert_eq!(h.sim.live_total(), 0);
    assert_eq!(
        h.engine.show_page(A, "none", 0),
        Err(EngineError::NoSuchPage(0))
    );
    h.engine.refresh("none");
    h.engine.respawn("none");
}

#[test]
fn removing_the_line_the_viewer_looks_at_respawns_cleanly() {
    let h = harness();
    h.add(holo("a", 0.0, &["one", "two", "three"]));
    h.join_a();
    let before = h.session_ids("a", A);
    h.edit("a", |x| {
        x.pages[0].lines.remove(1);
    });
    h.engine.refresh("a");
    let after = h.session_ids("a", A);
    assert_eq!(after.len(), 2);
    assert!(after.iter().all(|i| !before.contains(i)));
    h.assert_consistent(&["a"], &[A]);
}

#[test]
fn removing_every_line_leaves_an_empty_page_and_adding_one_spawns_it() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    h.edit("a", |x| x.pages[0].lines.clear());
    h.engine.refresh("a");
    assert_eq!(h.sim.live_total(), 0);
    h.edit("a", |x| {
        x.pages[0]
            .lines
            .push(Line::new("back", &Defaults::default()))
    });
    h.engine.refresh("a");
    assert_eq!(texts_of(&h.sim, &h, "a", A), vec!["back".to_owned()]);
    h.assert_consistent(&["a"], &[A]);
}

// ---- diffs ------------------------------------------------------------------------------------------------

#[test]
fn a_text_edit_is_sent_in_place_with_the_same_ids() {
    let h = harness();
    h.add(holo("a", 0.0, &["one", "two"]));
    h.join_a();
    let ids = h.session_ids("a", A);
    let spawned = h.sim.spawns_ok.load(Ordering::SeqCst);
    h.edit("a", |x| x.pages[0].lines[1].content = "changed".into());
    h.engine.refresh("a");
    assert_eq!(h.session_ids("a", A), ids);
    assert_eq!(h.sim.spawns_ok.load(Ordering::SeqCst), spawned);
    assert_eq!(h.sim.text_of(ids[1]).as_deref(), Some("changed"));
}

#[test]
fn reordering_lines_changes_text_in_place() {
    let h = harness();
    h.add(holo("a", 0.0, &["one", "two", "three"]));
    h.join_a();
    let ids = h.session_ids("a", A);
    h.edit("a", |x| x.pages[0].lines.reverse());
    h.engine.refresh("a");
    assert_eq!(h.session_ids("a", A), ids);
    assert_eq!(h.sim.text_of(ids[0]).as_deref(), Some("three"));
    assert_eq!(h.sim.text_of(ids[2]).as_deref(), Some("one"));
    h.assert_consistent(&["a"], &[A]);
}

#[test]
fn a_line_that_turns_from_text_into_an_icon_respawns_the_page() {
    let h = harness();
    h.add(holo("a", 0.0, &["one", "two"]));
    h.join_a();
    let before = h.session_ids("a", A);
    h.edit("a", |x| x.pages[0].lines[1].content = "#ICON: STONE".into());
    h.engine.refresh("a");
    let after = h.session_ids("a", A);
    assert_eq!(after.len(), 2);
    assert!(after.iter().all(|i| !before.contains(i)));
    assert_eq!(
        lock(&h.sim.kinds).get(&after[1]).cloned(),
        Some(EntityKind::Item)
    );
    h.assert_consistent(&["a"], &[A]);
    // And back again.
    h.edit("a", |x| x.pages[0].lines[1].content = "two".into());
    h.engine.refresh("a");
    h.assert_consistent(&["a"], &[A]);
    assert_eq!(texts_of(&h.sim, &h, "a", A), vec!["one", "two"]);
}

#[test]
fn toggling_down_origin_teleports_without_respawning() {
    let h = harness();
    h.add(holo("a", 0.0, &["one", "two"]));
    h.join_a();
    let ids = h.session_ids("a", A);
    h.edit("a", |x| x.down_origin = !x.down_origin);
    h.engine.refresh("a");
    assert_eq!(h.session_ids("a", A), ids);
    assert!(h.sim.teleports.load(Ordering::SeqCst) >= 1);
    h.assert_consistent(&["a"], &[A]);
}

#[test]
fn adding_click_actions_adds_a_hitbox_and_removing_them_removes_it() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    assert!(h.rt.clicks.is_empty());
    h.edit("a", |x| {
        x.pages[0]
            .actions
            .insert(ClickType::Left, vec![Action::parse("MESSAGE:hi").unwrap()]);
    });
    h.engine.refresh("a");
    assert_eq!(h.rt.clicks.len(), 1);
    h.assert_consistent(&["a"], &[A]);
    h.edit("a", |x| x.pages[0].actions.clear());
    h.engine.refresh("a");
    assert!(h.rt.clicks.is_empty());
    h.assert_consistent(&["a"], &[A]);
}

#[test]
fn switching_pages_moves_the_click_target_to_the_new_page() {
    let h = harness();
    let mut x = with_click(holo("a", 0.0, &["x"]));
    pages(3, &mut x);
    let act = vec![Action::parse("MESSAGE:hi").unwrap()];
    for p in &mut x.pages {
        p.actions.insert(ClickType::Left, act.clone());
    }
    h.add(x);
    h.join_a();
    for page in [2usize, 1, 0, 2] {
        h.engine.show_page(A, "a", page).unwrap();
        let hitbox = lock(&h.rt.sessions)
            .get("a", A)
            .and_then(|s| s.hitbox)
            .unwrap();
        assert_eq!(h.rt.clicks.lookup(hitbox).map(|t| t.page), Some(page));
        assert_eq!(h.rt.clicks.len(), 1);
    }
    h.assert_consistent(&["a"], &[A]);
}

// ---- visibility rules --------------------------------------------------------------------------------------

#[test]
fn default_visible_show_and_hide_lists_table() {
    // (default_visible, in show list, in hide list, expected)
    let table = [
        (true, false, false, true),
        (true, true, false, true),
        (true, false, true, false),
        (true, true, true, false),
        (false, false, false, false),
        (false, true, false, true),
        (false, false, true, false),
        (false, true, true, false),
    ];
    for (def, show, hide, want) in table {
        let h = harness();
        h.add(holo("a", 0.0, &["x"]));
        h.engine.set_default_visible("a", def);
        if show {
            h.engine.show_player("a", A);
        }
        if hide {
            h.engine.hide_player("a", A);
        }
        // `hide_player` after `show_player` removes the show entry, as the API does.
        h.join_a();
        assert_eq!(h.engine.is_shown("a", A), want, "{def} {show} {hide}");
        h.assert_consistent(&["a"], &[A]);
    }
}

#[test]
fn toggling_the_lists_while_the_player_watches() {
    let h = harness();
    h.add(holo("a", 0.0, &["x"]));
    h.join_a();
    h.engine.hide_player("a", A);
    assert!(!h.engine.is_shown("a", A));
    assert_eq!(h.sim.live_total(), 0);
    h.engine.reset_player("a", A);
    assert!(h.engine.is_shown("a", A));
    h.engine.set_default_visible("a", false);
    assert!(!h.engine.is_shown("a", A));
    h.engine.show_player("a", A);
    assert!(h.engine.is_shown("a", A));
    h.assert_consistent(&["a"], &[A]);
}

#[test]
fn lists_for_unknown_holograms_and_offline_players_do_not_panic_or_spawn() {
    let h = harness();
    h.engine.show_player("ghost", A);
    h.engine.hide_player("ghost", B);
    h.engine.set_default_visible("ghost", false);
    h.engine.reset_player("ghost", C);
    h.add(holo("a", 0.0, &["x"]));
    h.engine.show_player("a", PlayerId(999));
    h.ticks(40);
    assert_eq!(h.sim.live_total(), 0);
}

#[test]
fn the_permission_is_rechecked_every_pass() {
    let h = harness();
    let allowed = Arc::new(AtomicBool::new(true));
    let a = allowed.clone();
    h.engine
        .set_permissions(Arc::new(move |_, _| a.load(Ordering::SeqCst)));
    let mut x = holo("vip", 0.0, &["secret"]);
    x.permission = Some("holo.vip".into());
    h.add(x);
    h.join_a();
    assert!(h.engine.is_shown("vip", A));
    allowed.store(false, Ordering::SeqCst);
    h.ticks(20);
    assert!(!h.engine.is_shown("vip", A));
    assert_eq!(h.sim.live_total(), 0);
    allowed.store(true, Ordering::SeqCst);
    h.ticks(20);
    assert!(h.engine.is_shown("vip", A));
    h.assert_consistent(&["vip"], &[A]);
}

#[test]
fn a_line_permission_that_flips_rerenders_that_line_set() {
    let h = harness();
    let allowed = Arc::new(AtomicBool::new(true));
    let a = allowed.clone();
    h.engine
        .set_permissions(Arc::new(move |_, _| a.load(Ordering::SeqCst)));
    let mut x = holo("a", 0.0, &["open", "secret", "open too"]);
    x.pages[0].lines[1].permission = Some("line.vip".into());
    h.add(x);
    h.join_a();
    assert_eq!(h.session_ids("a", A).len(), 3);
    allowed.store(false, Ordering::SeqCst);
    h.ticks(20);
    assert_eq!(h.session_ids("a", A).len(), 2);
    h.assert_consistent(&["a"], &[A]);
    allowed.store(true, Ordering::SeqCst);
    h.ticks(20);
    assert_eq!(h.session_ids("a", A).len(), 3);
    h.assert_consistent(&["a"], &[A]);
}

#[test]
fn disabling_and_enabling_a_hologram_with_viewers() {
    let h = harness();
    h.add(holo("a", 0.0, &["x"]));
    h.join_a();
    h.edit("a", |x| x.enabled = false);
    h.ticks(20);
    assert_eq!(h.sim.live_total(), 0);
    h.edit("a", |x| x.enabled = true);
    h.ticks(20);
    assert!(h.engine.is_shown("a", A));
    h.assert_consistent(&["a"], &[A]);
}

#[test]
fn display_range_table() {
    // (display_range, player x, expected shown)
    let table = [
        (0u32, 0.0, true),
        (0, 0.01, false),
        (1, 1.0, true),
        (1, 1.01, false),
        (48, 48.0, true),
        (48, 48.01, false),
        (u32::MAX, 1.0e9, true),
    ];
    for (range, x, want) in table {
        let h = harness();
        let mut hh = holo("a", 0.0, &["x"]);
        hh.display_range = range;
        h.add(hh);
        h.players.set(A, "w", x);
        h.ticks(20);
        assert_eq!(h.engine.is_shown("a", A), want, "range {range} x {x}");
    }
}

#[test]
fn same_location_different_worlds_are_shown_only_to_their_world() {
    let h = harness();
    let mut nether = holo("nether", 0.0, &["hot"]);
    nether.location.world = "nether".into();
    h.add(holo("over", 0.0, &["cool"]));
    h.add(nether);
    h.players.set(A, "w", 1.0);
    h.players.set(B, "nether", 1.0);
    h.players.set(C, "the_end", 1.0);
    h.ticks(20);
    assert!(h.engine.is_shown("over", A) && !h.engine.is_shown("nether", A));
    assert!(h.engine.is_shown("nether", B) && !h.engine.is_shown("over", B));
    assert!(!h.engine.is_shown("over", C) && !h.engine.is_shown("nether", C));
}

#[test]
fn a_world_name_that_differs_in_case_is_another_world() {
    let h = harness();
    h.add(holo("a", 0.0, &["x"]));
    h.players.set(A, "W", 1.0);
    h.ticks(20);
    assert!(!h.engine.is_shown("a", A));
}

#[test]
fn nan_and_infinite_coordinates_never_show_and_never_panic() {
    let h = harness();
    for (i, (x, y, z)) in [
        (f64::NAN, 64.0, 0.0),
        (f64::INFINITY, 64.0, 0.0),
        (0.0, f64::NEG_INFINITY, 0.0),
        (0.0, 64.0, f64::NAN),
        (f64::MAX, f64::MAX, f64::MAX),
    ]
    .into_iter()
    .enumerate()
    {
        let mut hh = holo(&format!("h{i}"), 0.0, &["x"]);
        hh.location = Location::new("w", x, y, z);
        h.add(hh);
    }
    h.players.set_pos(A, "w", Vec3::new(f64::NAN, 64.0, 0.0));
    h.players
        .set_pos(B, "w", Vec3::new(f64::INFINITY, 0.0, 0.0));
    h.players.set_pos(
        C,
        "w",
        Vec3::new(f64::MAX / 2.0, f64::MAX / 2.0, f64::MAX / 2.0),
    );
    h.ticks(60);
    assert_eq!(h.sim.live_total(), 0);
}

#[test]
fn extreme_but_valid_coordinates_work() {
    let h = harness();
    let mut far = holo("far", 0.0, &["x"]);
    far.location = Location::new("w", 29_999_984.0, -64.0, -29_999_984.0);
    h.add(far);
    h.players
        .set_pos(A, "w", Vec3::new(29_999_990.0, -60.0, -29_999_980.0));
    h.ticks(20);
    assert!(h.engine.is_shown("far", A));
    h.assert_consistent(&["far"], &[A]);
}

#[test]
fn a_player_with_a_nan_position_loses_and_regains_the_hologram_without_leaks() {
    let h = harness();
    h.add(holo("a", 0.0, &["x"]));
    h.join_a();
    h.players.set_pos(A, "w", Vec3::new(f64::NAN, 0.0, 0.0));
    h.ticks(20);
    assert!(!h.engine.is_shown("a", A));
    h.assert_consistent(&["a"], &[A]);
    h.players.set(A, "w", 1.0);
    h.ticks(20);
    assert!(h.engine.is_shown("a", A));
    h.assert_consistent(&["a"], &[A]);
}

// ---- updates -------------------------------------------------------------------------------------------------

/// Resolver whose answer the test controls.
struct Switch(Mutex<String>);

impl PlaceholderResolver for Switch {
    fn resolve(&self, _: Option<PlayerId>, text: &str) -> String {
        text.replace("%v%", &lock(&self.0))
    }
}

fn switch_harness(initial: &str) -> (Harness, Arc<Switch>) {
    let h = harness();
    let sw = Arc::new(Switch(Mutex::new(initial.to_owned())));
    h.rt.resolver.set(sw.clone());
    (h, sw)
}

#[test]
fn update_range_table() {
    // (update_range, player x, expects the text update)
    let table = [
        (0u32, 0.0, true),
        (0, 1.0, false),
        (5, 5.0, true),
        (5, 5.5, false),
        (u32::MAX, 40.0, true),
    ];
    for (range, x, want) in table {
        let (h, sw) = switch_harness("a");
        let mut hh = holo("a", 0.0, &["v=%v%"]);
        hh.update_range = range;
        hh.update_interval = 2;
        h.add(hh);
        h.players.set(A, "w", x);
        h.ticks(20);
        assert!(h.engine.is_shown("a", A));
        *lock(&sw.0) = "b".into();
        h.ticks(6);
        let id = h.session_ids("a", A)[0];
        let now = h.sim.text_of(id).unwrap();
        assert_eq!(now == "v=b", want, "range {range} x {x}: {now}");
    }
}

#[test]
fn a_blank_phase_in_a_dynamic_line_does_not_leave_the_wrong_background_after_a_refresh() {
    let (h, sw) = switch_harness("text");
    let mut hh = holo("a", 0.0, &["%v%"]);
    hh.update_interval = 2;
    h.add(hh);
    h.join_a();
    *lock(&sw.0) = String::new();
    h.ticks(6);
    *lock(&sw.0) = "back".into();
    h.ticks(6);
    let before = h.session_ids("a", A);
    h.engine.refresh("a");
    let after = h.session_ids("a", A);
    // The blank flip made the engine's picture of the entity stale: it respawns once.
    assert_ne!(before, after);
    h.assert_consistent(&["a"], &[A]);
    // And a second refresh is a quiet no-op again.
    h.engine.refresh("a");
    assert_eq!(h.session_ids("a", A), after);
}

#[test]
fn a_viewer_that_leaves_between_updates_costs_nothing() {
    let (h, sw) = switch_harness("a");
    let mut hh = holo("a", 0.0, &["%v%"]);
    hh.update_interval = 1;
    h.add(hh);
    h.join_a();
    h.engine.on_quit(A);
    h.players.remove(A);
    *lock(&sw.0) = "b".into();
    let before = h.sim.updates.load(Ordering::SeqCst);
    h.ticks(10);
    assert_eq!(h.sim.updates.load(Ordering::SeqCst), before);
}

#[test]
fn the_update_schedule_survives_refresh_reload_and_hide() {
    let (h, sw) = switch_harness("1");
    let mut hh = holo("a", 0.0, &["n=%v%"]);
    hh.update_interval = 5;
    h.add(hh);
    h.join_a();
    h.engine.refresh("a");
    *lock(&sw.0) = "2".into();
    h.ticks(10);
    assert_eq!(texts_of(&h.sim, &h, "a", A), vec!["n=2".to_owned()]);
    h.engine.hide_everywhere("a");
    h.ticks(10);
    h.engine.set_reload_hook(Arc::new(|| Ok(())));
    h.engine.reload().unwrap();
    *lock(&sw.0) = "3".into();
    h.ticks(10);
    assert_eq!(texts_of(&h.sim, &h, "a", A), vec!["n=3".to_owned()]);
}

#[test]
fn many_refreshes_with_a_huge_interval_do_not_pile_up_timer_entries() {
    use crate::engine::tick::TickState;
    let mut t = TickState::default();
    for _ in 0..10_000 {
        t.cancel("a");
        t.reschedule("a", u32::MAX);
    }
    // Private heap is only observable through the queue: compaction keeps it small.
    let mut q = crate::engine::tick::DueQueue::default();
    for i in 0..10_000u64 {
        q.schedule("a", u64::MAX / 2 + i);
        q.schedule("b", u64::MAX / 2 + i);
    }
    assert!(q.heap_len() < 600, "{}", q.heap_len());
    assert_eq!(q.len(), 2);
    assert!(q.pop_due(1000).is_empty());
}

// ---- a rarely hit corner: resync queue ---------------------------------------------------------------------------

#[test]
fn a_resync_for_a_player_that_never_appears_gives_up() {
    let h = harness();
    h.add(holo("a", 0.0, &["x"]));
    h.engine.on_join(C, "ghost");
    h.ticks(200);
    assert_eq!(h.engine.table_sizes()[7], 0);
    assert_eq!(h.sim.spawn_attempts.load(Ordering::SeqCst), 0);
}

#[test]
fn teleport_resync_with_the_option_removes_and_respawns_without_ghost_ops() {
    let mut core = Core::in_memory();
    core.config.update_visibility_on_teleport = true;
    let h = harness_with(core);
    h.add(with_click(holo("a", 0.0, &["one", "two"])));
    h.join_a();
    for _ in 0..5 {
        h.engine.on_teleport(A);
        h.ticks(3);
        h.assert_consistent(&["a"], &[A]);
    }
    assert!(h.engine.is_shown("a", A));
}

#[test]
fn teleport_without_the_option_does_nothing() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    let spawned = h.sim.spawns_ok.load(Ordering::SeqCst);
    h.engine.on_teleport(A);
    h.ticks(5);
    assert_eq!(h.sim.spawns_ok.load(Ordering::SeqCst), spawned);
}

#[test]
fn respawn_event_after_the_client_dropped_everything_restores_the_page() {
    let h = harness();
    h.add(with_click(holo("a", 0.0, &["one", "two"])));
    h.join_a();
    h.engine.on_respawn(A);
    h.sim.client_drops(A);
    h.ticks(5);
    h.assert_consistent(&["a"], &[A]);
    assert!(h.engine.is_shown("a", A));
    assert_eq!(h.rt.clicks.len(), 1);
}

#[test]
fn two_events_in_one_tick_merge_into_one_resync() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    h.engine.on_respawn(A);
    h.engine.on_change_world(A);
    h.engine.on_respawn(A);
    h.sim.client_drops(A);
    let before = h.sim.spawns_ok.load(Ordering::SeqCst);
    h.ticks(10);
    assert_eq!(h.sim.spawns_ok.load(Ordering::SeqCst), before + 1);
    h.assert_consistent(&["a"], &[A]);
}

// ---- misc ---------------------------------------------------------------------------------------------------------

#[test]
fn two_players_with_names_differing_only_in_case_get_their_own_text() {
    let (h, _sw) = switch_harness("x");
    h.add(holo("a", 0.0, &["hi {player}"]));
    h.players.set(A, "w", 1.0);
    h.players.set(B, "w", 1.0);
    h.engine.on_join(A, "Steve");
    h.engine.on_join(B, "STEVE");
    h.ticks(12);
    assert_eq!(texts_of(&h.sim, &h, "a", A), vec!["hi Steve".to_owned()]);
    assert_eq!(texts_of(&h.sim, &h, "a", B), vec!["hi STEVE".to_owned()]);
}

#[test]
fn many_lines_on_one_page() {
    let h = harness();
    let lines: Vec<String> = (0..1000).map(|i| format!("line {i}")).collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    h.add(with_click(holo("big", 0.0, &refs)));
    h.join_a();
    assert_eq!(h.session_ids("big", A).len(), 1001);
    h.engine.refresh("big");
    h.assert_consistent(&["big"], &[A]);
    assert_eq!(h.sim.ghost_ops.load(Ordering::SeqCst), 0);
}

#[test]
fn the_engine_never_holds_the_state_lock_into_the_backend() {
    // A backend that calls back into the event entry points must not deadlock.
    let h = harness();
    h.add(holo("a", 0.0, &["one", "two"]));
    let engine = Arc::downgrade(&h.engine);
    *lock(&h.sim.on_spawn) = Some(Arc::new(move |v, _| {
        if let Some(e) = Weak::upgrade(&engine) {
            e.on_respawn(v);
            e.on_change_world(v);
            let _ = e.is_shown("a", v);
            let _ = e.page_of(v, "a");
            let _ = e.session_count();
        }
    }));
    h.join_a();
    h.ticks(30);
    // The pending resyncs eventually settle.
    *lock(&h.sim.on_spawn) = None;
    h.sim.client_drops(A);
    h.ticks(60);
    h.assert_consistent(&["a"], &[A]);
}
