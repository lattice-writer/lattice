/**
 * The drawn caret (drawn-caret.ts): one height for every line of a block
 * type, scaled with the type, centred on the line the native caret marks; and
 * the native caret back wherever the drawn one does not show.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CARET_EM, caretPlacement, systemBlinkKeyframes } from "./drawn-caret";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke }));

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };
const caret = () => document.querySelector<HTMLElement>(".lx-md-caret")!;

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("caretPlacement", () => {
  it("sizes the caret from the block's type, whatever run the native caret sits in", () => {
    const block = { fontSize: 16, lineHeight: 27 };
    // A plain run, an inline-code run and an empty line's full line box.
    const runs = [{ top: 104, bottom: 123, left: 10 }, { top: 106, bottom: 121, left: 40 }, { top: 100, bottom: 127, left: 0 }];
    const placed = runs.map((run) => caretPlacement(run, { top: 0, left: 0 }, block));
    expect(new Set(placed.map((place) => place.height))).toEqual(new Set([16 * CARET_EM]));
    // All three share the line's middle, so the caret does not hop between them.
    expect(new Set(placed.map((place) => place.top + place.height / 2))).toEqual(new Set([113.5]));
  });

  it("scales with a heading's size but never outgrows its line", () => {
    expect(caretPlacement({ top: 0, bottom: 30, left: 0 }, { top: 0, left: 0 }, { fontSize: 22.4, lineHeight: 29.1 }).height).toBeCloseTo(22.4 * CARET_EM);
    expect(caretPlacement({ top: 0, bottom: 30, left: 0 }, { top: 0, left: 0 }, { fontSize: 30, lineHeight: 33 }).height).toBe(33);
    // "normal" line height reads as NaN: the type's own size bounds it.
    expect(caretPlacement({ top: 0, bottom: 20, left: 0 }, { top: 0, left: 0 }, { fontSize: 16, lineHeight: Number.NaN }).height).toBeCloseTo(16 * CARET_EM);
  });

  it("measures from its host", () => {
    expect(caretPlacement({ top: 120, bottom: 140, left: 80 }, { top: 100, left: 50 }, { fontSize: 10, lineHeight: 20 })).toEqual({ top: 24, left: 30, height: 12 });
  });
});

// The ask: the caret blinks as the system caret does. An NSTextView's caret
// on macOS 27, its layer sampled every 20 ms: solid for 500 ms, then 0.75,
// 0.5 and 0.25 for 37.5 ms each, hidden for 237.5 ms, then 0.25, 0.5 and 0.75
// back to solid, a 650 ms on phase and a 350 ms off phase.
describe("systemBlinkKeyframes", () => {
  it("holds, steps out, stays hidden and steps back in, as AppKit's caret does", () => {
    expect(systemBlinkKeyframes(650, 350)).toEqual([
      { offset: 0, opacity: 1 },
      { offset: 0.5, opacity: 1, easing: "steps(4, end)" },
      { offset: 0.65, opacity: 0 },
      { offset: 0.85, opacity: 0, easing: "steps(4, end)" },
      { offset: 1, opacity: 1 },
    ]);
  });

  it("keeps the phases a writer set in their defaults, each opening with the same fade", () => {
    expect(systemBlinkKeyframes(300, 700).map((frame) => frame.offset)).toEqual([0, 0.15, 0.3, 0.85, 1]);
  });
});

describe("the drawn caret in the editor", () => {
  function renderFocused(text: string) {
    render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
    const { editor } = surface();
    const computed = window.getComputedStyle.bind(window);
    vi.spyOn(window, "getComputedStyle").mockImplementation((element) => {
      const style = computed(element);
      if (element instanceof HTMLElement && element.matches("p")) Object.assign(style, { fontSize: "16px", lineHeight: "27px" });
      if (element instanceof HTMLElement && element.matches("h2")) Object.assign(style, { fontSize: "22px", lineHeight: "29px" });
      return style;
    });
    vi.spyOn(editor.view, "coordsAtPos").mockImplementation(() => ({ left: 40, right: 41, top: 100, bottom: 120 }));
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    act(() => editor.view.focus());
    return editor;
  }
  const place = (editor: Editor, at: number) => act(() => {
    editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, at)));
  });

  it("stands in for the native caret at an empty selection, sized by its block", async () => {
    const editor = renderFocused("## Title\n\nBody text");
    place(editor, 3);
    await waitFor(() => expect(caret().hidden).toBe(false));
    expect(surface()).toHaveAttribute("data-drawn-caret");
    expect(caret().style.height).toBe(`${22 * CARET_EM}px`);
    place(editor, editor.state.doc.content.size - 2);
    await waitFor(() => expect(caret().style.height).toBe(`${16 * CARET_EM}px`));
  });

  it("gives the native caret and selection back for a range and when the surface loses focus", async () => {
    const editor = renderFocused("Body text");
    place(editor, 2);
    await waitFor(() => expect(caret().hidden).toBe(false));
    act(() => {
      editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, 1, 5)));
    });
    await waitFor(() => expect(caret().hidden).toBe(true));
    expect(surface()).not.toHaveAttribute("data-drawn-caret");
    place(editor, 2);
    await waitFor(() => expect(caret().hidden).toBe(false));
    act(() => editor.view.dom.blur());
    await waitFor(() => expect(caret().hidden).toBe(true));
  });

  it("moves along a line with one style write, and rewinds its blink without another", async () => {
    const editor = renderFocused("Body text");
    vi.mocked(editor.view.coordsAtPos).mockImplementation((at) => ({ left: 10 * at, right: 10 * at + 1, top: 100, bottom: 120 }));
    place(editor, 2);
    await waitFor(() => expect(caret().hidden).toBe(false));
    const rewound: number[] = [];
    const blink = { set currentTime(time: number) { rewound.push(time); } };
    // jsdom runs no CSS animations; the caret's blink stands in for WebKit's.
    caret().getAnimations = () => [blink as unknown as Animation];
    const records: MutationRecord[] = [];
    const observer = new MutationObserver((batch) => records.push(...batch));
    observer.observe(document.body, { attributes: true, subtree: true });
    place(editor, 3);
    await waitFor(() => expect(caret().style.transform).toContain("translate(30px"));
    records.push(...observer.takeRecords());
    observer.disconnect();
    // Only the caret's style changed: the surface's flag and the caret's
    // `hidden` were already set, and the height is the line's own. (The
    // editor's other plugins mark the blocks they decorate.)
    const caretWrites = records.filter((record) => record.target === caret() || record.attributeName === "data-drawn-caret");
    expect(caretWrites.map((record) => [record.target, record.attributeName])).toEqual([[caret(), "style"]]);
    expect(rewound).toEqual([0]);
  });

  it("blinks to the system caret's phases where the host sends them, and takes new ones as it shows again", async () => {
    const root = document.documentElement.style;
    const phases = (on: string, off: string) => {
      root.setProperty("--editor-caret-blink-on", on);
      root.setProperty("--editor-caret-blink-off", off);
    };
    phases("650ms", "350ms");
    try {
      const editor = renderFocused("Body text");
      // jsdom runs no animations: the caret's blinks are recorded instead.
      const first = { cancel: vi.fn() };
      const animate = vi.fn(() => first as unknown as Animation);
      caret().animate = animate;
      place(editor, 2);
      await waitFor(() => expect(caret().hidden).toBe(false));
      expect(animate).toHaveBeenCalledTimes(1);
      expect(animate).toHaveBeenLastCalledWith(expect.any(Array), { duration: 1000, iterations: Infinity });
      expect(caret()).toHaveAttribute("data-system-blink");
      // The writer set their own blink and the host sent it with a settings change.
      phases("400ms", "800ms");
      act(() => editor.view.dom.blur());
      await waitFor(() => expect(caret().hidden).toBe(true));
      act(() => editor.view.focus());
      await waitFor(() => expect(caret().hidden).toBe(false));
      expect(first.cancel).toHaveBeenCalledTimes(1);
      expect(animate).toHaveBeenCalledTimes(2);
      expect(animate).toHaveBeenLastCalledWith(expect.any(Array), { duration: 1200, iterations: Infinity });
    } finally {
      root.removeProperty("--editor-caret-blink-on");
      root.removeProperty("--editor-caret-blink-off");
    }
  });

  it("keeps the stylesheet's blink where no host sends the system's", async () => {
    const editor = renderFocused("Body text");
    const animate = vi.fn();
    caret().animate = animate;
    place(editor, 2);
    await waitFor(() => expect(caret().hidden).toBe(false));
    expect(animate).not.toHaveBeenCalled();
    expect(caret()).not.toHaveAttribute("data-system-blink");
  });

  it("stays drawn, at its block's height, while an input method composes", async () => {
    const editor = renderFocused("Body text");
    vi.mocked(editor.view.coordsAtPos).mockImplementation((at) => ({ left: 10 * at, right: 10 * at + 1, top: 100, bottom: 120 }));
    place(editor, 2);
    await waitFor(() => expect(caret().hidden).toBe(false));
    act(() => {
      surface().dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
    });
    expect(editor.view.composing).toBe(true);
    // Pinyin's marked text, typed in at the caret until the writer commits it.
    act(() => {
      editor.view.dispatch(editor.state.tr.insertText("ni").setMeta("composition", 1));
    });
    await waitFor(() => expect(caret().style.transform).toContain("translate(40px"));
    expect(caret().hidden).toBe(false);
    expect(surface()).toHaveAttribute("data-drawn-caret");
    expect(caret().style.height).toBe(`${16 * CARET_EM}px`);
  });
});
