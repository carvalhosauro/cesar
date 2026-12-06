//! In-app performance counters. Off by default and free when off: every entry point checks
//! one thread-local `Cell<bool>` first. Turned on by `CESAR_PERF=1` or by the agent tool
//! `perf_stats`, which also reads them back.

use std::cell::{Cell, RefCell};
use std::sync::OnceLock;
use std::time::Instant;

use serde_json::{Value, json};

/// Samples kept per histogram; older ones are overwritten.
const RING: usize = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub count: u64,
    pub p50: u64,
    pub p95: u64,
    pub max: u64,
}

/// Durations in microseconds; percentiles over the most recent `RING` samples.
#[derive(Clone, Debug, Default)]
pub struct Histogram {
    samples: Vec<u64>,
    next: usize,
    count: u64,
}

impl Histogram {
    pub fn record(&mut self, us: u64) {
        if self.samples.len() < RING {
            self.samples.push(us);
        } else {
            self.samples[self.next] = us;
        }
        self.next = (self.next + 1) % RING;
        self.count += 1;
    }

    /// Nearest-rank percentiles of the kept samples; `count` is every sample ever recorded.
    pub fn summary(&self) -> Summary {
        let mut sorted = self.samples.clone();
        sorted.sort_unstable();
        let rank = |p: usize| match sorted.len() {
            0 => 0,
            n => sorted[(p * n).div_ceil(100).max(1) - 1],
        };
        Summary {
            count: self.count,
            p50: rank(50),
            p95: rank(95),
            max: sorted.last().copied().unwrap_or(0),
        }
    }

    fn over(&self, threshold_us: u64) -> u64 {
        self.samples.iter().filter(|&&us| us > threshold_us).count() as u64
    }

    fn to_json(&self) -> Value {
        let s = self.summary();
        json!({"count": s.count, "p50_us": s.p50, "p95_us": s.p95, "max_us": s.max})
    }
}

/// Intervals between painted frames, in microseconds.
#[derive(Clone, Debug, Default)]
pub struct FrameStats {
    intervals: Histogram,
}

impl FrameStats {
    pub fn record_interval(&mut self, us: u64) {
        self.intervals.record(us);
    }

    /// Intervals longer than `threshold_us` among the recent ones.
    pub fn dropped(&self, threshold_us: u64) -> u64 {
        self.intervals.over(threshold_us)
    }

    pub fn worst_us(&self) -> u64 {
        self.intervals.summary().max
    }

    pub fn frames(&self) -> u64 {
        self.intervals.count
    }
}

#[derive(Clone, Debug, Default)]
pub struct Counters {
    /// Sidebar redraws that rebuilt every row / that updated only changed rows.
    pub renders_full: u64,
    pub renders_rows: u64,
    /// Full rebuilds / in-place row patches.
    pub render_us: Histogram,
    pub render_rows_us: Histogram,
    /// Session saves written to disk / skipped because nothing changed.
    pub saves: u64,
    pub save_skips: u64,
    pub save_us: Histogram,
    /// History visits written in batches.
    pub visits_flushed: u64,
    pub frames: FrameStats,
    /// Agent recording: frames sent to the encoder / timer ticks skipped because the
    /// previous page snapshot had not come back yet.
    pub record_frames: u64,
    pub record_skipped: u64,
    /// Process start to the first painted frame of the first window.
    pub startup_ms: Option<u64>,
}

thread_local! {
    static ENABLED: Cell<bool> = Cell::new(std::env::var("CESAR_PERF").is_ok_and(|v| v == "1"));
    static COUNTERS: RefCell<Counters> = RefCell::new(Counters::default());
}

static START: OnceLock<Instant> = OnceLock::new();

/// Call first thing in `main`: the reference point of `startup_ms`.
pub fn mark_start() {
    START.get_or_init(Instant::now);
}

/// Records the first painted frame (later calls keep the first value). Always on: it is
/// one comparison per window.
pub fn mark_first_frame() {
    let Some(start) = START.get() else { return };
    let ms = start.elapsed().as_millis() as u64;
    COUNTERS.with(|c| {
        let mut c = c.borrow_mut();
        if c.startup_ms.is_none() {
            c.startup_ms = Some(ms);
        }
    });
}

