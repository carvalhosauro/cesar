"""Benchmark helpers: launch a release Cesar with its own data folders, drive it through
cesar-mcp and read /proc. Used by bench.py; Linux only, needs a graphical session.
"""
import importlib.util, json, os, shutil, signal, subprocess, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PROFILE = os.environ.get("CESAR_BENCH_PROFILE", "profiling")
# CESAR_BENCH_TARGET points at another build's target dir (A/B against a worktree).
TARGET = os.environ.get("CESAR_BENCH_TARGET", os.path.join(ROOT, "target"))
BIN = os.path.join(TARGET, PROFILE, "cesar")
MCP = os.path.join(TARGET, PROFILE, "cesar-mcp")
WORK = os.path.expanduser("~/.cache/cesar-bench/run")
DATA, CACHE = f"{WORK}/data", f"{WORK}/cache"
# A separate Cesar instance (own app id and agent socket): the browser in daily use can
# stay open. cesar-mcp, started by agent-call.py, inherits it.
INSTANCE = "bench"
os.environ["CESAR_INSTANCE"] = INSTANCE
APP_ID = f"app.cesar.Cesar.{INSTANCE}"
# A named instance keeps its folders under <XDG base>/cesar-instances/<name>/.
APP_DATA = f"{DATA}/cesar-instances/{INSTANCE}/cesar"
APP_CACHE = f"{CACHE}/cesar-instances/{INSTANCE}/cesar"
SOCK = os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/run/user/%d" % os.getuid()), f"cesar-{INSTANCE}", "agent.sock")
HZ = os.sysconf("SC_CLK_TCK")
FIXTURES = os.path.join(ROOT, "scripts", "fixtures")
VIDEO = os.path.join(FIXTURES, "video-480p-vp9.webm")  # generated, git-ignored

_spec = importlib.util.spec_from_file_location("agent_call", os.path.join(ROOT, "scripts", "agent-call.py"))
agent_call = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(agent_call)


def fixture(name, query=""):
    return "file://" + os.path.join(FIXTURES, name) + query


_server = []


def http_fixture(name, query=""):
    """The fixture over a local HTTP server (WebKit won't play media from file://)."""
    if not _server:
        import functools, http.server, threading
        class Quiet(http.server.SimpleHTTPRequestHandler):
            def log_message(self, *args):
                pass
        handler = functools.partial(Quiet, directory=FIXTURES)
        srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        _server.append(srv)
    return f"http://127.0.0.1:{_server[0].server_address[1]}/{name}{query}"


def build():
    subprocess.run(["cargo", "build", "-q", "--locked", "--profile", PROFILE, "--manifest-path", f"{ROOT}/Cargo.toml"], check=True)


def call(tool, args=None):
    r = agent_call.call(tool, args or {}, binary=MCP)
    text = "\n".join(c.get("text", "") for c in r["content"] if c["type"] == "text")
    if r.get("isError"):
        raise RuntimeError(f"{tool}: {text}")
    return text


def run_js(code):
    return json.loads(call("run_js", {"code": code}))


def perf_stats(reset=False):
    return json.loads(call("perf_stats", {"reset": reset}))


def ref_of(outline, label):
    """The `[ref]` of the element labelled `label` in a read_page outline."""
    for line in outline.splitlines():
        if f'"{label}"' in line and "[" in line:
            return int(line.split("[", 1)[1].split("]", 1)[0])
    raise RuntimeError(f"no element {label!r} in the page")


def videos_env():
    """Environment that sends recordings to the benchmark's folder, not ~/Videos (GLib
    reads the Videos folder from user-dirs.dirs only)."""
    config = f"{WORK}/config"
    os.makedirs(config, exist_ok=True)
    with open(f"{config}/user-dirs.dirs", "w") as f:
        f.write(f'XDG_VIDEOS_DIR="{WORK}/videos"\n')
    return {"XDG_CONFIG_HOME": config}


def running():
    """A benchmark instance already answers on its socket (leftover of a killed run)."""
    import socket
    with socket.socket(socket.AF_UNIX) as s:
        try:
            s.connect(SOCK)
            return True
        except OSError:
            return False


