#!/usr/bin/env python3
"""End-to-end check of the agent bridge: starts Cesar with empty data folders, drives
it through cesar-mcp and checks every tool. Exits 0 and prints OK when all pass.

Needs a graphical session. Runs as instance "smoke" (CESAR_INSTANCE), so it does not
touch a Cesar already open.
"""
import base64, importlib.util, json, os, shutil, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
spec = importlib.util.spec_from_file_location("agent_call", os.path.join(ROOT, "scripts", "agent-call.py"))
agent_call = importlib.util.module_from_spec(spec)
spec.loader.exec_module(agent_call)
FORM = "file://" + os.path.join(ROOT, "scripts", "fixtures", "form.html")
CONSOLE = "file://" + os.path.join(ROOT, "scripts", "fixtures", "console.html")
HEAVY = "file://" + os.path.join(ROOT, "scripts", "fixtures", "heavy.html")
RESIZE = "file://" + os.path.join(ROOT, "scripts", "fixtures", "resize.html")
# Shortened recording limit (CESAR_RECORD_MAX_SECONDS); users always get 5 minutes.
RECORD_LIMIT_S = 8
failures = []


def call(tool, args=None):
    r = agent_call.call(tool, args or {})
    text = "\n".join(c.get("text", "") for c in r["content"] if c["type"] == "text")
    return r, text


def check(name, ok, detail=""):
    print(("  ok   " if ok else "  FAIL ") + name + ("" if ok else f" — {detail[:300]}"))
    if not ok:
        failures.append(name)


def ref_of(outline, label):
    for line in outline.splitlines():
        if f'"{label}"' in line and "[" in line:
            return int(line.split("[", 1)[1].split("]", 1)[0])
    raise SystemExit(f"no element {label!r} in:\n{outline}")


def open_tab(url):
    r, t = call("tab_open", {"url": url})
    return json.loads(t.split(" (")[0])["tab"]


def webm_ok(path, videos):
    """The file is in the smoke's Videos folder, over 1 KB, starts with the EBML magic and
    (with ffprobe) decodes without errors."""
    if not path.startswith(videos + "/Cesar/cesar-") or not os.path.isfile(path):
        return False
    with open(path, "rb") as f:
        if f.read(4) != b"\x1a\x45\xdf\xa3" or os.path.getsize(path) <= 1024:
            return False
    p = probe(path)
    return p is None or ("error" not in p and int(p.get("nb_read_frames", 0)) > 0)


def probe(path):
    """width, height, sample aspect ratio and decoded frames (ffprobe; {"error"} when it
    cannot read the file), or None without ffprobe."""
    if not shutil.which("ffprobe"):
        return None
    out = subprocess.run(["ffprobe", "-v", "error", "-count_frames", "-select_streams", "v:0", "-show_entries",
                          "stream=width,height,sample_aspect_ratio,nb_read_frames", "-of", "json", path],
                         capture_output=True, text=True)
    if out.returncode != 0 or out.stderr.strip():
        return {"error": out.stderr.strip()[:200]}
    return (json.loads(out.stdout or "{}").get("streams") or [{}])[0]


def cursor_look(tab):
    """What the virtual cursor's shadow root shows on the page of `tab`."""
    r, t = call("run_js", {"tab": tab, "code": """(() => {
        const h = document.getElementById('cesar-agent-cursor');
        if (!h || !h.shadowRoot) return {cursor: false};
        const r = h.shadowRoot, tag = r.querySelector('.tag'), pill = r.querySelector('.pill');
        return {cursor: true, tag: !!tag && getComputedStyle(tag).display !== 'none',
                neutral: r.querySelector('.c').classList.contains('neutral'),
                pill: pill ? pill.textContent : null};
    })()"""})
    return json.loads(t) if not r["isError"] else {"error": t}


def ui_pss_mb(pid):
    with open(f"/proc/{pid}/smaps_rollup") as f:
        return next(int(l.split()[1]) for l in f if l.startswith("Pss:")) / 1024


