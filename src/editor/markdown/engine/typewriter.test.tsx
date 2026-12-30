/**
 * Typewriter mode (typewriter.ts): the spring that glides the pane, and the
 * caret's line put in the middle of the pane as the writer types or moves.
 */
import { act, cleanup, render, screen } from "@testing-library/react";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import { zoomTo } from "./list-zoom";
import { centredScrollTop, glideStep, type Glide } from "./typewriter";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke }));

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

/** The system's Reduce Motion, as a media query list the rest of the editor can listen on. */
const motion = (reduce: boolean) => (query: string) => ({
  matches: reduce && query.includes("reduce"),
  media: query,
  addEventListener: () => {},
  removeEventListener: () => {},
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

/** A pane 400px tall at the top of the page, scrolled to `top` over 2000px of content. */
function pane(top = 0): HTMLElement {
  const scroller = document.createElement("div");
  scroller.className = "editor-doc-scroll";
  Object.defineProperties(scroller, {
    clientHeight: { value: 400 },
    scrollHeight: { value: 2000 },
  });
  scroller.scrollTop = top;
  scroller.getBoundingClientRect = () => ({ top: 0, bottom: 400, left: 0, right: 600, width: 600, height: 400, x: 0, y: 0, toJSON: () => ({}) });
  return scroller;
}

describe("glideStep", () => {
  it("settles on the target in about a quarter of a second without passing it", () => {
    let glide: Glide = { position: 0, velocity: 0 };
    const seen: number[] = [];
    for (let frame = 0; frame < 30; frame += 1) {
      glide = glideStep(glide, 300, 1 / 60);
      seen.push(glide.position);
    }
    expect(Math.max(...seen)).toBeLessThanOrEqual(300);
    expect(seen[14]).toBeGreaterThan(290);
    expect(300 - seen.at(-1)!).toBeLessThan(0.5);
  });

  it("takes a long frame in one step without overshooting", () => {
    expect(glideStep({ position: 0, velocity: 0 }, 100, 0.05).position).toBeLessThan(100);
  });
});

describe("centredScrollTop", () => {
  it("puts the caret's line in the middle, within the pane's range", () => {
    expect(centredScrollTop(pane(100), { top: 390, bottom: 410 })).toBe(300);
    expect(centredScrollTop(pane(0), { top: 50, bottom: 70 })).toBe(0);
    expect(centredScrollTop(pane(1500), { top: 390, bottom: 410 })).toBe(1600);
  });
});

describe("typewriter mode in the editor", () => {
  function open(typewriter: boolean) {
    const scroller = pane(0);
    document.body.append(scroller);
    render(<LatticeVisualMarkdownEditor text={"one\n\ntwo\n"} activePath="notes.md" typewriter={typewriter} onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />, { container: scroller });
    const { editor } = surface();
    vi.spyOn(editor.view, "coordsAtPos").mockImplementation(() => ({ left: 10, right: 11, top: 690, bottom: 710 }));
    vi.spyOn(editor.view, "hasFocus").mockReturnValue(true);
    return { editor, scroller };
  }

  const frames = async (count: number) => {
    for (let index = 0; index < count; index += 1) await act(() => new Promise((resolve) => requestAnimationFrame(resolve)));
  };

  it("jumps to the caret's line when the system asks for reduced motion", async () => {
    vi.stubGlobal("matchMedia", motion(true));
    const { editor, scroller } = open(true);
    act(() => {
      editor.commands.setTextSelection(7);
    });
    await frames(1);
    expect(scroller.scrollTop).toBe(500);
  });

  it("glides there otherwise", async () => {
    vi.stubGlobal("matchMedia", motion(false));
    const { editor, scroller } = open(true);
    act(() => {
      editor.commands.setTextSelection(7);
    });
    await frames(3);
    expect(scroller.scrollTop).toBeGreaterThan(0);
    expect(scroller.scrollTop).toBeLessThan(500);
  });

  it("leaves the pane alone when it is off", async () => {
    vi.stubGlobal("matchMedia", motion(true));
    const { editor, scroller } = open(false);
    act(() => {
      editor.commands.setTextSelection(7);
    });
    await frames(2);
    expect(scroller.scrollTop).toBe(0);
  });

  // The pane is 400px tall and the caret, at the title's end, is 700px down it: centred, the pane is at 500.
  it.each([
    ["shows a long title from its first line", 300, 236],
    ["centres the caret when the title fits above it", 660, 500],
  ])("zooming in %s", async (_name, titleTop, scrolled) => {
    vi.stubGlobal("matchMedia", motion(true));
    const scroller = pane(0);
    document.body.append(scroller);
    const listFolds = { folds: [], onChange: () => {}, zoom: null, fileName: "notes.md", onZoom: () => {} };
    render(<LatticeVisualMarkdownEditor text={"- title\n- other\n"} activePath="notes.md" typewriter listFolds={listFolds} onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />, { container: scroller });
    const { editor } = surface();
    // The first item is at 1, so its title's text starts at 3.
    vi.spyOn(editor.view, "coordsAtPos").mockImplementation((pos) => ({ left: 10, right: 11, top: pos === 3 ? titleTop : 690, bottom: pos === 3 ? titleTop + 20 : 710 }));
    vi.spyOn(editor.view, "hasFocus").mockReturnValue(true);
    act(() => {
      zoomTo(editor.view, 1, { caret: true });
    });
    await frames(1);
    expect(scroller.scrollTop).toBe(scrolled);
  });
});
