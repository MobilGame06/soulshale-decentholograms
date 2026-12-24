//! Visibility: decides, for every (hologram, player) pair, show or hide.
//!
//! Rules (FEATURES 10, 11): a hologram is shown when it is enabled, the player is not in its
//! hide list, the default state is visible or the player is in its show list, the player has the
//! hologram permission, and the player is in the same world within the display range.

use std::collections::HashSet;

use crate::model::{Hologram, PlayerId, Vec3};

/// Per-hologram viewer lists (the API's `defaultVisibleState`, show and hide players).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewerRules {
    /// Visible to everybody unless hidden.
    pub default_visible: bool,
    /// Players that see it even when the default is hidden.
    pub show: HashSet<PlayerId>,
    /// Players that never see it.
    pub hide: HashSet<PlayerId>,
}

impl Default for ViewerRules {
    fn default() -> Self {
        Self {
            default_visible: true,
            show: HashSet::new(),
            hide: HashSet::new(),
        }
    }
}

impl ViewerRules {
    /// Whether the lists allow the player (permission and range are checked separately).
    #[must_use]
    pub fn allows(&self, player: PlayerId) -> bool {
        !self.hide.contains(&player) && (self.default_visible || self.show.contains(&player))
    }
}

/// A player as the pass sees them (taken from `Player::positions()` in one call per pass).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerSnapshot {
    /// Identity.
    pub id: PlayerId,
    /// World name.
    pub world: String,
    /// Position.
    pub pos: Vec3,
}

/// Permission checks, cached per pass by the caller.
pub trait PermissionCheck {
    /// Whether `player` has the node (see `perms::has` for the admin/group expansion rules).
    fn has(&self, player: PlayerId, node: &str) -> bool;
}

impl<F: Fn(PlayerId, &str) -> bool> PermissionCheck for F {
    fn has(&self, player: PlayerId, node: &str) -> bool {
        self(player, node)
    }
}

/// Whether `pos` is within `range` blocks of `center` (squared 3D distance).
#[must_use]
pub fn in_range(center: Vec3, pos: Vec3, range: u32) -> bool {
    let r = f64::from(range);
    center.distance_squared(&pos) <= r * r
}

/// Whether the player should see the hologram now.
#[must_use]
pub fn should_show(
    h: &Hologram,
    rules: &ViewerRules,
    p: &PlayerSnapshot,
    perms: &dyn PermissionCheck,
) -> bool {
    h.enabled
        && p.world == h.location.world
        && rules.allows(p.id)
        && in_range(h.location.pos(), p.pos, h.display_range)
        && h.permission
            .as_deref()
            .is_none_or(|node| perms.has(p.id, node))
}

/// Wraps a permission function with a per-pass cache: each (player, node) pair is asked once.
///
/// Build one per pass; it is not shared between threads.
pub struct CachedPerms<'a> {
    inner: &'a (dyn Fn(PlayerId, &str) -> bool + Send + Sync),
    cache: std::cell::RefCell<std::collections::HashMap<(PlayerId, String), bool>>,
}

impl<'a> CachedPerms<'a> {
    /// A cache over `inner`.
    #[must_use]
    pub fn new(inner: &'a (dyn Fn(PlayerId, &str) -> bool + Send + Sync)) -> Self {
        Self {
            inner,
            cache: std::cell::RefCell::new(std::collections::HashMap::new()),
        }
    }

    /// Number of distinct questions asked so far (tests, statistics).
    #[must_use]
    pub fn asked(&self) -> usize {
        self.cache.borrow().len()
    }
}

impl PermissionCheck for CachedPerms<'_> {
    fn has(&self, player: PlayerId, node: &str) -> bool {
        let key = (player, node.to_owned());
        if let Some(v) = self.cache.borrow().get(&key) {
            return *v;
        }
        let v = (self.inner)(player, node);
        self.cache.borrow_mut().insert(key, v);
        v
    }
}

