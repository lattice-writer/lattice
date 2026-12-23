import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { build } from "esbuild";
import { transformOpenSlidePrintExport } from "./print-export-patch.mjs";

const EXPORT_PDF = "node_modules/@open-slide/core/src/app/lib/export-pdf.ts";
const runtimeId = `/runtime/${EXPORT_PDF}?direct`;
const GRADIENT = "linear-gradient(135deg, rgb(0, 135, 178), rgb(201, 83, 91))";

// Everything the export imports, reduced to what it calls on the way to print.
const STUBS = {
  react: "export const createElement = () => null;",
  "react-dom/client": "export const createRoot = () => ({ render() {}, unmount() {} });",
  "./design": "export const designToCssVars = () => ({});",
  "./desktop": "export const desktopHost = undefined;",
  "./dom": "export const nextPaint = async () => {}; export const sleep = async () => {};",
  "./page-context": "export const SlidePageProvider = null;",
  "./print-ready":
    "export const isFrameAnimationSettled = () => true; export const waitForDataWaitfor = async () => {}; export const waitForFonts = async () => {};",
  "./sdk": "export const CANVAS_WIDTH = 1920; export const CANVAS_HEIGHT = 1080;",
};

async function patchedExport() {
  const source = await readFile(new URL(`./${EXPORT_PDF}`, import.meta.url), "utf8");
  const { outputFiles } = await build({
    stdin: { contents: transformOpenSlidePrintExport(source, runtimeId), loader: "ts" },
    bundle: true,
    format: "esm",
    write: false,
    plugins: [{
      name: "stubs",
      setup(bundle) {
        bundle.onResolve({ filter: /.*/ }, ({ path }) => ({ path, namespace: "stub" }));
        bundle.onLoad({ filter: /.*/, namespace: "stub" }, ({ path }) => ({ contents: STUBS[path] }));
      },
    }],
  });
  return import(`data:text/javascript,${encodeURIComponent(outputFiles[0].text)}`);
}

const FADE = "linear-gradient(90deg, rgba(0, 135, 120, 0.8), rgba(0, 0, 0, 0))";
const FRAME = { top: 0, left: 0, width: 1920, height: 1080 };

/** An element of a slide as the export sees it: its computed style and where its text sits. */
function node({ backgroundImage = GRADIENT, clip = "border-box", text, children = 0 } = {}) {
  const computed = { backgroundImage, backgroundClip: clip, filter: "none", position: "static" };
  const element = {
    computed,
    style: {},
    childNodes: Array.from({ length: children }, () => ({})),
    text,
    appendChild(child) { this.childNodes.push(child); },
    setAttribute() {},
    closest: () => ({ getBoundingClientRect: () => FRAME }),
  };
  element.ownerDocument = {
    createElement: () => ({ style: {} }),
    createRange: () => ({ selectNodeContents() {}, getBoundingClientRect: () => element.text }),
  };
  return element;
}

/** What `elements` and the print sheet look like as the page goes to print. */
async function printedBy(userAgent, elements) {
  const sheets = [];
  const container = () => ({
    style: { setProperty() {} },
    setAttribute() {},
    appendChild() {},
    remove() {},
    querySelectorAll: () => elements,
  });
  let afterPrint;
  let css;
  const globals = {
    navigator: { userAgent },
    document: {
      title: "",
      head: { appendChild: (sheet) => sheets.push(sheet) },
      body: { appendChild() {} },
      createElement: container,
    },
    window: {
      addEventListener: (_, listener) => { afterPrint = listener; },
      removeEventListener() {},
      print() {
        css = sheets[0].textContent;
        afterPrint();
      },
    },
    // Inline styles win, as they do in a browser.
    getComputedStyle: (element, pseudo) => (pseudo
      ? { backgroundImage: "none", filter: "none" }
      : { ...element.computed, ...element.style }),
  };
  const previous = Object.keys(globals).map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)]);
  for (const [name, value] of Object.entries(globals)) {
    Object.defineProperty(globalThis, name, { value, configurable: true, writable: true });
  }
  try {
    const { exportSlideAsPdf } = await patchedExport();
    await exportSlideAsPdf({ default: [() => null] }, "talk");
  } finally {
    for (const [name, descriptor] of previous) {
      if (descriptor) Object.defineProperty(globalThis, name, descriptor);
      else delete globalThis[name];
    }
  }
  return css;
}

// The Mac app's WKWebView, and the Windows app's WebView2.
const WEBKIT = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)";
const CHROMIUM = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Safari/537.36 Edg/140.0";

