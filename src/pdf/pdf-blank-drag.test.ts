/**
 * Intent: a drag that starts in the blank space beside body text, or on a link
 * (citations, URLs), selects text, while a plain click on a link still opens
 * it. A drag straying off the glyphs keeps its range at the nearest text.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { pdfSelectedOrCachedPlainText } from "./pdf-text-layer-selection";
import { glyphLayer, mockGlyphBox, withSelection } from "./pdf-text-layer-test-utils";

vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({ writeText: vi.fn(async () => undefined) }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => undefined) }));

afterEach(() => {
  document.body.replaceChildren();
  document.getSelection()?.removeAllRanges();
  vi.mocked(invoke).mockClear();
});

const LAYER_BOX = { left: 0, top: 0, right: 600, bottom: 800 };

/** Two lines of a column at x 100..300, the second one indented to x 120; each 12 px tall with a 8 px gap. */
function page() {
  const { layer, spans } = glyphLayer("alpha beta gamma", "delta epsilon");
  mockGlyphBox(layer, LAYER_BOX);
  mockGlyphBox(spans[0]!, { left: 100, top: 100, right: 300, bottom: 112 });
  mockGlyphBox(spans[1]!, { left: 120, top: 120, right: 300, bottom: 132 });
  const host = document.createElement("div");
  host.className = "page";
  layer.replaceWith(host);
  host.append(layer);
  const canvas = document.createElement("canvas");
  host.prepend(canvas);
  const link = document.createElement("a");
  link.href = "#cite.1";
  const annotations = document.createElement("div");
  annotations.className = "annotationLayer";
  annotations.append(link);
  host.append(annotations);
  return { layer, spans, canvas, link };
}

const mouse = (type: string, x: number, y: number, init: PointerEventInit = {}) =>
  new PointerEvent(type, { bubbles: true, cancelable: true, button: 0, pointerType: "mouse", clientX: x, clientY: y, ...init });

function drag(target: Element, from: [number, number], to: [number, number]) {
  target.dispatchEvent(mouse("pointerdown", ...from));
  document.dispatchEvent(mouse("pointermove", ...to));
  document.dispatchEvent(mouse("pointerup", ...to));
}

describe("a drag from blank space or a link", () => {
  it.each([
    ["the indent before a line", [105, 126], [250, 126], "delta eps"],
    ["the gap between two lines", [150, 116], [250, 106], "a beta g"],
    ["past the end of a line", [450, 106], [150, 106], "a beta gamma"],
  ] as const)("selects the line from %s", async (_name, from, to, text) => {
    const { layer, canvas } = page();
    await withSelection(layer, () => {
      drag(canvas, [...from], [...to]);
      expect(pdfSelectedOrCachedPlainText()).toBe(text);
    });
  });

  it("selects from a press on a link, and the click that follows does not open it", async () => {
    const { layer, link } = page();
    const opened = vi.fn();
    link.addEventListener("click", opened);
    await withSelection(layer, async () => {
      drag(link, [150, 106], [250, 106]);
      expect(pdfSelectedOrCachedPlainText()).toBe("a beta g");
      link.click();
      expect(opened).not.toHaveBeenCalled();
      await new Promise((resolve) => setTimeout(resolve));
      link.click();
      expect(opened).toHaveBeenCalledOnce();
    });
  });

  it("lets a click on a link open it, with no selection", async () => {
    const { layer, link } = page();
    const opened = vi.fn();
    link.addEventListener("click", opened);
    await withSelection(layer, () => {
      link.dispatchEvent(mouse("pointerdown", 150, 106));
      document.dispatchEvent(mouse("pointermove", 151, 106));
      document.dispatchEvent(mouse("pointerup", 151, 106));
      link.click();
      expect(opened).toHaveBeenCalledOnce();
      expect(pdfSelectedOrCachedPlainText()).toBe("");
    });
  });

  it("keeps a drag that strays far off the glyphs at the nearest text, not the page start", async () => {
    const { layer, canvas } = page();
    await withSelection(layer, () => {
      drag(canvas, [105, 126], [590, 700]);
      const text = pdfSelectedOrCachedPlainText();
      expect(text).toContain("delta");
      expect(text).not.toContain("alpha");
    });
  });

  it("starts nothing from a press far from any text line", async () => {
    const { layer, canvas } = page();
    await withSelection(layer, () => {
      drag(canvas, [300, 500], [350, 520]);
      expect(pdfSelectedOrCachedPlainText()).toBe("");
    });
  });
});
