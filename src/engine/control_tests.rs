//! Scenario tests of the engine with a recording backend and a fake player directory.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use super::control::{Engine, EngineDeps, TickReport};
use super::visibility::PlayerSnapshot;
use crate::config::Defaults;
use crate::contracts::{EngineControl, EngineError, PlayerDirectory};
use crate::model::animation::{AnimationTag, FrameSource};
use crate::model::{Action, ClickType, Flag, Hologram, Line, Location, PlayerId, Vec3};
use crate::plugin::Core;
use crate::render::backend::{
    BackendCall, BackendError, EntityId, EntitySpawn, Meta, RecordingBackend, ViewerBackend,
};
use crate::runtime::Runtime;
use crate::text::format::PlaceholderResolver;

const A: PlayerId = PlayerId(1);
const B: PlayerId = PlayerId(2);

#[derive(Default)]
struct FakePlayers {
    online: Mutex<Vec<PlayerSnapshot>>,
}

impl FakePlayers {
    fn set(&self, id: PlayerId, world: &str, x: f64) {
        let mut v = self.online.lock().unwrap_or_else(PoisonError::into_inner);
        v.retain(|p| p.id != id);
        v.push(PlayerSnapshot {
            id,
            world: world.to_owned(),
            pos: Vec3::new(x, 64.0, 0.0),
        });
    }

    fn remove(&self, id: PlayerId) {
        self.online
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|p| p.id != id);
    }
}