test("a WebKit view prints without the zoom, shadow and gradient workarounds", async () => {
  const card = node({ children: 1 });
  const css = await printedBy(WEBKIT, [card]);
  assert.match(css, /\.os-print-frame/);
  assert.doesNotMatch(css, /zoom:|box-shadow: none|background-image: none/);
  // An opaque gradient prints right as it is.
  assert.deepEqual(card.style, {});
});

test("WebKit draws as a bitmap only the gradient text its PDF mask would break", async () => {
  const words = (left, top) => node({ clip: "text", text: { left, top, right: left + 400 } });
  const inside = words(92, 300);
  const nearTop = words(92, 100);
  const nearRight = words(1300, 300);
  await printedBy(WEBKIT, [inside, nearTop, nearRight]);
  assert.equal(inside.style.filter, undefined);
  assert.equal(nearTop.style.filter, "opacity(0.999)");
  assert.equal(nearRight.style.filter, "opacity(0.999)");
});

test("WebKit keeps a fade's transparency and leaves the content over it as text", async () => {
  const overlay = node({ backgroundImage: FADE });
  const card = node({ backgroundImage: FADE, children: 1 });
  await printedBy(WEBKIT, [overlay, card]);
  assert.equal(overlay.style.filter, "opacity(0.999)");
  assert.equal(card.style.filter, undefined);
  assert.equal(card.style.backgroundImage, "none");
  const layer = card.childNodes.at(-1);
  assert.equal(layer.style.backgroundImage, FADE);
  assert.equal(layer.style.filter, "opacity(0.999)");
  assert.equal(layer.style.zIndex, "-1");
});

/** A slide's elements as the mask pass walks them: a page box holding `element`. */
function onPage(element, { children = [] } = {}) {
  const box = (computed, extra) => ({
    computed: { backgroundImage: "none", filter: "none", position: "static", ...computed },
    style: { setProperty(name, value) { this[name] = value; } },
    childNodes: [],
    classList: { contains: () => false },
    querySelectorAll: () => [],
    ...extra,
  });
  const page = box({}, { classList: { contains: (name) => name === "os-print-supersample" } });
  const parent = box({}, { parentElement: page, querySelectorAll: () => children });
  Object.assign(element, box({ maskImage: FADE, ...element }, { parentElement: parent }));
  return { page, parent };
}

test("WebKit filters around a gradient mask, which a filter on the masked element would not reach", async () => {
  const element = {};
  const { page, parent } = onPage(element);
  await printedBy(WEBKIT, [element]);
  assert.equal(element.style.filter, undefined);
  assert.equal(parent.style.filter, "opacity(0.999)");
  assert.equal(page.style.filter, undefined);
});

test("WebKit does not filter a box where that would move what is inside", async () => {
  const element = {};
  let parent;
  const child = {
    computed: {},
    style: {},
    // Placed against the box once the box is filtered, against the page until then.
    getBoundingClientRect: () => ({ left: parent.style.filter ? 40 : 0, top: 0, width: 10, height: 10 }),
  };
  const boxes = onPage(element, { children: [child] });
  parent = boxes.parent;
  await printedBy(WEBKIT, [element]);
  assert.equal(parent.style.filter, "");
  assert.equal(boxes.page.style.filter, "opacity(0.999)");
});

test("WebKit draws an absolutely placed masked element from a copy in a filtered layer", async () => {
  const element = { position: "absolute", animationName: "none", zIndex: "2" };
  const { parent } = onPage(element);
  const rect = { left: 0, top: 0, width: 10, height: 10 };
  const copy = { getBoundingClientRect: () => rect };
  const layers = [];
  parent.insertBefore = (layer) => layers.push(layer);
  Object.assign(element, {
    cloneNode: () => copy,
    getBoundingClientRect: () => rect,
    ownerDocument: { createElement: () => ({ style: {}, appendChild() {} }) },
  });
  await printedBy(WEBKIT, [element]);
  assert.equal(layers[0].style.filter, "opacity(0.999)");
  assert.equal(layers[0].style.zIndex, "2");
  assert.equal(element.style.display, "none");
  assert.equal(parent.style.filter, undefined);
});

test("Chromium keeps upstream's print workarounds", async () => {
  const card = node({ children: 1 });
  const css = await printedBy(CHROMIUM, [card]);
  assert.equal(card.style.backgroundImage, "none");
  assert.match(css, /zoom: 2;/);
  assert.match(css, /box-shadow: none/);
});

test("leaves other modules alone and fails loudly when upstream's export moves", () => {
  assert.equal(transformOpenSlidePrintExport("x", "/project/slides/talk/index.tsx"), null);
  assert.throws(() => transformOpenSlidePrintExport("changed", runtimeId), /PDF export/);
});
