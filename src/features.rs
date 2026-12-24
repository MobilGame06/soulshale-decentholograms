//! Toggleable features (`/dh features`): damage and healing display, plus the pieces that belong
//! with them: the profiler (`features/profiler.rs`) and the update checker logic
//! (`features/update.rs`).
//!
//! Everything here is pure: the SDK adapter (`host/features.rs`) reads the entity state from
//! the events, hands plain values to the functions below and creates the temporary hologram.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{OnceLock, PoisonError, RwLock};

use crate::config::{Config, Defaults, DisplayFeature};
use crate::model::{Hologram, Location, Vec3};

pub mod profiler;
pub mod update;

/// Feature names as used by `/dh features`.
pub const FEATURE_NAMES: [&str; 2] = ["damage_display", "healing_display"];

/// A feature that can be switched at runtime.
pub trait Feature: Send + Sync {
    /// Unique name (`damage_display`).
    fn name(&self) -> &'static str;
    /// One-line description for `/dh features info`.
    fn description(&self) -> &'static str;
    /// Whether it is currently enabled.
    fn enabled(&self) -> bool;
    /// Enables or disables it; returns the previous state.
    fn set_enabled(&self, on: bool) -> bool;
    /// Re-reads its config section.
    fn reload(&self, config: &crate::config::Config);
}

/// Whether `name` names a feature (ignores case).
#[must_use]
pub fn is_feature(name: &str) -> bool {
    FEATURE_NAMES
        .iter()
        .any(|n| n.eq_ignore_ascii_case(name.trim()))
}

/// Formats `{damage}` / `{heal}` numbers like the original (`DecimalFormat("#.#")`): at most one
/// decimal, rounded half to even on the exact value, no trailing `.0`.
#[must_use]
pub fn format_number(v: f64) -> String {
    if !v.is_finite() {
        return "0".to_owned();
    }
    // Rust formats the exact binary value and breaks exact ties to even, like Java's HALF_EVEN.
    let text = format!("{v:.1}");
    let text = text.strip_suffix(".0").unwrap_or(&text);
    if text == "-0" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

// ---------------------------------------------------------------------------------------------
// Where the plugin lives on disk (set once by the adapter; the pure code only reads it).

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Records the plugin's data folder (`plugins/<id>`). Later calls are ignored.
pub fn set_data_dir(dir: PathBuf) {
    let _ = DATA_DIR.set(dir);
}

/// The plugin's data folder, when the adapter has recorded it.
#[must_use]
pub fn data_dir() -> Option<&'static Path> {
    DATA_DIR.get().map(PathBuf::as_path)
}

/// The server's `plugins` folder (the parent of the data folder): where `/dh convert` looks for
/// the other plugins' files.
#[must_use]
pub fn plugins_dir() -> Option<&'static Path> {
    data_dir().and_then(Path::parent)
}

// ---------------------------------------------------------------------------------------------
// The two features.

/// Which of the two display features.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayKind {
    /// `damage_display`.
    Damage,
    /// `healing_display`.
    Healing,
}

/// One display feature: its switch and its settings (both change at runtime).
#[derive(Debug)]
pub struct DisplayFeatureState {
    kind: DisplayKind,
    enabled: AtomicBool,
    settings: RwLock<DisplayFeature>,
}

impl DisplayFeatureState {
    /// A feature with the settings of `config`.
    #[must_use]
    pub fn new(kind: DisplayKind, config: &Config) -> Self {
        let settings = Self::section(kind, config).clone();
        Self {
            kind,
            enabled: AtomicBool::new(settings.enabled),
            settings: RwLock::new(settings),
        }
    }

    fn section(kind: DisplayKind, config: &Config) -> &DisplayFeature {
        match kind {
            DisplayKind::Damage => &config.damage_display,
            DisplayKind::Healing => &config.healing_display,
        }
    }

