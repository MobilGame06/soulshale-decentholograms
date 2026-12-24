//! Edge cases of clicks, validation, routing and the action chain (audit area E).

use std::cell::RefCell;
use std::sync::Mutex;

use super::exec::{
    ActionHost, ActionRunner, MAX_TELEPORT_XZ, MAX_VOLUME, clamp_pitch, clamp_volume, console_line,
    split_command, teleport_in_bounds,
};
use super::input::{Hand, PacketClick, Route, entity_id_from, route};
use super::*;
use crate::config::Defaults;
use crate::contracts::{
    EditError, EngineControl, EngineError, HologramEdit, HologramView, MemoryRegistry,
};
use crate::model::{Flag, Location, TeleportTarget};
use crate::text::format::{HexColors, PlaceholderResolver};

fn holo() -> Hologram {
    let mut h = Hologram::new(
        "h",
        Location::new("w", 0.0, 64.0, 0.0),
        &Defaults::default(),
    );
    h.pages[0]
        .actions
        .insert(ClickType::Left, vec![Action::Message("hi".into())]);
    h
}

fn req(viewer: u128, tick: u64) -> ClickRequest {
    ClickRequest {
        viewer: PlayerId(viewer),
        entity_id: 10,
        click: ClickType::Left,
        tick,
        world: "w".into(),
        pos: Vec3::new(1.0, 64.0, 1.0),
    }
}

fn target(viewer: u128, page: usize) -> ClickTarget {
    ClickTarget {
        hologram: "h".into(),
        page,
        viewer: PlayerId(viewer),
    }
}

fn accepted(p: &ClickPlan) -> bool {
    matches!(p, ClickPlan::Accepted { .. })
}

// ---- index -------------------------------------------------------------------------------

#[test]
fn negative_and_extreme_ids_are_unknown() {
    let i = ClickIndex::default();
    i.register(&[5], &target(1, 0));
    for id in [-1, i32::MIN, i32::MAX, 0, 6] {
        assert_eq!(i.classify(id), Lookup::Unknown, "{id}");
        assert!(i.lookup(id).is_none());
    }
    assert!(matches!(i.classify(5), Lookup::Live(_)));
    assert_eq!(entity_id_from(-1), Some(-1));
    assert_eq!(entity_id_from(i64::from(i32::MAX) + 1), None);
    assert_eq!(entity_id_from(i64::MIN), None);
    assert_eq!(entity_id_from(i64::from(i32::MIN) - 1), None);
}

#[test]
fn retired_ids_are_bounded_and_re_registering_clears_them() {
    let i = ClickIndex::default();
    let n = RETIRED_CAPACITY as i32 + 100;
    let ids: Vec<i32> = (1..=n).collect();
    i.register(&ids, &target(1, 0));
    i.unregister(&ids);
    assert!(i.is_empty());
    // The oldest ids fell out of the ring; the newest are still retired.
    assert_eq!(i.classify(1), Lookup::Unknown);
    assert_eq!(i.classify(n), Lookup::Retired);
    // Unregistering an id twice does not grow the ring.
    i.unregister(&[n, n, n]);
    // Registering again brings the id back as live and not retired.
    i.register(&[n], &target(2, 0));
    assert!(matches!(i.classify(n), Lookup::Live(t) if t.viewer == PlayerId(2)));
    assert!(!i.is_idle());
}

#[test]
fn unregistering_ids_that_were_never_registered_remembers_nothing() {
    let i = ClickIndex::default();
    i.unregister(&[1, 2, 3, -4]);
    assert!(i.is_idle());
    assert_eq!(i.classify(1), Lookup::Unknown);
}

#[test]
fn an_id_reused_for_another_viewer_belongs_to_the_new_one() {
    let i = ClickIndex::default();
    i.register(&[7], &target(1, 0));
    i.register(&[7], &target(2, 3));
    let t = i.lookup(7).unwrap();
    assert_eq!((t.viewer, t.page), (PlayerId(2), 3));
}

