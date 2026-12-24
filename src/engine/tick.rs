//! The 1-tick task: animation clock and the queue of holograms due for a placeholder update.
//!
//! One Global scheduler task calls [`TickState::advance`] every tick. Holograms with
//! placeholders are scheduled every `update-interval` ticks; animations advance with the shared
//! clock and are pushed every tick for lines that have animation tags.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

/// Min-heap of `(due tick, hologram)` with lazy removal.
#[derive(Debug, Default)]
pub struct DueQueue {
    heap: BinaryHeap<Reverse<(u64, String)>>,
    /// The current due tick of each hologram; heap entries that differ are stale.
    current: HashMap<String, u64>,
}

impl DueQueue {
    /// Schedules (or reschedules) a hologram to be due at `tick`.
    pub fn schedule(&mut self, hologram: &str, tick: u64) {
        self.current.insert(hologram.to_owned(), tick);
        self.heap.push(Reverse((tick, hologram.to_owned())));
        // Rescheduling and cancelling leave stale entries behind that only vanish when their
        // tick comes; with long intervals and many refreshes they would pile up.
        if self.heap.len() > 64 && self.heap.len() > self.current.len().saturating_mul(4) {
            let current = &self.current;
            self.heap = current
                .iter()
                .map(|(name, tick)| Reverse((*tick, name.clone())))
                .collect();
        }
    }

    /// Forgets a hologram.
    pub fn cancel(&mut self, hologram: &str) {
        self.current.remove(hologram);
    }

    /// Removes and returns every hologram due at or before `now`, earliest first.
    pub fn pop_due(&mut self, now: u64) -> Vec<String> {
        let mut out = Vec::new();
        while let Some(Reverse((tick, name))) = self.heap.peek().cloned() {
            if tick > now {
                break;
            }
            self.heap.pop();
            if self.current.get(&name) == Some(&tick) {
                self.current.remove(&name);
                out.push(name);
            }
        }
        out
    }

    /// Number of scheduled holograms.
    #[must_use]
    pub fn len(&self) -> usize {
        self.current.len()
    }

    /// Whether nothing is scheduled.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.current.is_empty()
    }

    /// Number of heap entries including stale ones (tests).
    #[must_use]
    pub fn heap_len(&self) -> usize {
        self.heap.len()
    }
}

/// What the tick task must do after advancing one tick.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct TickWork {
    /// The new tick value (the animation clock).
    pub tick: u64,
    /// Holograms whose placeholders are due; the caller refreshes them and calls
    /// [`TickState::reschedule`].
    pub due: Vec<String>,
    /// Whether the 20-tick visibility pass runs now.
    pub visibility_pass: bool,
}

/// Ticks between visibility passes.
pub const VISIBILITY_PERIOD: u64 = 20;

/// The tick state.
#[derive(Debug, Default)]
pub struct TickState {
    tick: u64,
    queue: DueQueue,
}

impl TickState {
    /// The current tick.
    #[must_use]
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Advances one tick and reports the work.
    pub fn advance(&mut self) -> TickWork {
        self.tick += 1;
        TickWork {
            tick: self.tick,
            due: self.queue.pop_due(self.tick),
            visibility_pass: self.tick.is_multiple_of(VISIBILITY_PERIOD),
        }
    }

    /// Schedules the next update of a hologram `interval` ticks from now (at least 1).
    pub fn reschedule(&mut self, hologram: &str, interval: u32) {
        self.queue
            .schedule(hologram, self.tick + u64::from(interval.max(1)));
    }

    /// Stops updating a hologram (deleted, disabled).
    pub fn cancel(&mut self, hologram: &str) {
        self.queue.cancel(hologram);
    }

    /// Resets the clock and the queue (reload).
    pub fn reset(&mut self) {
        *self = TickState::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_pops_in_order_and_ignores_stale_entries() {
        let mut q = DueQueue::default();
        q.schedule("b", 5);
        q.schedule("a", 3);
        q.schedule("b", 8); // reschedule: the entry at 5 is stale
        assert_eq!(q.len(), 2);
        assert_eq!(q.pop_due(4), vec!["a".to_owned()]);
        assert!(q.pop_due(7).is_empty());
        assert_eq!(q.pop_due(8), vec!["b".to_owned()]);
        assert!(q.is_empty());
    }

    #[test]
    fn cancel_drops_a_hologram() {
        let mut q = DueQueue::default();
        q.schedule("a", 1);
        q.cancel("a");
        assert!(q.pop_due(10).is_empty());
    }

    #[test]
    fn tick_state_schedules_and_flags_the_visibility_pass() {
        let mut t = TickState::default();
        t.reschedule("a", 3);
        let mut due_at = None;
        let mut passes = 0;
        for _ in 0..40 {
            let w = t.advance();
            if w.due.contains(&"a".to_owned()) {
                due_at = Some(w.tick);
            }
            passes += u32::from(w.visibility_pass);
        }
        assert_eq!(due_at, Some(3));
        assert_eq!(passes, 2);
        assert_eq!(t.tick(), 40);
    }
}
