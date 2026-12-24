//! The internal timing profiler behind `/dh profiler`: named timers with a count, min, max, an
//! average and a histogram (the buckets and the report layout of the original). It costs one
//! atomic load while it is off.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, PoisonError, RwLock};
use std::time::Instant;

/// Timer names the plugin records (the names of the original where one exists).
pub mod metrics {
    /// Whole text post-processing of a line.
    pub const POST_PROCESS: &str = "post_process";
    /// Text lines.
    pub const POST_PROCESS_TEXT: &str = "post_process.text";
    /// Formatting of one line.
    pub const POST_PROCESS_TEXT_FORMAT_LINE: &str = "post_process.text.format_line";
    /// Animation frames of one line.
    pub const POST_PROCESS_TEXT_ANIMATIONS_LINE: &str = "post_process.text.animate_line";
    /// Diffing what a viewer has against what it should have.
    pub const RENDER_DIFF: &str = "render.diff";
    /// Sending to the render backend.
    pub const RENDER_PLATFORM: &str = "render.platform";
    /// Handling a damage or healing event.
    pub const FEATURE_DISPLAY: &str = "feature.display";
    /// Resolving a `%dh_*%` placeholder.
    pub const PLACEHOLDER_RESOLVE: &str = "placeholder.resolve";
}

/// `(upper bound in ns, label)`: a measurement goes into the first bucket it is below.
const BUCKETS: [(u64, &str); 11] = [
    (100, "< 100ns"),
    (250, "< 250ns"),
    (500, "< 500ns"),
    (1_000, "< 1us"),
    (5_000, "< 5us"),
    (10_000, "< 10us"),
    (50_000, "< 50us"),
    (100_000, "< 100us"),
    (500_000, "< 500us"),
    (1_000_000, "< 1ms"),
    (u64::MAX, ">= 1ms"),
];

/// One named timer.
#[derive(Debug)]
pub struct Timer {
    name: String,
    count: AtomicU64,
    total: AtomicU64,
    min: AtomicU64,
    max: AtomicU64,
    buckets: [AtomicU64; BUCKETS.len()],
}

impl Timer {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            count: AtomicU64::new(0),
            total: AtomicU64::new(0),
            min: AtomicU64::new(u64::MAX),
            max: AtomicU64::new(0),
            buckets: std::array::from_fn(|_| AtomicU64::new(0)),
        }
    }

    /// The timer's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Records one measurement in nanoseconds.
    pub fn record(&self, ns: u64) {
        self.count.fetch_add(1, Ordering::Relaxed);
        self.total.fetch_add(ns, Ordering::Relaxed);
        self.min.fetch_min(ns, Ordering::Relaxed);
        self.max.fetch_max(ns, Ordering::Relaxed);
        if let Some(i) = BUCKETS.iter().position(|(bound, _)| ns < *bound) {
            self.buckets[i].fetch_add(1, Ordering::Relaxed);
        } else {
            self.buckets[BUCKETS.len() - 1].fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Number of measurements.
    #[must_use]
    pub fn count(&self) -> u64 {
        self.count.load(Ordering::Relaxed)
    }

    /// Sum of the measurements in nanoseconds.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.total.load(Ordering::Relaxed)
    }

    /// Average in nanoseconds (0 without measurements).
    #[must_use]
    pub fn avg(&self) -> u64 {
        self.total().checked_div(self.count()).unwrap_or(0)
    }

    /// Smallest measurement (0 without measurements).
    #[must_use]
    pub fn min(&self) -> u64 {
        match self.min.load(Ordering::Relaxed) {
            u64::MAX => 0,
            v => v,
        }
    }

    /// Largest measurement (0 without measurements).
    #[must_use]
    pub fn max(&self) -> u64 {
        self.max.load(Ordering::Relaxed)
    }

    fn bucket(&self, i: usize) -> u64 {
        self.buckets[i].load(Ordering::Relaxed)
    }

    /// The label of the bucket that holds percentile `p` (0..=100).
    #[must_use]
    pub fn percentile(&self, p: f64) -> &'static str {
        let total = self.count();
        let target = (total as f64 * p / 100.0) as u64;
        let mut cumulative = 0;
        for (i, (_, label)) in BUCKETS.iter().enumerate() {
            cumulative += self.bucket(i);
            if cumulative >= target {
                return label;
            }
        }
        BUCKETS[BUCKETS.len() - 1].1
    }

    /// Clears the timer.
    pub fn reset(&self) {
        self.count.store(0, Ordering::Relaxed);
        self.total.store(0, Ordering::Relaxed);
        self.min.store(u64::MAX, Ordering::Relaxed);
        self.max.store(0, Ordering::Relaxed);
        for b in &self.buckets {
            b.store(0, Ordering::Relaxed);
        }
    }

    /// The detailed report of `/dh profiler stats <timer>`, one line per element.
    #[must_use]
    pub fn detail_lines(&self) -> Vec<String> {
        let mut out = vec![
            format!("{}:", self.name),
            format!("  Count: {}", group_digits(self.count())),
            format!("  Avg: {} ns", group_digits(self.avg())),
            format!("  Min: {} ns", group_digits(self.min())),
            format!("  Max: {} ns", group_digits(self.max())),
            format!("  P50: {}", self.percentile(50.0)),
            format!("  P95: {}", self.percentile(95.0)),
            format!("  P99: {}", self.percentile(99.0)),
            format!("  P99.9: {}", self.percentile(99.9)),
            "  Distribution:".to_owned(),
        ];
        let total = self.count();
        for (i, (_, label)) in BUCKETS.iter().enumerate() {
            let n = self.bucket(i);
            if n > 0 {
                let pct = n as f64 / total as f64 * 100.0;
                out.push(format!("    {label}: {} ({pct:.2}%)", group_digits(n)));
            }
        }
        out
    }
}

