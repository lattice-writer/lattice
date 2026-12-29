import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { runInNewContext } from "node:vm";
import { transform as transformTsx } from "esbuild";
import { transformOpenSlideSelectionBox } from "./inspector-patch.mjs";

// The bug: a side panel narrowing the pane refits the slide after the overlay
// has measured it, and the selection box stayed where the slide had been.
test("measures the selection box again when the slide's frame is refitted", async () => {
  const path = "node_modules/@open-slide/core/src/app/components/inspector/inspect-overlay.tsx";
  const source = await readFile(new URL(`./${path}`, import.meta.url), "utf8");
  const transformed = transformOpenSlideSelectionBox(source, `/runtime/${path}?direct`);
  await transformTsx(transformed, { loader: "tsx" });
  const effect = transformed.match(/useLayoutEffect\(\(\) => \{\n {4}if \(!active\) return;([\s\S]*?)\n {2}\}, \[active, displayed, hover, opsVersion\]\);/)[1];
  const { code } = await transformTsx(`function track() {${effect}\n} track();`, { loader: "ts" });
  let slide = { left: 30, top: 200, width: 620, height: 349 };
  const frame = {};
  const overlay = { getBoundingClientRect: () => ({ left: 0, top: 0 }) };
  const anchor = { isConnected: true, getBoundingClientRect: () => ({ ...slide }) };
  const observed = new Map();
  let box;
  runInNewContext(code, {
    opsVersion: 0,
    displayed: [{ anchor }],
    hover: null,
    overlayRef: { current: overlay },
    measureRef: {},
    frameIds: { current: new Map() },
    nextFrameId: { current: 0 },
    readCanvas: () => ({ root: { parentElement: frame, getBoundingClientRect: () => ({ ...slide }) }, scale: 1 }),
    setFrames: (update) => { box = update(box ?? []); },
    setHoverFrame() {},
    setCanvasFrame() {},
    setScale() {},
    ResizeObserver: class {
      constructor(callback) { this.callback = callback; }
      observe(element) { observed.set(element, this.callback); }
      disconnect() {}
    },
    performance: { now: () => 0 },
    requestAnimationFrame: () => 0,
    cancelAnimationFrame() {},
    window: { addEventListener() {}, removeEventListener() {} },
  });
  assert.equal(box[0].width, 620);

  slide = { left: 90, top: 120, width: 494, height: 278 };
  observed.get(frame)?.();
  assert.equal(box[0].width, 494);
  assert.equal(box[0].left, 90);
});