#[test]
fn the_index_survives_a_poisoned_lock() {
    let i = ClickIndex::default();
    let j = i.clone();
    let _ = std::thread::spawn(move || {
        let _g = j.inner.write().unwrap();
        panic!("poison");
    })
    .join();
    i.register(&[1], &target(1, 0));
    assert!(matches!(i.classify(1), Lookup::Live(_)));
    i.unregister(&[1]);
    assert_eq!(i.classify(1), Lookup::Retired);
}

// ---- routing -----------------------------------------------------------------------------

#[test]
fn routing_table() {
    let live = Lookup::Live(target(1, 0));
    let main = PacketClick::interact(1, Hand::Main, false);
    let off = PacketClick::interact(1, Hand::Off, false);
    let atk = PacketClick::attack(1);
    assert_eq!(route(&main, &live), Route::Handle);
    assert_eq!(route(&off, &live), Route::Cancel);
    assert_eq!(route(&atk, &live), Route::Handle);
    for c in [main, off, atk] {
        assert_eq!(route(&c, &Lookup::Retired), Route::Cancel);
        assert_eq!(route(&c, &Lookup::Unknown), Route::Pass);
    }
}

#[test]
fn hand_names_never_fire_twice() {
    assert_eq!(Hand::parse(""), Hand::Off);
    assert_eq!(Hand::parse("MAIN_HAND"), Hand::Main);
    assert_eq!(Hand::parse("main_hand\0"), Hand::Off);
    assert_eq!(Hand::parse("both"), Hand::Off);
}

#[test]
fn click_types_from_packets() {
    let sneak = || true;
    let calm = || false;
    assert_eq!(
        PacketClick::attack(1).click_type(sneak),
        ClickType::ShiftLeft
    );
    assert_eq!(PacketClick::attack(1).click_type(calm), ClickType::Left);
    // The sneak closure is not asked for an interact packet.
    let p = PacketClick::interact(1, Hand::Main, true);
    assert_eq!(p.click_type(|| panic!("not needed")), ClickType::ShiftRight);
    assert!(!p.needs_sneak_state());
    assert!(PacketClick::attack(1).needs_sneak_state());
}

// ---- validation --------------------------------------------------------------------------

#[test]
fn spoofed_ids_of_other_viewers_are_rejected() {
    let mut cd = ClickCooldown::default();
    let p = plan_click(&req(2, 100), &target(1, 0), &holo(), 0, &mut cd, 1);
    assert_eq!(p, ClickPlan::Rejected(Rejection::UnknownEntity));
    // A rejected click does not start a cooldown for the spoofer.
    assert!(cd.ready(PlayerId(2), 100, 1000));
}

#[test]
fn cooldown_is_per_player_and_cleaned_on_forget() {
    let mut cd = ClickCooldown::default();
    let h = holo();
    assert!(accepted(&plan_click(
        &req(1, 100),
        &target(1, 0),
        &h,
        0,
        &mut cd,
        5
    )));
    assert_eq!(
        plan_click(&req(1, 104), &target(1, 0), &h, 0, &mut cd, 5),
        ClickPlan::Rejected(Rejection::Cooldown)
    );
    // Another player is not affected.
    assert!(accepted(&plan_click(
        &req(2, 101),
        &target(2, 0),
        &h,
        0,
        &mut cd,
        5
    )));
    assert!(accepted(&plan_click(
        &req(1, 105),
        &target(1, 0),
        &h,
        0,
        &mut cd,
        5
    )));
    cd.forget(PlayerId(1));
    cd.forget(PlayerId(1));
    cd.forget(PlayerId(99));
    assert!(cd.ready(PlayerId(1), 105, 300));
    assert!(!cd.ready(PlayerId(2), 102, 300));
}