impl PlayerDirectory for FakePlayers {
    fn name_of(&self, id: PlayerId) -> Option<String> {
        self.online
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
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
        self.online
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

struct Harness {
    rt: Runtime,
    engine: Arc<Engine>,
    backend: Arc<RecordingBackend>,
    players: Arc<FakePlayers>,
}

fn harness_with(core: Core) -> Harness {
    let rt = Runtime::new(Arc::new(core));
    let backend = Arc::new(RecordingBackend::default());
    let players = Arc::new(FakePlayers::default());
    rt.backend.set(backend.clone());
    rt.players.set(players.clone());
    let engine = Arc::new(Engine::new(EngineDeps::from_runtime(&rt)));
    engine.set_permissions(Arc::new(|_, _| true));
    Harness {
        rt,
        engine,
        backend,
        players,
    }
}

fn harness() -> Harness {
    harness_with(Core::in_memory())
}

fn holo(name: &str, x: f64, lines: &[&str]) -> Hologram {
    let d = Defaults::default();
    let mut h = Hologram::new(name, Location::new("w", x, 64.0, 0.0), &d);
    h.pages[0].lines = lines.iter().map(|t| Line::new(*t, &d)).collect();
    h
}

impl Harness {
    fn add(&self, h: Hologram) {
        self.rt.registry.insert(h).unwrap();
    }

    fn ticks(&self, n: u64) -> Vec<TickReport> {
        (0..n).map(|_| self.engine.tick()).collect()
    }

    fn spawns(calls: &[BackendCall]) -> Vec<(PlayerId, EntitySpawn)> {
        calls
            .iter()
            .filter_map(|c| match c {
                BackendCall::Spawn(v, s) => Some((*v, s.clone())),
                _ => None,
            })
            .collect()
    }

    fn removes(calls: &[BackendCall]) -> Vec<(PlayerId, Vec<EntityId>)> {
        calls
            .iter()
            .filter_map(|c| match c {
                BackendCall::Remove(v, ids) => Some((*v, ids.clone())),
                _ => None,
            })
            .collect()
    }

    fn updates(calls: &[BackendCall]) -> Vec<(PlayerId, EntityId, Vec<Meta>)> {
        calls
            .iter()
            .filter_map(|c| match c {
                BackendCall::Update(v, id, m) => Some((*v, *id, m.clone())),
                _ => None,
            })
            .collect()
    }

    /// Join `A` near the origin and run until the first spawn.
    fn join_a(&self) {
        self.players.set(A, "w", 1.0);
        self.engine.on_join(A, "Alex");
        self.ticks(12);
    }
}

fn text_of(s: &EntitySpawn) -> String {
    s.meta
        .iter()
        .find_map(|m| match m {
            Meta::Text(t) => Some(t.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

// ---- join, range, resync ------------------------------------------------------------------

#[test]
fn join_spawns_the_in_range_hologram_once() {
    let h = harness();
    h.add(holo("a", 0.0, &["one", "two"]));
    h.add(holo("far", 500.0, &["x"]));
    h.players.set(A, "w", 1.0);
    h.engine.on_join(A, "Alex");
    // Nothing before the join delay.
    h.ticks(9);
    assert!(h.backend.take().is_empty());
    h.ticks(60);
    let calls = h.backend.take();
    let spawns = Harness::spawns(&calls);
    assert_eq!(spawns.len(), 2, "two lines, spawned once: {calls:?}");
    assert!(spawns.iter().all(|(v, _)| *v == A));
    assert_eq!(text_of(&spawns[0].1), "one");
    assert!(h.engine.is_shown("a", A));
    assert!(!h.engine.is_shown("far", A));
    assert_eq!(h.engine.session_count(), 1);
}

#[test]
fn the_periodic_pass_finds_players_without_a_join_event() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.players.set(A, "w", 1.0);
    h.ticks(19);
    assert!(h.backend.take().is_empty());
    h.ticks(1);
    assert_eq!(Harness::spawns(&h.backend.take()).len(), 1);
}

#[test]
fn walking_out_of_range_removes_and_coming_back_respawns_with_fresh_ids() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    let first = Harness::spawns(&h.backend.take());
    assert_eq!(first.len(), 1);
    h.players.set(A, "w", 100.0);
    h.ticks(20);
    let calls = h.backend.take();
    assert_eq!(
        Harness::removes(&calls),
        vec![(A, vec![first[0].1.id])],
        "{calls:?}"
    );
    assert!(!h.engine.is_shown("a", A));
    h.players.set(A, "w", 3.0);
    h.ticks(20);
    let again = Harness::spawns(&h.backend.take());
    assert_eq!(again.len(), 1);
    assert_ne!(again[0].1.id, first[0].1.id);
}

#[test]
fn the_range_boundary_is_inclusive() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.players.set(A, "w", 48.0);
    h.ticks(20);
    assert!(h.engine.is_shown("a", A));
    h.players.set(A, "w", 48.5);
    h.ticks(20);
    assert!(!h.engine.is_shown("a", A));
}

#[test]
fn respawn_forgets_without_packets_and_spawns_again_with_new_ids() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    let first = Harness::spawns(&h.backend.take());
    h.engine.on_respawn(A);
    assert!(!h.engine.is_shown("a", A), "forgotten at once");
    h.ticks(3);
    let calls = h.backend.take();
    assert!(
        Harness::removes(&calls).is_empty(),
        "client already lost them"
    );
    let spawns = Harness::spawns(&calls);
    assert_eq!(spawns.len(), 1);
    assert_ne!(spawns[0].1.id, first[0].1.id);
}

#[test]
fn world_change_respawns_in_the_new_world_only() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    let mut nether = holo("n", 0.0, &["nether"]);
    nether.location.world = "nether".into();
    h.add(nether);
    h.join_a();
    let _ = h.backend.take();
    assert!(h.engine.is_shown("a", A) && !h.engine.is_shown("n", A));
    h.players.set(A, "nether", 1.0);
    h.engine.on_change_world(A);
    h.ticks(6);
    let calls = h.backend.take();
    assert!(Harness::removes(&calls).is_empty());
    assert!(h.engine.is_shown("n", A) && !h.engine.is_shown("a", A));
    assert_eq!(Harness::spawns(&calls).len(), 1);
}

#[test]
fn teleport_does_nothing_by_default() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    let _ = h.backend.take();
    h.engine.on_teleport(A);
    h.ticks(5);
    assert!(h.backend.take().is_empty());
}

#[test]
fn teleport_with_the_option_removes_and_respawns() {
    let mut core = Core::in_memory();
    core.config.update_visibility_on_teleport = true;
    let h = harness_with(core);
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    let first = Harness::spawns(&h.backend.take());
    h.engine.on_teleport(A);
    h.ticks(3);
    let calls = h.backend.take();
    assert_eq!(Harness::removes(&calls), vec![(A, vec![first[0].1.id])]);
    assert_eq!(Harness::spawns(&calls).len(), 1);
    assert!(h.engine.is_shown("a", A));
}

#[test]
fn quit_forgets_everything_without_packets() {
    let h = harness();
    let mut x = holo("a", 0.0, &["one"]);
    x.pages[0]
        .actions
        .insert(ClickType::Left, vec![Action::parse("MESSAGE:hi").unwrap()]);
    h.add(x);
    h.join_a();
    let _ = h.backend.take();
    assert_eq!(h.rt.clicks.len(), 1);
    h.engine.show_player("a", A);
    h.engine.on_quit(A);
    h.players.remove(A);
    assert!(!h.engine.is_shown("a", A));
    assert!(h.rt.clicks.is_empty());
    assert_eq!(h.engine.page_of(A, "a"), 0);
    assert!(h.engine.rules_of("a").show.is_empty());
    h.ticks(40);
    assert!(h.backend.take().is_empty());
}

