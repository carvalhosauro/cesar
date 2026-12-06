---
name: cesar-perf
description: Use when changing anything in the Cesar app (src/, Cargo.toml, style.css, resources) and before saying it is done, ready for review, writing a PR description or merging — including tiny, UI-only, docs-adjacent or urgent changes.
---

# Cesar performance gate

Cesar must stay light: memory, CPU and disk are measured on every change. **No change to the app is "ready" without `scripts/perf-gate` output in hand.** Reading the diff and guessing the cost is not measuring it.

## Steps

1. **Before coding**, skim the traps below and the budgets in `docs/perf/budgets.json`. The full knowledge base is `docs/performance.md` (how each metric is measured, where time goes, decisions with numbers).
2. **When the code is done** (tests and clippy green), run:
   ```bash
   env -u RUSTUP_TOOLCHAIN python3 scripts/perf-gate
   ```
   It runs the headless microbenchmarks, `bench.py --quick --check`, builds `main` in a worktree and benchmarks it in the same session, then prints a branch × main table. First run of the day: ~10 min (builds main). Needs a graphical session.
   The benchmark runs its own Cesar instance (`CESAR_INSTANCE=bench`): a Cesar already open can stay open, but don't open or close one (or other WebKit apps) while the gate runs — shared libraries split PSS, so memory moves ~30 MB with no code change.
3. **If it fails:**
   - *Budget over:* rerun that scenario `python3 scripts/bench.py --no-build --repeat 3 <scenario>`. Only a median over 3 runs that is still over counts.
   - *Regression:* `scripts/profile.sh <scenario>` (needs `sudo sysctl kernel.perf_event_paranoid=1`), find the cause in the report, fix it. If it must stay, explain why in the PR and get the maintainer's explicit OK.
4. **In the PR**, paste the table under "Performance" (`.github/pull_request_template.md`) and tick the perf-gate box.

If the gate truly cannot run (no display, no hardware), say so in the PR in those words, run the headless part (`cargo test --profile profiling --test perf_micro -- --ignored`), and leave the box unticked. Never write "perf impact unverified" as a footnote and move on.

## Traps already found here

| Trap | Cost measured | Do instead |
|---|---|---|
| Work in `render_sidebar` (DB query, I/O, allocation per row) | it runs on every page event; a rebuild is ~9 ms at 50 tabs | compute on change or lazily; patch rows (`update_rows`) |
| SQLite/`fsync` on the UI thread per event | 10–12 ms each on btrfs | queue (`Store::queue_visit`), ride the 4 s save |
| Large `push_fill` clip/mask in a snapshot | 27 % of a core during video | rectangle clips; fill only small regions |
| Tabs kept awake | 2 GB peaks | let `tab_sleep` run; never hold a view alive |
| Recording code (`src/record/`, `agent_ops/record.rs`) checked only by the gate | `record` is not in `--quick`: the gate never reads the `record.*` budgets | run `python3 scripts/bench.py --no-build --repeat 3 record` by hand and compare with `record.*` in `budgets.json` |
| New periodic timer or infinite CSS animation | wakeups while idle | add it to the table in `docs/performance.md` with owner and reason |

## Rationalizations

| Excuse | Reality |
|---|---|
| "It's tiny / UI-only" | The worst regression found so far was a 15-line UI change (a DB query per sidebar redraw). |
| "The maintainer wants it today" | The gate is ~10 min. A shipped regression costs every user, every day. |
| "I reviewed the code; I can see the cost" | Then the gate will confirm it in minutes. Reviews miss what profiles catch. |
| "I'll note perf as unverified" | An unverified change is not ready. Run the gate or state it could not run. |
| "One budget failed but it's noise" | Prove it: `--repeat 3`. Noise is a measured claim, not a feeling. |
| "Main doesn't have this scenario, so the comparison is incomplete" | Report the branch numbers against the budgets; say which rows have no main value. |

## Red flags — stop and run the gate

- About to write the PR description without a perf-gate table.
- "Perf impact unverified", "should be negligible", "no measurable cost".
- Touched `render_sidebar`, `store.rs`, `webkit_factory.rs`, `sleep.rs`, a `snapshot()` or a timer, and haven't measured.