#[test]
fn cooldown_with_extreme_ticks() {
    let mut cd = ClickCooldown::default();
    cd.mark(PlayerId(1), u64::MAX);
    // The clock going backwards (or a restart) must not panic; the player waits.
    assert!(!cd.ready(PlayerId(1), 0, 1));
    assert!(cd.ready(PlayerId(1), 0, 0));
    cd.mark(PlayerId(1), 0);
    assert!(cd.ready(PlayerId(1), u64::MAX, u32::MAX));
    assert!(!cd.ready(PlayerId(1), 10, u32::MAX));
}

#[test]
fn world_distance_and_page_checks() {
    let h = holo();
    let mut cd = ClickCooldown::default();
    let mut r = req(1, 10);
    r.world = "other".into();
    assert_eq!(
        plan_click(&r, &target(1, 0), &h, 0, &mut cd, 1),
        ClickPlan::Rejected(Rejection::WrongWorld)
    );
    // World names are case sensitive.
    let mut r = req(1, 10);
    r.world = "W".into();
    assert_eq!(
        plan_click(&r, &target(1, 0), &h, 0, &mut cd, 1),
        ClickPlan::Rejected(Rejection::WrongWorld)
    );
    for (x, z, near) in [
        (5.0, 5.0, true),
        (-5.0, -5.0, true),
        (5.0001, 0.0, false),
        (0.0, -5.0001, false),
        (f64::NAN, 0.0, false),
        (0.0, f64::NAN, false),
        (f64::INFINITY, 0.0, false),
        (f64::NEG_INFINITY, 0.0, false),
        (1e300, 1e300, false),
    ] {
        let mut r = req(1, 10);
        r.pos = Vec3::new(x, 0.0, z);
        let p = plan_click(&r, &target(1, 0), &h, 0, &mut cd, 1);
        assert_eq!(accepted(&p), near, "{x} {z}");
        cd.forget(PlayerId(1));
    }
    // Height does not matter (the original only checks X and Z).
    let mut r = req(1, 10);
    r.pos = Vec3::new(0.0, 1e9, 0.0);
    assert!(accepted(&plan_click(&r, &target(1, 0), &h, 0, &mut cd, 1)));
    cd.forget(PlayerId(1));
    // The entity of page 0 after the viewer switched to page 1, and the reverse.
    assert_eq!(
        plan_click(&req(1, 20), &target(1, 0), &h, 1, &mut cd, 1),
        ClickPlan::Rejected(Rejection::WrongPage)
    );
    assert_eq!(
        plan_click(&req(1, 20), &target(1, 7), &h, 0, &mut cd, 1),
        ClickPlan::Rejected(Rejection::WrongPage)
    );
}

#[test]
fn a_hologram_that_lost_its_page_accepts_the_click_with_no_actions() {
    let mut h = holo();
    h.pages.clear();
    let mut cd = ClickCooldown::default();
    assert_eq!(
        plan_click(&req(1, 10), &target(1, 0), &h, 0, &mut cd, 1),
        ClickPlan::Accepted { actions: vec![] }
    );
}

#[test]
fn disable_actions_flags_on_hologram_and_page() {
    let mut cd = ClickCooldown::default();
    let mut h = holo();
    h.flags.insert(Flag::DisableActions);
    assert_eq!(
        plan_click(&req(1, 10), &target(1, 0), &h, 0, &mut cd, 1),
        ClickPlan::Accepted { actions: vec![] }
    );
    let mut h = holo();
    h.pages[0].flags.insert(Flag::DisableActions);
    assert_eq!(
        plan_click(&req(1, 20), &target(1, 0), &h, 0, &mut cd, 1),
        ClickPlan::Accepted { actions: vec![] }
    );
    // A click type without actions is accepted and empty.
    let mut r = req(1, 30);
    r.click = ClickType::ShiftRight;
    assert_eq!(
        plan_click(&r, &target(1, 0), &holo(), 0, &mut cd, 1),
        ClickPlan::Accepted { actions: vec![] }
    );
}