def record_checks(app, videos):
    """record_start / record_stop end to end. The Parar button cannot be driven from the
    MCP: it is not covered here."""
    r, t = call("record_stop")
    check("record_stop without a recording is an error", r["isError"] and "Nenhuma gravação" in t, t)
    tab = open_tab(FORM)
    r, t = call("record_start", {"tab": tab})
    check("record_start answers where it records", not r["isError"] and "Gravando em " + videos in t, t)
    r, t = call("record_start", {"tab": tab})
    check("a second record_start is an error", r["isError"] and "já está gravando" in t, t)
    r, outline = call("read_page", {"tab": tab, "interactive_only": True})
    call("click", {"tab": tab, "ref": ref_of(outline, "Contar")})
    look = cursor_look(tab)
    check("recording without badge: neutral cursor, no tag, no pill",
          look.get("cursor") and look.get("neutral") and not look.get("tag") and look.get("pill") is None, str(look))
    # A new page load is a new JS world: the style must come back with the next action.
    call("navigate", {"tab": tab, "url": CONSOLE})
    look = cursor_look(tab)
    check("after navigating, no Claude tag on the new page", not look.get("tag") and look.get("pill") is None, str(look))
    call("navigate", {"tab": tab, "url": FORM + "?depois"})
    r, outline = call("read_page", {"tab": tab, "interactive_only": True})
    call("click", {"tab": tab, "ref": ref_of(outline, "Contar")})
    look = cursor_look(tab)
    check("the neutral style survives page loads",
          look.get("cursor") and look.get("neutral") and not look.get("tag") and look.get("pill") is None, str(look))
    time.sleep(1)
    r, path = call("record_stop")
    check("record_stop returns a valid WebM", not r["isError"] and webm_ok(path, videos), path)
    look = cursor_look(tab)
    check("record_stop restores the normal cursor", look.get("tag") and not look.get("neutral"), str(look))
    r, t = call("record_stop")
    check("record_stop twice is an error", r["isError"] and "Nenhuma gravação" in t, t)

    r, t = call("record_start", {"tab": tab, "badge": True})
    call("click", {"tab": tab, "ref": ref_of(outline, "Contar")})
    look = cursor_look(tab)
    check("badge=true shows the tag and the 'Agente de IA' pill",
          look.get("tag") and look.get("pill") == "Agente de IA" and not look.get("neutral"), str(look))
    r, path = call("record_stop")
    check("badge recording is a valid WebM", not r["isError"] and webm_ok(path, videos), path)

    doomed = open_tab(FORM + "?fechar")
    call("record_start", {"tab": doomed})
    time.sleep(1.5)
    call("tab_close", {"tab": doomed})
    r, path = call("record_stop")
    check("closing the recorded tab still leaves a valid WebM", not r["isError"] and webm_ok(path, videos), path)

    call("record_start", {"tab": tab})
    time.sleep(RECORD_LIMIT_S + 2)
    r, path = call("record_stop")
    p = probe(path) or {}
    check("the time limit ends the recording and record_stop returns its file",
          not r["isError"] and webm_ok(path, videos), path)
    check("the time-limited file is about the limit long",
          RECORD_LIMIT_S * 15 * 0.5 < int(p.get("nb_read_frames", 0)) <= RECORD_LIMIT_S * 15 + 2, str(p))

    # Stopped before the first frame reached the encoder: an error and no broken file.
    folder = os.path.join(videos, "Cesar")
    before = set(os.listdir(folder))
    call("record_start", {"tab": tab})
    r, t = call("record_stop")
    check("record_stop right after record_start is an error and leaves no file",
          r["isError"] and "sem nenhum quadro" in t and set(os.listdir(folder)) == before, t)
    # Same when the tab goes away at once (a frame may still sneak in: then the file is valid).
    instant = open_tab(FORM + "?instante")
    call("record_start", {"tab": instant})
    call("tab_close", {"tab": instant})
    r, t = call("record_stop")
    new = set(os.listdir(folder)) - before
    ok = (r["isError"] and "sem nenhum quadro" in t and not new) or (not r["isError"] and webm_ok(t, videos))
    check("a recorded tab closed at once leaves no broken file", ok, f"{t} {new}")

    heavy = open_tab(HEAVY)
    call("perf_stats", {"reset": True})
    call("record_start", {"tab": heavy})
    # The encoder's buffers fill in the first ~2 s (≈250 MB of malloc, see docs/performance.md);
    # after that, a page that cannot keep up must not make memory grow.
    time.sleep(3)
    before = ui_pss_mb(app.pid)
    time.sleep(4)
    grown = ui_pss_mb(app.pid) - before
    r, path = call("record_stop")
    r2, s = call("perf_stats")
    skipped = json.loads(s).get("record_skipped", 0)
    check("a page busy in JS skips frames instead of queueing them", skipped > 0, s)
    check("a page busy in JS does not queue frames (UI memory +< 50 MB while recording)", grown < 50, f"{grown:.1f} MB")
    check("a page busy in JS still gives a valid WebM", not r["isError"] and webm_ok(path, videos), path)
    call("tab_close", {"tab": heavy})

    resize = open_tab(RESIZE)
    call("record_start", {"tab": resize})
    time.sleep(3)
    r, path = call("record_stop")
    check("an iframe changing width gives a valid WebM", not r["isError"] and webm_ok(path, videos), path)
    call("tab_close", {"tab": resize})


