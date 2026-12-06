#!/usr/bin/env python3
"""Cesar release benchmark: drives the app through cesar-mcp and reads /proc.

usage:
  bench.py [SCENARIO ...] [--repeat N] [--label L] [--check] [--quick] [--no-build]
  bench.py compare A.json B.json

Scenarios: startup idle0 idle1 mem1 render frame animate video record twenty (default: all but twenty).
--quick runs only local fixtures (startup idle1 mem1 render frame), about 2 minutes.
CESAR_BENCH_TARGET=<dir> measures another build (A/B).
Every run is saved in docs/perf/history/<date>-<commit>-<label>.json (schema 1).
--check compares the medians with docs/perf/budgets.json and exits 1 when one is over.
Needs a graphical session and no other Cesar running.
"""
import argparse, datetime, json, os, platform, statistics, subprocess, sys, threading, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bench_lib as b  # noqa: E402

HISTORY = os.path.join(b.ROOT, "docs", "perf", "history")
BUDGETS = os.path.join(b.ROOT, "docs", "perf", "budgets.json")
SITES20 = [
    "https://mail.google.com", "https://www.youtube.com", "https://github.com", "https://www.wikipedia.org",
    "https://news.ycombinator.com", "https://www.reddit.com", "https://stackoverflow.com", "https://www.google.com",
    "https://docs.rs", "https://crates.io", "https://www.rust-lang.org", "https://developer.mozilla.org",
    "https://www.bbc.com", "https://g1.globo.com", "https://www.amazon.com.br", "https://www.mercadolivre.com.br",
    "https://web.whatsapp.com", "https://www.linkedin.com", "https://x.com", "https://www.twitch.tv",
]


def warm_up():
    """First run of a fresh data folder downloads and compiles the filter lists."""
    marker = os.path.join(b.APP_CACHE, ".warm")
    if os.path.exists(marker):
        return
    print("aquecendo: baixando e compilando as listas de bloqueio (uma vez)…", flush=True)
    p, _ = b.start()
    time.sleep(30)
    b.stop(p)
    os.makedirs(os.path.dirname(marker), exist_ok=True)
    open(marker, "w").close()


def first_frame_ms():
    for _ in range(100):
        ms = b.perf_stats().get("startup_ms")
        if ms is not None:
            return ms
        time.sleep(0.05)
    return None


def scenario_startup(quick):
    p, sock = b.start()
    try:
        return {"socket_ms": round(sock * 1000), "first_frame_ms": first_frame_ms()}
    finally:
        b.stop(p)


def scenario_idle0(quick):
    p, _ = b.start()
    try:
        time.sleep(10)
        m = b.memory(p.pid)
        s = b.sample(p.pid, 20 if quick else 60)
        return {"pss_mb": m["pss_mb"], "ui_mb": m["ui_mb"], **s}
    finally:
        b.stop(p)


def scenario_idle1(quick):
    p, _ = b.start()
    try:
        b.call("tab_open", {"url": b.fixture("light.html")})
        time.sleep(8)
        return b.sample(p.pid, 20 if quick else 60)
    finally:
        b.stop(p)


def scenario_mem1(quick):
    p, _ = b.start()
    try:
        b.call("tab_open", {"url": b.fixture("light.html")})
        time.sleep(10)
        m = b.memory(p.pid)
        page = sum(v for k, v in m["per_process_mb"].items() if k.startswith("WebKitWebProces"))
        return {"pss_mb": m["pss_mb"], "ui_mb": m["ui_mb"], "page_mb": round(page, 1)}
    finally:
        b.stop(p)


def scenario_render(quick):
    """50 tabs, then the sidebar redraw times from the app's own counters."""
    p, _ = b.start()
    try:
        b.perf_stats(reset=True)
        for i in range(50):
            b.call("tab_open", {"url": b.fixture("light.html", f"?n={i}")})
        time.sleep(2)
        s = b.perf_stats()
        r, rows = s["render"], s["render_rows"]
        return {"render_p50_us": r["p50_us"], "render_p95_us": r["p95_us"], "render_max_us": r["max_us"],
                "rows_p95_us": rows["p95_us"], "renders": r["count"] + rows["count"],
                "renders_full": s["renders_full"], "renders_rows": s["renders_rows"],
                "saves": s["saves"], "save_skips": s["save_skips"], "save_p95_us": s["save"]["p95_us"]}
    finally:
        b.stop(p)


def scenario_frame(quick):
    """The agent window's page frame rendered offscreen 120 times (GSK cost of the frame
    clip and borders; works with the window covered)."""
    p, _ = b.start({"CESAR_AGENT_VISIBLE": "1"})
    try:
        b.call("tabs_list")
        time.sleep(2)
        r = b.agent_call.call("perf_stats", {"frames": 120}, binary=b.MCP)
        f = json.loads(r["content"][-1]["text"])
        return {"frame_p50_us": f["frame_p50_us"], "frame_p95_us": f["frame_p95_us"]}
    finally:
        b.stop(p)


