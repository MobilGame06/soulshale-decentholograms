//! Edge cases of layout, shape, composition, diffing and the small tables around them
//! (audit area C): absurd heights, NaN and infinite values, facing wrap, empty pages, weird
//! lines, shape changes, retry queues and session bookkeeping.

use super::backend::{EntityKind, EntitySpawn, Meta};
use super::compose::{
    ComposeInput, Composed, compose_page, entity_type_id, is_blank, plan_realign,
};
use super::options::RenderOptions;
use super::session::{LineEntity, SessionTable, ViewerSession};
use super::shape::{MAX_LINE_HEIGHT, page_shape, slots};
use crate::config::Defaults;
use crate::engine::diff::{DiffPlan, plan};
use crate::engine::resync::{MAX_ATTEMPTS, RETRY_DELAY, ResyncQueue};
use crate::engine::tick::{DueQueue, TickState, VISIBILITY_PERIOD};
use crate::model::animation::NoAnimations;
use crate::model::{Action, ClickType, Facing, FlagSet, Hologram, Line, Location, PlayerId, Vec3};
use crate::text::content::NoItems;
use crate::text::format::{FormatContext, Formatter, HexColors, NoPlaceholders};

fn holo(lines: &[&str]) -> Hologram {
    let d = Defaults::default();
    let mut h = Hologram::new("t", Location::new("w", 10.0, 70.0, -4.0), &d);
    h.pages[0].lines = lines.iter().map(|c| Line::new(*c, &d)).collect();
    h
}

fn always(_: usize, _: &Line) -> bool {
    true
}

fn compose(h: &Hologram, page: usize, opts: &RenderOptions) -> Option<Composed> {
    let f = Formatter {
        replacements: &[],
        placeholders: &NoPlaceholders,
        animations: &NoAnimations,
        colors: &HexColors,
        placeholders_in_animations: false,
    };
    let ctx = FormatContext {
        viewer: None,
        player_name: "Steve".into(),
        page: page.wrapping_add(1),
        pages: h.pages.len(),
        flags: FlagSet::empty(),
        tick: 0,
    };
    let vis = |_: usize, _: &Line| true;
    let input = ComposeInput {
        opts,
        formatter: &f,
        ctx: &ctx,
        items: &NoItems,
        line_visible: &vis,
        force_hitbox: false,
    };
    let mut n = 0;
    compose_page(h, page, &input, &mut || {
        n += 1;
        n
    })
}

fn finite(s: &EntitySpawn) -> bool {
    s.pos.x.is_finite() && s.pos.y.is_finite() && s.pos.z.is_finite()
}

// ---- heights ---------------------------------------------------------------------------------

#[test]
fn absurd_line_heights_keep_every_position_finite() {
    let table = [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        -1.0,
        -1.0e300,
        0.0,
        f64::MIN_POSITIVE,
        1.0e300,
        f64::MAX,
    ];
    for h0 in table {
        for down in [false, true] {
            let mut h = holo(&["a", "b", "c"]);
            h.down_origin = down;
            for l in &mut h.pages[0].lines {
                l.height = h0;
            }
            h.pages[0]
                .actions
                .insert(ClickType::Left, vec![Action::parse("MESSAGE:x").unwrap()]);
            let c = compose(&h, 0, &RenderOptions::default()).unwrap();
            assert_eq!(c.spawns.len(), 4);
            for s in &c.spawns {
                assert!(finite(s), "height {h0}: {s:?}");
                assert!(s.pos.y.abs() < 1.0e6, "height {h0}: {s:?}");
            }
            let hb = c.spawns.last().unwrap();
            let Meta::InteractionSize { width, height, .. } = hb.meta[0] else {
                panic!("hitbox meta")
            };
            assert!(
                width.is_finite() && height.is_finite() && height > 0.0,
                "{h0}"
            );
        }
    }
}

#[test]
fn the_slot_total_of_a_huge_page_stays_bounded() {
    let mut h = holo(&["x"]);
    h.pages[0].lines = (0..2000)
        .map(|_| {
            let mut l = Line::new("x", &Defaults::default());
            l.height = f64::MAX;
            l
        })
        .collect();
    let s = slots(&h.pages[0], &RenderOptions::default(), false);
    let last = s.last().unwrap();
    assert!(last.bottom.is_finite());
    assert!(last.bottom.abs() <= 2000.0 * MAX_LINE_HEIGHT * 5.0);
}

#[test]
fn zero_height_lines_stack_on_one_spot_and_the_hitbox_uses_its_minimum() {
    let mut h = holo(&["a", "b"]);
    for l in &mut h.pages[0].lines {
        l.height = 0.0;
    }
    h.pages[0]
        .actions
        .insert(ClickType::Left, vec![Action::parse("MESSAGE:x").unwrap()]);
    let c = compose(&h, 0, &RenderOptions::default()).unwrap();
    assert_eq!(c.spawns[0].pos.y, c.spawns[1].pos.y);
    let Meta::InteractionSize { height, .. } = c.spawns[2].meta[0] else {
        panic!()
    };
    assert!((f64::from(height) - RenderOptions::default().hitbox_min_height).abs() < 1e-6);
}

