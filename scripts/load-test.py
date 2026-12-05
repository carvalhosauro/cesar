#!/usr/bin/env python3
"""Memory with 20 tabs (spec §9.3): opens 20 sites in the agent window of a running
Cesar, waits for idle tabs to sleep, then sums PSS of Cesar and every process it
started (WebKit web/network processes). Run the same sites in Brave and compare.

usage: load-test.py [--settle SECONDS]   (Cesar must be running)
"""
import argparse, importlib.util, os, subprocess, sys, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
spec = importlib.util.spec_from_file_location("agent_call", os.path.join(ROOT, "scripts", "agent-call.py"))
agent_call = importlib.util.module_from_spec(spec)
spec.loader.exec_module(agent_call)

SITES = [
    "https://mail.google.com", "https://www.youtube.com", "https://github.com", "https://www.wikipedia.org",
    "https://news.ycombinator.com", "https://www.reddit.com", "https://stackoverflow.com", "https://www.google.com",
    "https://docs.rs", "https://crates.io", "https://www.rust-lang.org", "https://developer.mozilla.org",
    "https://www.bbc.com", "https://g1.globo.com", "https://www.amazon.com.br", "https://www.mercadolivre.com.br",
    "https://web.whatsapp.com", "https://www.linkedin.com", "https://x.com", "https://www.twitch.tv",
]


def children(pid):
    kids = {}
    for p in os.listdir("/proc"):
        if p.isdigit():
            try:
                with open(f"/proc/{p}/stat") as f:
                    ppid = int(f.read().rsplit(")", 1)[1].split()[1])
                kids.setdefault(ppid, []).append(int(p))
            except (OSError, ValueError, IndexError):
                pass
    out, todo = [], [pid]
    while todo:
        p = todo.pop()
        out.append(p)
        todo.extend(kids.get(p, []))
    return out


def pss_kb(pid):
    try:
        with open(f"/proc/{pid}/smaps_rollup") as f:
            for line in f:
                if line.startswith("Pss:"):
                    return int(line.split()[1])
    except OSError:
        pass
    return 0


def name(pid):
    try:
        with open(f"/proc/{pid}/comm") as f:
            return f.read().strip()
    except OSError:
        return "?"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--settle", type=int, default=90)
    a = ap.parse_args()
    found = subprocess.run(["pgrep", "-x", "cesar"], capture_output=True, text=True).stdout.split()
    if not found:
        sys.exit("Abra o Cesar primeiro.")
    root = int(found[0])
    t0 = time.time()
    for i, url in enumerate(SITES, 1):
        r = agent_call.call("tab_open", {"url": url})
        text = r["content"][0].get("text", "")
        print(f"{i:2d}/{len(SITES)} {url:40s} {'erro: ' + text if r.get('isError') else 'ok'}", flush=True)
    print(f"abertas em {time.time() - t0:.0f} s; esperando {a.settle} s para as abas ociosas dormirem…", flush=True)
    time.sleep(a.settle)
    rows = {}
    for p in children(root):
        rows.setdefault(name(p), [0, 0])
        rows[name(p)][0] += 1
        rows[name(p)][1] += pss_kb(p)
    total = sum(v[1] for v in rows.values())
    print(f"\n{'processo':28s} {'qtd':>4s} {'PSS (MB)':>10s}")
    for n, (count, kb) in sorted(rows.items(), key=lambda kv: -kv[1][1]):
        print(f"{n:28s} {count:4d} {kb / 1024:10.0f}")
    print(f"{'TOTAL':28s} {'':4s} {total / 1024:10.0f}")


if __name__ == "__main__":
    main()
