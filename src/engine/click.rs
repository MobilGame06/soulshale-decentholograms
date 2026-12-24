//! Clicks: the entity index read by the packet listener, the cooldown, the validation plan and
//! the action chain.
//!
//! Flow (docs/ARCHITECTURE.md): the network-thread listener only looks the entity id up in the
//! [`ClickIndex`] (no plugin state), cancels the packet and hands a [`ClickRequest`] to a
//! scheduler task. That task calls [`plan_click`] and then [`run_chain`] with the adapter's
//! [`ActionExecutor`]. Nothing here calls the SDK.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, PoisonError, RwLock};

use crate::model::{Action, ClickType, Flag, Hologram, PlayerId, Vec3};
use crate::render::backend::EntityId;

pub mod exec;
pub mod input;

#[cfg(test)]
mod edge_e_click;

/// What a clickable entity id belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClickTarget {
    /// Hologram name.
    pub hologram: String,
    /// The page (0-based) the entity belongs to.
    pub page: usize,
    /// The viewer the entity was spawned for (an id is only valid for its viewer).
    pub viewer: PlayerId,
}

/// How many removed entity ids the index remembers (see [`ClickIndex::unregister`]).
pub const RETIRED_CAPACITY: usize = 4096;

/// What the index knows about an entity id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    /// A live clickable entity.
    Live(ClickTarget),
    /// An id that was a hologram entity a moment ago (the client clicked while the removal was
    /// on its way). The server does not know the id either.
    Retired,
    /// Not ours.
    Unknown,
}

#[derive(Debug, Default)]
struct IndexState {
    live: HashMap<EntityId, ClickTarget>,
    retired: HashSet<EntityId>,
    order: VecDeque<EntityId>,
}

/// Shared index of clickable entities. Cloning shares the table; reads take a read lock only.
///
/// Removed ids are remembered in a bounded ring ([`RETIRED_CAPACITY`]) so that a click that
/// races with a removal is still recognised as a hologram click and cancelled instead of
/// reaching the server with an id it does not know.
#[derive(Debug, Clone, Default)]
pub struct ClickIndex {
    inner: Arc<RwLock<IndexState>>,
}

impl ClickIndex {
    /// Registers entity ids for a target.
    pub fn register(&self, ids: &[EntityId], target: &ClickTarget) {
        let mut m = self.inner.write().unwrap_or_else(PoisonError::into_inner);
        for id in ids {
            m.retired.remove(id);
            m.live.insert(*id, target.clone());
        }
    }

    /// Removes entity ids; they are remembered as retired.
    pub fn unregister(&self, ids: &[EntityId]) {
        let mut m = self.inner.write().unwrap_or_else(PoisonError::into_inner);
        for id in ids {
            if m.live.remove(id).is_some() && m.retired.insert(*id) {
                m.order.push_back(*id);
                if m.order.len() > RETIRED_CAPACITY
                    && let Some(old) = m.order.pop_front()
                {
                    m.retired.remove(&old);
                }
            }
        }
    }

    /// Looks a live id up.
    #[must_use]
    pub fn lookup(&self, id: EntityId) -> Option<ClickTarget> {
        self.inner
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .live
            .get(&id)
            .cloned()
    }

    /// Classifies an id: live, recently removed or unknown.
    #[must_use]
    pub fn classify(&self, id: EntityId) -> Lookup {
        let m = self.inner.read().unwrap_or_else(PoisonError::into_inner);
        if let Some(t) = m.live.get(&id) {
            Lookup::Live(t.clone())
        } else if m.retired.contains(&id) {
            Lookup::Retired
        } else {
            Lookup::Unknown
        }
    }

    /// Number of live clickable entities.
    #[must_use]
    pub fn len(&self) -> usize {
        self.inner
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .live
            .len()
    }

    /// Whether no entity is live.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether the index knows no id at all (nothing live, nothing retired): the listener can
    /// skip decoding packets.
    #[must_use]
    pub fn is_idle(&self) -> bool {
        let m = self.inner.read().unwrap_or_else(PoisonError::into_inner);
        m.live.is_empty() && m.retired.is_empty()
    }
}

/// Per-player click cooldown in ticks.
#[derive(Debug, Default)]
pub struct ClickCooldown {
    last: HashMap<PlayerId, u64>,
}

impl ClickCooldown {
    /// Whether the player may click at `now` (at least `cooldown` ticks since the last handled
    /// click).
    #[must_use]
    pub fn ready(&self, player: PlayerId, now: u64, cooldown: u32) -> bool {
        self.last
            .get(&player)
            .is_none_or(|last| now.saturating_sub(*last) >= u64::from(cooldown))
    }