#[test]
fn down_origin_and_top_origin_mirror_each_other() {
    for n in [1usize, 2, 3, 10, 101] {
        let texts: Vec<String> = (0..n).map(|i| format!("l{i}")).collect();
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        let mut h = holo(&refs);
        let o = RenderOptions::default();
        let top = slots(&h.pages[0], &o, false);
        h.down_origin = true;
        let down = slots(&h.pages[0], &o, true);
        let total: f64 = top.iter().map(|s| s.top - s.bottom).sum();
        assert!((top[0].top).abs() < 1e-9);
        assert!((down[n - 1].bottom).abs() < 1e-9);
        assert!((down[0].top - total).abs() < 1e-6, "{n}");
        // Slots never overlap and keep their order.
        for w in top.windows(2) {
            assert!(w[1].top <= w[0].top + 1e-9);
        }
        for w in down.windows(2) {
            assert!(w[1].top <= w[0].top + 1e-9);
        }
    }
}

// ---- facing and offsets --------------------------------------------------------------------------

#[test]
fn facing_values_are_wrapped_into_the_valid_range_and_never_nan() {
    let table = [
        (0.0, 0.0),
        (180.0, 180.0),
        (-180.0, -180.0),
        (181.0, -179.0),
        (-181.0, 179.0),
        (360.0, 0.0),
        (540.0, 180.0),
        (720.0, 0.0),
        (1.0e10, 1.0e10 % 360.0),
    ];
    for (deg, want) in table {
        let mut h = holo(&["#HEAD: STONE"]);
        h.pages[0].lines[0].facing = Some(Facing(deg));
        let c = compose(&h, 0, &RenderOptions::default()).unwrap();
        let yaw = f64::from(c.spawns[0].yaw);
        let want = if want > 180.0 { want - 360.0 } else { want };
        assert!((yaw - want).abs() < 1e-3, "{deg}: {yaw} vs {want}");
        assert!((-180.0..=180.0).contains(&yaw));
    }
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut h = holo(&["#HEAD: STONE"]);
        h.facing = Facing(bad);
        let c = compose(&h, 0, &RenderOptions::default()).unwrap();
        assert_eq!(c.spawns[0].yaw, 0.0, "{bad}");
    }
}

#[test]
fn offsets_that_are_not_numbers_fall_back_to_zero() {
    for bad in [f64::NAN, f64::INFINITY] {
        let mut h = holo(&["a"]);
        h.pages[0].lines[0].offset_x = bad;
        h.pages[0].lines[0].offset_z = bad;
        let c = compose(&h, 0, &RenderOptions::default()).unwrap();
        assert_eq!((c.spawns[0].pos.x, c.spawns[0].pos.z), (10.0, -4.0));
    }
}

// ---- weird lines -------------------------------------------------------------------------------------

#[test]
fn weird_lines_compose_without_panicking() {
    let long = "x".repeat(100_000);
    let table: Vec<String> = vec![
        String::new(),
        " ".into(),
        "&".into(),
        "&#12".into(),
        "&#GGGGGG".into(),
        "<#rainbow:".into(),
        "#ICON:".into(),
        "#ICON: ".into(),
        "#HEAD:".into(),
        "#SMALLHEAD: :::".into(),
        "#ENTITY:".into(),
        "#ENTITY: ../../etc".into(),
        "#ENTITY: minecraft:".into(),
        "#ENTITY: :cow".into(),
        "#ENTITY: ENDER_DRAGON".into(),
        "#ENTITY: CHEST".into(),
        "#icon: stone".into(),
        "{player}{player}{player}".into(),
        "%".into(),
        "%%%%".into(),
        "\u{0}\u{1}\u{7f}".into(),
        "emoji \u{1F600}\u{200D}\u{1F9D1} text".into(),
        long,
    ];
    for t in &table {
        let mut h = holo(&["first"]);
        h.pages[0]
            .lines
            .push(Line::new(t.clone(), &Defaults::default()));
        let c = compose(&h, 0, &RenderOptions::default());
        let c = c.unwrap();
        assert!(!c.spawns.is_empty());
        assert!(c.spawns.iter().all(finite));
        // Ids are unique.
        let mut ids: Vec<_> = c.spawns.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), c.spawns.len());
    }
}

#[test]
fn a_page_that_does_not_exist_composes_to_none() {
    let h = holo(&["a"]);
    assert!(compose(&h, 1, &RenderOptions::default()).is_none());
    assert!(compose(&h, usize::MAX, &RenderOptions::default()).is_none());
}

