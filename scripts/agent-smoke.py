#!/usr/bin/env python3
"""End-to-end check of the agent bridge: starts Cesar with empty data folders, drives
it through cesar-mcp and checks every tool. Exits 0 and prints OK when all pass.

Needs a graphical session. Runs as instance "smoke" (CESAR_INSTANCE), so it does not
touch a Cesar already open.
"""
import base64, importlib.util, json, os, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
spec = importlib.util.spec_from_file_location("agent_call", os.path.join(ROOT, "scripts", "agent-call.py"))
agent_call = importlib.util.module_from_spec(spec)
spec.loader.exec_module(agent_call)
FORM = "file://" + os.path.join(ROOT, "scripts", "fixtures", "form.html")
CONSOLE = "file://" + os.path.join(ROOT, "scripts", "fixtures", "console.html")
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


def main():
    # A separate instance (own app id and socket): the browser in daily use can stay open.
    os.environ["CESAR_INSTANCE"] = "smoke"
    sock = os.path.join(os.environ["XDG_RUNTIME_DIR"], "cesar-smoke", "agent.sock")
    if os.path.exists(sock):
        os.remove(sock)  # leftover of a killed run; the app makes a new one
    subprocess.run(["cargo", "build", "-q", "--manifest-path", os.path.join(ROOT, "Cargo.toml")], check=True)
    tmp = tempfile.mkdtemp(prefix="cesar-smoke-")
    env = dict(os.environ, XDG_DATA_HOME=f"{tmp}/data", XDG_CACHE_HOME=f"{tmp}/cache", CESAR_AGENT_CONFIRM_SECONDS="3", CESAR_AGENT_ALLOW_FILE="1")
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
        sys.exit(f"{len(failures)} falha(s)")
    print("OK")


if __name__ == "__main__":
    main()
