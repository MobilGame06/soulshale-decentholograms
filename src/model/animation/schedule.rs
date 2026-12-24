//! Pure helpers that tell the engine when an animation frame can change.
//!
//! All animations share one global tick counter. A frame only changes when the step index
//! changes, so an engine that knows the next due tick can skip the ticks in between.

use super::{Timing, step_at};

/// The step index sequence period in steps: `max_step + pause / speed`, at least 1.
#[must_use]
pub fn period_steps(timing: Timing, max_step: usize) -> u64 {
    let speed = u64::from(timing.speed.max(1));
    (max_step as u64)
        .saturating_add(u64::from(timing.pause) / speed)
        .max(1)
}

/// The length of one full cycle in ticks (saturating).
#[must_use]
pub fn period_ticks(timing: Timing, max_step: usize) -> u64 {
    period_steps(timing, max_step).saturating_mul(u64::from(timing.speed.max(1)))
}

/// The first tick after `tick` at which [`step_at`] returns a different step, or `None` when the
/// step never changes (a single step, or `max_step == 0`).
#[must_use]
pub fn next_due(tick: u64, timing: Timing, max_step: usize) -> Option<u64> {
    if max_step == 0 {
        return None;
    }
    let speed = u64::from(timing.speed.max(1));
    let period = period_steps(timing, max_step);
    if period <= 1 {
        return None;
    }
    let step = tick / speed;
    let r = step % period;
    let next_step = if r < max_step as u64 {
        step.checked_add(1)?
    } else {
        step.checked_add(period - r)?
    };
    next_step.checked_mul(speed)
}

/// Whether the frame at `a` and `b` is the same step (the engine may reuse the encoded frame).
#[must_use]
pub fn same_step(a: u64, b: u64, timing: Timing, max_step: usize) -> bool {
    step_at(a, timing, max_step) == step_at(b, timing, max_step)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_due_matches_a_brute_force_scan() {
        for speed in [1_u32, 2, 3, 4, 7] {
            for pause in [0_u32, 1, 2, 5, 20, 40] {
                for max_step in [0_usize, 1, 2, 3, 6, 11] {
                    let t = Timing { speed, pause };
                    let horizon = period_ticks(t, max_step) * 3 + 10;
                    for tick in 0..horizon {
                        let cur = step_at(tick, t, max_step);
                        let brute = (tick + 1..tick + 1 + horizon)
                            .find(|k| step_at(*k, t, max_step) != cur);
                        assert_eq!(
                            next_due(tick, t, max_step),
                            brute,
                            "speed {speed} pause {pause} max {max_step} tick {tick}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn next_due_handles_huge_ticks() {
        let t = Timing {
            speed: 3,
            pause: 20,
        };
        // No panic and no wrap-around near the end of the counter.
        for k in 0..50 {
            if let Some(due) = next_due(u64::MAX - k, t, 5) {
                assert!(due > u64::MAX - k);
            }
        }
    }

    #[test]
    fn period_values() {
        let t = Timing {
            speed: 2,
            pause: 40,
        };
        assert_eq!(period_steps(t, 4), 24);
        assert_eq!(period_ticks(t, 4), 48);
        assert_eq!(period_steps(Timing { speed: 0, pause: 0 }, 0), 1);
        assert!(same_step(0, 1, t, 4));
        assert!(!same_step(0, 2, t, 4));
    }
}