#[test]
fn a_thousand_clicks_a_second_run_once_per_cooldown() {
    let mut cd = ClickCooldown::default();
    let h = holo();
    let mut accepted_count = 0;
    // 1000 clicks in 20 ticks (one second) with a cooldown of 5 ticks.
    for i in 0..1000u64 {
        let tick = i / 50;
        if accepted(&plan_click(&req(1, tick), &target(1, 0), &h, 0, &mut cd, 5)) {
            accepted_count += 1;
        }
    }
    assert_eq!(accepted_count, 4);
}

// ---- executor ----------------------------------------------------------------------------

#[derive(Default)]
struct Host {
    log: RefCell<Vec<String>>,
    perms: Vec<&'static str>,
    fail_teleport: bool,
    name: Option<&'static str>,
}

impl ActionHost for Host {
    fn player_name(&self, _: PlayerId) -> Option<String> {
        self.name.map(str::to_owned)
    }
    fn send_message(&self, _: PlayerId, t: &str) -> Result<(), String> {
        self.log.borrow_mut().push(format!("msg:{t}"));
        Ok(())
    }
    fn player_command(&self, _: PlayerId, l: &str) -> Result<(), String> {
        self.log.borrow_mut().push(format!("cmd:{l}"));
        Ok(())
    }
    fn player_chat(&self, _: PlayerId, l: &str) -> Result<(), String> {
        self.log.borrow_mut().push(format!("chat:{l}"));
        Ok(())
    }
    fn console_command(&self, l: &str) -> Result<(), String> {
        self.log.borrow_mut().push(format!("console:{l}"));
        Ok(())
    }
    fn plugin_message(&self, _: PlayerId, c: &str, d: &[u8]) -> Result<(), String> {
        self.log.borrow_mut().push(format!("pm:{c}:{}", d.len()));
        Ok(())
    }
    fn teleport(&self, _: PlayerId, t: &TeleportTarget) -> Result<(), String> {
        if self.fail_teleport {
            return Err("no world".into());
        }
        self.log.borrow_mut().push(format!("tp:{}", t.x));
        Ok(())
    }
    fn play_sound(&self, _: PlayerId, s: &str, v: f32, p: f32) -> Result<(), String> {
        self.log.borrow_mut().push(format!("snd:{s}:{v}:{p}"));
        Ok(())
    }
    fn has_permission(&self, _: PlayerId, n: &str) -> bool {
        self.perms.contains(&n)
    }
}

#[derive(Default)]
struct Engine {
    shown: Mutex<Vec<(String, usize)>>,
    current: usize,
    gone: bool,
}

impl EngineControl for Engine {
    fn show_page(&self, _: PlayerId, h: &str, p: usize) -> Result<(), EngineError> {
        if self.gone {
            return Err(EngineError::ViewerGone);
        }
        self.shown.lock().unwrap().push((h.to_owned(), p));
        Ok(())
    }
    fn page_of(&self, _: PlayerId, _: &str) -> usize {
        self.current
    }
    fn refresh(&self, _: &str) {}
    fn hide_everywhere(&self, _: &str) {}
    fn reload(&self) -> Result<(), EngineError> {
        Ok(())
    }
}

struct Ident;
impl PlaceholderResolver for Ident {
    fn resolve(&self, _: Option<PlayerId>, t: &str) -> String {
        t.to_owned()
    }
}

fn registry(pages: usize) -> MemoryRegistry {
    let r = MemoryRegistry::default();
    let mut h = holo();
    for _ in 1..pages {
        h.pages.push(h.pages[0].clone());
    }
    let _: Result<_, EditError> = r.insert(h);
    r
}