#[test]
fn a_viewer_that_vanished_without_a_quit_event_is_dropped_by_the_pass() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    let _ = h.backend.take();
    h.players.remove(A);
    // Missing from one pass is not enough (the player list may have failed to arrive).
    h.ticks(20);
    assert_eq!(h.engine.session_count(), 1);
    h.ticks(20);
    assert!(h.backend.take().is_empty());
    assert_eq!(h.engine.session_count(), 0);
}

#[test]
fn a_resync_waits_for_a_player_who_is_not_listed_yet() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.engine.on_join(A, "Alex");
    h.ticks(14);
    assert!(h.backend.take().is_empty());
    h.players.set(A, "w", 1.0);
    h.ticks(4);
    assert_eq!(Harness::spawns(&h.backend.take()).len(), 1);
}

// ---- who may see what ---------------------------------------------------------------------

#[test]
fn disabled_holograms_never_spawn_and_enabling_needs_a_refresh_or_the_next_pass() {
    let h = harness();
    let mut x = holo("a", 0.0, &["one"]);
    x.enabled = false;
    h.add(x);
    h.join_a();
    h.ticks(40);
    assert!(h.backend.take().is_empty());
    h.rt.registry
        .update("a", &mut |x| x.enabled = true)
        .unwrap();
    h.engine.refresh("a");
    assert_eq!(Harness::spawns(&h.backend.take()).len(), 1);
    h.rt.registry
        .update("a", &mut |x| x.enabled = false)
        .unwrap();
    h.engine.refresh("a");
    assert_eq!(Harness::removes(&h.backend.take()).len(), 1);
}

#[test]
fn viewer_lists_default_hidden_show_and_hide() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.players.set(A, "w", 1.0);
    h.players.set(B, "w", 1.0);
    h.ticks(20);
    assert!(h.engine.is_shown("a", A) && h.engine.is_shown("a", B));
    h.engine.set_default_visible("a", false);
    assert!(!h.engine.is_shown("a", A) && !h.engine.is_shown("a", B));
    h.engine.show_player("a", B);
    assert!(h.engine.is_shown("a", B) && !h.engine.is_shown("a", A));
    h.engine.hide_player("a", B);
    assert!(!h.engine.is_shown("a", B));
    h.engine.reset_player("a", B);
    h.engine.set_default_visible("a", true);
    assert!(h.engine.is_shown("a", A) && h.engine.is_shown("a", B));
    h.engine.hide_player("a", A);
    assert!(!h.engine.is_shown("a", A) && h.engine.is_shown("a", B));
    h.ticks(40);
    assert!(!h.engine.is_shown("a", A), "the pass respects the list");
}

#[test]
fn hologram_permission_is_checked_per_pass_and_cached() {
    let h = harness();
    let asked = Arc::new(AtomicUsize::new(0));
    let granted = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (a2, g2) = (asked.clone(), granted.clone());
    h.engine.set_permissions(Arc::new(move |_, node| {
        a2.fetch_add(1, Ordering::Relaxed);
        node == "vip" && g2.load(Ordering::Relaxed)
    }));
    for n in 0..5 {
        let mut x = holo(&format!("h{n}"), 0.0, &["one"]);
        x.permission = Some("vip".into());
        h.add(x);
    }
    h.players.set(A, "w", 1.0);
    h.ticks(20);
    assert_eq!(h.engine.session_count(), 0);
    assert_eq!(
        asked.load(Ordering::Relaxed),
        1,
        "one question per player and node and pass"
    );
    granted.store(true, Ordering::Relaxed);
    h.ticks(20);
    assert_eq!(h.engine.session_count(), 5);
    granted.store(false, Ordering::Relaxed);
    h.ticks(20);
    assert_eq!(h.engine.session_count(), 0);
}

#[test]
fn a_line_permission_hides_only_that_line_and_follows_the_permission() {
    let h = harness();
    let granted = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let g2 = granted.clone();
    h.engine
        .set_permissions(Arc::new(move |_, _| g2.load(Ordering::Relaxed)));
    let mut x = holo("a", 0.0, &["open", "secret"]);
    x.pages[0].lines[1].permission = Some("vip".into());
    h.add(x);
    h.players.set(A, "w", 1.0);
    h.ticks(20);
    let first = Harness::spawns(&h.backend.take());
    assert_eq!(first.len(), 1);
    assert_eq!(text_of(&first[0].1), "open");
    granted.store(true, Ordering::Relaxed);
    h.ticks(20);
    let calls = h.backend.take();
    assert_eq!(
        Harness::spawns(&calls).len(),
        2,
        "respawned with the secret line"
    );
    assert_eq!(Harness::removes(&calls).len(), 1);
    granted.store(false, Ordering::Relaxed);
    h.ticks(20);
    assert_eq!(Harness::spawns(&h.backend.take()).len(), 1);
}