/// `1234567` as `1,234,567`.
#[must_use]
pub fn group_digits(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Records the time from its creation to its drop; does nothing when the profiler was off.
#[derive(Debug)]
#[must_use = "the measurement ends when the handle is dropped"]
pub struct TimerHandle {
    active: Option<(Arc<Timer>, Instant)>,
}

impl Drop for TimerHandle {
    fn drop(&mut self) {
        if let Some((timer, start)) = self.active.take() {
            timer.record(u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX));
        }
    }
}

/// The profiler: an on/off switch and the timers by name.
#[derive(Debug, Default)]
pub struct Profiler {
    enabled: AtomicBool,
    timers: RwLock<BTreeMap<String, Arc<Timer>>>,
}

impl Profiler {
    /// Whether it records.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// Starts recording (keeps old data).
    pub fn start(&self) {
        self.enabled.store(true, Ordering::Relaxed);
    }

    /// Stops recording (keeps the data).
    pub fn stop(&self) {
        self.enabled.store(false, Ordering::Relaxed);
    }

    fn timer_or_create(&self, name: &str) -> Arc<Timer> {
        if let Some(t) = self
            .timers
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
        {
            return t.clone();
        }
        self.timers
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(name.to_owned())
            .or_insert_with(|| Arc::new(Timer::new(name)))
            .clone()
    }

    /// Starts measuring `name`; drop the handle to record.
    pub fn start_timer(&self, name: &str) -> TimerHandle {
        if !self.is_enabled() {
            return TimerHandle { active: None };
        }
        TimerHandle {
            active: Some((self.timer_or_create(name), Instant::now())),
        }
    }

    /// Counts an event without timing it.
    pub fn increment(&self, name: &str) {
        if self.is_enabled() {
            self.timer_or_create(name).record(0);
        }
    }

    /// One timer, if anything was ever recorded under the name.
    #[must_use]
    pub fn timer(&self, name: &str) -> Option<Arc<Timer>> {
        self.timers
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .cloned()
    }

    /// The names of all timers, sorted.
    #[must_use]
    pub fn timer_names(&self) -> Vec<String> {
        self.timers
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .cloned()
            .collect()
    }

    /// Clears every timer.
    pub fn reset(&self) {
        for t in self
            .timers
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
        {
            t.reset();
        }
    }