fn run_on(
    host: &Host,
    engine: &Engine,
    reg: &MemoryRegistry,
    actions: &[&str],
) -> (usize, Vec<String>) {
    let sounds = crate::sound::SoundTable::from_vanilla_ids(["entity.creeper.primed"]);
    let runner = ActionRunner {
        host,
        resolver: &Ident,
        colors: &HexColors,
        sounds: &sounds,
        engine,
        registry: reg,
    };
    let parsed: Vec<Action> = actions.iter().map(|a| Action::parse(a).unwrap()).collect();
    run_chain(&parsed, PlayerId(1), "h", &runner)
}

fn run(host: &Host, engine: &Engine, pages: usize, actions: &[&str]) -> (usize, Vec<String>) {
    run_on(host, engine, &registry(pages), actions)
}

#[test]
fn clamps_for_sound_values() {
    assert_eq!(clamp_volume(f32::MAX), MAX_VOLUME);
    assert_eq!(clamp_volume(1e30), MAX_VOLUME);
    assert_eq!(clamp_volume(f32::NEG_INFINITY), 1.0);
    assert_eq!(clamp_volume(-0.0), 0.0);
    assert_eq!(clamp_pitch(f32::MAX), 2.0);
    assert_eq!(clamp_pitch(f32::MIN), 0.5);
    assert_eq!(clamp_pitch(f32::NEG_INFINITY), 1.0);
    assert_eq!(clamp_pitch(f32::INFINITY), 1.0);
}

#[test]
fn sound_action_with_hostile_numbers_plays_clamped_values() {
    let host = Host::default();
    let (_, f) = run(
        &host,
        &Engine::default(),
        1,
        &[
            "SOUND:ENTITY_CREEPER_PRIMED:1e30:1e30",
            "SOUND:ENTITY_CREEPER_PRIMED:-4:-4",
            "SOUND:ENTITY_CREEPER_PRIMED:1e39:1e-50",
            "SOUND:nope_nope",
        ],
    );
    assert_eq!(f.len(), 1);
    assert_eq!(
        *host.log.borrow(),
        vec![
            "snd:minecraft:entity.creeper.primed:100:2",
            "snd:minecraft:entity.creeper.primed:0:0.5",
            "snd:minecraft:entity.creeper.primed:1:0.5",
        ]
    );
}

#[test]
fn teleport_bounds() {
    let t = |x: f64, y: f64, z: f64| TeleportTarget {
        world: None,
        x,
        y,
        z,
        yaw: None,
        pitch: None,
    };
    assert!(teleport_in_bounds(&t(0.0, 64.0, 0.0)));
    assert!(teleport_in_bounds(&t(
        MAX_TELEPORT_XZ,
        -64.0,
        -MAX_TELEPORT_XZ
    )));
    assert!(!teleport_in_bounds(&t(MAX_TELEPORT_XZ + 1.0, 0.0, 0.0)));
    assert!(!teleport_in_bounds(&t(0.0, 1e6, 0.0)));
    assert!(!teleport_in_bounds(&t(0.0, 0.0, -1e300)));
    assert!(!teleport_in_bounds(&t(f64::NAN, 0.0, 0.0)));
    assert!(!teleport_in_bounds(&t(0.0, f64::INFINITY, 0.0)));
}

#[test]
fn a_far_teleport_stops_the_chain_before_the_host_is_asked() {
    let host = Host::default();
    let (ran, f) = run(
        &host,
        &Engine::default(),
        1,
        &["MESSAGE:a", "TELEPORT:1e300:0:0", "MESSAGE:b"],
    );
    assert_eq!((ran, f.len()), (2, 0));
    assert_eq!(*host.log.borrow(), vec!["msg:a"]);
}

