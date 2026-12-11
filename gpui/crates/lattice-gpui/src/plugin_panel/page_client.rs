//! The script a plugin panel's page gets before its own: `window.lattice`,
//! and the page's console and errors sent on to the panel's log.

/// What the page's script calls: `window.lattice`, over the island bridge.
/// Run in the main frame after the bridge, before the page's own scripts.
pub const PAGE_CLIENT: &str = r#"
(() => {
  const host = window.latticeHost;
  const failure = (error) => {
    let code = "failed";
    let message = String((error && error.message) || error);
    try {
      const parsed = JSON.parse(message);
      if (parsed && parsed.code) {
        code = parsed.code;
        message = parsed.message || message;
      }
    } catch (_) {}
    const out = new Error(message);
    out.code = code;
    return out;
  };
  const text = (value) => {
    if (value instanceof Error) return value.stack || value.message;
    if (typeof value === "string") return value;
    try { return JSON.stringify(value); } catch (_) { return String(value); }
  };
  for (const level of ["log", "info", "warn", "error"]) {
    const original = console[level].bind(console);
    console[level] = (...args) => {
      original(...args);
      try { host.post("panel:log", { level, message: args.map(text).join(" ") }); } catch (_) {}
    };
  }
  window.addEventListener("unhandledrejection", (event) => {
    host.post("panel:log", { level: "error", message: "Unhandled rejection: " + text(event.reason) });
  });
  const listeners = new Map();
  host.on("lattice:topic", (update) => {
    for (const listener of [...(listeners.get(update.topic) || [])]) {
      try {
        listener(update.value, update.error ? failure(JSON.stringify(update.error)) : undefined);
      } catch (error) {
        console.error(error);
      }
    }
  });
  let loaded = false;
  Object.defineProperty(window, "lattice", {
    configurable: false,
    writable: false,
    value: Object.freeze({
      read(topic) {
        return host.request("lattice:read", { topic: String(topic) }).catch((error) => {
          throw failure(error);
        });
      },
      subscribe(topic, listener) {
        topic = String(topic);
        if (!listeners.has(topic)) listeners.set(topic, new Set());
        listeners.get(topic).add(listener);
        host
          .request("lattice:subscribe", { topic })
          .then((value) => listener(value, undefined))
          .catch((error) => listener(undefined, failure(error)));
        return () => {
          const set = listeners.get(topic);
          if (!set || !set.delete(listener)) return;
          if (set.size === 0) {
            listeners.delete(topic);
            host.post("lattice:unsubscribe", { topic });
          }
        };
      },
    }),
  });
  window.addEventListener("error", (event) => {
    host.post(loaded ? "panel:log" : "panel:error", { level: "error", message: String(event.message || "error") });
  });
  const ready = () => {
    loaded = true;
    host.ready();
  };
  if (document.readyState === "complete") ready();
  else window.addEventListener("load", ready, { once: true });
})();
"#;
