//! Per-viewer behaviour of the display engine under odd input (audit area E).

use super::*;
use crate::model::{Location, Vec3};
use crate::render::backend::{BackendCall, RecordingBackend};

struct Fx {
    hub: DisplayHub,
    backend: RecordingBackend,
    engine: DisplayEngine,
}

fn snap(id: u128, world: &str, x: f64, y: f64, z: f64) -> PlayerSnapshot {
    PlayerSnapshot {
        id: PlayerId(id),
        world: world.into(),
        pos: Vec3::new(x, y, z),
    }
}

fn text(name: &str, x: f64, lines: &[&str]) -> DisplayHologram {
    let mut d = DisplayHologram::new(name, DisplayKind::Text, Location::new("w", x, 0.0, 0.0));
    d.lines = lines.iter().map(|s| (*s).to_owned()).collect();
    d
}

impl Fx {
    fn new() -> Self {
        Self {
            hub: DisplayHub::new(),
            backend: RecordingBackend::default(),
            engine: DisplayEngine::new(),
        }
    }

    fn tick(&self, tick: u64, players: &[PlayerSnapshot]) -> Report {
        let names = |p: PlayerId| format!("P{}", p.0);
        let ctx = PassCtx {
            hub: &self.hub,
            backend: &self.backend,
            text: &PlainText,
            names: &names,
            canon: &|w: &str| w.to_owned(),
            tick,
            now_ms: tick * 50,
        };
        self.engine.tick(&ctx, players)
    }
}

#[test]
fn a_viewer_with_a_non_finite_position_sees_nothing() {
    let f = Fx::new();
    f.hub.insert(text("a", 0.0, &["x"]), false).unwrap();
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for p in [
            snap(1, "w", bad, 0.0, 0.0),
            snap(1, "w", 0.0, bad, 0.0),
            snap(1, "w", 0.0, 0.0, bad),
        ] {
            assert_eq!(f.tick(0, &[p]).spawned, 0);
        }
    }
    assert_eq!(f.engine.spawned(), 0);
    assert!(f.backend.take().is_empty());
}

#[test]
fn huge_coordinates_never_spawn_or_panic() {
    let f = Fx::new();
    f.hub.insert(text("far", 1e300, &["x"]), false).unwrap();
    f.hub.insert(text("near", 0.0, &["x"]), false).unwrap();
    let r = f.tick(
        0,
        &[snap(1, "w", 0.0, 0.0, 0.0), snap(2, "w", 1e300, 0.0, 0.0)],
    );
    assert_eq!(r.spawned, 1 + 1);
    assert!(f.engine.entity_of(PlayerId(1), "near").is_some());
    assert!(f.engine.entity_of(PlayerId(1), "far").is_none());
    assert!(f.engine.entity_of(PlayerId(2), "far").is_some());
    assert!(f.engine.entity_of(PlayerId(2), "near").is_none());
}

#[test]
fn a_viewer_who_quits_and_returns_gets_fresh_entities_without_removal_packets() {
    let f = Fx::new();
    f.hub.insert(text("a", 0.0, &["x"]), false).unwrap();
    let me = [snap(1, "w", 0.0, 0.0, 0.0)];
    f.tick(0, &me);
    let first = f.engine.entity_of(PlayerId(1), "a").unwrap();
    let _ = f.backend.take();
    f.hub.push_event(ViewerEvent::Leave(PlayerId(1)));
    f.tick(1, &[]);
    assert!(f.engine.entity_of(PlayerId(1), "a").is_none());
    assert!(
        f.backend.take().is_empty(),
        "no packet to a player who left"
    );
    f.hub.push_event(ViewerEvent::Join(PlayerId(1)));
    assert_eq!(f.tick(2, &me).spawned, 0);
    assert_eq!(f.tick(2 + JOIN_DELAY, &me).spawned, 1);
    assert_ne!(f.engine.entity_of(PlayerId(1), "a").unwrap(), first);
}

#[test]
fn a_viewer_who_vanishes_without_an_event_is_forgotten_on_the_periodic_pass() {
    let f = Fx::new();
    f.hub.insert(text("a", 0.0, &["x"]), false).unwrap();
    f.tick(0, &[snap(1, "w", 0.0, 0.0, 0.0)]);
    assert_eq!(f.engine.spawned(), 1);
    f.tick(VISIBILITY_PERIOD, &[]);
    assert_eq!(f.engine.spawned(), 0);
}