pub fn enabled() -> bool {
    ENABLED.with(Cell::get)
}

pub fn set_enabled(on: bool) {
    ENABLED.with(|e| e.set(on));
}

/// Runs `f`, recording its duration in the histogram `h` picks when counters are on.
pub fn time<T>(h: fn(&mut Counters) -> &mut Histogram, f: impl FnOnce() -> T) -> T {
    if !enabled() {
        return f();
    }
    let t = Instant::now();
    let out = f();
    let us = t.elapsed().as_micros() as u64;
    COUNTERS.with(|c| h(&mut c.borrow_mut()).record(us));
    out
}

/// Applies `f` to the counters when they are on.
pub fn count(f: impl FnOnce(&mut Counters)) {
    if enabled() {
        COUNTERS.with(|c| f(&mut c.borrow_mut()));
    }
}

/// The counters as JSON; `reset` clears them afterwards (`startup_ms` is kept).
pub fn snapshot(reset: bool) -> Value {
    COUNTERS.with(|c| {
        let mut c = c.borrow_mut();
        let out = json!({
            "startup_ms": c.startup_ms,
            "renders_full": c.renders_full,
            "renders_rows": c.renders_rows,
            "render": c.render_us.to_json(),
            "render_rows": c.render_rows_us.to_json(),
            "saves": c.saves,
            "save_skips": c.save_skips,
            "save": c.save_us.to_json(),
            "visits_flushed": c.visits_flushed,
            "frames": c.frames.frames(),
            "frames_over_25ms": c.frames.dropped(25_000),
            "worst_frame_us": c.frames.worst_us(),
            "record_frames": c.record_frames,
            "record_skipped": c.record_skipped,
        });
        if reset {
            let startup_ms = c.startup_ms;
            *c = Counters {
                startup_ms,
                ..Counters::default()
            };
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_counts_only_intervals_over_the_threshold() {
        let mut f = FrameStats::default();
        for us in [10, 20, 30, 40] {
            f.record_interval(us);
        }
        assert_eq!(f.dropped(20), 2);
    }

    #[test]
    fn startup_time_survives_a_counter_reset() {
        mark_start();
        mark_first_frame();
        assert!(snapshot(true)["startup_ms"].is_u64());
        assert!(snapshot(false)["startup_ms"].is_u64());
    }

    #[test]
    fn histogram_percentiles() {
        let mut h = Histogram::default();
        for us in (1..=100).rev() {
            h.record(us);
        }
        assert_eq!(
            h.summary(),
            Summary {
                count: 100,
                p50: 50,
                p95: 95,
                max: 100
            }
        );
    }

    #[test]
    fn empty_histogram_is_zero() {
        assert_eq!(Histogram::default().summary(), Summary::default());
    }

    #[test]
    fn histogram_ring_keeps_recent() {
        let mut h = Histogram::default();
        for _ in 0..RING {
            h.record(1_000_000);
        }
        for _ in 0..RING {
            h.record(5);
        }
        let s = h.summary();
        assert_eq!((s.count, s.max, s.p95), (2 * RING as u64, 5, 5));
    }

    #[test]
    fn frame_stats_counts_dropped() {
        let mut f = FrameStats::default();
        for us in [16_000, 17_000, 40_000, 16_000] {
            f.record_interval(us);
        }
        assert_eq!(f.dropped(25_000), 1);
        assert_eq!(f.worst_us(), 40_000);
        assert_eq!(f.frames(), 4);
    }

    #[test]
    fn time_is_passthrough_when_disabled() {
        set_enabled(false);
        assert_eq!(time(|c| &mut c.render_us, || 7), 7);
        count(|c| c.saves += 1);
        let s = snapshot(false);
        assert_eq!((s["render"]["count"].as_u64(), s["saves"].as_u64()), (Some(0), Some(0)));
    }

    #[test]
    fn time_records_when_enabled_and_reset_clears() {
        set_enabled(true);
        time(|c| &mut c.save_us, || ());
        count(|c| c.saves += 1);
        let s = snapshot(true);
        assert_eq!((s["save"]["count"].as_u64(), s["saves"].as_u64()), (Some(1), Some(1)));
        assert_eq!(snapshot(false)["saves"].as_u64(), Some(0));
        set_enabled(false);
    }
}