#[test]
fn holograms_in_other_worlds_are_ignored() {
    let h = harness();
    let mut x = holo("a", 0.0, &["one"]);
    x.location.world = "elsewhere".into();
    h.add(x);
    h.players.set(A, "w", 0.0);
    h.ticks(40);
    assert!(h.backend.take().is_empty());
}

// ---- pages --------------------------------------------------------------------------------

fn two_page_hologram() -> Hologram {
    let d = Defaults::default();
    let mut x = holo("a", 0.0, &["page one"]);
    x.pages.push(crate::model::Page {
        lines: vec![Line::new("page two", &d)],
        ..crate::model::Page::default()
    });
    x
}

#[test]
fn pages_are_per_player_and_switching_updates_in_place_for_equal_shapes() {
    let h = harness();
    h.add(two_page_hologram());
    h.players.set(A, "w", 1.0);
    h.players.set(B, "w", 1.0);
    h.ticks(20);
    let _ = h.backend.take();
    h.engine.show_page(A, "a", 1).unwrap();
    assert_eq!(h.engine.page_of(A, "a"), 1);
    assert_eq!(h.engine.page_of(B, "a"), 0);
    let calls = h.backend.take();
    assert!(Harness::spawns(&calls).is_empty(), "same shape: no flicker");
    let ups = Harness::updates(&calls);
    assert_eq!(ups.len(), 1);
    assert_eq!(ups[0].0, A);
    assert_eq!(ups[0].2, vec![Meta::Text("page two".into())]);
    // B is untouched by the passes that follow.
    h.ticks(40);
    assert!(h.backend.take().is_empty());
    assert_eq!(h.engine.page_of(B, "a"), 0);
}

#[test]
fn switching_to_a_page_of_another_shape_respawns_and_registers_the_hitbox() {
    let h = harness();
    let mut x = two_page_hologram();
    x.pages[1]
        .lines
        .push(Line::new("more", &Defaults::default()));
    x.pages[1]
        .actions
        .insert(ClickType::Right, vec![Action::parse("MESSAGE:hi").unwrap()]);
    h.add(x);
    h.players.set(A, "w", 1.0);
    h.ticks(20);
    let before = Harness::spawns(&h.backend.take());
    assert_eq!(h.rt.clicks.len(), 0);
    h.engine.show_page(A, "a", 1).unwrap();
    let calls = h.backend.take();
    assert_eq!(Harness::spawns(&calls).len(), 3, "two lines and the hitbox");
    assert_eq!(Harness::removes(&calls), vec![(A, vec![before[0].1.id])]);
    assert_eq!(h.rt.clicks.len(), 1);
    let hit = calls
        .iter()
        .find_map(|c| match c {
            BackendCall::Spawn(_, s)
                if s.kind == crate::render::backend::EntityKind::Interaction =>
            {
                Some(s.id)
            }
            _ => None,
        })
        .unwrap();
    let t = h.rt.clicks.lookup(hit).unwrap();
    assert_eq!((t.hologram.as_str(), t.page, t.viewer), ("a", 1, A));
    // Back to page 0: the old hitbox id is no longer clickable.
    h.engine.show_page(A, "a", 0).unwrap();
    assert!(h.rt.clicks.lookup(hit).is_none());
    assert!(h.rt.clicks.is_empty());
}

#[test]
fn a_page_chosen_while_out_of_range_is_remembered() {
    let h = harness();
    h.add(two_page_hologram());
    h.players.set(A, "w", 400.0);
    h.ticks(20);
    h.engine.show_page(A, "a", 1).unwrap();
    assert!(h.backend.take().is_empty());
    h.players.set(A, "w", 1.0);
    h.ticks(20);
    let spawns = Harness::spawns(&h.backend.take());
    assert_eq!(text_of(&spawns[0].1), "page two");
}

#[test]
fn show_page_errors() {
    let h = harness();
    h.add(two_page_hologram());
    h.players.set(A, "w", 1.0);
    assert_eq!(
        h.engine.show_page(A, "zz", 0),
        Err(EngineError::NoSuchHologram("zz".into()))
    );
    assert_eq!(
        h.engine.show_page(A, "a", 2),
        Err(EngineError::NoSuchPage(2))
    );
    assert_eq!(h.engine.show_page(B, "a", 1), Err(EngineError::ViewerGone));
    assert_eq!(h.engine.show_page(A, "a", 1), Ok(()));
}