#[test]
fn deleting_a_display_while_a_viewer_is_pending_does_not_spawn_it() {
    let f = Fx::new();
    f.hub.insert(text("a", 0.0, &["x"]), false).unwrap();
    let me = [snap(1, "w", 0.0, 0.0, 0.0)];
    f.hub.push_event(ViewerEvent::Join(PlayerId(1)));
    f.tick(1, &me);
    f.hub.remove("a").unwrap();
    let r = f.tick(1 + JOIN_DELAY, &me);
    assert_eq!((r.spawned, r.removed), (0, 0));
    assert_eq!(f.engine.spawned(), 0);
}

#[test]
fn world_change_events_for_a_viewer_in_another_world_spawn_nothing() {
    let f = Fx::new();
    f.hub.insert(text("a", 0.0, &["x"]), false).unwrap();
    let me = [snap(1, "w", 0.0, 0.0, 0.0)];
    f.tick(0, &me);
    f.hub.push_event(ViewerEvent::WorldChange(PlayerId(1)));
    f.tick(1, &me);
    assert_eq!(f.engine.spawned(), 0);
    let elsewhere = [snap(1, "nether", 0.0, 0.0, 0.0)];
    assert_eq!(f.tick(1 + RESPAWN_DELAY, &elsewhere).spawned, 0);
}

#[test]
fn a_thousand_viewers_get_one_entity_each_and_independent_ids() {
    let f = Fx::new();
    f.hub.insert(text("a", 0.0, &["x"]), false).unwrap();
    let players: Vec<PlayerSnapshot> = (1..=1000).map(|i| snap(i, "w", 0.0, 0.0, 0.0)).collect();
    assert_eq!(f.tick(0, &players).spawned, 1000);
    let mut ids: Vec<_> = (1..=1000)
        .map(|i| f.engine.entity_of(PlayerId(i), "a").unwrap())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 1000);
    assert_eq!(f.tick(1, &players), Report::default());
}

#[test]
fn removing_everything_removes_each_viewers_entities_once() {
    let f = Fx::new();
    f.hub.insert(text("a", 0.0, &["x"]), false).unwrap();
    f.hub.insert(text("b", 1.0, &["y"]), false).unwrap();
    f.tick(
        0,
        &[snap(1, "w", 0.0, 0.0, 0.0), snap(2, "w", 0.0, 0.0, 0.0)],
    );
    let _ = f.backend.take();
    let r = f.engine.remove_all(&f.backend);
    assert_eq!(r.removed, 4);
    assert_eq!(f.engine.spawned(), 0);
    let removes = f
        .backend
        .take()
        .iter()
        .filter(|c| matches!(c, BackendCall::Remove(..)))
        .count();
    assert_eq!(removes, 2);
    assert_eq!(f.engine.remove_all(&f.backend), Report::default());
}

#[test]
fn text_with_control_characters_and_huge_size_is_sent_bounded() {
    let f = Fx::new();
    let big = "\u{1f600}".repeat(200_000);
    f.hub
        .insert(text("a", 0.0, &[&big, "\0\u{7}\r\n\t", ""]), false)
        .unwrap();
    assert_eq!(f.tick(0, &[snap(1, "w", 0.0, 0.0, 0.0)]).spawned, 1);
    let calls = f.backend.take();
    let BackendCall::Spawn(_, s) = &calls[0] else {
        panic!("{calls:?}")
    };
    let t = s
        .meta
        .iter()
        .find_map(|m| match m {
            crate::render::backend::Meta::Text(t) => Some(t),
            _ => None,
        })
        .unwrap();
    assert!(t.chars().count() <= super::meta::MAX_TEXT_CHARS);
}

#[test]
fn an_update_interval_of_zero_stored_by_hand_does_not_spin() {
    let f = Fx::new();
    let mut d = text("a", 0.0, &["x"]);
    d.settings.update_interval = 0;
    f.hub.insert(d, false).unwrap();
    let me = [snap(1, "w", 0.0, 0.0, 0.0)];
    f.tick(0, &me);
    for t in 1..50 {
        let _ = f.tick(t, &me);
    }
    assert_eq!(f.engine.spawned(), 1);
}

#[test]
fn display_range_edges() {
    let f = Fx::new();
    let mut d = text("a", 0.0, &["x"]);
    d.settings.display_range = 10.0;
    f.hub.insert(d, false).unwrap();
    assert_eq!(f.tick(0, &[snap(1, "w", 10.0, 0.0, 0.0)]).spawned, 1);
    assert_eq!(f.tick(20, &[snap(1, "w", 10.000001, 0.0, 0.0)]).removed, 1);
    let mut d = text("b", 0.0, &["x"]);
    d.settings.display_range = 0.0;
    f.hub.insert(d, false).unwrap();
    assert_eq!(f.tick(40, &[snap(2, "w", 0.0, 0.0, 0.0)]).spawned, 2);
}