    /// The overview of `/dh profiler stats`: timers by total time, most expensive first.
    #[must_use]
    pub fn stats_lines(&self) -> Vec<String> {
        let mut timers: Vec<Arc<Timer>> = self
            .timers
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .cloned()
            .collect();
        timers.sort_by(|a, b| b.total().cmp(&a.total()).then_with(|| a.name.cmp(&b.name)));
        let mut out = vec!["=== Profiler Statistics ===".to_owned()];
        for t in &timers {
            out.push(format!("{}:", t.name));
            out.push(format!(
                "  {:>10} ns avg | {:>10} calls | P50: {:>8} | P95: {:>8} | P99: {:>8}",
                group_digits(t.avg()),
                group_digits(t.count()),
                t.percentile(50.0),
                t.percentile(95.0),
                t.percentile(99.0)
            ));
        }
        out.push("============================".to_owned());
        out.push("Use '/dh profiler stats <timer>' for detailed statistics.".to_owned());
        out
    }
}

static GLOBAL: OnceLock<Profiler> = OnceLock::new();

/// The process-wide profiler.
#[must_use]
pub fn global() -> &'static Profiler {
    GLOBAL.get_or_init(Profiler::default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_are_grouped() {
        for (n, s) in [
            (0, "0"),
            (7, "7"),
            (999, "999"),
            (1000, "1,000"),
            (12_345, "12,345"),
            (1_234_567, "1,234,567"),
            (u64::MAX, "18,446,744,073,709,551,615"),
        ] {
            assert_eq!(group_digits(n), s);
        }
    }

    #[test]
    fn a_stopped_profiler_records_nothing() {
        let p = Profiler::default();
        drop(p.start_timer("a"));
        p.increment("b");
        assert!(p.timer_names().is_empty());
        p.start();
        drop(p.start_timer("a"));
        p.increment("b");
        assert_eq!(p.timer_names(), vec!["a", "b"]);
        assert_eq!(p.timer("a").map(|t| t.count()), Some(1));
        p.stop();
        drop(p.start_timer("a"));
        assert_eq!(p.timer("a").map(|t| t.count()), Some(1));
        assert!(!p.is_enabled());
    }

    #[test]
    fn timer_statistics() {
        let t = Timer::new("x");
        assert_eq!((t.count(), t.avg(), t.min(), t.max()), (0, 0, 0, 0));
        assert_eq!(t.percentile(50.0), "< 100ns");
        for ns in [50, 150, 150, 600, 2_000_000] {
            t.record(ns);
        }
        assert_eq!(t.count(), 5);
        assert_eq!(t.total(), 50 + 150 + 150 + 600 + 2_000_000);
        assert_eq!(t.min(), 50);
        assert_eq!(t.max(), 2_000_000);
        assert_eq!(t.avg(), 400_190);
        assert_eq!(t.percentile(50.0), "< 250ns");
        assert_eq!(t.percentile(99.0), "< 1us");
        let lines = t.detail_lines();
        assert_eq!(lines[0], "x:");
        assert!(lines.contains(&"  Count: 5".to_owned()));
        assert!(lines.iter().any(|l| l.contains("< 250ns: 2 (40.00%)")));
        t.reset();
        assert_eq!((t.count(), t.min(), t.max()), (0, 0, 0));
    }

    #[test]
    fn bucket_boundaries_are_exclusive() {
        let t = Timer::new("b");
        t.record(99);
        t.record(100);
        assert_eq!(t.bucket(0), 1);
        assert_eq!(t.bucket(1), 1);
        t.record(u64::MAX);
        assert_eq!(t.bucket(10), 1);
    }

    #[test]
    fn stats_are_sorted_by_total_time() {
        let p = Profiler::default();
        p.start();
        p.timer_or_create("cheap").record(10);
        p.timer_or_create("costly").record(5_000);
        let lines = p.stats_lines();
        assert_eq!(lines[0], "=== Profiler Statistics ===");
        assert_eq!(lines[1], "costly:");
        assert_eq!(lines[3], "cheap:");
        assert!(lines.last().is_some_and(|l| l.contains("stats <timer>")));
        p.reset();
        assert_eq!(p.timer("costly").map(|t| t.count()), Some(0));
    }
}