#[test]
fn a_page_index_that_vanished_falls_back_to_page_zero() {
    let h = harness();
    h.add(two_page_hologram());
    h.players.set(A, "w", 1.0);
    h.ticks(20);
    h.engine.show_page(A, "a", 1).unwrap();
    let _ = h.backend.take();
    h.rt.registry
        .update("a", &mut |x| {
            x.pages.pop();
        })
        .unwrap();
    h.ticks(20);
    assert_eq!(h.engine.page_of(A, "a"), 0);
    let ups = Harness::updates(&h.backend.take());
    assert_eq!(ups[0].2, vec![Meta::Text("page one".into())]);
}

#[test]
fn an_empty_page_is_a_session_without_entities() {
    let h = harness();
    let mut x = holo("a", 0.0, &[]);
    x.pages[0].lines.clear();
    h.add(x);
    h.players.set(A, "w", 1.0);
    let reports = h.ticks(20);
    assert!(h.backend.take().is_empty());
    assert!(reports.iter().all(|r| r.errors.is_empty()));
    assert!(h.engine.is_shown("a", A));
}

// ---- edits, refresh, delete, reload -------------------------------------------------------

#[test]
fn refresh_after_a_text_edit_sends_one_update_and_no_spawn() {
    let h = harness();
    h.add(holo("a", 0.0, &["one", "two"]));
    h.join_a();
    let _ = h.backend.take();
    h.rt.registry
        .update("a", &mut |x| {
            x.pages[0].lines[1].content = "änderung ✓".into()
        })
        .unwrap();
    h.engine.refresh("a");
    let calls = h.backend.take();
    assert_eq!(calls.len(), 1, "{calls:?}");
    let ups = Harness::updates(&calls);
    assert_eq!(ups[0].2, vec![Meta::Text("änderung ✓".into())]);
    h.engine.refresh("a");
    assert!(h.backend.take().is_empty(), "nothing changed, nothing sent");
}

#[test]
fn an_edit_without_refresh_is_healed_by_the_next_pass() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    let _ = h.backend.take();
    h.rt.registry
        .update("a", &mut |x| x.pages[0].lines[0].content = "healed".into())
        .unwrap();
    h.ticks(20);
    assert_eq!(Harness::updates(&h.backend.take()).len(), 1);
}

#[test]
fn moving_a_hologram_teleports_its_lines() {
    let h = harness();
    h.add(holo("a", 0.0, &["one", "two"]));
    h.join_a();
    let _ = h.backend.take();
    h.rt.registry
        .update("a", &mut |x| x.location.y += 2.0)
        .unwrap();
    h.engine.refresh("a");
    let calls = h.backend.take();
    let teleports = calls
        .iter()
        .filter(|c| matches!(c, BackendCall::Teleport(..)))
        .count();
    assert_eq!(teleports, 2);
    assert!(Harness::spawns(&calls).is_empty());
}

#[test]
fn adding_a_line_respawns_new_first_then_removes_the_old() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    let first = Harness::spawns(&h.backend.take());
    h.rt.registry
        .update("a", &mut |x| {
            let d = Defaults::default();
            x.pages[0].lines.push(Line::new("two", &d));
        })
        .unwrap();
    h.engine.refresh("a");
    let calls = h.backend.take();
    assert!(matches!(calls[0], BackendCall::Spawn(..)));
    assert!(matches!(calls[1], BackendCall::Spawn(..)));
    assert_eq!(
        calls[2],
        BackendCall::Remove(A, vec![first[0].1.id]),
        "{calls:?}"
    );
}

#[test]
fn deleting_a_hologram_removes_it_everywhere() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.players.set(A, "w", 1.0);
    h.players.set(B, "w", 1.0);
    h.ticks(20);
    let _ = h.backend.take();
    h.rt.registry.remove("a");
    h.engine.hide_everywhere("a");
    let removes = Harness::removes(&h.backend.take());
    assert_eq!(removes.len(), 2);
    assert_eq!(h.engine.session_count(), 0);
    h.ticks(40);
    assert!(h.backend.take().is_empty());
}

#[test]
fn a_hologram_removed_without_hide_everywhere_is_healed_by_the_pass() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    let _ = h.backend.take();
    h.rt.registry.remove("a");
    h.ticks(20);
    assert_eq!(Harness::removes(&h.backend.take()).len(), 1);
}

#[test]
fn rename_hides_the_old_name_and_shows_the_new_one() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    let _ = h.backend.take();
    h.rt.registry.rename("a", "b").unwrap();
    h.engine.hide_everywhere("a");
    h.engine.refresh("b");
    let calls = h.backend.take();
    assert_eq!(Harness::removes(&calls).len(), 1);
    assert_eq!(Harness::spawns(&calls).len(), 1);
    assert!(h.engine.is_shown("b", A) && !h.engine.is_shown("a", A));
}