    /// A copy of the current settings.
    #[must_use]
    pub fn settings(&self) -> DisplayFeature {
        self.settings
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Feature for DisplayFeatureState {
    fn name(&self) -> &'static str {
        match self.kind {
            DisplayKind::Damage => "damage_display",
            DisplayKind::Healing => "healing_display",
        }
    }

    fn description(&self) -> &'static str {
        match self.kind {
            DisplayKind::Damage => "Spawn a temporary hologram displaying damage.",
            DisplayKind::Healing => "Spawn a temporary hologram displaying heals.",
        }
    }

    fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    fn set_enabled(&self, on: bool) -> bool {
        self.enabled.swap(on, Ordering::Relaxed)
    }

    fn reload(&self, config: &Config) {
        let fresh = Self::section(self.kind, config).clone();
        self.enabled.store(fresh.enabled, Ordering::Relaxed);
        *self
            .settings
            .write()
            .unwrap_or_else(PoisonError::into_inner) = fresh;
    }
}

/// Both features.
#[derive(Debug)]
pub struct FeatureSet {
    /// `damage_display`.
    pub damage: DisplayFeatureState,
    /// `healing_display`.
    pub healing: DisplayFeatureState,
}

impl FeatureSet {
    /// Both features with the settings of `config`.
    #[must_use]
    pub fn new(config: &Config) -> Self {
        Self {
            damage: DisplayFeatureState::new(DisplayKind::Damage, config),
            healing: DisplayFeatureState::new(DisplayKind::Healing, config),
        }
    }

    /// All features in `/dh features list` order.
    #[must_use]
    pub fn all(&self) -> [&dyn Feature; 2] {
        [&self.damage, &self.healing]
    }

    /// A feature by name (ignores case).
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&dyn Feature> {
        let name = name.trim();
        self.all()
            .into_iter()
            .find(|f| f.name().eq_ignore_ascii_case(name))
    }

    /// Re-reads both sections of `config`.
    pub fn reload_all(&self, config: &Config) {
        for f in self.all() {
            f.reload(config);
        }
    }
}

static GLOBAL: OnceLock<FeatureSet> = OnceLock::new();

/// The process-wide feature set (the event handlers and the command read the same one). Starts
/// with the default config; the adapter calls [`FeatureSet::reload_all`] with the loaded one.
#[must_use]
pub fn global() -> &'static FeatureSet {
    GLOBAL.get_or_init(|| FeatureSet::new(&Config::default()))
}

/// Re-reads `config.yml` from the data folder (the original re-reads its file on
/// `/dh features reload`); `fallback` is used when the folder is unknown or unreadable.
#[must_use]
pub fn read_config_file(fallback: &Config) -> Config {
    let Some(dir) = data_dir() else {
        return fallback.clone();
    };
    match crate::store::repo::read_text(&dir.join("config.yml")) {
        Ok(text) => Config::from_yaml(&text).0,
        Err(_) => fallback.clone(),
    }
}

// ---------------------------------------------------------------------------------------------
// Decisions of the damage display.

/// What the event says about the damaged or healed entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Subject {
    /// A player (otherwise a mob).
    pub is_player: bool,
    /// A living entity (has health). Everything else is ignored.
    pub is_living: bool,
    /// An armor stand: ignored like the original.
    pub is_armor_stand: bool,
}

impl Subject {
    fn allowed(&self, cfg: &DisplayFeature) -> bool {
        if !self.is_living || self.is_armor_stand {
            return false;
        }
        if self.is_player {
            cfg.players
        } else {
            cfg.mobs
        }
    }
}

/// The text of a damage display, or `None` when nothing is shown.
#[must_use]
pub fn damage_text(
    cfg: &DisplayFeature,
    damage: f64,
    subject: &Subject,
    critical: bool,
) -> Option<String> {
    if damage.is_nan() || (damage <= 0.0 && !cfg.zero_damage) {
        return None;
    }
    if !subject.allowed(cfg) {
        return None;
    }
    let appearance = if critical {
        &cfg.critical_appearance
    } else {
        &cfg.appearance
    };
    Some(appearance.replace("{damage}", &format_number(damage)))
}