def scenario_animate(quick):
    """The sidebar fold stepped offscreen with 20 tabs: worst frame and frames over 16.7 ms."""
    p, _ = b.start({"CESAR_AGENT_VISIBLE": "1"})
    try:
        for i in range(20):
            b.call("tab_open", {"url": b.fixture("light.html", f"?a={i}")})
        out = {}
        for run in range(5):
            r = json.loads(b.call("perf_animate", {"what": "fold"}))
            out[f"run{run}"] = r
        worst = max(r["worst_us"] for r in out.values())
        over = sum(r["over_16ms"] for r in out.values())
        return {"fold_worst_us": worst, "fold_frames_over_16ms": over}
    finally:
        b.stop(p)


def scenario_video(quick):
    """Local 480p VP9 clip playing in a visible window (skipped when it cannot be shown)."""
    src = os.path.basename(b.ensure_video())
    p, _ = b.start({"CESAR_AGENT_VISIBLE": "1"})
    try:
        b.call("tab_open", {"url": b.http_fixture("video.html", "?src=" + src)})
        if not b.show_agent_window():
            print("  vídeo: a janela do agente não ficou visível; cenário pulado", flush=True)
            return None
        b.run_js("(document.getElementById('v').play(), 1)")
        time.sleep(4)
        q0 = b.run_js("document.getElementById('v').getVideoPlaybackQuality().totalVideoFrames")
        s = b.sample(p.pid, 15)
        q = b.run_js("(() => { const q = document.getElementById('v').getVideoPlaybackQuality(); "
                     "return {total: q.totalVideoFrames, dropped: q.droppedVideoFrames, vis: document.visibilityState} })()")
        if q["vis"] != "visible" or q["total"] <= q0:
            print(f"  vídeo: não tocou visível ({q}); cenário pulado", flush=True)
            return None
        return {**s, "dropped_frames": q["dropped"]}
    finally:
        b.stop(p)


def scenario_record(quick):
    """20 s recording of a light page (agent window minimized) with a click every 2 s,
    then the idle after record_stop. The video goes to the benchmark's folder and is deleted."""
    p, _ = b.start(b.videos_env())
    stop = threading.Event()
    try:
        b.call("tab_open", {"url": b.fixture("form.html")})
        time.sleep(3)
        ref = b.ref_of(b.call("read_page", {"interactive_only": True}), "Contar")
        def clicks():
            while not stop.wait(2):
                b.call("click", {"ref": ref})
        b.perf_stats(reset=True)
        b.call("record_start")
        clicker = threading.Thread(target=clicks, daemon=True)
        clicker.start()
        s = b.sample(p.pid, 20)
        m = b.memory(p.pid)
        stop.set()
        clicker.join()
        c = b.perf_stats()
        os.remove(b.call("record_stop"))
        # Same wait and window as idle1, so the two compare.
        time.sleep(8)
        idle = b.sample(p.pid, 20 if quick else 60)
        return {"cpu_pct": s["cpu_pct"], "ui_cpu_pct": s["ui_cpu_pct"], "pss_mb": m["pss_mb"], "ui_mb": m["ui_mb"],
                "frames": c["record_frames"], "frames_skipped": c["record_skipped"],
                "idle_after_cpu_pct": idle["cpu_pct"], "idle_after_ui_cpu_pct": idle["ui_cpu_pct"],
                "idle_after_wakeups_s": idle["wakeups_s"], "idle_after_ui_mb": b.memory(p.pid)["ui_mb"]}
    finally:
        stop.set()
        b.stop(p)


def scenario_twenty(quick):
    """The 20 real sites of load-test.py: peak, 90 s, 5 min, database writes while loading."""
    p, _ = b.start()
    db = f"{b.APP_DATA}/profiles/cesar--agente/cesar.db"
    seen, stop = set(), [False]
    def watch():
        while not stop[0]:
            for f in (db, db + "-journal", db + "-wal"):
                try:
                    seen.add((f, os.stat(f).st_mtime_ns))
                except OSError:
                    pass
            time.sleep(0.05)
    threading.Thread(target=watch, daemon=True).start()
    try:
        peak = 0
        for u in SITES20:
            try:
                b.call("tab_open", {"url": u})
            except RuntimeError as e:
                print(f"  {u}: {e}", flush=True)
            peak = max(peak, b.memory(p.pid)["pss_mb"])
        writes = len(seen)
        for _ in range(9):
            time.sleep(10)
            peak = max(peak, b.memory(p.pid)["pss_mb"])
        m90 = b.memory(p.pid)
        out = {"peak_mb": peak, "mb_90s": m90["pss_mb"], "page_processes_90s": m90["page_processes"],
               "db_writes_load": writes}
        out.update({f"idle_{k}": v for k, v in b.sample(p.pid, 60).items()})
        if not quick:
            time.sleep(150)
            out["mb_5min"] = b.memory(p.pid)["pss_mb"]
        return out
    finally:
        stop[0] = True
        b.stop(p)


