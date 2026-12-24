//! Tests of the display features: number format, show decisions, critical rule, final damage,
//! the temporary hologram and the runtime switches.

use super::*;
use crate::config::Config;

fn cfg() -> Config {
    Config::default()
}

fn player() -> Subject {
    Subject {
        is_player: true,
        is_living: true,
        is_armor_stand: false,
    }
}

fn mob() -> Subject {
    Subject {
        is_player: false,
        is_living: true,
        is_armor_stand: false,
    }
}

#[test]
fn names() {
    assert!(is_feature("Damage_Display"));
    assert!(is_feature(" healing_display "));
    assert!(!is_feature("x"));
    assert!(!is_feature(""));
}

#[test]
fn numbers_follow_decimal_format_one_digit() {
    for (v, s) in [
        (4.0, "4"),
        (0.0, "0"),
        (3.456, "3.5"),
        (3.44, "3.4"),
        (0.5, "0.5"),
        (0.25, "0.2"),
        (0.35, "0.3"),
        (2.5, "2.5"),
        (20.0, "20"),
        (1234.56, "1234.6"),
        (0.04, "0"),
        (-0.04, "0"),
        (-1.5, "-1.5"),
        (f64::NAN, "0"),
        (f64::INFINITY, "0"),
        (1e15, "1000000000000000"),
    ] {
        assert_eq!(format_number(v), s, "{v}");
    }
}

#[test]
fn damage_text_table() {
    let c = cfg().damage_display;
    let zero = DisplayFeature {
        zero_damage: true,
        ..c.clone()
    };
    let no_players = DisplayFeature {
        players: false,
        ..c.clone()
    };
    let no_mobs = DisplayFeature {
        mobs: false,
        ..c.clone()
    };
    let stand = Subject {
        is_armor_stand: true,
        ..mob()
    };
    let item = Subject {
        is_living: false,
        ..mob()
    };
    for (cfg, damage, subject, crit, want) in [
        (&c, 4.0, player(), false, Some("&c4")),
        (&c, 4.5, mob(), false, Some("&c4.5")),
        (&c, 4.0, player(), true, Some("&4&lCrit!&4 4")),
        (&c, 0.0, player(), false, None),
        (&c, -3.0, player(), false, None),
        (&c, f64::NAN, player(), false, None),
        (&zero, 0.0, player(), false, Some("&c0")),
        (&zero, -2.0, mob(), false, Some("&c-2")),
        (&no_players, 4.0, player(), false, None),
        (&no_players, 4.0, mob(), false, Some("&c4")),
        (&no_mobs, 4.0, mob(), false, None),
        (&no_mobs, 4.0, player(), false, Some("&c4")),
        (&c, 4.0, stand, false, None),
        (&c, 4.0, item, false, None),
    ] {
        assert_eq!(
            damage_text(cfg, damage, &subject, crit).as_deref(),
            want,
            "{damage} {subject:?} {crit}"
        );
    }
}

#[test]
fn damage_text_without_the_token_and_with_it_twice() {
    let mut c = cfg().damage_display;
    c.appearance = "hit".into();
    assert_eq!(damage_text(&c, 2.0, &mob(), false).as_deref(), Some("hit"));
    c.appearance = "{damage}/{damage} {heal}".into();
    assert_eq!(
        damage_text(&c, 2.0, &mob(), false).as_deref(),
        Some("2/2 {heal}")
    );
    c.appearance = String::new();
    assert_eq!(damage_text(&c, 2.0, &mob(), false).as_deref(), Some(""));
}

#[test]
fn heal_text_table() {
    let c = cfg().healing_display;
    let no_mobs = DisplayFeature {
        mobs: false,
        ..c.clone()
    };
    for (cfg, heal, subject, full, want) in [
        (&c, 2.0, player(), false, Some("&a+ 2")),
        (&c, 0.5, mob(), false, Some("&a+ 0.5")),
        (&c, 0.0, player(), false, None),
        (&c, -1.0, player(), false, None),
        (&c, f64::NAN, player(), false, None),
        (&c, 2.0, player(), true, None),
        (&no_mobs, 2.0, mob(), false, None),
        (&no_mobs, 2.0, player(), false, Some("&a+ 2")),
    ] {
        assert_eq!(
            heal_text(cfg, heal, &subject, full).as_deref(),
            want,
            "{heal} {subject:?} {full}"
        );
    }
}