#[test]
fn chain_stops_on_permission_teleport_but_not_on_failures() {
    let host = Host {
        perms: vec!["ok.node"],
        ..Host::default()
    };
    let e = Engine::default();
    let (ran, _) = run(
        &host,
        &e,
        1,
        &[
            "PERMISSION:ok.node",
            "MESSAGE:1",
            "PERMISSION:no.node",
            "MESSAGE:2",
        ],
    );
    assert_eq!(ran, 3);
    assert_eq!(*host.log.borrow(), vec!["msg:1"]);

    // An empty node never passes; a blank one neither.
    let host = Host::default();
    assert_eq!(run(&host, &e, 1, &["PERMISSION", "MESSAGE:x"]).0, 1);
    assert_eq!(run(&host, &e, 1, &["PERMISSION: ", "MESSAGE:x"]).0, 1);

    let host = Host {
        fail_teleport: true,
        ..Host::default()
    };
    assert_eq!(run(&host, &e, 1, &["TELEPORT:w:1:2:3", "MESSAGE:x"]).0, 1);
    assert!(host.log.borrow().is_empty());
}

#[test]
fn page_actions_that_point_nowhere_are_ignored() {
    let host = Host::default();
    let e = Engine::default();
    let reg = registry(2);
    let (ran, f) = run_on(
        &host,
        &e,
        &reg,
        &[
            "PAGE:3",
            "PAGE:999999999999",
            "PAGE:gone:1",
            "NEXT_PAGE:gone",
            "PREV_PAGE:gone",
            "PREV_PAGE",
            "MESSAGE:end",
        ],
    );
    assert_eq!((ran, f.len()), (7, 0));
    assert!(e.shown.lock().unwrap().is_empty());
    assert_eq!(*host.log.borrow(), vec!["msg:end"]);
}

#[test]
fn next_page_at_the_last_page_and_with_a_huge_current_page() {
    let host = Host::default();
    let reg = registry(2);
    for current in [1, 2, usize::MAX] {
        let e = Engine {
            current,
            ..Engine::default()
        };
        run_on(&host, &e, &reg, &["NEXT_PAGE"]);
        assert!(e.shown.lock().unwrap().is_empty(), "{current}");
    }
    let e = Engine {
        current: 0,
        ..Engine::default()
    };
    run_on(&host, &e, &reg, &["NEXT_PAGE:h"]);
    assert_eq!(*e.shown.lock().unwrap(), vec![("h".to_owned(), 1)]);
    let e = Engine {
        current: usize::MAX,
        ..Engine::default()
    };
    run_on(&host, &e, &reg, &["PREV_PAGE"]);
    assert!(e.shown.lock().unwrap().is_empty());
}

#[test]
fn a_viewer_who_left_mid_chain_only_fails_the_page_action() {
    let host = Host::default();
    let e = Engine {
        gone: true,
        ..Engine::default()
    };
    let (ran, f) = run(&host, &e, 2, &["PAGE:2", "MESSAGE:after"]);
    assert_eq!(ran, 2);
    assert_eq!(f.len(), 1);
    assert_eq!(*host.log.borrow(), vec!["msg:after"]);
}

#[test]
fn a_chain_may_page_switch_teleport_and_keep_going() {
    let host = Host::default();
    let e = Engine::default();
    let (ran, f) = run(
        &host,
        &e,
        3,
        &["PAGE:3", "TELEPORT:w:5:6:7", "MESSAGE:done", "PAGE:1"],
    );
    assert_eq!((ran, f.len()), (4, 0));
    assert_eq!(
        *e.shown.lock().unwrap(),
        vec![("h".to_owned(), 2), ("h".to_owned(), 0)]
    );
    assert_eq!(*host.log.borrow(), vec!["tp:5", "msg:done"]);
}

#[test]
fn empty_commands_fail_without_running_anything() {
    let host = Host::default();
    let (ran, f) = run(
        &host,
        &Engine::default(),
        1,
        &[
            "COMMAND:",
            "COMMAND:/",
            "COMMAND:   ",
            "CONSOLE:",
            "CONSOLE:/",
            "CONSOLE: // ",
        ],
    );
    assert_eq!((ran, f.len()), (6, 6));
    assert!(host.log.borrow().is_empty());
}