#[test]
fn reload_removes_everything_runs_the_hook_and_respawns() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    let first = Harness::spawns(&h.backend.take());
    let reg = h.rt.registry.clone();
    let order = Arc::new(Mutex::new(Vec::<&'static str>::new()));
    let o2 = order.clone();
    h.engine.set_reload_hook(Arc::new(move || {
        o2.lock().unwrap().push("hook");
        reg.clear();
        let d = Defaults::default();
        let mut n = Hologram::new("b", Location::new("w", 0.0, 64.0, 0.0), &d);
        n.pages[0].lines[0].content = "fresh".into();
        reg.insert(n).map(|_| ()).map_err(|e| e.to_string())
    }));
    h.engine.reload().unwrap();
    let calls = h.backend.take();
    // Removal of the old entity comes before the new spawn.
    assert!(
        matches!(&calls[0], BackendCall::Remove(v, ids) if *v == A && *ids == vec![first[0].1.id])
    );
    let spawns = Harness::spawns(&calls);
    assert_eq!(spawns.len(), 1);
    assert_eq!(text_of(&spawns[0].1), "fresh");
    assert_eq!(order.lock().unwrap().as_slice(), &["hook"]);
    assert!(h.engine.is_shown("b", A) && !h.engine.is_shown("a", A));
}

#[test]
fn a_failing_reload_hook_reports_an_error_but_still_resyncs() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    let _ = h.backend.take();
    h.engine
        .set_reload_hook(Arc::new(|| Err("broken file".to_owned())));
    assert!(h.engine.reload().is_err());
    assert!(h.engine.is_shown("a", A), "the old registry is shown again");
    let report = h.engine.tick();
    assert!(report.errors.iter().any(|e| e.contains("broken file")));
}

// ---- updates: interval, range, animations ------------------------------------------------

#[derive(Default)]
struct Counter(AtomicUsize);

impl PlaceholderResolver for Counter {
    fn resolve(&self, _: Option<PlayerId>, text: &str) -> String {
        let n = self.0.fetch_add(1, Ordering::Relaxed);
        text.replace("%n%", &n.to_string())
    }
}

#[test]
fn only_due_holograms_with_placeholders_are_updated_at_their_interval() {
    let h = harness();
    h.rt.resolver.set(Arc::new(Counter::default()));
    let mut fast = holo("fast", 0.0, &["n=%n%"]);
    fast.update_interval = 5;
    let mut slow = holo("slow", 0.0, &["n=%n%"]);
    slow.update_interval = 20;
    h.add(fast);
    h.add(slow);
    h.add(holo("static", 0.0, &["plain"]));
    h.players.set(A, "w", 1.0);
    h.engine.on_join(A, "Alex");
    h.ticks(10); // spawned at tick 10; the schedule starts there
    let _ = h.backend.take();
    let reports = h.ticks(20);
    let per_tick: Vec<usize> = reports.iter().map(|r| r.text_updates).collect();
    // `fast` is due 5, 10, 15 and 20 ticks after the spawn, `slow` after 20; "static" never.
    for (i, n) in per_tick.iter().enumerate() {
        let k = i + 1;
        let expected = match k {
            5 | 10 | 15 => 1,
            20 => 2,
            _ => 0,
        };
        assert_eq!(*n, expected, "tick +{k}: {per_tick:?}");
    }
}

#[test]
fn identical_text_sends_nothing() {
    let h = harness();
    h.add(holo("a", 0.0, &["{player} {page}/{pages}"]));
    h.join_a();
    let _ = h.backend.take();
    h.ticks(60);
    assert!(h.backend.take().is_empty());
}

#[test]
fn viewers_outside_the_update_range_are_not_updated() {
    let h = harness();
    h.rt.resolver.set(Arc::new(Counter::default()));
    let mut x = holo("a", 0.0, &["n=%n%"]);
    x.update_interval = 5;
    x.update_range = 5;
    h.add(x);
    h.players.set(A, "w", 3.0);
    h.players.set(B, "w", 20.0); // displayed (48) but outside the update range (5)
    h.engine.on_join(A, "Alex");
    h.engine.on_join(B, "Bob");
    h.ticks(14); // both spawned at tick 10, the update is due at 15
    let _ = h.backend.take();
    h.ticks(1);
    let ups = Harness::updates(&h.backend.take());
    assert!(ups.iter().all(|(v, ..)| *v == A), "{ups:?}");
    assert_eq!(ups.len(), 1);
}