    /// Records a handled click.
    pub fn mark(&mut self, player: PlayerId, now: u64) {
        self.last.insert(player, now);
    }

    /// Forgets a player (quit).
    pub fn forget(&mut self, player: PlayerId) {
        self.last.remove(&player);
    }
}

/// A click as the adapter reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct ClickRequest {
    /// Who clicked.
    pub viewer: PlayerId,
    /// The entity id the client sent.
    pub entity_id: EntityId,
    /// Button and sneak state.
    pub click: ClickType,
    /// Current tick.
    pub tick: u64,
    /// The viewer's world.
    pub world: String,
    /// The viewer's position.
    pub pos: Vec3,
}

/// Why a click was ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    /// The entity is not a hologram entity of this viewer.
    UnknownEntity,
    /// Within the cooldown.
    Cooldown,
    /// The viewer is in another world than the hologram.
    WrongWorld,
    /// More than 5 blocks away in X or Z (anti entity-id exploit).
    TooFar,
    /// The viewer is on another page than the entity's.
    WrongPage,
}

/// The outcome of validation.
#[derive(Debug, Clone, PartialEq)]
pub enum ClickPlan {
    /// Accepted. The caller fires the cancellable click event; unless it is cancelled and unless
    /// `actions` is empty (flag `DISABLE_ACTIONS` or none stored) it runs `actions`.
    Accepted {
        /// Actions to run for this click type, empty when disabled.
        actions: Vec<Action>,
    },
    /// Ignored.
    Rejected(Rejection),
}

/// Maximum distance in X and Z between the viewer and the hologram for a click.
pub const MAX_CLICK_DISTANCE: f64 = 5.0;

/// Validates a click (FEATURES 9) and selects the actions. Marks the cooldown on acceptance.
pub fn plan_click(
    req: &ClickRequest,
    target: &ClickTarget,
    hologram: &Hologram,
    viewer_page: usize,
    cooldown: &mut ClickCooldown,
    cooldown_ticks: u32,
) -> ClickPlan {
    if target.viewer != req.viewer {
        return ClickPlan::Rejected(Rejection::UnknownEntity);
    }
    if !cooldown.ready(req.viewer, req.tick, cooldown_ticks) {
        return ClickPlan::Rejected(Rejection::Cooldown);
    }
    if req.world != hologram.location.world {
        return ClickPlan::Rejected(Rejection::WrongWorld);
    }
    // Written so that a NaN position is "too far" instead of "not greater than".
    let within = (req.pos.x - hologram.location.x).abs() <= MAX_CLICK_DISTANCE
        && (req.pos.z - hologram.location.z).abs() <= MAX_CLICK_DISTANCE;
    if !within {
        return ClickPlan::Rejected(Rejection::TooFar);
    }
    if target.page != viewer_page {
        return ClickPlan::Rejected(Rejection::WrongPage);
    }
    cooldown.mark(req.viewer, req.tick);
    let actions = match hologram.page(viewer_page) {
        Some(page)
            if !hologram.flags.contains(Flag::DisableActions)
                && !page.flags.contains(Flag::DisableActions) =>
        {
            page.actions.get(&req.click).cloned().unwrap_or_default()
        }
        _ => Vec::new(),
    };
    ClickPlan::Accepted { actions }
}

/// The result of one action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionOutcome {
    /// Run the next action.
    Continue,
    /// Stop the chain (`PERMISSION` without the node, failed `TELEPORT`).
    Stop,
    /// The action failed for a technical reason; the chain continues, the message is logged.
    Failed(String),
}

/// Executes single actions. The SDK adapter implements it (WP5): message, command, console,
/// connect, teleport, sound, permission and the page actions (which call the engine).
pub trait ActionExecutor {
    /// Runs one action for the clicker.
    fn execute(&self, viewer: PlayerId, hologram: &str, action: &Action) -> ActionOutcome;
}

