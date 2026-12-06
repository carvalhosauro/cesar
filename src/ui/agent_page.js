// Runs in the isolated world "cesar-agent": shares the DOM with the page, not its
// globals. Loaded before every call.
{
  window.__cesar = (() => {
    const MAX_ELEMENTS = 400;
    const MAX_TEXT = 20000;
    const MAX_NAME = 80;
    // Refs live on the elements as `data-cesar-ref` (state in this world does not
    // survive between evaluations); the counter lives on <html>.
    const ATTR = "data-cesar-ref";
    // Every element carrying a ref, open shadow roots included.
    const tagged = (root = document, out = []) => {
      for (const el of root.querySelectorAll(`[${ATTR}]`)) out.push(el);
      for (const el of root.querySelectorAll("*")) if (el.shadowRoot) tagged(el.shadowRoot, out);
      return out;
    };
    let nextRef = 0;
    const refOf = (el) => {
      if (!nextRef) {
        // Never trust a counter the page could set: continue after the highest ref.
        nextRef = tagged().reduce((m, e) => Math.max(m, parseInt(e.getAttribute(ATTR), 10) || 0), 0) + 1;
      }
      let r = el.getAttribute(ATTR);
      if (!r) {
        r = String(nextRef++);
        el.setAttribute(ATTR, r);
      }
      return r;
    };
    // The page shares this DOM: a ref that became ambiguous (copied) or hidden is
    // refused instead of acting on an element the agent never saw.
    const get = (r) => {
      const all = tagged().filter((e) => e.getAttribute(ATTR) === String(Number(r)));
      if (all.length === 0) throw new Error(`ref ${r} não existe mais nesta página; chame read_page de novo`);
      if (all.length > 1) throw new Error(`ref ${r} está ambíguo nesta página; chame read_page de novo`);
      if (!visible(all[0]) && all[0].tagName !== "OPTION") throw new Error(`ref ${r} está oculto; chame read_page de novo`);
      return all[0];
    };

    // Virtual cursor: shows the user where the agent is about to act. Lives in a
    // shadow root so page styles can't touch it, and never takes pointer events.
    const CURSOR_ID = "cesar-agent-cursor";
    const MOVE_MS = 380;
    const cursorHost = () => {
      let host = document.getElementById(CURSOR_ID);
      if (host && host.shadowRoot) return host;
      if (host) host.removeAttribute("id"); // a page element with our id
      host = document.createElement("div");
      host.id = CURSOR_ID;
      host.style.cssText = "position:fixed;left:0;top:0;width:0;height:0;z-index:2147483647;pointer-events:none;";
      const root = host.attachShadow({ mode: "open" });
      root.innerHTML = `<style>
        .c{position:fixed;left:0;top:0;transition:transform ${MOVE_MS}ms cubic-bezier(.2,.8,.2,1);will-change:transform;filter:drop-shadow(0 2px 4px rgba(0,0,0,.45))}
        .tag{position:absolute;left:18px;top:18px;background:#A970FF;color:#fff;font:600 11px/1 system-ui,sans-serif;padding:4px 7px;border-radius:9px;white-space:nowrap}
        .ring{position:fixed;left:0;top:0;width:28px;height:28px;margin:-14px 0 0 -14px;border-radius:50%;border:2px solid #A970FF;opacity:0}
        .c.rec{transition:none}
        .ring.on{animation:p 480ms ease-out}
        .c.neutral path{fill:#000}
        .c.neutral .tag{display:none}
        .ring.neutral{border-color:#fff;box-shadow:0 0 0 1px rgba(0,0,0,.6)}
        .pill{position:fixed;right:16px;bottom:16px;background:#A970FF;color:#fff;font:600 12px/1 system-ui,sans-serif;padding:7px 11px;border-radius:12px;white-space:nowrap;box-shadow:0 2px 6px rgba(0,0,0,.35)}
        @keyframes p{from{transform:var(--at) scale(.4);opacity:.95}to{transform:var(--at) scale(1.9);opacity:0}}
      </style>
      <div class="ring"></div>
      <div class="c"><svg width="22" height="22" viewBox="0 0 22 22"><path d="M3 2 L3 18 L7.5 13.8 L10.6 20.5 L13.4 19.2 L10.4 12.7 L16.5 12.4 Z" fill="#A970FF" stroke="#fff" stroke-width="1.4" stroke-linejoin="round"/></svg><span class="tag">Claude</span></div>`;
      document.documentElement.appendChild(host);
      const c = root.querySelector(".c");
      c.style.transform = `translate(${innerWidth / 2}px, ${innerHeight / 2}px)`;
      host.dataset.x = innerWidth / 2;
      host.dataset.y = innerHeight / 2;
      return host;
    };
    const point = (r) => {
      const el = get(r);
      el.scrollIntoView({ block: "center", inline: "center" });
      const rect = el.getBoundingClientRect();
      const x = Math.round(rect.x + Math.min(rect.width / 2, 40));
      const y = Math.round(rect.y + rect.height / 2);
      const host = cursorHost();
      if (host.dataset.rec) {
        // Recording: cursorTick() moves it (CSS transitions freeze in a minimized window).
        const [fx, fy] = cursorAt(host, performance.now());
        Object.assign(host.dataset, { fx, fy, movedAt: performance.now() });
      } else {
        host.shadowRoot.querySelector(".c").style.transform = `translate(${x}px, ${y}px)`;
      }
      host.dataset.x = x;
      host.dataset.y = y;
      return { ok: true, waitMs: MOVE_MS };
    };
    // JS versions of the CSS easings (state lives on the host: this world is rebuilt
    // on every call).
    const bezier = (x1, y1, x2, y2) => (t) => {
      const at = (a, b, u) => 3 * a * u * (1 - u) * (1 - u) + 3 * b * u * u * (1 - u) + u * u * u;
      let lo = 0, hi = 1, u = t;
      for (let i = 0; i < 20; i++) {
        u = (lo + hi) / 2;
        if (at(x1, x2, u) < t) lo = u;
        else hi = u;
      }
      return at(y1, y2, u);
    };
    const MOVE_EASE = bezier(0.2, 0.8, 0.2, 1);
    const PULSE_EASE = bezier(0, 0, 0.58, 1); // ease-out
    const PULSE_MS = 480;
    // Where the recording-mode cursor is at `now`, along its last move.
    const cursorAt = (host, now) => {
      const d = host.dataset;
      const to = [Number(d.x), Number(d.y)];
      if (d.movedAt === undefined) return to;
      const t = Math.min(1, Math.max(0, (now - Number(d.movedAt)) / MOVE_MS));
      const k = MOVE_EASE(t);
      return [Number(d.fx) + (to[0] - Number(d.fx)) * k, Number(d.fy) + (to[1] - Number(d.fy)) * k];
    };
    // Recording only: places the cursor and the click ring for this instant. Called
    // before every captured frame.
    const cursorTick = () => {
      const host = document.getElementById(CURSOR_ID);
      if (!host || !host.dataset.rec) return { ok: true };
      const now = performance.now();
      const [x, y] = cursorAt(host, now);
      const root = host.shadowRoot;
      root.querySelector(".c").style.transform = `translate(${x}px, ${y}px)`;
      const ring = root.querySelector(".ring");
      const e = (now - Number(host.dataset.pulseAt || -1e9)) / PULSE_MS;
      if (e >= 0 && e < 1) {
        const k = PULSE_EASE(e);
        ring.style.transform = `translate(${host.dataset.x}px, ${host.dataset.y}px) scale(${0.4 + 1.5 * k})`;
        ring.style.opacity = String(0.95 * (1 - k));
      } else {
        ring.style.opacity = "0";
      }
      return { ok: true };
    };
    const cursorVisible = (on) => {
      const host = document.getElementById(CURSOR_ID);
      if (host) host.style.visibility = on ? "visible" : "hidden";
      return { ok: true };
    };
    // null = normal look; false = neutral arrow/ring, no tag, no pill; true = normal
    // look plus the "Agente de IA" pill. Idempotent.
    const cursorStyle = (badge) => {
      const host = cursorHost();
      const root = host.shadowRoot;
      const c = root.querySelector(".c");
      const ring = root.querySelector(".ring");
      if (badge === null) {
        if (host.dataset.rec) {
          // Back to CSS motion: settle where the cursor was headed.
          delete host.dataset.rec;
          delete host.dataset.movedAt;
          delete host.dataset.pulseAt;
          c.classList.remove("rec");
          c.style.transform = `translate(${host.dataset.x}px, ${host.dataset.y}px)`;
          ring.style.transform = "";
          ring.style.opacity = "";
        }
      } else if (!host.dataset.rec) {
        host.dataset.rec = "1";
        c.classList.add("rec");
      }
      const neutral = badge === false;
      root.querySelector(".c").classList.toggle("neutral", neutral);
      root.querySelector(".ring").classList.toggle("neutral", neutral);
      const pill = root.querySelector(".pill");
      if (badge === true && !pill) {
        const el = document.createElement("div");
        el.className = "pill";
        el.textContent = "Agente de IA";
        root.appendChild(el);
      } else if (badge !== true && pill) {
        pill.remove();
      }
      return { ok: true };
    };
    const pulse = () => {
      const host = document.getElementById(CURSOR_ID);
      if (!host) return;
      if (host.dataset.rec) {
        host.dataset.pulseAt = performance.now(); // drawn by cursorTick()
        return;
      }
      const ring = host.shadowRoot.querySelector(".ring");
      ring.style.setProperty("--at", `translate(${host.dataset.x}px, ${host.dataset.y}px)`);
      ring.classList.remove("on");
      void ring.offsetWidth; // restart the animation
      ring.classList.add("on");
    };

    // Well-formed UTF-16: a lone surrogate would make the JSON reply unreadable.
    const wellFormed = (s) => s.replace(/[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/g, "\uFFFD");
    const cut = (s, n) => {
      const chars = Array.from(wellFormed(s));
      return chars.length > n ? chars.slice(0, n - 1).join("") + "…" : chars.join("");
    };
    const clean = (s) => (s || "").replace(/\s+/g, " ").trim();
    const short = (s) => cut(clean(s), MAX_NAME);
    const visible = (el) => {
      const r = el.getBoundingClientRect();
      if (r.width === 0 && r.height === 0) return false;
      const st = getComputedStyle(el);
      return st.visibility !== "hidden" && st.display !== "none" && st.opacity !== "0";
    };

    const INTERACTIVE_ROLES = new Set([
      "button", "link", "checkbox", "radio", "tab", "menuitem", "option", "switch",
      "textbox", "searchbox", "combobox", "slider", "spinbutton",
    ]);
    const role = (el) => {
      const explicit = el.getAttribute("role");
      if (explicit) return explicit;
      const tag = el.tagName.toLowerCase();
      switch (tag) {
        case "a": return el.hasAttribute("href") ? "link" : "";
        case "button": case "summary": return "button";
        case "select": return "combobox";
        case "textarea": return "textbox";
        case "img": return "img";
        case "nav": return "navigation";
        case "main": return "main";
        case "form": return "form";
        case "dialog": return "dialog";
        case "h1": case "h2": case "h3": case "h4": case "h5": case "h6": return "heading";
        case "input": {
          const t = (el.getAttribute("type") || "text").toLowerCase();
          if (t === "hidden") return "";
          if (["submit", "button", "reset", "image"].includes(t)) return "button";
          if (t === "checkbox" || t === "radio") return t;
          if (t === "search") return "searchbox";
          if (t === "range") return "slider";
          return "textbox";
        }
      }
      if (el.isContentEditable && el.parentElement && !el.parentElement.isContentEditable) return "textbox";
      return "";
    };
    const isInteractive = (el, r) =>
      INTERACTIVE_ROLES.has(r) ||
      el.hasAttribute("onclick") ||
      (el.tabIndex >= 0 && el.hasAttribute("tabindex"));

    const name = (el) => {
      const aria = el.getAttribute("aria-label");
      if (aria) return short(aria);
      const by = el.getAttribute("aria-labelledby");
      if (by) {
        const t = by.split(/\s+/).map((id) => document.getElementById(id)?.innerText || "").join(" ");
        if (clean(t)) return short(t);
      }
      if (el.labels && el.labels.length) return short(el.labels[0].innerText);
      for (const a of ["alt", "title", "placeholder"]) {
        if (el.getAttribute(a)) return short(el.getAttribute(a));
      }
      if (el.tagName === "INPUT" && ["submit", "button", "reset"].includes(el.type)) return short(el.value);
      return short(el.innerText || el.textContent);
    };
    const state = (el, r) => {
      const parts = [];
      if (r === "textbox" || r === "searchbox" || r === "combobox") {
        const v = el.isContentEditable ? el.innerText : el.value;
        if (v) parts.push(`valor: "${short(v)}"`);
      }
      if (r === "checkbox" || r === "radio" || r === "switch") parts.push(el.checked ? "marcado" : "desmarcado");
      if (el.disabled) parts.push("desabilitado");
      if (r === "heading") parts.push(`nível ${el.tagName.slice(1) || el.getAttribute("aria-level") || ""}`);
      const rect = el.getBoundingClientRect();
      if (rect.bottom < 0 || rect.top > innerHeight) parts.push("fora da tela");
      return parts.length ? ` (${parts.join(", ")})` : "";
    };

    const snapshot = (interactiveOnly) => {
      const lines = [`${document.title} — ${location.href}`];
      let count = 0;
      let truncated = false;
      const walk = (node, depth) => {
        for (const el of node.children) {
          if (count >= MAX_ELEMENTS) { truncated = true; return; }
          if (el.id === CURSOR_ID) continue;
          if (!visible(el) && el.tagName !== "DETAILS") continue;
          const r = role(el);
          const keep = isInteractive(el, r) ||
            (!interactiveOnly && ["heading", "img", "navigation", "main", "form", "dialog"].includes(r));
          if (keep) {
            const container = ["navigation", "main", "form", "dialog"].includes(r);
            const n = container ? short(el.getAttribute("aria-label") || el.getAttribute("title")) : name(el);
            if (r === "img" && !n) { walk(el, depth); continue; }
            lines.push(`${"  ".repeat(depth)}[${refOf(el)}] ${r || el.tagName.toLowerCase()} "${n}"${state(el, r)}`);
            count++;
            // An interactive element's inside is described by its name.
            if (!isInteractive(el, r)) walk(el, depth + 1);
          } else {
            if (el.shadowRoot) walk(el.shadowRoot, depth);
            walk(el, depth);
          }
        }
      };
      if (document.body) walk(document.body, 0);
      if (truncated) lines.push(`… (cortado em ${MAX_ELEMENTS} elementos; use interactive_only ou scroll)`);
      return lines.join("\n");
    };

    // The submit button a click on `el` would activate: the element itself, a button
    // it sits inside, or the control of a label. `type` via the IDL property, which
    // turns invalid values into "submit" like the browser does.
    const submitter = (el) => {
      let t = el.closest("button, input, label") || el;
      if (t.tagName === "LABEL") t = t.control || t;
      const isSubmit = (t.tagName === "BUTTON" && t.type === "submit") ||
        (t.tagName === "INPUT" && (t.type === "submit" || t.type === "image"));
      return isSubmit && t.form ? t : null;
    };
    const FORM = HTMLFormElement.prototype;
    const confirmFor = (form, by) => {
      const pay = FORM.querySelector.call(form, '[autocomplete^="cc-"], [autocomplete*=" cc-"]');
      let host = location.host;
      // A submitter's formaction overrides the form's action.
      const target = (by && by.hasAttribute("formaction") ? by.formAction : null) || FORM.getAttribute.call(form, "action");
      try { host = new URL(target || location.href, location.href).host; } catch (_) {}
      return { needsConfirm: pay ? "payment" : "form", host };
    };
    // `approved` is the host the user allowed (or false): anything else asks again.
    const gate = (form, by, approved) => {
      const c = confirmFor(form, by);
      return approved === c.host ? null : c;
    };
    // Prototype methods: a field named "requestSubmit" would shadow form.requestSubmit.
    const submit = (form) => (FORM.requestSubmit ? FORM.requestSubmit.call(form) : FORM.submit.call(form));

    const click = (r, force) => {
      const el = get(r);
      el.scrollIntoView({ block: "center", inline: "center" });
      const by = submitter(el);
      if (by) {
        const ask = gate(by.form, by, force);
        if (ask) return ask;
      }
      pulse();
      const rect = el.getBoundingClientRect();
      const opts = { bubbles: true, cancelable: true, composed: true, clientX: rect.x + rect.width / 2, clientY: rect.y + rect.height / 2, button: 0 };
      el.dispatchEvent(new PointerEvent("pointerdown", opts));
      el.dispatchEvent(new MouseEvent("mousedown", opts));
      if (el.focus) el.focus();
      el.dispatchEvent(new PointerEvent("pointerup", opts));
      el.dispatchEvent(new MouseEvent("mouseup", opts));
      el.click();
      return { ok: true };
    };

    const setValue = (el, text) => {
      if (el.isContentEditable) {
        el.textContent = text;
      } else {
        const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype
          : el instanceof HTMLSelectElement ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
        Object.getOwnPropertyDescriptor(proto, "value").set.call(el, text);
      }
      el.dispatchEvent(new InputEvent("input", { bubbles: true, composed: true, data: text, inputType: "insertText" }));
      el.dispatchEvent(new Event("change", { bubbles: true }));
    };

    const typeText = (r, text, doSubmit, force) => {
      const el = get(r);
      el.scrollIntoView({ block: "center" });
      if (el.focus) el.focus();
      pulse();
      setValue(el, text);
      if (!doSubmit) return { ok: true };
      const form = el.form || el.closest("form");
      if (form) {
        const ask = gate(form, null, force);
        if (ask) return ask;
        submit(form);
        return { ok: true };
      }
      return key("Enter", force);
    };

    const KEYS = { Enter: 13, Escape: 27, Tab: 9, Backspace: 8, ArrowUp: 38, ArrowDown: 40, ArrowLeft: 37, ArrowRight: 39, Space: 32, " ": 32 };
    const key = (name, force) => {
      const el = document.activeElement || document.body;
      const form = el.form || (el.closest && el.closest("form"));
      if (name === "Enter" && form && el.tagName !== "TEXTAREA") {
        const ask = gate(form, null, force);
        if (ask) return ask;
      }
      const keyName = name === "Space" ? " " : name;
      const opts = { key: keyName, code: name, keyCode: KEYS[name] || 0, which: KEYS[name] || 0, bubbles: true, cancelable: true, composed: true };
      const goOn = el.dispatchEvent(new KeyboardEvent("keydown", opts));
      el.dispatchEvent(new KeyboardEvent("keyup", opts));
      if (goOn) {
        if (name === "Enter" && form && el.tagName !== "TEXTAREA") submit(form);
        else if (name === "Enter" && el.click && ["A", "BUTTON"].includes(el.tagName)) el.click();
        else if (name === "Tab") {
          const all = [...document.querySelectorAll("a[href], button, input, select, textarea, [tabindex]")]
            .filter((e) => e.tabIndex >= 0 && !e.disabled && visible(e));
          const i = all.indexOf(el);
          (all[i + 1] || all[0])?.focus();
        }
      }
      return { ok: true };
    };

    const scroll = (r, dy) => {
      if (r) get(r).scrollIntoView({ block: "center" });
      else window.scrollBy(0, dy);
      return { ok: true, scrollY: Math.round(window.scrollY), height: document.documentElement.scrollHeight };
    };

    const text = () => cut(document.body ? document.body.innerText : "", MAX_TEXT);

    return { snapshot, text, click, type: typeText, key, scroll, point, cursorVisible, cursorStyle, cursorTick };
  })();
}
