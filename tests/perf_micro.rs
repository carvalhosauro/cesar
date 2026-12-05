//! Headless performance budgets. Ignored by default (timing needs a release build):
//!   cargo test --profile profiling --test perf_micro -- --ignored --nocapture
//! Each case takes the median of 20 rounds and fails above budget × 1.5 (slack for CI
//! machines). Files go to $TMPDIR: point it at a real disk, tmpfs hides fsync costs.

use std::time::{Duration, Instant};

use cesar::model::Sidebar;
use cesar::store::Store;

const ROUNDS: usize = 20;
const SLACK: f64 = 1.5;

fn median(mut f: impl FnMut()) -> Duration {
    let mut times: Vec<Duration> = (0..ROUNDS)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed()
        })
        .collect();
    times.sort();
    times[ROUNDS / 2]
}

fn within(name: &str, took: Duration, budget_us: u64) {
    let limit = Duration::from_micros((budget_us as f64 * SLACK) as u64);
    println!("{name}: median {} µs (budget {budget_us} µs)", took.as_micros());
    assert!(took <= limit, "{name}: {took:?} over {limit:?}");
}

fn sidebar(n: usize) -> Sidebar {
    let mut s = Sidebar::new();
    for i in 0..n {
        let id = s.new_tab(&format!("https://site{i}.example/page"));
        s.set_title(id, &format!("Página {i}"));
    }
    s
}

#[test]
#[ignore = "timing; run with --ignored on a release build"]
fn store_save_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let mut st = Store::open(&dir.path().join("cesar.db")).unwrap();
    let s = sidebar(50);
    st.save(&s).unwrap();
    within("store_save_unchanged", median(|| assert!(!st.save(&s).unwrap())), 50);
}

#[test]
#[ignore = "timing; run with --ignored on a release build"]
fn store_save_50_tabs() {
    let dir = tempfile::tempdir().unwrap();
    let mut st = Store::open(&dir.path().join("cesar.db")).unwrap();
    let mut s = sidebar(50);
    let first = s.visual_order()[0];
    let mut n = 0;
    within(
        "store_save_50_tabs",
        median(|| {
            n += 1;
            s.set_title(first, &format!("título {n}"));
            assert!(st.save(&s).unwrap());
        }),
        3000,
    );
}

#[test]
#[ignore = "timing; run with --ignored on a release build"]
fn store_flush_10_visits() {
    let dir = tempfile::tempdir().unwrap();
    let mut st = Store::open(&dir.path().join("cesar.db")).unwrap();
    let mut at = 0;
    within(
        "store_flush_10_visits",
        median(|| {
            for i in 0..10 {
                at += 3600;
                st.queue_visit(&format!("https://site{i}.example/"), "Página", at);
            }
            st.flush_visits().unwrap();
        }),
        3000,
    );
}
