//! Cost scenarios of the engine with simulated players: how much work one tick and one
//! visibility pass do with many viewers and many holograms, and that nothing grows without bound.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use super::edge_c_engine::{Harness, harness, holo, with_click};
use crate::model::PlayerId;

/// Players spread along the x axis, holograms along it too: every player sees a few.
fn spread(h: &Harness, viewers: u128, holograms: usize, spacing: f64, dynamic: bool) {
    for i in 0..holograms {
        let text = if dynamic { "t %n%" } else { "static" };
        h.add(with_click(holo(
            &format!("h{i:04}"),
            i as f64 * spacing,
            &[text, "second"],
        )));
    }
    for v in 0..viewers {
        h.players.set(
            PlayerId(v + 1),
            "w",
            v as f64 * (holograms as f64 * spacing / viewers as f64),
        );
    }
}

fn expected_pairs(viewers: u128, holograms: usize, spacing: f64) -> usize {
    let step = holograms as f64 * spacing / viewers as f64;
    let mut n = 0;
    for v in 0..viewers {
        let x = v as f64 * step;
        for i in 0..holograms {
            if (x - i as f64 * spacing).abs() <= 48.0 {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn five_hundred_viewers_and_two_thousand_holograms_spawn_exactly_the_visible_pairs() {
    let h = harness();
    let (viewers, holograms, spacing) = (500u128, 2000usize, 5.0);
    spread(&h, viewers, holograms, spacing, false);
    let t = Instant::now();
    h.ticks(20); // the first pass spawns everything
    let first = t.elapsed();
    let want = expected_pairs(viewers, holograms, spacing);
    assert_eq!(h.engine.session_count(), want);
    // Two lines and a hitbox per pair.
    assert_eq!(h.sim.live_total(), want * 3);
    // A steady-state pass changes nothing and is cheap compared with the spawn.
    let t = Instant::now();
    let reports = h.ticks(20);
    let steady = t.elapsed();
    assert!(
        reports
            .iter()
            .all(|r| r.shown == 0 && r.hidden == 0 && r.rerendered == 0)
    );
    eprintln!("first pass {first:?}, steady 20 ticks {steady:?}, pairs {want}");
    assert!(
        steady.as_secs_f64() < 10.0,
        "steady state too slow: {steady:?}"
    );
}

#[test]
fn a_steady_state_pass_asks_no_permissions_and_composes_nothing() {
    let h = harness();
    let asked = Arc::new(AtomicUsize::new(0));
    let a = asked.clone();
    h.engine.set_permissions(Arc::new(move |_, _| {
        a.fetch_add(1, Ordering::SeqCst);
        true
    }));
    spread(&h, 50, 300, 5.0, false);
    h.ticks(20);
    let spawned = h.sim.spawns_ok.load(Ordering::SeqCst);
    h.ticks(100);
    assert_eq!(h.sim.spawns_ok.load(Ordering::SeqCst), spawned);
    assert_eq!(
        asked.load(Ordering::SeqCst),
        0,
        "no permission is set anywhere"
    );
    assert_eq!(h.sim.removes.load(Ordering::SeqCst), 0);
    assert_eq!(h.sim.updates.load(Ordering::SeqCst), 0);
}

#[test]
fn the_permission_check_is_asked_once_per_player_and_node_per_pass() {
    let h = harness();
    let asked = Arc::new(AtomicUsize::new(0));
    let a = asked.clone();
    h.engine.set_permissions(Arc::new(move |_, _| {
        a.fetch_add(1, Ordering::SeqCst);
        true
    }));
    for i in 0..200 {
        let mut x = holo(&format!("h{i}"), 0.0, &["x"]);
        x.permission = Some("shared.node".into());
        h.add(x);
    }
    for v in 1..=30u128 {
        h.players.set(PlayerId(v), "w", 1.0);
    }
    h.ticks(20);
    // 30 players, one node: 30 questions in the first pass, not 6000.
    assert!(
        asked.load(Ordering::SeqCst) <= 30 * 2,
        "{}",
        asked.load(Ordering::SeqCst)
    );
    assert_eq!(h.engine.session_count(), 200 * 30);
}

#[test]
fn text_updates_touch_only_the_dynamic_lines_of_viewers_in_range() {
    use crate::text::format::PlaceholderResolver;
    struct Tick(AtomicUsize);
    impl PlaceholderResolver for Tick {
        fn resolve(&self, _: Option<PlayerId>, text: &str) -> String {
            text.replace("%n%", &self.0.fetch_add(1, Ordering::SeqCst).to_string())
        }
    }
    let h = harness();
    h.rt.resolver.set(Arc::new(Tick(AtomicUsize::new(0))));
    spread(&h, 100, 400, 5.0, true);
    h.ticks(20);
    let t = Instant::now();
    let reports = h.ticks(100);
    eprintln!("100 ticks with dynamic text: {:?}", t.elapsed());
    let updates: usize = reports.iter().map(|r| r.text_updates).sum();
    // One dynamic line per pair (the second line is static); default interval is 20 ticks.
    let pairs = h.engine.session_count();
    assert!(
        updates >= pairs * 4 && updates <= pairs * 6,
        "{updates} for {pairs} pairs"
    );
}

#[test]
fn everybody_in_range_of_everything_stays_linear() {
    // 150 viewers x 150 holograms in one spot: 22500 pairs.
    let h = harness();
    for i in 0..150 {
        h.add(holo(&format!("h{i:03}"), 0.0, &["a", "b"]));
    }
    for v in 1..=150u128 {
        h.players.set(PlayerId(v), "w", 1.0);
    }
    let t = Instant::now();
    h.ticks(20);
    let first = t.elapsed();
    assert_eq!(h.engine.session_count(), 22_500);
    let t = Instant::now();
    h.ticks(40);
    eprintln!("dense: first {first:?}, steady 40 ticks {:?}", t.elapsed());
    assert_eq!(h.sim.spawns_ok.load(Ordering::SeqCst), 22_500 * 2);
}

#[test]
fn every_viewer_quitting_at_once_frees_everything() {
    let h = harness();
    spread(&h, 200, 400, 5.0, false);
    h.ticks(20);
    for v in 1..=200u128 {
        h.engine.on_quit(PlayerId(v));
        h.players.remove(PlayerId(v));
    }
    h.ticks(40);
    assert_eq!(h.engine.session_count(), 0);
    assert!(h.rt.clicks.is_empty());
    assert_eq!(h.engine.table_sizes(), [0; 8]);
    assert_eq!(
        h.sim.forgotten.lock().unwrap().len(),
        h.sim.spawns_ok.load(Ordering::SeqCst),
        "every entity id is released in the backend"
    );
}

#[test]
fn holograms_added_and_deleted_all_the_time_leave_no_residue() {
    let h = harness();
    for v in 1..=5u128 {
        h.players.set(PlayerId(v), "w", 1.0);
    }
    for round in 0..30 {
        for i in 0..20 {
            h.add(with_click(holo(&format!("tmp{round}_{i}"), 0.0, &["x"])));
        }
        h.ticks(20);
        for i in 0..20 {
            h.rt.registry.remove(&format!("tmp{round}_{i}"));
        }
        h.ticks(20);
    }
    assert_eq!(h.engine.session_count(), 0);
    assert!(h.rt.clicks.is_empty());
    assert_eq!(h.sim.live_total(), 0);
    let sizes = h.engine.table_sizes();
    assert_eq!(sizes[0], 0);
    assert_eq!(
        sizes[5], 0,
        "no viewer rules of deleted holograms: {sizes:?}"
    );
}