/// The text of a healing display, or `None` when nothing is shown. `at_full_health` is the
/// state before the heal (the original ignores heals of entities that are already full).
#[must_use]
pub fn heal_text(
    cfg: &DisplayFeature,
    heal: f64,
    subject: &Subject,
    at_full_health: bool,
) -> Option<String> {
    if heal.is_nan() || heal <= 0.0 || at_full_health {
        return None;
    }
    if !subject.allowed(cfg) {
        return None;
    }
    Some(cfg.appearance.replace("{heal}", &format_number(heal)))
}

/// The state of a player that decides whether a hit is critical.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CritState {
    /// Blocks fallen.
    pub fall_distance: f64,
    /// Standing on the ground.
    pub on_ground: bool,
    /// Riding something.
    pub in_vehicle: bool,
    /// Has the Blindness effect.
    pub blind: bool,
    /// Stands in a ladder or a vine block.
    pub on_climbable: bool,
    /// Has the Slow Falling effect.
    pub slow_falling: bool,
}

/// The vanilla critical hit rule the original copies: falling, not on the ground, not riding, not
/// blind, not on a ladder or vine, not slow falling.
#[must_use]
pub fn is_critical(s: &CritState) -> bool {
    s.fall_distance.is_finite()
        && s.fall_distance > 0.0
        && !s.on_ground
        && !s.in_vehicle
        && !s.blind
        && !s.on_climbable
        && !s.slow_falling
}

/// Whether an effect id occurs in the `active_effects` part of an entity's SNBT.
#[must_use]
pub fn snbt_has_effect(snbt: &str, effect: &str) -> bool {
    let Some(at) = snbt.find("active_effects") else {
        return false;
    };
    let id = effect.strip_prefix("minecraft:").unwrap_or(effect);
    let rest = &snbt[at..];
    rest.contains(&format!("minecraft:{id}")) || rest.contains(&format!("\"{id}\""))
}

// ---------------------------------------------------------------------------------------------
// The damage the player sees.

/// What the damage event reports about the hit and the victim.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageInput {
    /// The damage of the event.
    pub amount: f32,
    /// Enchantment protection (before the cap of 20).
    pub protection: f32,
    /// Armour value.
    pub armor: f32,
    /// Armour toughness.
    pub toughness: f32,
    /// Resistance amplifier, `-1` for none.
    pub resistance: i32,
    /// Absorption hearts.
    pub absorption: f32,
}

/// Damage types armour does not reduce (approximation of the vanilla `bypasses_armor` tag).
const BYPASSES_ARMOR: &[&str] = &[
    "cramming",
    "drown",
    "dry_out",
    "ender_pearl",
    "fall",
    "fly_into_wall",
    "freeze",
    "generic_kill",
    "in_wall",
    "indirect_magic",
    "magic",
    "mace_smash",
    "on_fire",
    "out_of_world",
    "outside_border",
    "sonic_boom",
    "starve",
    "wither",
];

/// Damage types the Resistance effect does not reduce.
const BYPASSES_RESISTANCE: &[&str] = &["generic_kill", "out_of_world"];

fn short(damage_type: &str) -> &str {
    damage_type
        .strip_prefix("minecraft:")
        .unwrap_or(damage_type)
}

/// Whether armour reduces this damage type.
#[must_use]
pub fn armor_applies(damage_type: &str) -> bool {
    !BYPASSES_ARMOR.contains(&short(damage_type))
}

