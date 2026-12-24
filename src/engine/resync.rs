//! The queue of delayed per-player resyncs.
//!
//! Event handlers must stay cheap and must not send packets or call back into the host, so they
//! only note "this player needs a resync in N ticks" here. The 1-tick task drains the queue.
//! Entries of one player are merged: the earliest due tick wins, and a request that must forget
//! the player's holograms first keeps that demand.

use std::collections::HashMap;

use super::visibility::ResyncReason;
use crate::model::PlayerId;

/// Ticks to wait after a join before the first spawn (the client is still loading).
pub const JOIN_DELAY: u64 = 10;
/// Ticks to wait after a respawn.
pub const RESPAWN_DELAY: u64 = 2;
/// Ticks to wait after a world change.
pub const WORLD_DELAY: u64 = 4;
/// Ticks to wait after a teleport.
pub const TELEPORT_DELAY: u64 = 1;
/// How often a resync of a player that is not in the player list yet is retried.
pub const MAX_ATTEMPTS: u8 = 20;
/// Ticks between those retries.
pub const RETRY_DELAY: u64 = 2;

/// The delay for a reason.
#[must_use]
pub const fn delay_for(reason: ResyncReason) -> u64 {
    match reason {
        ResyncReason::Join => JOIN_DELAY,
        ResyncReason::Respawn => RESPAWN_DELAY,
        ResyncReason::ChangeWorld => WORLD_DELAY,
        ResyncReason::Teleport => TELEPORT_DELAY,
    }
}

/// One pending resync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pending {
    /// The player.
    pub viewer: PlayerId,
    /// First tick at which it may run.
    pub due: u64,
    /// Whether the player's holograms are removed (with packets) before the pass; set by a
    /// teleport with `update-visibility-on-teleport`.
    pub hide_first: bool,
    /// How many times the player was missing from the player list.
    pub attempts: u8,
}

/// The queue: at most one entry per player.
#[derive(Debug, Default)]
pub struct ResyncQueue {
    map: HashMap<PlayerId, Pending>,
}

impl ResyncQueue {
    /// Adds or merges a request.
    pub fn push(&mut self, viewer: PlayerId, due: u64, hide_first: bool) {
        self.map
            .entry(viewer)
            .and_modify(|p| {
                p.due = p.due.min(due);
                p.hide_first |= hide_first;
            })
            .or_insert(Pending {
                viewer,
                due,
                hide_first,
                attempts: 0,
            });
    }

    /// Puts a request back for a retry; gives up after [`MAX_ATTEMPTS`] and returns whether it
    /// was queued again.
    pub fn retry(&mut self, mut pending: Pending, now: u64) -> bool {
        pending.attempts = pending.attempts.saturating_add(1);
        if pending.attempts > MAX_ATTEMPTS {
            return false;
        }
        pending.due = now + RETRY_DELAY;
        let entry = self.map.entry(pending.viewer).or_insert(pending);
        entry.attempts = entry.attempts.max(pending.attempts);
        true
    }

    /// Removes and returns every request due at or before `now`, ordered by due tick and id.
    pub fn take_due(&mut self, now: u64) -> Vec<Pending> {
        let mut out: Vec<Pending> = self
            .map
            .values()
            .filter(|p| p.due <= now)
            .copied()
            .collect();
        out.sort_by_key(|p| (p.due, p.viewer));
        for p in &out {
            self.map.remove(&p.viewer);
        }
        out
    }

    /// Forgets a player (quit).
    pub fn remove(&mut self, viewer: PlayerId) {
        self.map.remove(&viewer);
    }

    /// The players that have a request queued.
    #[must_use]
    pub fn viewers(&self) -> std::collections::HashSet<PlayerId> {
        self.map.keys().copied().collect()
    }

    /// Number of queued players.
    #[must_use]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Whether nothing is queued.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: PlayerId = PlayerId(1);
    const B: PlayerId = PlayerId(2);

    #[test]
    fn delays_follow_the_reason() {
        assert_eq!(delay_for(ResyncReason::Join), JOIN_DELAY);
        assert!(delay_for(ResyncReason::Teleport) < delay_for(ResyncReason::Join));
    }

    #[test]
    fn requests_of_one_player_merge_to_the_earliest_due() {
        let mut q = ResyncQueue::default();
        q.push(A, 10, false);
        q.push(A, 4, true);
        q.push(A, 20, false);
        assert_eq!(q.len(), 1);
        assert!(q.take_due(3).is_empty());
        let due = q.take_due(4);
        assert_eq!(due.len(), 1);
        assert_eq!((due[0].due, due[0].hide_first), (4, true));
        assert!(q.is_empty());
    }

    #[test]
    fn take_due_is_ordered_and_leaves_the_rest() {
        let mut q = ResyncQueue::default();
        q.push(B, 5, false);
        q.push(A, 5, false);
        q.push(PlayerId(3), 9, false);
        let due = q.take_due(6);
        assert_eq!(due.iter().map(|p| p.viewer).collect::<Vec<_>>(), vec![A, B]);
        assert_eq!(q.len(), 1);
    }

    #[test]
    fn retry_gives_up_after_the_limit() {
        let mut q = ResyncQueue::default();
        q.push(A, 0, false);
        let mut p = q.take_due(0).remove(0);
        let mut tick = 0;
        let mut rounds = 0;
        loop {
            if !q.retry(p, tick) {
                break;
            }
            rounds += 1;
            tick += RETRY_DELAY;
            p = q.take_due(tick).remove(0);
        }
        assert_eq!(rounds, usize::from(MAX_ATTEMPTS));
        assert!(q.is_empty());
    }

    #[test]
    fn remove_drops_the_entry() {
        let mut q = ResyncQueue::default();
        q.push(A, 0, false);
        q.remove(A);
        assert!(q.take_due(100).is_empty());
    }
}