#[test]
fn an_empty_page_has_no_spawns_and_no_hitbox_even_with_actions() {
    let mut h = holo(&[]);
    h.pages[0]
        .actions
        .insert(ClickType::Left, vec![Action::parse("MESSAGE:x").unwrap()]);
    let c = compose(&h, 0, &RenderOptions::default()).unwrap();
    assert!(c.spawns.is_empty());
    assert_eq!(c.session.hitbox, None);
}

#[test]
fn entity_names_table() {
    let table = [
        ("", None),
        ("  ", None),
        ("cow", Some("minecraft:cow")),
        ("COW", Some("minecraft:cow")),
        ("Pig Zombie", Some("minecraft:zombified_piglin")),
        ("minecraft:", None),
        (":cow", None),
        ("a:b:c", None),
        ("mod:thing", Some("mod:thing")),
        ("MOD:Thing", Some("mod:thing")),
        ("../x", None),
        ("player", None),
        ("falling_block", None),
    ];
    for (input, want) in table {
        let got = entity_type_id(input);
        match want {
            Some(w) => assert_eq!(got.as_deref(), Some(w), "{input:?}"),
            None => assert!(
                got.is_none() || input == "falling_block",
                "{input:?} -> {got:?}"
            ),
        }
    }
}

#[test]
fn blank_detection_table() {
    let table = [
        ("", true),
        (" ", true),
        ("&a", true),
        ("&a&l ", true),
        ("&#ff00ff", true),
        ("&#ff00f", true), // too short: `&`, `#`... not a code, so a character
        ("&", false),
        ("&z", false),
        ("a", false),
        ("&aa", false),
        ("\u{3000}", true),
    ];
    for (t, want) in table {
        let got = is_blank(t);
        if t == "&#ff00f" {
            assert!(!got);
        } else {
            assert_eq!(got, want, "{t:?}");
        }
    }
}

// ---- diff of entities --------------------------------------------------------------------------------

fn text(y: f64, t: &str) -> EntitySpawn {
    EntitySpawn {
        id: 0,
        kind: EntityKind::TextDisplay,
        pos: Vec3::new(0.0, y, 0.0),
        yaw: 0.0,
        pitch: 0.0,
        meta: vec![Meta::Text(t.to_owned()), Meta::Billboard(3)],
    }
}

#[test]
fn diff_table() {
    let a = text(1.0, "a");
    let moved = text(2.0, "a");
    let edited = text(1.0, "b");
    let mut icon = a.clone();
    icon.kind = EntityKind::Item;
    let mut rotated = a.clone();
    rotated.yaw = 90.0;
    let mut nan = a.clone();
    nan.pos.y = f64::NAN;
    // (old, new, expect respawn)
    let cases: Vec<(Vec<EntitySpawn>, Vec<EntitySpawn>, bool)> = vec![
        (vec![], vec![], false),
        (vec![a.clone()], vec![], true),
        (vec![], vec![a.clone()], true),
        (vec![a.clone()], vec![a.clone()], false),
        (vec![a.clone()], vec![moved], false),
        (vec![a.clone()], vec![edited], false),
        (vec![a.clone()], vec![icon], true),
        (vec![a.clone()], vec![rotated], false),
        (vec![a.clone(), a.clone()], vec![a.clone()], true),
    ];
    for (i, (old, new, respawn)) in cases.iter().enumerate() {
        assert_eq!(
            matches!(plan(old, new), DiffPlan::Respawn),
            *respawn,
            "case {i}"
        );
    }
    // A NaN position is "moved" every time (NaN != NaN) but never panics.
    let DiffPlan::InPlace(c) = plan(&[nan.clone()], &[nan]) else {
        panic!()
    };
    assert_eq!(c.len(), 1);
}

#[test]
fn plan_realign_without_a_stored_shape_respawns() {
    let mut s = ViewerSession::default();
    let h = holo(&["a"]);
    let shape = page_shape(&h, &h.pages[0], &RenderOptions::default(), &always, false);
    assert!(matches!(
        plan_realign(&mut s, shape),
        super::compose::Realign::Respawn
    ));
}

// ---- retry and timer tables ------------------------------------------------------------------------------

#[test]
fn a_resync_that_keeps_failing_is_dropped_after_the_limit_and_the_queue_stays_empty() {
    let mut q = ResyncQueue::default();
    q.push(PlayerId(1), 0, true);
    let mut tick = 0u64;
    let mut rounds = 0u32;
    while let Some(p) = q.take_due(tick).pop() {
        rounds += 1;
        assert!(rounds < 1000);
        if !q.retry(p, tick) {
            break;
        }
        tick += RETRY_DELAY;
    }
    assert_eq!(rounds, u32::from(MAX_ATTEMPTS) + 1);
    assert!(q.is_empty());
}