/// The damage after armour, Resistance, enchantments and absorption, like Bukkit's
/// `getFinalDamage`. The damage event fires before the server applies these, so they are
/// recomputed with the vanilla formulas from the values the event carries (an approximation:
/// the damage type tags are copied for the common types only).
#[must_use]
pub fn final_damage(i: &DamageInput, damage_type: &str) -> f64 {
    let mut d = f64::from(i.amount);
    if !d.is_finite() || d <= 0.0 {
        return d.max(0.0);
    }
    if armor_applies(damage_type) {
        let armor = f64::from(i.armor).max(0.0);
        let toughness = f64::from(i.toughness).max(0.0);
        let reduction = (armor / 5.0)
            .max(armor - d / (2.0 + toughness / 4.0))
            .clamp(0.0, 20.0);
        d *= 1.0 - reduction / 25.0;
    }
    if i.resistance >= 0 && !BYPASSES_RESISTANCE.contains(&short(damage_type)) {
        let level = f64::from(i.resistance.min(4) + 1);
        d *= ((25.0 - level * 5.0) / 25.0).max(0.0);
    }
    let protection = f64::from(i.protection);
    let protection = if protection.is_nan() {
        0.0
    } else {
        protection.clamp(0.0, 20.0)
    };
    d *= 1.0 - protection / 25.0;
    d - f64::from(i.absorption).max(0.0).min(d)
}

// ---------------------------------------------------------------------------------------------
// The temporary hologram.

/// Name prefix of temporary holograms the displays create.
pub const TEMP_PREFIX: &str = "dh_temp_";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A fresh, valid name for a temporary hologram.
#[must_use]
pub fn next_temp_name() -> String {
    format!(
        "{TEMP_PREFIX}{}",
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

/// The most temporary holograms alive at once. A flood of hits (a farm, a hostile client)
/// would otherwise create one hologram per hit for `duration` ticks; hits over the limit show
/// nothing.
pub const MAX_TEMP_HOLOGRAMS: usize = 256;

/// Counts the temporary holograms that are alive.
#[derive(Debug)]
pub struct TempBudget {
    live: AtomicUsize,
    limit: usize,
}

impl TempBudget {
    /// A budget of `limit` holograms.
    #[must_use]
    pub const fn new(limit: usize) -> Self {
        Self {
            live: AtomicUsize::new(0),
            limit,
        }
    }

    /// Takes one slot; `false` when all are taken.
    pub fn try_acquire(&self) -> bool {
        self.live
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < self.limit).then_some(n + 1)
            })
            .is_ok()
    }

    /// Gives a slot back (never below zero).
    pub fn release(&self) {
        let _ = self
            .live
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1));
    }

    /// Slots in use.
    #[must_use]
    pub fn live(&self) -> usize {
        self.live.load(Ordering::Acquire)
    }
}

static TEMP_BUDGET: TempBudget = TempBudget::new(MAX_TEMP_HOLOGRAMS);

/// The process-wide budget of the damage and healing displays.
#[must_use]
pub fn temp_budget() -> &'static TempBudget {
    &TEMP_BUDGET
}

/// A small deterministic random source (splitmix64) for the position jitter.
#[derive(Debug, Clone)]
pub struct Jitter(u64);

impl Jitter {
    /// A source with a seed.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// The next number in `[0, 1)`.
    pub fn next_unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    }

    /// The next offset in `[-0.5, 0.5)`.
    pub fn next_offset(&mut self) -> f64 {
        self.next_unit() - 0.5
    }
}

/// Where the line appears: one block above the entity plus the configured height, moved by a
/// random offset of up to half a block on every axis (`randomizeLocation` of the original).
#[must_use]
pub fn display_position(entity: Vec3, height: f64, jitter: &mut Jitter) -> Vec3 {
    Vec3::new(
        entity.x + jitter.next_offset(),
        entity.y + 1.0 + height + jitter.next_offset(),
        entity.z + jitter.next_offset(),
    )
}

/// The temporary hologram of a display: one line, never saved. `text` is the formatted
/// appearance (colour codes, placeholders and animations still work: the normal pipeline
/// renders it).
#[must_use]
pub fn temp_hologram(
    name: String,
    world: &str,
    pos: Vec3,
    text: &str,
    defaults: &Defaults,
) -> Hologram {
    let mut h = Hologram::new(name, Location::new(world, pos.x, pos.y, pos.z), defaults);
    if let Some(line) = h.pages.first_mut().and_then(|p| p.lines.first_mut()) {
        line.content = text.to_owned();
    }
    h.persistent = false;
    h
}

#[cfg(test)]
mod edge_e_features;
#[cfg(test)]
mod tests;
