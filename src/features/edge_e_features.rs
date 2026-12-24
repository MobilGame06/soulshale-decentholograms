//! Edge cases of the damage and healing displays and the update checker (audit area E).

use super::update::{Version, is_newer, newer_release, tag_name};
use super::*;
use crate::config::Config;

fn cfg() -> DisplayFeature {
    Config::default().damage_display
}

fn player() -> Subject {
    Subject {
        is_player: true,
        is_living: true,
        is_armor_stand: false,
    }
}

fn input(amount: f32) -> DamageInput {
    DamageInput {
        amount,
        protection: 0.0,
        armor: 0.0,
        toughness: 0.0,
        resistance: -1,
        absorption: 0.0,
    }
}

#[test]
fn damage_values_that_must_not_show() {
    let c = cfg();
    for d in [0.0, -0.0, -1.0, f64::NAN, f64::NEG_INFINITY, -1e300] {
        assert_eq!(damage_text(&c, d, &player(), false), None, "{d}");
    }
}

#[test]
fn damage_values_that_show_without_crashing() {
    let c = cfg();
    let t = damage_text(&c, f64::INFINITY, &player(), false).unwrap();
    assert!(t.contains('0') || !t.contains("inf"));
    assert!(!t.contains("{damage}"));
    let t = damage_text(&c, 1e300, &player(), false).unwrap();
    assert!(t.len() < 2000);
    let t = damage_text(&c, f64::MIN_POSITIVE, &player(), false).unwrap();
    assert!(!t.contains("{damage}"));
}

#[test]
fn zero_damage_setting_shows_zero_and_negative_but_not_nan() {
    let mut c = cfg();
    c.zero_damage = true;
    assert!(damage_text(&c, 0.0, &player(), false).is_some());
    assert!(damage_text(&c, -3.0, &player(), false).is_some());
    assert!(damage_text(&c, f64::NAN, &player(), false).is_none());
    assert!(damage_text(&c, f64::NEG_INFINITY, &player(), false).is_some());
}

#[test]
fn appearance_with_several_or_no_placeholders() {
    let mut c = cfg();
    c.appearance = "{damage}/{damage} {heal}".into();
    assert_eq!(
        damage_text(&c, 2.0, &player(), false).as_deref(),
        Some("2/2 {heal}")
    );
    c.appearance = String::new();
    assert_eq!(damage_text(&c, 2.0, &player(), false).as_deref(), Some(""));
}

#[test]
fn entities_that_are_never_shown() {
    let c = cfg();
    let none = Subject {
        is_player: false,
        is_living: false,
        is_armor_stand: false,
    };
    assert!(damage_text(&c, 4.0, &none, false).is_none());
    let stand = Subject {
        is_player: false,
        is_living: true,
        is_armor_stand: true,
    };
    assert!(damage_text(&c, 4.0, &stand, false).is_none());
    // A "player" that is flagged as an armor stand (cannot happen) is still ignored.
    let odd = Subject {
        is_player: true,
        is_living: true,
        is_armor_stand: true,
    };
    assert!(damage_text(&c, 4.0, &odd, false).is_none());
    let mut off = cfg();
    off.players = false;
    off.mobs = false;
    assert!(damage_text(&off, 4.0, &player(), false).is_none());
}

#[test]
fn heal_edge_cases() {
    let c = Config::default().healing_display;
    for h in [0.0, -1.0, f64::NAN, f64::NEG_INFINITY] {
        assert!(heal_text(&c, h, &player(), false).is_none(), "{h}");
    }
    assert!(heal_text(&c, 1.0, &player(), true).is_none());
    assert!(heal_text(&c, f64::INFINITY, &player(), false).is_some());
    assert!(heal_text(&c, 1e300, &player(), false).is_some());
}

#[test]
fn format_number_edge_cases() {
    for (v, s) in [
        (f64::NAN, "0"),
        (f64::INFINITY, "0"),
        (f64::NEG_INFINITY, "0"),
        (-0.04, "0"),
        (-0.0, "0"),
        (0.05, "0.1"),
        (0.25, "0.2"),
        (0.35, "0.3"),
        (1e15, "1000000000000000"),
        (123456.789, "123456.8"),
        (-2.55, "-2.5"),
    ] {
        assert_eq!(format_number(v), s, "{v}");
    }
    assert!(format_number(f64::MAX).len() < 400);
}

