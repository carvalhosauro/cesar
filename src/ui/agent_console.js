// Agent window only, main world, document start: keeps the page's last console
// messages and uncaught errors so the agent's `console` tool can read them.
(() => {
  if (window.__cesarConsole) return;
  const MAX = 200;
  const buf = [];
  Object.defineProperty(window, "__cesarConsole", { value: buf, enumerable: false });
  const show = (a) => {
    if (a instanceof Error) return a.stack || String(a);
    if (a && typeof a === "object") {
      try { return JSON.stringify(a); } catch (_) { return String(a); }
    }
    return String(a);
  };
  const push = (level, args) => {
    try {
      buf.push({ level, text: args.map(show).join(" ").slice(0, 2000), time: new Date().toISOString() });
      if (buf.length > MAX) buf.shift();
    } catch (_) {}
  };
  for (const level of ["log", "info", "warn", "error", "debug"]) {
    const original = console[level];
    console[level] = function (...args) {
      push(level, args);
      return original.apply(this, args);
    };
  }
  addEventListener("error", (e) => push("error", [`${e.message}${e.filename ? ` (${e.filename}:${e.lineno})` : ""}`]));
  addEventListener("unhandledrejection", (e) => push("error", ["Unhandled rejection: " + show(e.reason)]));
})();