def main():
    # A separate instance (own app id and socket): the browser in daily use can stay open.
    os.environ["CESAR_INSTANCE"] = "smoke"
    sock = os.path.join(os.environ["XDG_RUNTIME_DIR"], "cesar-smoke", "agent.sock")
    if os.path.exists(sock):
        os.remove(sock)  # leftover of a killed run; the app makes a new one
    subprocess.run(["cargo", "build", "-q", "--manifest-path", os.path.join(ROOT, "Cargo.toml")], check=True)
    tmp = tempfile.mkdtemp(prefix="cesar-smoke-")
    # Recordings go to the temp folder, not ~/Videos. GLib reads the Videos folder from
    # user-dirs.dirs only (an XDG_VIDEOS_DIR variable alone is ignored).
    videos = f"{tmp}/videos"
    os.makedirs(f"{tmp}/config")
    with open(f"{tmp}/config/user-dirs.dirs", "w") as f:
        f.write(f'XDG_VIDEOS_DIR="{videos}"\n')
    env = dict(os.environ, XDG_DATA_HOME=f"{tmp}/data", XDG_CACHE_HOME=f"{tmp}/cache", XDG_CONFIG_HOME=f"{tmp}/config",
               CESAR_AGENT_CONFIRM_SECONDS="3", CESAR_AGENT_ALLOW_FILE="1", CESAR_RECORD_MAX_SECONDS=str(RECORD_LIMIT_S))
    app = subprocess.Popen([os.path.join(ROOT, "target", "debug", "cesar")], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(50):
            if os.path.exists(sock):
                break
            time.sleep(0.2)
        time.sleep(1)

        r, t = call("tabs_list")
        check("tabs_list on a fresh agent window is empty", t == "[]", t)
        r, t = call("tab_open", {"url": FORM})
        check("tab_open loads the fixture", "Fixture formulário" in t or "form.html" in t, t)
        r, outline = call("read_page", {"interactive_only": True})
        check("read_page lists the form", '"Nome"' in outline and '"Enviar"' in outline, outline)
        r, t = call("type", {"ref": ref_of(outline, "Nome"), "text": "Cesar"})
        check("type fills the field", not r["isError"], t)
        r, t = call("click", {"ref": ref_of(outline, "Contar")})
        check("click runs the page's handler", not r["isError"], t)
        r, outline2 = call("read_page", {"interactive_only": True})
        check("page shows the typed value and the click", 'valor: "Cesar"' in outline2 and "Clicado 1" in outline2, outline2)
        start = time.time()
        r, t = call("click", {"ref": ref_of(outline2, "Enviar")})
        check("submitting asks and is denied without an answer", r["isError"] and "negou" in t and time.time() - start >= 2.5, t)
        r, t = call("run_js", {"code": "location.href"})
        check("denied submit did not navigate", "form.html" in t, t)
        r, t = call("click", {"ref": ref_of(outline2, "Enviar estranho")})
        check("button with an invalid type still asks", r["isError"] and "negou" in t and "example.org" in t, t)
        r, t = call("click", {"ref": ref_of(outline2, "Enviar por script")})
        check("form.submit() by page script is blocked", r["isError"] and "bloqueado" in t, t)
        r, t = call("run_js", {"code": "location.href"})
        check("blocked submits did not navigate", "form.html" in t, t)
        r, t = call("run_js", {"code": "document.querySelector('[data-cesar-ref]').cloneNode(true).outerHTML.length > 0 && (document.body.appendChild(document.querySelector('[data-cesar-ref]').cloneNode(true)), 1)"})
        r, t = call("click", {"ref": 1})
        check("a ref copied by the page is refused as ambiguous", r["isError"] and "ambíguo" in t, t)
        r, _ = call("screenshot")
        img = [c for c in r["content"] if c["type"] == "image"]
        check("screenshot is a PNG", bool(img) and base64.b64decode(img[0]["data"])[:8] == b"\x89PNG\r\n\x1a\n")
        r, t = call("get_text")
        check("get_text returns the page text", "Texto de exemplo" in t, t)
        r, t = call("run_js", {"code": "nope()"})
        check("run_js reports JS errors", r["isError"] and "nope" in t, t)
        r, t = call("tab_open", {"url": CONSOLE})
        tab = json.loads(t.split(" (")[0])["tab"]
        time.sleep(1)
        r, t = call("console", {"tab": tab})
        check("console captured log and warn", "olá do fixture" in t and "cuidado" in t, t)
        r, t = call("network", {"tab": tab})
        check("network logged the failed fetch", "nao-existe-404" in t, t)
        r, t = call("navigate", {"to": "sideways"})
        check("bad arguments are a tool error", r["isError"], t)
        r, t = call("tab_close", {"tab": 9999})
        check("unknown tab is a tool error", r["isError"] and "não existe" in t, t)
        r, t = call("tabs_list")
        check("tabs_list marks the agent's tab", '"agent":true' in t.replace(" ", ""), t)
        r, t = call("tab_close", {"tab": tab})
        check("tab_close closes", not r["isError"], t)
        record_checks(app, videos)
        # Logout/shutdown send SIGTERM: a change made a moment before must be saved
        # (the session is otherwise written up to 4 s later).
        call("tab_open", {"url": CONSOLE + "?sigterm"})
        app.terminate()
        app.wait(10)
        import sqlite3
        db = sqlite3.connect(f"{tmp}/data/cesar-instances/smoke/cesar/profiles/cesar--agente/cesar.db")
        urls = [u for (u,) in db.execute("SELECT url FROM tab")]
        check("SIGTERM saves the session first", any(u.endswith("?sigterm") for u in urls), str(urls))
    finally:
        app.terminate()
        try:
            app.wait(5)
        except subprocess.TimeoutExpired:
            app.kill()
    if failures:
        # The temp folder (data, logs, recorded WebM) stays as evidence of the failure.
        sys.exit(f"{len(failures)} falha(s); arquivos em {tmp}")
    shutil.rmtree(tmp, ignore_errors=True)  # ~100 MB per run, recordings included
    print("OK")


if __name__ == "__main__":
    main()
