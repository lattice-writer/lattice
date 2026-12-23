import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { transform } from "esbuild";
import { transformOpenSlideDeckDrawn } from "./deck-drawn-patch.mjs";
import { KEEP_FRAMES, transformOpenSlideExportFrames } from "./export-frames-patch.mjs";

// The bug: with the Mac app hidden, a deck's export stood at the page it had
// reached, because WebKit runs no animation frames in a hidden page.

const ROUTE = "node_modules/@open-slide/core/src/app/routes/slide.tsx";
const runtimeId = `/runtime/${ROUTE}?direct`;

test("patches the pinned slide route's exports", async () => {
  const route = await readFile(new URL(`./${ROUTE}`, import.meta.url), "utf8");
  const patched = transformOpenSlideExportFrames(transformOpenSlideDeckDrawn(route, runtimeId), runtimeId);
  await transform(patched, { loader: "tsx" });
  assert.equal(transformOpenSlideExportFrames(route, "/project/slides/talk/index.tsx"), null);
  assert.throws(() => transformOpenSlideExportFrames("changed", runtimeId), /slide HTML export/);
});

/** A page whose frames come only when the test paints one. */
async function page(visibilityState) {
  const frames = new Map();
  let ids = 0;
  const window = {
    requestAnimationFrame(callback) {
      frames.set(++ids, callback);
      return ids;
    },
    cancelAnimationFrame: (id) => frames.delete(id),
  };
  const listeners = new Set();
  const document = {
    visibilityState,
    addEventListener: (_, listener) => listeners.add(listener),
    removeEventListener: (_, listener) => listeners.delete(listener),
  };
  const { code } = await transform(KEEP_FRAMES, { loader: "ts" });
  const keepFrames = new Function("window", "document", `${code}\nreturn latticeKeepFrames;`)(window, document);
  const hide = () => {
    document.visibilityState = "hidden";
    for (const listener of listeners) listener();
  };
  return { window, frames, listeners, hide, keepFrames };
}

const frame = (window) => new Promise((resolve) => window.requestAnimationFrame(resolve));

test("an export in a hidden page gets its frames without one being painted", async () => {
  const { window, frames, listeners, keepFrames } = await page("hidden");
  const request = window.requestAnimationFrame;
  await keepFrames(async () => {
    await frame(window);
    await frame(window);
  });
  assert.equal(frames.size, 0);
  assert.equal(listeners.size, 0);
  assert.equal(window.requestAnimationFrame, request);
});

test("a frame owed when the window goes out of sight still runs", async () => {
  const { window, hide, keepFrames } = await page("visible");
  await keepFrames(async () => {
    const owed = frame(window);
    hide();
    await owed;
  });
});

test("a visible page waits for its own frames, and a cancelled one never runs", async () => {
  const { window, frames, hide, keepFrames } = await page("visible");
  await keepFrames(async () => {
    const ran = [];
    window.requestAnimationFrame(() => ran.push("painted"));
    const cancelled = window.requestAnimationFrame(() => ran.push("cancelled"));
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(ran, []);
    window.cancelAnimationFrame(cancelled);
    for (const callback of [...frames.values()]) callback(0);
    hide();
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(ran, ["painted"]);
  });
});
