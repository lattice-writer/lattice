import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";
import { GlobalWorkerOptions } from "pdfjs-dist";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
// PDF.js 6 calls Map#getOrInsertComputed, which Node 22 (CI) lacks.
import "../../public/polyfills.js";

// The ESM build is the one the app bundles; `main` is the UMD one.
const require = createRequire(import.meta.url);
const esmUrl = (name: string, file: string) =>
  pathToFileURL(join(dirname(require.resolve(`${name}/package.json`)), file)).href;

// Under jsdom, Node's fetch and structuredClone (which PDF.js, having no Worker
// here, uses to message itself) return byte arrays that fail PDF.js's
// `instanceof Uint8Array`, so no document loads without these two stubs.
beforeEach(() => vi.stubGlobal("structuredClone", (value: unknown) => value));
afterEach(() => vi.unstubAllGlobals());

let PDFSlick: typeof import("@pdfslick/core").PDFSlick;
beforeAll(async () => {
  GlobalWorkerOptions.workerSrc = esmUrl("pdfjs-dist", "build/pdf.worker.mjs");
  ({ PDFSlick } = await import(/* @vite-ignore */ esmUrl("@pdfslick/core", "dist/esm/index.js")));
});

/** Serves a blank one-page PDF of the given size in points, without an xref table (PDF.js rebuilds it). */
function onePagePdf(width: number, height: number): string {
  const objects = [
    "<</Type/Catalog/Pages 2 0 R>>",
    "<</Type/Pages/Kids[3 0 R]/Count 1>>",
    `<</Type/Page/Parent 2 0 R/MediaBox[0 0 ${width} ${height}]>>`,
  ];
  const body = objects.map((object, index) => `${index + 1} 0 obj${object}endobj\n`).join("");
  const pdf = `%PDF-1.7\n${body}trailer<</Root 1 0 R>>\n%%EOF`;
  const bytes = Uint8Array.from(pdf, (char) => char.charCodeAt(0));
  const stream = new ReadableStream({
    start(controller) {
      controller.enqueue(bytes);
      controller.close();
    },
  });
  vi.stubGlobal("fetch", async () => new Response(stream));
  return "https://lattice.test/page.pdf";
}

function createSlick() {
  const container = document.createElement("div");
  // PDF.js's viewer refuses a container that is not absolutely positioned.
  container.style.position = "absolute";
  const viewer = document.createElement("div");
  container.append(viewer);
  document.body.append(container);
  const slick = new PDFSlick({ container, viewer });
  const get = vi.spyOn(slick.l10n, "get");
  const dispose = () => {
    slick.unbindEvents();
    container.remove();
  };
  return { slick, get, dispose };
}

/** What PDFSlick asked the installed PDF.js for, with what came back. */
async function lookups(get: ReturnType<typeof createSlick>["get"]) {
  const results = await Promise.all(get.mock.results.map((result) => result.value));
  return Object.fromEntries(get.mock.calls.map(([id], index) => [String(id), results[index]]));
}

// PDFSlick falls back to its own English when an ID is unknown, so a renamed
// message only shows as an ID that resolves to nothing.
it.each([
  { size: "letter", width: 612, height: 792, orientation: "portrait" },
  { size: "legal", width: 1008, height: 612, orientation: "landscape" },
  { size: "a-three", width: 841.89, height: 1190.55, orientation: "portrait" },
  { size: "a-four", width: 595, height: 842, orientation: "portrait" },
])("resolves the page size IDs PDFSlick asks for on a $size page", async ({ size, width, height, orientation }) => {
  const { slick, get, dispose } = createSlick();
  try {
    await slick.loadDocument(onePagePdf(width, height));
    await vi.waitFor(() => expect(slick.store.getState().pageSize).toBeDefined(), { timeout: 4000 });
    const found = await lookups(get);
    expect(Object.keys(found)).toEqual(
      expect.arrayContaining([
        "pdfjs-document-properties-page-size-unit-inches",
        `pdfjs-document-properties-page-size-name-${size}`,
        `pdfjs-document-properties-page-size-orientation-${orientation}`,
      ]),
    );
    for (const [id, message] of Object.entries(found)) expect(message, id).toEqual(expect.stringMatching(/./));
  } finally {
    dispose();
  }
});

it("resolves the message PDFSlick shows when printing before the pages are ready", async () => {
  const { slick, get, dispose } = createSlick();
  const alert = vi.spyOn(window, "alert").mockImplementation(() => {});
  // With no document there are no pages to wait for, and PDFSlick would print.
  vi.spyOn(slick.viewer, "pageViewsReady", "get").mockReturnValue(false);
  try {
    window.dispatchEvent(new Event("beforeprint"));
    await vi.waitFor(() => expect(alert).toHaveBeenCalled());
    const found = await lookups(get);
    expect(found["pdfjs-printing-not-ready"]).toEqual(expect.stringMatching(/./));
    expect(alert).toHaveBeenCalledWith(found["pdfjs-printing-not-ready"]);
  } finally {
    alert.mockRestore();
    dispose();
  }
});
