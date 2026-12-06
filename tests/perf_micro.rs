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

#[test]
#[ignore = "timing; run with --ignored on a release build"]
fn render_plan_500_tabs() {
    use cesar::model::render_diff::{Snapshot, plan};
    let mut s = sidebar(500);
    let prev = Snapshot::new(&s, false, 0, |_| None, None);
    let first = s.visual_order()[0];
    s.set_title(first, "mudou");
    within(
        "render_plan_500_tabs",
        median(|| {
            let next = Snapshot::new(&s, false, 0, |_| None, None);
            std::hint::black_box(plan(Some(&prev), &next));
        }),
        200,
    );
}

#[test]
#[ignore = "timing; run with --ignored on a release build"]
fn search_rank_1000() {
    use cesar::search::{TabHit, rank};
    use cesar::store::HistoryEntry;
    let s = sidebar(200);
    let tabs: Vec<TabHit> = s
        .visual_order()
        .into_iter()
        .filter_map(|id| s.tab(id))
        .map(|t| TabHit {
            id: t.id,
            title: &t.title,
            url: &t.url,
        })
        .collect();
    let history: Vec<HistoryEntry> = (0..1000)
        .map(|i| HistoryEntry {
            url: format!("https://hist{i}.example/artigo"),
            title: format!("Artigo de história {i}"),
            visited_at: i,
        })
        .collect();
    within(
        "search_rank_1000",
        median(|| {
            std::hint::black_box(rank(
                "hist 5",
                &tabs,
                &history,
                cesar::url_input::SearchEngine::DuckDuckGo,
            ));
        }),
        2000,
    );
}

#[test]
#[ignore = "timing; run with --ignored on a release build"]
fn adblock_convert_full() {
    // The lists the app downloads; skipped where they are not cached (CI).
    let dir = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache/cesar/filters");
    let texts: Vec<String> = ["easylist.txt", "easyprivacy.txt"]
        .iter()
        .filter_map(|f| std::fs::read_to_string(dir.join(f)).ok())
        .collect();
    if texts.len() < 2 {
        println!("adblock_convert_full: lists not in {}, skipped", dir.display());
        return;
    }
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    within(
        "adblock_convert_full",
        median(|| {
            std::hint::black_box(cesar::adblock::lists::rules_from_lists(&refs));
        }),
        500_000,
    );
}