#[test]
fn flags_stop_updates() {
    let h = harness();
    h.rt.resolver.set(Arc::new(Counter::default()));
    let mut x = holo("a", 0.0, &["n=%n%"]);
    x.update_interval = 2;
    x.flags.insert(Flag::DisableUpdating);
    h.add(x);
    h.players.set(A, "w", 1.0);
    h.ticks(20);
    let _ = h.backend.take();
    h.ticks(10);
    assert!(h.backend.take().is_empty());
}

struct TickFrames;

impl FrameSource for TickFrames {
    fn frame(&self, tag: &AnimationTag, tick: u64) -> Option<String> {
        Some(format!("{}{}", tag.body, tick % 3))
    }
}

#[test]
fn animated_lines_update_every_tick_independent_of_the_interval() {
    let h = harness();
    h.rt.animations.set(Arc::new(TickFrames));
    let mut x = holo("a", 0.0, &["<#ANIM:x>f</#ANIM>", "static"]);
    x.update_interval = 1200;
    h.add(x);
    h.players.set(A, "w", 1.0);
    h.ticks(20);
    let _ = h.backend.take();
    let reports = h.ticks(6);
    // The frame changes with every tick (tick % 3 cycles), one line, one update each.
    assert!(reports.iter().all(|r| r.text_updates == 1), "{reports:?}");
}

#[test]
fn refresh_applies_a_new_update_interval() {
    let h = harness();
    h.rt.resolver.set(Arc::new(Counter::default()));
    let mut x = holo("a", 0.0, &["n=%n%"]);
    x.update_interval = 1000;
    h.add(x);
    h.players.set(A, "w", 1.0);
    h.ticks(20);
    let _ = h.backend.take();
    h.rt.registry
        .update("a", &mut |x| x.update_interval = 3)
        .unwrap();
    h.engine.refresh("a");
    let _ = h.backend.take();
    let reports = h.ticks(6);
    assert_eq!(reports.iter().map(|r| r.text_updates).sum::<usize>(), 2);
}

// ---- errors and races ---------------------------------------------------------------------

#[test]
fn the_skeleton_backend_reports_one_deduplicated_error_and_keeps_no_session() {
    let h = harness();
    h.rt.backend.set(Arc::new(
        crate::render::backend::NotImplementedBackend::default(),
    ));
    h.add(holo("a", 0.0, &["one"]));
    h.add(holo("b", 0.0, &["two"]));
    h.players.set(A, "w", 1.0);
    h.players.set(B, "w", 1.0);
    let reports = h.ticks(20);
    let errors: Vec<_> = reports.iter().flat_map(|r| r.errors.iter()).collect();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("not implemented"));
    assert_eq!(h.engine.session_count(), 0);
}

struct FailSecond {
    inner: RecordingBackend,
    spawned: AtomicUsize,
}

impl ViewerBackend for FailSecond {
    fn next_entity_id(&self) -> EntityId {
        self.inner.next_entity_id()
    }

    fn spawn(&self, v: PlayerId, s: &EntitySpawn) -> Result<(), BackendError> {
        if self.spawned.fetch_add(1, Ordering::Relaxed) == 1 {
            return Err(BackendError::Host("boom".into()));
        }
        self.inner.spawn(v, s)
    }

    fn update(&self, v: PlayerId, id: EntityId, m: &[Meta]) -> Result<(), BackendError> {
        self.inner.update(v, id, m)
    }

    fn teleport(
        &self,
        v: PlayerId,
        id: EntityId,
        p: Vec3,
        y: f32,
        pi: f32,
    ) -> Result<(), BackendError> {
        self.inner.teleport(v, id, p, y, pi)
    }

    fn remove(&self, v: PlayerId, ids: &[EntityId]) -> Result<(), BackendError> {
        self.inner.remove(v, ids)
    }
}

#[test]
fn a_failed_spawn_removes_the_entities_already_sent_and_records_nothing() {
    let h = harness();
    let backend = Arc::new(FailSecond {
        inner: RecordingBackend::default(),
        spawned: AtomicUsize::new(0),
    });
    h.rt.backend.set(backend.clone());
    h.add(holo("a", 0.0, &["one", "two"]));
    h.players.set(A, "w", 1.0);
    let reports = h.ticks(20);
    assert_eq!(h.engine.session_count(), 0);
    let calls = backend.inner.take();
    assert_eq!(Harness::spawns(&calls).len(), 1);
    assert_eq!(
        Harness::removes(&calls).len(),
        1,
        "cleanup of the first entity"
    );
    assert!(
        reports
            .iter()
            .any(|r| r.errors.iter().any(|e| e.contains("boom")))
    );
}

struct Hooked {
    inner: RecordingBackend,
    on_spawn: Mutex<Option<Box<dyn Fn() + Send>>>,
}