#[test]
fn final_damage_never_gives_nan_or_negative_for_finite_input() {
    let weird = [
        0.0f32,
        -1.0,
        1.0,
        1e-30,
        1e30,
        f32::MAX,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ];
    for &amount in &weird {
        for &armor in &weird {
            for &prot in &weird {
                for &abs in &weird {
                    for res in [-1, 0, 4, 100, i32::MAX] {
                        let d = final_damage(
                            &DamageInput {
                                amount,
                                protection: prot,
                                armor,
                                toughness: armor,
                                resistance: res,
                                absorption: abs,
                            },
                            "minecraft:player_attack",
                        );
                        assert!(!d.is_nan(), "{amount} {armor} {prot} {abs} {res}");
                        assert!(d >= 0.0, "{amount} {armor} {prot} {abs} {res}: {d}");
                    }
                }
            }
        }
    }
}

#[test]
fn final_damage_of_a_nan_protection_is_the_unprotected_damage() {
    let mut i = input(10.0);
    i.protection = f32::NAN;
    assert_eq!(final_damage(&i, "fall"), 10.0);
}

#[test]
fn damage_types_with_odd_names() {
    let i = input(4.0);
    for t in [
        "",
        "minecraft:",
        ":",
        "\u{1f600}",
        "FALL",
        "minecraft:minecraft:fall",
    ] {
        let d = final_damage(&i, t);
        assert!(d.is_finite() && d > 0.0, "{t:?}");
    }
    assert!(!armor_applies("minecraft:fall"));
    assert!(armor_applies("minecraft:FALL"));
}

#[test]
fn critical_rule_with_hostile_numbers() {
    let mut s = CritState {
        fall_distance: f64::NAN,
        on_ground: false,
        in_vehicle: false,
        blind: false,
        on_climbable: false,
        slow_falling: false,
    };
    assert!(!is_critical(&s));
    s.fall_distance = f64::INFINITY;
    assert!(!is_critical(&s));
    s.fall_distance = f64::MIN_POSITIVE;
    assert!(is_critical(&s));
    s.fall_distance = -1.0;
    assert!(!is_critical(&s));
}

#[test]
fn effect_search_in_snbt() {
    assert!(!snbt_has_effect("", "minecraft:blindness"));
    assert!(!snbt_has_effect(
        "{active_effects:[]}",
        "minecraft:blindness"
    ));
    assert!(snbt_has_effect(
        "{active_effects:[{id:\"minecraft:blindness\"}]}",
        "blindness"
    ));
    assert!(snbt_has_effect(
        "{active_effects:[{id:\"minecraft:blindness\"}]}",
        "minecraft:blindness"
    ));
    assert!(!snbt_has_effect("{Health:1.0f}", "minecraft:blindness"));
    assert!(!snbt_has_effect("active_effects", ""));
}

#[test]
fn temp_names_are_valid_and_unique_under_threads() {
    let names: Vec<String> = (0..8)
        .map(|_| std::thread::spawn(|| (0..500).map(|_| next_temp_name()).collect::<Vec<_>>()))
        .flat_map(|h| h.join().unwrap())
        .collect();
    let mut sorted = names.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), names.len());
    assert!(
        names
            .iter()
            .all(|n| crate::model::is_valid_name(n) && n.starts_with(TEMP_PREFIX))
    );
}

#[test]
fn jitter_stays_in_range_for_any_seed() {
    for seed in [0, 1, u64::MAX, 0x9E37_79B9_7F4A_7C15] {
        let mut j = Jitter::new(seed);
        for _ in 0..10_000 {
            let o = j.next_offset();
            assert!((-0.5..0.5).contains(&o), "{seed}: {o}");
        }
    }
}

#[test]
fn display_position_with_extreme_entities() {
    let mut j = Jitter::new(1);
    let p = display_position(Vec3::new(f64::MAX, f64::MAX, -f64::MAX), 1e308, &mut j);
    assert!(!p.x.is_nan() && !p.y.is_nan() && !p.z.is_nan());
}

#[test]
fn temp_hologram_is_never_persistent_and_keeps_odd_text() {
    for text in ["", "line1\nline2", "%x% {player} &c", &"x".repeat(100_000)] {
        let h = temp_hologram(
            next_temp_name(),
            "w",
            Vec3::new(0.0, 0.0, 0.0),
            text,
            &Defaults::default(),
        );
        assert!(!h.persistent);
        assert_eq!(h.pages[0].lines[0].content, text);
        assert_eq!(h.pages.len(), 1);
    }
}