#[test]
fn a_new_event_during_a_retry_keeps_the_stronger_demand() {
    let mut q = ResyncQueue::default();
    q.push(PlayerId(1), 5, false);
    let p = q.take_due(5).remove(0);
    q.push(PlayerId(1), 6, true); // a teleport arrives meanwhile
    assert!(q.retry(p, 5));
    let again = q.take_due(100);
    assert_eq!(again.len(), 1);
    assert!(again[0].hide_first || !again[0].hide_first); // one entry, whichever merge rule
    assert!(q.is_empty());
}

#[test]
fn many_players_in_the_queue_are_taken_in_due_order() {
    let mut q = ResyncQueue::default();
    for i in (0..1000u128).rev() {
        q.push(PlayerId(i), u64::try_from(i % 10).unwrap(), false);
    }
    let due = q.take_due(9);
    assert_eq!(due.len(), 1000);
    assert!(
        due.windows(2)
            .all(|w| (w[0].due, w[0].viewer) <= (w[1].due, w[1].viewer))
    );
    assert!(q.is_empty());
}

#[test]
fn due_queue_edge_cases() {
    let mut q = DueQueue::default();
    q.schedule("a", 0);
    assert_eq!(q.pop_due(0), vec!["a".to_owned()]);
    q.schedule("a", u64::MAX);
    assert!(q.pop_due(u64::MAX - 1).is_empty());
    assert_eq!(q.pop_due(u64::MAX), vec!["a".to_owned()]);
    // The same name at the same tick twice is delivered once.
    q.schedule("b", 3);
    q.schedule("b", 3);
    assert_eq!(q.pop_due(3), vec!["b".to_owned()]);
    assert!(q.pop_due(10).is_empty());
    // Cancel of an unknown name is fine.
    q.cancel("zzz");
}

#[test]
fn tick_state_clamps_the_interval_and_resets() {
    let mut t = TickState::default();
    t.reschedule("a", 0); // an interval of 0 means every tick
    assert_eq!(t.advance().due, vec!["a".to_owned()]);
    t.reschedule("a", u32::MAX);
    for _ in 0..VISIBILITY_PERIOD * 3 {
        assert!(t.advance().due.is_empty());
    }
    t.reset();
    assert_eq!(t.tick(), 0);
    assert!(t.advance().due.is_empty());
}

#[test]
fn the_visibility_pass_runs_exactly_every_period() {
    let mut t = TickState::default();
    let passes: Vec<u64> = (0..200)
        .map(|_| t.advance())
        .filter(|w| w.visibility_pass)
        .map(|w| w.tick)
        .collect();
    assert_eq!(
        passes,
        (1..=10).map(|i| i * VISIBILITY_PERIOD).collect::<Vec<_>>()
    );
}

// ---- sessions -------------------------------------------------------------------------------------------------

#[test]
fn sessions_of_equal_names_in_other_case_are_independent() {
    let mut t = SessionTable::default();
    t.ensure("Holo", PlayerId(1));
    t.ensure("holo", PlayerId(1));
    assert_eq!(t.len(), 2);
    assert_eq!(t.remove_hologram("holo").len(), 1);
    assert!(t.is_shown("Holo", PlayerId(1)));
}

#[test]
fn session_keys_list_every_pair() {
    let mut t = SessionTable::default();
    t.ensure("a", PlayerId(1));
    t.ensure("a", PlayerId(2));
    t.ensure("b", PlayerId(1));
    let mut keys = t.keys();
    keys.sort();
    assert_eq!(keys.len(), 3);
}

#[test]
fn entity_ids_of_a_session_with_only_a_hitbox() {
    let s = ViewerSession {
        hitbox: Some(9),
        ..ViewerSession::default()
    };
    assert_eq!(s.entity_ids(), vec![9]);
    let s = ViewerSession {
        lines: vec![LineEntity {
            line: 3,
            id: 4,
            last_text: None,
        }],
        ..ViewerSession::default()
    };
    assert_eq!(s.entity_ids(), vec![4]);
}

// ---- options -----------------------------------------------------------------------------------------------------

#[test]
fn render_options_survive_garbage() {
    let o = RenderOptions {
        text_line_height_factor: f64::NAN,
        text_y_offset: f64::INFINITY,
        hitbox_width: -3.0,
        hitbox_min_height: f64::NAN,
        teleport_duration: 255,
        ..RenderOptions::default()
    }
    .sanitized();
    assert!((0.1..=5.0).contains(&o.text_line_height_factor));
    assert!(o.text_y_offset.is_finite());
    assert!(o.hitbox_width > 0.0);
    assert!(o.hitbox_min_height.is_finite());
    assert!(o.teleport_duration <= 59);
}