impl ViewerBackend for Hooked {
    fn next_entity_id(&self) -> EntityId {
        self.inner.next_entity_id()
    }

    fn spawn(&self, v: PlayerId, s: &EntitySpawn) -> Result<(), BackendError> {
        let hook = self.on_spawn.lock().unwrap().take();
        if let Some(f) = hook {
            f();
        }
        self.inner.spawn(v, s)
    }

    fn update(&self, v: PlayerId, id: EntityId, m: &[Meta]) -> Result<(), BackendError> {
        self.inner.update(v, id, m)
    }

    fn teleport(
        &self,
        v: PlayerId,
        id: EntityId,
        p: Vec3,
        y: f32,
        pi: f32,
    ) -> Result<(), BackendError> {
        self.inner.teleport(v, id, p, y, pi)
    }

    fn remove(&self, v: PlayerId, ids: &[EntityId]) -> Result<(), BackendError> {
        self.inner.remove(v, ids)
    }
}

#[test]
fn a_viewer_forgotten_while_the_pass_spawns_is_not_recorded() {
    let h = harness();
    let backend = Arc::new(Hooked {
        inner: RecordingBackend::default(),
        on_spawn: Mutex::new(None),
    });
    h.rt.backend.set(backend.clone());
    h.add(holo("a", 0.0, &["one"]));
    h.players.set(A, "w", 1.0);
    let e = h.engine.clone();
    *backend.on_spawn.lock().unwrap() = Some(Box::new(move || e.on_respawn(A)));
    h.ticks(20);
    // The respawn event arrived mid-spawn: the stale entities are dropped, not recorded...
    assert!(Harness::removes(&backend.inner.take()).len() <= 1);
    // ...and the queued resync spawns a fresh copy shortly after.
    h.ticks(5);
    assert!(h.engine.is_shown("a", A));
}

#[test]
fn many_holograms_and_players_are_handled_in_one_pass() {
    let h = harness();
    let asked = Arc::new(AtomicUsize::new(0));
    let a2 = asked.clone();
    h.engine.set_permissions(Arc::new(move |_, _| {
        a2.fetch_add(1, Ordering::Relaxed);
        true
    }));
    for n in 0..100 {
        let mut x = holo(&format!("h{n}"), f64::from(n % 10), &["line"]);
        x.permission = Some("p".into());
        h.add(x);
    }
    for n in 0..30 {
        h.players.set(PlayerId(100 + n), "w", 1.0);
    }
    h.ticks(20);
    assert_eq!(h.engine.session_count(), 3000);
    assert_eq!(
        asked.load(Ordering::Relaxed),
        30,
        "once per player for the node"
    );
    assert_eq!(Harness::spawns(&h.backend.take()).len(), 3000);
    // A steady state sends nothing.
    h.ticks(40);
    assert!(h.backend.take().is_empty());
}

#[test]
fn the_player_placeholder_uses_the_viewer_name() {
    let h = harness();
    h.add(holo("a", 0.0, &["hello {player}"]));
    h.players.set(A, "w", 1.0);
    h.players.set(B, "w", 1.0);
    h.ticks(20);
    let spawns = Harness::spawns(&h.backend.take());
    let for_a = spawns.iter().find(|(v, _)| *v == A).unwrap();
    let for_b = spawns.iter().find(|(v, _)| *v == B).unwrap();
    assert_eq!(text_of(&for_a.1), "hello P1");
    assert_eq!(text_of(&for_b.1), "hello P2");
}

#[test]
fn clicks_are_registered_per_viewer_and_unregistered_on_hide() {
    let h = harness();
    let mut x = holo("a", 0.0, &["one"]);
    x.pages[0]
        .actions
        .insert(ClickType::Left, vec![Action::parse("MESSAGE:hi").unwrap()]);
    h.add(x);
    h.players.set(A, "w", 1.0);
    h.players.set(B, "w", 1.0);
    h.ticks(20);
    assert_eq!(h.rt.clicks.len(), 2);
    h.players.set(A, "w", 900.0);
    h.ticks(20);
    assert_eq!(h.rt.clicks.len(), 1);
    h.engine.hide_everywhere("a");
    assert!(h.rt.clicks.is_empty());
}

#[test]
fn respawn_all_gives_fresh_ids() {
    let h = harness();
    h.add(holo("a", 0.0, &["one"]));
    h.join_a();
    let first = Harness::spawns(&h.backend.take());
    h.engine.respawn("a");
    let calls = h.backend.take();
    assert_eq!(Harness::removes(&calls).len(), 1);
    let second = Harness::spawns(&calls);
    assert_ne!(second[0].1.id, first[0].1.id);
}
