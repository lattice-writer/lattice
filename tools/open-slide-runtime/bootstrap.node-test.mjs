import assert from "node:assert/strict";
import { test } from "node:test";
import { runInNewContext } from "node:vm";
import { createOpenSlideSessionScript } from "./bootstrap.mjs";

test("applies session preferences before opening authenticated presentation windows", () => {
  const calls = [];
  const stored = new Map();
  const location = new URL("http://127.0.0.1:4321/s/talk");
  const localStorage = { setItem: (key, value) => stored.set(key, value) };
  const window = {
    addEventListener() {},
    open(...args) {
      calls.push(args);
      return null;
    },
  };
  runInNewContext(
    createOpenSlideSessionScript("session-secret", { locale: "zh-CN", theme: "dark" }),
    { localStorage, location, URL, window },
  );

  window.open("/s/talk/presenter", "presenter", "popup,width=1280,height=800");
  window.open("https://example.com/help", "help");

  assert.equal(stored.get("open-slide:locale"), "zh-CN");
  assert.equal(stored.get("theme"), "dark");
  assert.equal(
    calls[0][0],
    "http://127.0.0.1:4321/__lattice/bootstrap?token=session-secret&next=%2Fs%2Ftalk%2Fpresenter",
  );
  assert.deepEqual(calls[0].slice(1), ["presenter", "popup,width=1280,height=800"]);
  assert.equal(calls[1][0], "https://example.com/help");
});

// The ask: under a tint the slide editor's toolbar, canvas surround and
// thumbnail rail take the surface of the Lattice panel around the frame.
test("takes the workspace's tint as the editor's ground, and only from the workspace", () => {
  const style = new Map();
  let receive;
  const window = {
    parent: {},
    open: () => null,
    addEventListener: (type, listener) => { if (type === "message") receive = listener; },
  };
  const document = {
    documentElement: { style: { setProperty: (name, value) => style.set(name, value), removeProperty: (name) => style.delete(name) } },
  };
  runInNewContext(createOpenSlideSessionScript("session-secret"), {
    window, document, localStorage: { setItem() {} }, location: new URL("http://127.0.0.1:4321/s/talk"), URL,
  });
  const surface = (color) => ({ type: "lattice:surface", color });

  receive({ source: {}, data: surface("#191c1a") });
  assert.equal(style.size, 0);
  receive({ source: window.parent, data: surface("#191c1a") });
  assert.deepEqual(Object.fromEntries(style), { "--background": "#191c1a", "--canvas": "#191c1a", "--sidebar": "#191c1a" });
  receive({ source: window.parent, data: surface(null) });
  assert.equal(style.size, 0);
});