#[test]
fn temp_budget_bounds_live_holograms_under_a_flood() {
    let b = TempBudget::new(MAX_TEMP_HOLOGRAMS);
    let mut shown = 0;
    // 1000 hits in a second while nothing has expired yet.
    for _ in 0..1000 {
        if b.try_acquire() {
            shown += 1;
        }
    }
    assert_eq!(shown, MAX_TEMP_HOLOGRAMS);
    assert_eq!(b.live(), MAX_TEMP_HOLOGRAMS);
    // Expiry frees slots again.
    for _ in 0..10 {
        b.release();
    }
    assert_eq!(b.live(), MAX_TEMP_HOLOGRAMS - 10);
    assert!((0..20).filter(|_| b.try_acquire()).count() == 10);
}

#[test]
fn temp_budget_never_goes_below_zero_and_is_thread_safe() {
    let b = TempBudget::new(10);
    b.release();
    b.release();
    assert_eq!(b.live(), 0);
    let b = std::sync::Arc::new(TempBudget::new(100));
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let b = b.clone();
            std::thread::spawn(move || (0..1000).filter(|_| b.try_acquire()).count())
        })
        .collect();
    let total: usize = handles.into_iter().map(|h| h.join().unwrap()).sum();
    assert_eq!(total, 100);
    assert_eq!(b.live(), 100);
    assert!(!TempBudget::new(0).try_acquire());
}

#[test]
fn global_budget_is_the_documented_limit() {
    assert_eq!(MAX_TEMP_HOLOGRAMS, 256);
    assert!(temp_budget().live() <= MAX_TEMP_HOLOGRAMS);
}

#[test]
fn feature_set_lookup_with_odd_names() {
    let set = FeatureSet::new(&Config::default());
    for n in [
        "",
        " ",
        "damage",
        "damage_display\0",
        "DAMAGE_DISPLAY ",
        "healing-display",
    ] {
        let found = set.get(n).is_some();
        assert_eq!(
            found,
            n.trim().eq_ignore_ascii_case("damage_display"),
            "{n:?}"
        );
    }
    assert!(set.get("  Healing_Display\t").is_some());
}

#[test]
fn feature_switch_returns_the_previous_state() {
    let set = FeatureSet::new(&Config::default());
    let f = &set.damage;
    let before = f.enabled();
    assert_eq!(f.set_enabled(!before), before);
    assert_eq!(f.set_enabled(!before), !before);
    f.reload(&Config::default());
    assert_eq!(f.enabled(), Config::default().damage_display.enabled);
}

// ---- update checker ------------------------------------------------------------------

#[test]
fn versions_with_hostile_text() {
    for v in [
        "",
        " ",
        "v",
        "1.",
        ".1",
        "1..2",
        "1.2.3.4.5.6.7.8.9",
        "99999999999999999999.0",
        "-",
        "1.0.0-",
        "+",
        "1.0.0+",
        "\0",
        "1.0\n.0",
        "\u{ff11}.0",
        "1.0.0-\u{1f600}",
    ] {
        let _ = Version::parse(v);
        let _ = is_newer("1.0.0", v);
        let _ = is_newer(v, "1.0.0");
    }
    assert!(!is_newer("1.0.0", "99999999999999999999.0"));
    assert!(!is_newer("99999999999999999999.0", "1.0.0"));
    assert!(is_newer("1.0.0", "1.0.0.1"));
    assert!(!is_newer("1.0.0.1", "1.0.0"));
}

#[test]
fn tag_name_with_hostile_json() {
    for j in [
        "\"tag_name\"",
        "\"tag_name\":",
        "\"tag_name\":\"",
        "\"tag_name\":\"\\",
        "\"tag_name\"  :  \"v1\"",
        "{\"tag_name\":\"\u{1f600}\"}",
        "{\"tag_name\":\"a\\u0041\"}",
    ] {
        let _ = tag_name(j);
    }
    assert_eq!(tag_name("\"tag_name\"  :  \"v1\"").as_deref(), Some("v1"));
    assert_eq!(
        tag_name(&format!("{{\"tag_name\":\"{}", "a".repeat(5_000_000))),
        None
    );
}