/// The holograms of `world` within `distance` blocks of `pos`, nearest first, with their
/// distance (`/dh hologram near`). Names break ties so the order is stable.
#[must_use]
pub fn holograms_near<'a>(
    holograms: impl IntoIterator<Item = &'a Hologram>,
    world: &str,
    pos: Vec3,
    distance: f64,
) -> Vec<(String, f64)> {
    if !distance.is_finite() || distance < 0.0 {
        return Vec::new();
    }
    let limit = distance * distance;
    let mut out: Vec<(String, f64)> = holograms
        .into_iter()
        .filter(|h| h.location.world == world)
        .filter_map(|h| {
            let d2 = h.location.pos().distance_squared(&pos);
            (d2 <= limit).then(|| (h.name.clone(), d2.sqrt()))
        })
        .collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    out
}

/// One change the pass wants executed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Spawn the hologram for the player.
    Show,
    /// Remove it from the player.
    Hide,
}

/// A planned change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Planned {
    /// Hologram name.
    pub hologram: String,
    /// The player.
    pub viewer: PlayerId,
    /// What to do.
    pub change: Change,
}

/// Plans one visibility pass: compares what should be visible with what is (`is_shown`) and
/// returns only the differences, holograms in the order given, players in the order given.
///
/// `rules` is looked up per hologram name; holograms without an entry use the defaults.
pub fn plan_pass<'a>(
    holograms: impl IntoIterator<Item = &'a Hologram>,
    rules: &dyn Fn(&str) -> ViewerRules,
    players: &[PlayerSnapshot],
    perms: &dyn PermissionCheck,
    is_shown: &dyn Fn(&str, PlayerId) -> bool,
) -> Vec<Planned> {
    let mut out = Vec::new();
    for h in holograms {
        let r = rules(&h.name);
        for p in players {
            let want = should_show(h, &r, p, perms);
            let have = is_shown(&h.name, p.id);
            let change = match (want, have) {
                (true, false) => Change::Show,
                (false, true) => Change::Hide,
                _ => continue,
            };
            out.push(Planned {
                hologram: h.name.clone(),
                viewer: p.id,
                change,
            });
        }
    }
    out
}

/// Events that force an immediate re-sync of one player (the adapter maps SDK events to these).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResyncReason {
    /// The player joined.
    Join,
    /// The player respawned (the client dropped its entities).
    Respawn,
    /// The player changed world.
    ChangeWorld,
    /// The player teleported (only used with `update-visibility-on-teleport`).
    Teleport,
}