/// Runs the actions in order until one says [`ActionOutcome::Stop`]. Returns how many ran and
/// the failure messages.
pub fn run_chain(
    actions: &[Action],
    viewer: PlayerId,
    hologram: &str,
    exec: &dyn ActionExecutor,
) -> (usize, Vec<String>) {
    let mut failures = Vec::new();
    let mut ran = 0;
    for a in actions {
        ran += 1;
        match exec.execute(viewer, hologram, a) {
            ActionOutcome::Continue => {}
            ActionOutcome::Stop => break,
            ActionOutcome::Failed(m) => failures.push(m),
        }
    }
    (ran, failures)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Defaults;
    use crate::model::Location;
    use std::cell::RefCell;

    fn holo() -> Hologram {
        let mut h = Hologram::new(
            "h",
            Location::new("w", 0.0, 64.0, 0.0),
            &Defaults::default(),
        );
        h.pages[0].actions.insert(
            ClickType::Left,
            vec![Action::Message("hi".into()), Action::None],
        );
        h
    }

    fn req(tick: u64, x: f64) -> ClickRequest {
        ClickRequest {
            viewer: PlayerId(1),
            entity_id: 10,
            click: ClickType::Left,
            tick,
            world: "w".into(),
            pos: Vec3::new(x, 64.0, 0.0),
        }
    }

    fn target(page: usize) -> ClickTarget {
        ClickTarget {
            hologram: "h".into(),
            page,
            viewer: PlayerId(1),
        }
    }

    #[test]
    fn index_registers_and_unregisters() {
        let i = ClickIndex::default();
        let j = i.clone();
        i.register(&[1, 2], &target(0));
        assert_eq!(j.lookup(2), Some(target(0)));
        j.unregister(&[2]);
        assert_eq!(i.lookup(2), None);
        assert_eq!(i.len(), 1);
    }

    #[test]
    fn removed_ids_are_remembered_as_retired() {
        let i = ClickIndex::default();
        assert!(i.is_idle());
        assert_eq!(i.classify(1), Lookup::Unknown);
        i.register(&[1, 2], &target(0));
        assert!(!i.is_idle());
        assert_eq!(i.classify(1), Lookup::Live(target(0)));
        i.unregister(&[1, 9]);
        assert_eq!(i.classify(1), Lookup::Retired);
        assert_eq!(i.classify(9), Lookup::Unknown);
        assert_eq!(i.lookup(1), None);
        // Registering again makes it live and no longer retired.
        i.register(&[1], &target(1));
        assert_eq!(i.classify(1), Lookup::Live(target(1)));
        i.unregister(&[1, 2]);
        i.unregister(&[1]); // already retired: no duplicate in the ring
        assert!(i.is_empty());
        assert!(!i.is_idle());
    }

    #[test]
    fn the_retired_ring_is_bounded() {
        let i = ClickIndex::default();
        let n = RETIRED_CAPACITY as i32 + 10;
        let ids: Vec<i32> = (0..n).collect();
        i.register(&ids, &target(0));
        i.unregister(&ids);
        assert_eq!(i.classify(0), Lookup::Unknown);
        assert_eq!(i.classify(9), Lookup::Unknown);
        assert_eq!(i.classify(10), Lookup::Retired);
        assert_eq!(i.classify(n - 1), Lookup::Retired);
    }

    #[test]
    fn negative_and_extreme_ids() {
        let i = ClickIndex::default();
        i.register(&[i32::MIN, -1, i32::MAX], &target(0));
        assert!(matches!(i.classify(i32::MIN), Lookup::Live(_)));
        assert!(matches!(i.classify(-1), Lookup::Live(_)));
        assert_eq!(i.classify(0), Lookup::Unknown);
    }

    #[test]
    fn accepted_click_selects_the_actions_and_sets_the_cooldown() {
        let mut cd = ClickCooldown::default();
        let plan = plan_click(&req(100, 1.0), &target(0), &holo(), 0, &mut cd, 5);
        assert!(matches!(&plan, ClickPlan::Accepted { actions } if actions.len() == 2));
        let again = plan_click(&req(102, 1.0), &target(0), &holo(), 0, &mut cd, 5);
        assert_eq!(again, ClickPlan::Rejected(Rejection::Cooldown));
        let later = plan_click(&req(105, 1.0), &target(0), &holo(), 0, &mut cd, 5);
        assert!(matches!(later, ClickPlan::Accepted { .. }));
    }

    #[test]
    fn rejections() {
        let mut cd = ClickCooldown::default();
        let far = plan_click(&req(1, 5.5), &target(0), &holo(), 0, &mut cd, 1);
        assert_eq!(far, ClickPlan::Rejected(Rejection::TooFar));
        let mut r = req(1, 1.0);
        r.world = "x".into();
        assert_eq!(
            plan_click(&r, &target(0), &holo(), 0, &mut cd, 1),
            ClickPlan::Rejected(Rejection::WrongWorld)
        );
        assert_eq!(
            plan_click(&req(1, 1.0), &target(1), &holo(), 0, &mut cd, 1),
            ClickPlan::Rejected(Rejection::WrongPage)
        );
        let mut other = target(0);
        other.viewer = PlayerId(2);
        assert_eq!(
            plan_click(&req(1, 1.0), &other, &holo(), 0, &mut cd, 1),
            ClickPlan::Rejected(Rejection::UnknownEntity)
        );
        // None of the rejections used up the cooldown.
        assert!(matches!(
            plan_click(&req(1, 1.0), &target(0), &holo(), 0, &mut cd, 1),
            ClickPlan::Accepted { .. }
        ));
    }

    #[test]
    fn cooldown_boundaries() {
        let mut cd = ClickCooldown::default();
        assert!(cd.ready(PlayerId(1), 0, 300));
        cd.mark(PlayerId(1), 10);
        assert!(!cd.ready(PlayerId(1), 10, 1));
        assert!(cd.ready(PlayerId(1), 11, 1));
        assert!(!cd.ready(PlayerId(1), 309, 300));
        assert!(cd.ready(PlayerId(1), 310, 300));
        assert!(cd.ready(PlayerId(2), 10, 300));
        cd.forget(PlayerId(1));
        assert!(cd.ready(PlayerId(1), 10, 300));
    }

    #[test]
    fn distance_boundary_is_five_blocks_in_x_and_z_only() {
        let mut cd = ClickCooldown::default();
        let mut r = req(1, 5.0);
        assert!(matches!(
            plan_click(&r, &target(0), &holo(), 0, &mut cd, 1),
            ClickPlan::Accepted { .. }
        ));
        r.tick = 5;
        r.pos = Vec3::new(0.0, 500.0, 5.0); // height does not matter
        assert!(matches!(
            plan_click(&r, &target(0), &holo(), 0, &mut cd, 1),
            ClickPlan::Accepted { .. }
        ));
        r.tick = 9;
        r.pos = Vec3::new(0.0, 64.0, -5.01);
        assert_eq!(
            plan_click(&r, &target(0), &holo(), 0, &mut cd, 1),
            ClickPlan::Rejected(Rejection::TooFar)
        );
        r.pos = Vec3::new(f64::NAN, 64.0, 0.0);
        assert_eq!(
            plan_click(&r, &target(0), &holo(), 0, &mut cd, 1),
            ClickPlan::Rejected(Rejection::TooFar)
        );
    }

    #[test]
    fn click_types_select_their_own_actions() {
        let mut h = holo();
        h.pages[0]
            .actions
            .insert(ClickType::ShiftRight, vec![Action::Connect("lobby".into())]);
        let mut cd = ClickCooldown::default();
        let mut r = req(1, 0.0);
        r.click = ClickType::ShiftRight;
        assert_eq!(
            plan_click(&r, &target(0), &h, 0, &mut cd, 1),
            ClickPlan::Accepted {
                actions: vec![Action::Connect("lobby".into())]
            }
        );
        r.tick = 3;
        r.click = ClickType::Right; // nothing stored for it
        assert_eq!(
            plan_click(&r, &target(0), &h, 0, &mut cd, 1),
            ClickPlan::Accepted { actions: vec![] }
        );
    }

    #[test]
    fn page_flag_disables_actions_and_a_missing_page_runs_nothing() {
        let mut h = holo();
        h.pages[0].flags.insert(Flag::DisableActions);
        let mut cd = ClickCooldown::default();
        assert_eq!(
            plan_click(&req(1, 1.0), &target(0), &h, 0, &mut cd, 1),
            ClickPlan::Accepted { actions: vec![] }
        );
        let h = holo();
        let mut t = target(7);
        t.page = 7;
        assert_eq!(
            plan_click(&req(3, 1.0), &t, &h, 7, &mut cd, 1),
            ClickPlan::Accepted { actions: vec![] }
        );
    }

    #[test]
    fn disable_actions_flag_still_accepts_but_runs_nothing() {
        let mut h = holo();
        h.flags.insert(Flag::DisableActions);
        let mut cd = ClickCooldown::default();
        assert_eq!(
            plan_click(&req(1, 1.0), &target(0), &h, 0, &mut cd, 1),
            ClickPlan::Accepted { actions: vec![] }
        );
    }

    struct Rec(RefCell<Vec<String>>, usize);
    impl ActionExecutor for Rec {
        fn execute(&self, _: PlayerId, _: &str, a: &Action) -> ActionOutcome {
            self.0.borrow_mut().push(a.to_string());
            if self.0.borrow().len() == self.1 {
                ActionOutcome::Stop
            } else {
                ActionOutcome::Continue
            }
        }
    }

    #[test]
    fn the_chain_stops_at_stop() {
        let actions = vec![
            Action::None,
            Action::Permission("x".into()),
            Action::Message("never".into()),
        ];
        let rec = Rec(RefCell::new(Vec::new()), 2);
        let (ran, failures) = run_chain(&actions, PlayerId(1), "h", &rec);
        assert_eq!(ran, 2);
        assert!(failures.is_empty());
        assert_eq!(rec.0.borrow().len(), 2);
    }
}