#[test]
fn only_version_characters_reach_the_log_and_the_chat() {
    for tag in [
        "9.9.9-&cHACKED",
        "9.9.9-\u{a7}4x",
        "9.9.9-a\\nb",
        "9.9.9-\u{1b}[31m",
        "9.9.9-<click:run_command:/op>",
        "9.9.9-a b",
        "9.9.9-%dh_count%",
        "9.9.9-{player}",
    ] {
        let json = format!("{{\"tag_name\":\"{}\"}}", tag.replace('\\', "\\\\"));
        assert_eq!(newer_release("1.0.0", &json), None, "{tag}");
    }
    assert_eq!(
        newer_release("1.0.0", "{\"tag_name\":\"v9.9.9-rc.1+build_5\"}").as_deref(),
        Some("9.9.9-rc.1+build_5")
    );
}

#[test]
fn update_urls_have_no_user_data() {
    let u = update::latest_release_url();
    assert!(u.starts_with("https://"));
    assert!(u.chars().all(|c| c.is_ascii_graphic()));
    assert!(!u.contains(' ') && !u.contains('\'') && !u.contains('"') && !u.contains('`'));
    assert!(update::releases_page().starts_with("https://"));
}

#[test]
fn the_update_checker_is_opt_in() {
    assert!(!Config::default().update_checker);
    let (c, _) = Config::from_yaml("update-checker: maybe\n");
    assert!(!c.update_checker);
    let (c, _) = Config::from_yaml("update-checker: 'false'\n");
    assert!(!c.update_checker);
    let (c, _) = Config::from_yaml("");
    assert!(!c.update_checker);
}

// ---- profiler -------------------------------------------------------------------------------

mod profiler_edges {
    use crate::features::profiler::{Profiler, Timer, group_digits, metrics};

    #[test]
    fn digits_and_extremes() {
        assert_eq!(group_digits(0), "0");
        assert_eq!(group_digits(u64::MAX), "18,446,744,073,709,551,615");
    }

    #[test]
    fn a_stopped_profiler_records_nothing_and_creates_no_timer() {
        let p = Profiler::default();
        drop(p.start_timer("x"));
        p.increment("x");
        assert!(p.timer("x").is_none());
        assert!(p.timer_names().is_empty());
        p.start();
        drop(p.start_timer("x"));
        p.increment("y");
        assert_eq!(p.timer("x").unwrap().count(), 1);
        assert_eq!(p.timer("y").unwrap().count(), 1);
        p.stop();
        drop(p.start_timer("x"));
        assert_eq!(p.timer("x").unwrap().count(), 1);
    }

    #[test]
    fn a_handle_started_while_on_still_records_after_stop() {
        let p = Profiler::default();
        p.start();
        let h = p.start_timer(metrics::RENDER_DIFF);
        p.stop();
        drop(h);
        assert_eq!(p.timer(metrics::RENDER_DIFF).unwrap().count(), 1);
    }

    #[test]
    fn timers_survive_extreme_measurements() {
        let p = Profiler::default();
        p.start();
        p.increment("t");
        let t = p.timer("t").unwrap();
        t.record(u64::MAX);
        t.record(u64::MAX);
        t.record(0);
        assert_eq!(t.count(), 4);
        assert_eq!(t.max(), u64::MAX);
        assert_eq!(t.min(), 0);
        let _ = t.avg();
        for q in [
            0.0,
            50.0,
            99.9,
            100.0,
            1000.0,
            -5.0,
            f64::NAN,
            f64::INFINITY,
        ] {
            let _ = t.percentile(q);
        }
        assert!(!t.detail_lines().is_empty());
        t.reset();
        assert_eq!((t.count(), t.min(), t.max(), t.avg()), (0, 0, 0, 0));
    }

    #[test]
    fn an_empty_timer_reports_without_dividing_by_zero() {
        let p = Profiler::default();
        p.start();
        p.increment("e");
        p.reset();
        let lines = p.timer("e").unwrap().detail_lines();
        assert!(lines.iter().any(|l| l.contains("Count: 0")));
        assert!(p.stats_lines().len() >= 4);
        let _ = Timer::name;
    }

    #[test]
    fn concurrent_recording_keeps_the_count() {
        let p = std::sync::Arc::new(Profiler::default());
        p.start();
        let hs: Vec<_> = (0..8)
            .map(|_| {
                let p = p.clone();
                std::thread::spawn(move || (0..1000).for_each(|_| p.increment("c")))
            })
            .collect();
        hs.into_iter().for_each(|h| h.join().unwrap());
        assert_eq!(p.timer("c").unwrap().count(), 8000);
    }
}