#[test]
fn player_placeholder_without_a_name_stays_literal() {
    let host = Host::default();
    run(&host, &Engine::default(), 1, &["MESSAGE:hi {player}"]);
    assert_eq!(*host.log.borrow(), vec!["msg:hi {player}"]);
    let host = Host {
        name: Some("Steve"),
        ..Host::default()
    };
    run(
        &host,
        &Engine::default(),
        1,
        &["MESSAGE:{player}{player}", "CONSOLE:say {PLAYER}"],
    );
    assert_eq!(
        *host.log.borrow(),
        vec!["msg:SteveSteve", "console:say {PLAYER}"]
    );
}

#[test]
fn connect_with_an_oversized_name_fails_softly() {
    let host = Host::default();
    let big = format!("CONNECT:{}", "s".repeat(70_000));
    let (ran, f) = run(&host, &Engine::default(), 1, &[&big, "CONNECT:lobby"]);
    assert_eq!((ran, f.len()), (2, 1));
    assert_eq!(*host.log.borrow(), vec!["pm:bungeecord:main:16"]);
}

#[test]
fn a_very_long_chain_runs_completely() {
    let host = Host::default();
    let actions: Vec<&str> = std::iter::repeat_n("NONE", 100_000).collect();
    assert_eq!(run(&host, &Engine::default(), 1, &actions).0, 100_000);
}

#[test]
fn an_action_that_edits_the_registry_does_not_disturb_the_running_chain() {
    // The runner reads the hologram per action; removing it mid chain turns later page actions
    // into no ops instead of panics.
    struct Deleting<'a>(&'a MemoryRegistry);
    impl ActionHost for Deleting<'_> {
        fn player_name(&self, _: PlayerId) -> Option<String> {
            None
        }
        fn send_message(&self, _: PlayerId, _: &str) -> Result<(), String> {
            self.0.remove("h");
            Ok(())
        }
        fn player_command(&self, _: PlayerId, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn player_chat(&self, _: PlayerId, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn console_command(&self, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn plugin_message(&self, _: PlayerId, _: &str, _: &[u8]) -> Result<(), String> {
            Ok(())
        }
        fn teleport(&self, _: PlayerId, _: &TeleportTarget) -> Result<(), String> {
            Ok(())
        }
        fn play_sound(&self, _: PlayerId, _: &str, _: f32, _: f32) -> Result<(), String> {
            Ok(())
        }
        fn has_permission(&self, _: PlayerId, _: &str) -> bool {
            true
        }
    }
    let reg = registry(2);
    let host = Deleting(&reg);
    let e = Engine::default();
    let sounds = crate::sound::SoundTable::default();
    let runner = ActionRunner {
        host: &host,
        resolver: &Ident,
        colors: &HexColors,
        sounds: &sounds,
        engine: &e,
        registry: &reg,
    };
    let actions: Vec<Action> = ["MESSAGE:x", "PAGE:2", "NEXT_PAGE", "PREV_PAGE", "NONE"]
        .iter()
        .map(|a| Action::parse(a).unwrap())
        .collect();
    let (ran, f) = run_chain(&actions, PlayerId(1), "h", &runner);
    assert_eq!((ran, f.len()), (5, 0));
    assert!(e.shown.lock().unwrap().is_empty());
    assert!(reg.get("h").is_none());
}

#[test]
fn split_command_and_console_line_edge_cases() {
    use super::exec::CommandKind::{Chat, Command, Empty};
    assert_eq!(split_command("\t/\t"), Empty);
    assert_eq!(split_command("/\u{0}"), Command("\u{0}".into()));
    assert_eq!(split_command("\u{a0}/x"), Command("x".into()));
    assert_eq!(split_command("x\u{a0}"), Chat("x\u{a0}".into()));
    assert_eq!(split_command("/ / x"), Command("/ x".into()));
    assert_eq!(console_line("\n/\nsay"), Some("say".into()));
    assert_eq!(console_line("\u{200b}"), Some("\u{200b}".into()));
}