SCENARIOS = {name[len("scenario_"):]: fn for name, fn in globals().items() if name.startswith("scenario_")}
DEFAULT = ["startup", "idle0", "idle1", "mem1", "render", "frame", "animate", "video", "record"]
QUICK = ["startup", "idle1", "mem1", "render", "frame"]


def run(names, repeat, quick):
    """Medians per scenario. A scenario that raised is recorded under "_failed" (its
    budgets then fail); one that returned None (e.g. video without a visible window)
    under "_skipped"."""
    out = {"_failed": [], "_skipped": []}
    for name in names:
        runs, errors = [], 0
        for i in range(repeat):
            print(f"{name} {i + 1}/{repeat}…", flush=True)
            try:
                r = SCENARIOS[name](quick)
            except (RuntimeError, OSError, ValueError) as e:
                print(f"  {name}: falhou ({e})", flush=True)
                r = None
                errors += 1
            if r is not None:
                runs.append(r)
        if not runs:
            out["_failed" if errors else "_skipped"].append(name)
            continue
        keys = [k for k, v in runs[0].items() if isinstance(v, (int, float)) and v is not None]
        med = {k: statistics.median(r[k] for r in runs if r.get(k) is not None) for k in keys}
        spread = {k: round((max(r[k] for r in runs) - min(r[k] for r in runs)) / med[k] * 100, 1)
                  for k in keys if med[k] and len(runs) > 1}
        out[name] = {"median": med, "spread_pct": spread, "runs": runs}
    return out


def git(*args):
    return subprocess.run(["git", "-C", b.ROOT, *args], capture_output=True, text=True).stdout.strip()


def save(result, label):
    os.makedirs(HISTORY, exist_ok=True)
    commit = git("rev-parse", "--short=7", "HEAD")
    date = datetime.date.today().isoformat()
    doc = {"schema": 1, "date": date, "commit": commit, "dirty": bool(git("status", "--porcelain", "--untracked-files=no")),
           "label": label, "profile": b.PROFILE,
           "machine": {"kernel": platform.release(), "cpus": os.cpu_count(),
                       "ram_mb": os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES") // 2**20},
           "scenarios": result}
    path = os.path.join(HISTORY, f"{date}-{commit}-{label}.json")
    with open(path, "w") as f:
        json.dump(doc, f, indent=1, ensure_ascii=False)
    return path


def flat(doc):
    return {f"{s}.{k}": v for s, d in doc["scenarios"].items() if not s.startswith("_") for k, v in d["median"].items()}


def table(doc):
    for k, v in flat(doc).items():
        print(f"  {k:<32} {v}")


def check(doc):
    with open(BUDGETS) as f:
        budgets = json.load(f)["budgets"]
    values, failed = flat(doc), []
    broken, skipped = doc["scenarios"].get("_failed", []), doc["scenarios"].get("_skipped", [])
    for key, rule in budgets.items():
        scenario = key.split(".", 1)[0]
        if scenario in broken:
            print(f"  FAIL {key:<32} não medido: o cenário falhou")
            failed.append(key)
            continue
        if scenario in skipped:
            print(f"  SKIP {key:<32} cenário pulado (ver aviso acima)")
            continue
        if key not in values:
            if scenario in doc["scenarios"]:
                print(f"  FAIL {key:<32} métrica ausente")
                failed.append(key)
            continue
        v = values[key]
        ok = v <= rule["max"]
        print(f"  {'ok  ' if ok else 'FAIL'} {key:<32} {v} (máx {rule['max']})")
        if not ok:
            failed.append(key)
    return failed


def compare(a_path, c_path):
    with open(a_path) as f:
        a = json.load(f)
    with open(c_path) as f:
        c = json.load(f)
    fa, fc = flat(a), flat(c)
    print(f"| métrica | {a['commit']} {a['label']} | {c['commit']} {c['label']} | Δ |")
    print("|---|---|---|---|")
    for k in sorted(set(fa) | set(fc)):
        va, vc = fa.get(k), fc.get(k)
        d = f"{(vc - va) / va * 100:+.1f} %" if va and vc is not None else "—"
        print(f"| {k} | {va if va is not None else '—'} | {vc if vc is not None else '—'} | {d} |")


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "compare":
        return compare(sys.argv[2], sys.argv[3])
    ap = argparse.ArgumentParser()
    ap.add_argument("scenarios", nargs="*")
    ap.add_argument("--repeat", type=int, default=1)
    ap.add_argument("--label", default="run")
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--quick", action="store_true")
    ap.add_argument("--no-build", action="store_true")
    a = ap.parse_args()
    names = a.scenarios or (QUICK if a.quick else DEFAULT)
    unknown = [n for n in names if n not in SCENARIOS]
    if unknown:
        sys.exit(f"cenário desconhecido: {', '.join(unknown)} (há: {', '.join(SCENARIOS)})")
    if not a.no_build:
        b.build()
    warm_up()
    result = run(names, a.repeat, a.quick)
    path = save(result, a.label)
    with open(path) as f:
        doc = json.load(f)
    table(doc)
    print(path)
    if a.check and check(doc):
        sys.exit(1)


if __name__ == "__main__":
    main()