def start(extra_env=None):
    """Starts Cesar with fresh sessions (the downloaded filter lists are kept). Returns
    (process, seconds until the agent socket exists)."""
    if running():
        raise SystemExit("Já há um Cesar de benchmark rodando (instância 'bench'); feche-o antes.")
    for d in (f"{APP_DATA}/profiles", f"{APP_CACHE}/profiles"):
        shutil.rmtree(d, ignore_errors=True)
    env = dict(os.environ, XDG_DATA_HOME=DATA, XDG_CACHE_HOME=CACHE, CESAR_AGENT_ALLOW_FILE="1")
    env.update(extra_env or {})
    old = os.stat(SOCK).st_mtime if os.path.exists(SOCK) else 0
    t0 = time.monotonic()
    p = subprocess.Popen([BIN], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    while not (os.path.exists(SOCK) and os.stat(SOCK).st_mtime > old):
        time.sleep(0.005)
        if time.monotonic() - t0 > 20 or p.poll() is not None:
            p.kill()
            raise SystemExit("Cesar não abriu o socket do agente")
    return p, time.monotonic() - t0


def stop(p):
    p.send_signal(signal.SIGTERM)
    try:
        p.wait(10)
    except subprocess.TimeoutExpired:
        p.kill()
        p.wait()
    time.sleep(1)


def _children():
    kids = {}
    for d in os.listdir("/proc"):
        if d.isdigit():
            try:
                with open(f"/proc/{d}/stat") as f:
                    ppid = int(f.read().rsplit(")", 1)[1].split()[1])
                kids.setdefault(ppid, []).append(int(d))
            except (OSError, ValueError, IndexError):
                pass
    return kids


def tree(pid):
    kids, out, todo = _children(), [], [pid]
    while todo:
        q = todo.pop()
        out.append(q)
        todo.extend(kids.get(q, []))
    return out


def comm(pid):
    try:
        with open(f"/proc/{pid}/comm") as f:
            return f.read().strip()
    except OSError:
        return "?"


def _field(path, key):
    try:
        with open(path) as f:
            for line in f:
                if line.startswith(key):
                    return int(line.split()[1])
    except OSError:
        pass
    return 0


def pss_kb(pid):
    return _field(f"/proc/{pid}/smaps_rollup", "Pss:")


def cpu_ticks(pid):
    try:
        with open(f"/proc/{pid}/stat") as f:
            fields = f.read().rsplit(")", 1)[1].split()
        return int(fields[11]) + int(fields[12])
    except (OSError, IndexError):
        return 0


def switches(pid):
    return _field(f"/proc/{pid}/status", "voluntary_ctxt_switches:") + _field(f"/proc/{pid}/status", "nonvoluntary_ctxt_switches:")


def write_bytes(pid):
    return _field(f"/proc/{pid}/io", "write_bytes:")


def memory(root):
    """Total PSS (MB) of the tree, per process name, and the number of page processes."""
    per = {}
    for p in tree(root):
        per[comm(p)] = per.get(comm(p), 0) + pss_kb(p)
    pages = sum(1 for p in tree(root) if comm(p).startswith("WebKitWebProces"))
    return {
        "pss_mb": round(sum(per.values()) / 1024, 1),
        "ui_mb": round(per.get("cesar", 0) / 1024, 1),
        "page_processes": pages,
        "per_process_mb": {k: round(v / 1024, 1) for k, v in per.items()},
    }


def sample(root, seconds):
    """CPU (% of one core), wakeups/s and KB written over `seconds`, for the tree and the
    UI process alone."""
    def totals():
        ps = tree(root)
        return {p: (cpu_ticks(p), switches(p), write_bytes(p), comm(p)) for p in ps}
    a = totals()
    t0 = time.monotonic()
    time.sleep(seconds)
    b = totals()
    dt = time.monotonic() - t0
    def delta(i, only=None):
        return sum(v[i] - a.get(p, (0, 0, 0, ""))[i] for p, v in b.items() if only is None or v[3] == only)
    return {
        "cpu_pct": round(delta(0) / HZ / dt * 100, 2),
        "ui_cpu_pct": round(delta(0, "cesar") / HZ / dt * 100, 2),
        "wakeups_s": round(delta(1) / dt, 1),
        "write_kb": delta(2) // 1024,
    }


def show_agent_window():
    """Asks the app and KWin to show the agent window on top (a covered window is suspended
    and its page hidden); True if its page became visible. It covers the screen until the
    app stops."""
    script = os.path.join(WORK, "raise-agent.js")
    os.makedirs(WORK, exist_ok=True)
    with open(script, "w") as f:
        f.write('for (const w of workspace.windowList()) { if (w.caption === "Cesar — agente") '
                '{ w.minimized = false; w.keepAbove = true; workspace.activeWindow = w; } }')
    for _ in range(4):
        if run_js("document.visibilityState") == "visible":
            return True
        subprocess.run(["gdbus", "call", "--session", "--dest", APP_ID, "--object-path", "/" + APP_ID.replace(".", "/"),
                        "--method", "org.gtk.Actions.Activate", "show-agent", "[]", "{}"], capture_output=True)
        time.sleep(1)
        n = subprocess.run(["qdbus-qt6", "org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting.loadScript", script, "cesar-bench-raise"],
                           capture_output=True, text=True).stdout.strip()
        if n:
            subprocess.run(["qdbus-qt6", "org.kde.KWin", f"/Scripting/Script{n}", "org.kde.kwin.Script.run"], capture_output=True)
            time.sleep(1)
            subprocess.run(["qdbus-qt6", "org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting.unloadScript", "cesar-bench-raise"], capture_output=True)
        time.sleep(1)
    return run_js("document.visibilityState") == "visible"


def ensure_video():
    """A 60 s 854×480 30 fps VP9 clip (the format YouTube served in the 2026-12-05 run)."""
    if not os.path.exists(VIDEO):
        os.makedirs(os.path.dirname(VIDEO), exist_ok=True)
        subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=854x480:rate=30", "-t", "60",
                        "-pix_fmt", "yuv420p", "-c:v", "libvpx-vp9", "-b:v", "1M", "-deadline", "realtime", "-cpu-used", "8", VIDEO], check=True)
    return VIDEO