/// Whether a reason must forget all sessions of the player first (the client lost the entities)
/// instead of just running a pass.
#[must_use]
pub fn forgets_sessions(reason: ResyncReason, update_visibility_on_teleport: bool) -> bool {
    match reason {
        ResyncReason::Join | ResyncReason::Respawn | ResyncReason::ChangeWorld => true,
        ResyncReason::Teleport => update_visibility_on_teleport,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Defaults;
    use crate::model::Location;

    fn holo(name: &str) -> Hologram {
        Hologram::new(
            name,
            Location::new("w", 0.0, 64.0, 0.0),
            &Defaults::default(),
        )
    }

    fn player(id: u128, world: &str, x: f64) -> PlayerSnapshot {
        PlayerSnapshot {
            id: PlayerId(id),
            world: world.into(),
            pos: Vec3::new(x, 64.0, 0.0),
        }
    }

    fn allow(_: PlayerId, _: &str) -> bool {
        true
    }

    #[test]
    fn range_and_world() {
        let h = holo("a");
        let r = ViewerRules::default();
        assert!(should_show(&h, &r, &player(1, "w", 48.0), &allow));
        assert!(!should_show(&h, &r, &player(1, "w", 48.1), &allow));
        assert!(!should_show(&h, &r, &player(1, "other", 1.0), &allow));
    }

    #[test]
    fn disabled_and_lists() {
        let mut h = holo("a");
        let mut r = ViewerRules::default();
        r.hide.insert(PlayerId(1));
        assert!(!should_show(&h, &r, &player(1, "w", 1.0), &allow));
        assert!(should_show(&h, &r, &player(2, "w", 1.0), &allow));
        r.default_visible = false;
        assert!(!should_show(&h, &r, &player(2, "w", 1.0), &allow));
        r.show.insert(PlayerId(2));
        assert!(should_show(&h, &r, &player(2, "w", 1.0), &allow));
        h.enabled = false;
        assert!(!should_show(&h, &r, &player(2, "w", 1.0), &allow));
    }

    #[test]
    fn permission_is_required_only_when_set() {
        let mut h = holo("a");
        let r = ViewerRules::default();
        let only_two = |p: PlayerId, n: &str| p == PlayerId(2) && n == "vip";
        assert!(should_show(&h, &r, &player(1, "w", 1.0), &only_two));
        h.permission = Some("vip".into());
        assert!(!should_show(&h, &r, &player(1, "w", 1.0), &only_two));
        assert!(should_show(&h, &r, &player(2, "w", 1.0), &only_two));
    }

    #[test]
    fn plan_contains_only_differences() {
        let hs = [holo("a"), holo("b")];
        let players = [player(1, "w", 1.0), player(2, "w", 100.0)];
        let shown =
            |h: &str, p: PlayerId| (h == "a" && p == PlayerId(2)) || (h == "b" && p == PlayerId(1));
        let plan = plan_pass(&hs, &|_| ViewerRules::default(), &players, &allow, &shown);
        assert_eq!(
            plan,
            vec![
                Planned {
                    hologram: "a".into(),
                    viewer: PlayerId(1),
                    change: Change::Show
                },
                Planned {
                    hologram: "a".into(),
                    viewer: PlayerId(2),
                    change: Change::Hide
                },
            ]
        );
    }

    #[test]
    fn resync_reasons() {
        assert!(forgets_sessions(ResyncReason::Respawn, false));
        assert!(!forgets_sessions(ResyncReason::Teleport, false));
        assert!(forgets_sessions(ResyncReason::Teleport, true));
    }

    #[test]
    fn cached_perms_ask_once_per_pair() {
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let f = |_: PlayerId, n: &str| {
            calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            n == "yes"
        };
        let c = CachedPerms::new(&f);
        assert!(c.has(PlayerId(1), "yes"));
        assert!(c.has(PlayerId(1), "yes"));
        assert!(!c.has(PlayerId(1), "no"));
        assert!(c.has(PlayerId(2), "yes"));
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 3);
        assert_eq!(c.asked(), 3);
    }

    #[test]
    fn near_lists_sorted_by_distance_and_world() {
        let mut a = holo("a");
        a.location = Location::new("w", 3.0, 64.0, 0.0);
        let mut b = holo("b");
        b.location = Location::new("w", 1.0, 64.0, 0.0);
        let mut c = holo("c");
        c.location = Location::new("w", 1.0, 64.0, 0.0);
        let mut far = holo("far");
        far.location = Location::new("w", 50.0, 64.0, 0.0);
        let mut other = holo("other");
        other.location = Location::new("nether", 1.0, 64.0, 0.0);
        let all = [a, b, c, far, other];
        let near = holograms_near(&all, "w", Vec3::new(0.0, 64.0, 0.0), 5.0);
        let names: Vec<_> = near.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, vec!["b", "c", "a"]);
        assert!((near[0].1 - 1.0).abs() < 1e-9);
        // The boundary is inclusive.
        assert_eq!(
            holograms_near(&all, "w", Vec3::new(0.0, 64.0, 0.0), 3.0).len(),
            3
        );
        assert!(holograms_near(&all, "w", Vec3::default(), f64::NAN).is_empty());
        assert!(holograms_near(&all, "w", Vec3::default(), -1.0).is_empty());
    }
}