fn base_crit() -> CritState {
    CritState {
        fall_distance: 1.5,
        on_ground: false,
        in_vehicle: false,
        blind: false,
        on_climbable: false,
        slow_falling: false,
    }
}

#[test]
fn critical_rule() {
    assert!(is_critical(&base_crit()));
    for edit in [
        |s: &mut CritState| s.fall_distance = 0.0,
        |s: &mut CritState| s.fall_distance = -1.0,
        |s: &mut CritState| s.fall_distance = f64::NAN,
        |s: &mut CritState| s.fall_distance = f64::INFINITY,
        |s: &mut CritState| s.on_ground = true,
        |s: &mut CritState| s.in_vehicle = true,
        |s: &mut CritState| s.blind = true,
        |s: &mut CritState| s.on_climbable = true,
        |s: &mut CritState| s.slow_falling = true,
    ] {
        let mut s = base_crit();
        edit(&mut s);
        assert!(!is_critical(&s), "{s:?}");
    }
}

#[test]
fn effects_are_found_in_snbt() {
    let snbt = "{Health:20.0f,active_effects:[{id:\"minecraft:blindness\",duration:100}],x:1}";
    assert!(snbt_has_effect(snbt, "minecraft:blindness"));
    assert!(snbt_has_effect(snbt, "blindness"));
    assert!(!snbt_has_effect(snbt, "minecraft:slow_falling"));
    assert!(!snbt_has_effect("{Health:20.0f}", "minecraft:blindness"));
    assert!(!snbt_has_effect("", "minecraft:blindness"));
    // The name outside active_effects (an item name, say) does not count.
    assert!(!snbt_has_effect(
        "{Name:\"minecraft:blindness\",active_effects:[]}",
        "minecraft:blindness"
    ));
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

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn final_damage_without_modifiers_is_the_amount() {
    assert!(near(
        final_damage(&input(6.0), "minecraft:player_attack"),
        6.0
    ));
    assert!(near(final_damage(&input(0.0), "minecraft:generic"), 0.0));
    assert!(near(final_damage(&input(-4.0), "minecraft:generic"), 0.0));
    assert!(final_damage(&input(f32::NAN), "x").abs() < 1e-9);
}

#[test]
fn final_damage_armor() {
    // Full diamond: armor 20, toughness 8, 10 damage: reduction = max(4, 20 - 10/4) = 17.5.
    let i = DamageInput {
        armor: 20.0,
        toughness: 8.0,
        ..input(10.0)
    };
    assert!(near(
        final_damage(&i, "minecraft:mob_attack"),
        10.0 * (1.0 - 0.7)
    ));
    // Fall damage ignores armor.
    assert!(near(final_damage(&i, "minecraft:fall"), 10.0));
    assert!(near(final_damage(&i, "fall"), 10.0));
    // Armor 10 reduces 40 percent for small hits.
    let i = DamageInput {
        armor: 10.0,
        ..input(2.0)
    };
    assert!(near(final_damage(&i, "minecraft:mob_attack"), 2.0 * 0.64));
}

#[test]
fn final_damage_resistance_protection_absorption() {
    let i = DamageInput {
        resistance: 0,
        ..input(10.0)
    };
    assert!(near(final_damage(&i, "minecraft:mob_attack"), 8.0));
    assert!(near(final_damage(&i, "minecraft:generic_kill"), 10.0));
    let i = DamageInput {
        resistance: 4,
        ..input(10.0)
    };
    assert!(near(final_damage(&i, "minecraft:mob_attack"), 0.0));
    let i = DamageInput {
        resistance: 9,
        ..input(10.0)
    };
    assert!(near(final_damage(&i, "minecraft:mob_attack"), 0.0));
    let i = DamageInput {
        protection: 8.0,
        ..input(10.0)
    };
    assert!(near(final_damage(&i, "minecraft:mob_attack"), 6.8));
    let i = DamageInput {
        protection: 99.0,
        ..input(10.0)
    };
    assert!(near(final_damage(&i, "minecraft:mob_attack"), 2.0));
    let i = DamageInput {
        absorption: 4.0,
        ..input(10.0)
    };
    assert!(near(final_damage(&i, "minecraft:mob_attack"), 6.0));
    let i = DamageInput {
        absorption: 40.0,
        ..input(10.0)
    };
    assert!(near(final_damage(&i, "minecraft:mob_attack"), 0.0));
    let i = DamageInput {
        absorption: -5.0,
        armor: -3.0,
        ..input(10.0)
    };
    assert!(near(final_damage(&i, "minecraft:mob_attack"), 10.0));
}

#[test]
fn jitter_stays_in_range_and_is_deterministic() {
    let mut a = Jitter::new(42);
    let mut b = Jitter::new(42);
    let mut seen = std::collections::HashSet::new();
    for _ in 0..1000 {
        let x = a.next_offset();
        assert!((-0.5..0.5).contains(&x), "{x}");
        assert!(near(x, b.next_offset()));
        seen.insert(x.to_bits());
    }
    assert!(seen.len() > 990);
    let mut zero = Jitter::new(0);
    assert!(zero.next_unit() < 1.0);
    let mut max = Jitter::new(u64::MAX);
    assert!(max.next_unit() < 1.0);
}

#[test]
fn display_position_is_above_the_entity() {
    let mut j = Jitter::new(7);
    for _ in 0..200 {
        let p = display_position(Vec3::new(10.0, 64.0, -5.0), 0.5, &mut j);
        assert!((9.5..10.5).contains(&p.x));
        assert!((64.5 + 0.5 - 0.5..=65.5 + 0.5).contains(&p.y), "{}", p.y);
        assert!((-5.5..-4.5).contains(&p.z));
    }
}

#[test]
fn temp_names_are_unique_and_valid() {
    let a = next_temp_name();
    let b = next_temp_name();
    assert_ne!(a, b);
    assert!(a.starts_with(TEMP_PREFIX));
    assert!(crate::model::is_valid_name(&a));
}

#[test]
fn temp_hologram_is_one_unsaved_line() {
    let d = Defaults::default();
    let h = temp_hologram("dh_temp_1".into(), "w", Vec3::new(1.0, 2.0, 3.0), "&c4", &d);
    assert!(!h.persistent);
    assert_eq!(h.pages.len(), 1);
    assert_eq!(h.pages[0].lines.len(), 1);
    assert_eq!(h.pages[0].lines[0].content, "&c4");
    assert_eq!(h.location.world, "w");
    assert!(near(h.location.y, 2.0));
    assert!(h.enabled);
}

#[test]
fn feature_switches_and_reload() {
    let set = FeatureSet::new(&cfg());
    let d = set.get("Damage_Display").map(|f| f.name());
    assert_eq!(d, Some("damage_display"));
    assert!(set.get("nope").is_none());
    assert!(set.get("").is_none());
    assert_eq!(set.all().len(), FEATURE_NAMES.len());
    for (f, n) in set.all().iter().zip(FEATURE_NAMES) {
        assert_eq!(f.name(), n);
        assert!(!f.description().is_empty());
        assert!(!f.enabled());
    }
    assert!(!set.damage.set_enabled(true));
    assert!(set.damage.enabled());
    assert!(set.damage.set_enabled(true));
    assert!(!set.healing.enabled());

    let mut changed = cfg();
    changed.damage_display.enabled = false;
    changed.damage_display.appearance = "x {damage}".into();
    changed.healing_display.enabled = true;
    changed.healing_display.duration = 5;
    set.reload_all(&changed);
    assert!(!set.damage.enabled());
    assert!(set.healing.enabled());
    assert_eq!(set.damage.settings().appearance, "x {damage}");
    assert_eq!(set.healing.settings().duration, 5);
}

#[test]
fn a_config_with_the_feature_on_starts_enabled() {
    let (c, _) = Config::from_yaml("damage-display:\n  enabled: true\n");
    let set = FeatureSet::new(&c);
    assert!(set.damage.enabled());
    assert!(!set.healing.enabled());
}

#[test]
fn global_set_is_shared() {
    let a = global() as *const FeatureSet;
    let b = global() as *const FeatureSet;
    assert_eq!(a, b);
}

#[test]
fn config_file_fallback_without_a_folder() {
    // The data folder is process-wide and unset in unit tests: the fallback comes back.
    let mut c = cfg();
    c.click_cooldown = 9;
    if data_dir().is_none() {
        assert_eq!(read_config_file(&c).click_cooldown, 9);
        assert!(plugins_dir().is_none());
    }
}
