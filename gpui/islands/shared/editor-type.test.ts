import { describe, expect, it, vi } from "vitest";
import { applyEditorType, caretBlinkTokens, editorTypeTokens, proseMeasure, type EditorType } from "./editor-type";

const defaults: EditorType = {
  editorFontSize: 14, sourceFont: "", sourceLineHeight: 1.6,
  proseFont: "", proseFontSize: 14, proseLineHeight: 1.7, proseLineWidth: "default",
};

describe("editorTypeTokens", () => {
  it("leaves every default to theme.css and the editor's own measure", () => {
    expect(editorTypeTokens(defaults)).toEqual({
      "--editor-font-size": "14px",
      "--source-font": null,
      "--source-line-height": null,
      "--prose-font": null,
      "--prose-font-size": null,
      "--prose-line-height": null,
      "--prose-reading-line-height": null,
      "--prose-wide-line-height": null,
      "--prose-measure": null,
      "--editor-caret-blink": null,
      "--editor-caret-blink-on": null,
      "--editor-caret-blink-off": null,
    });
  });

  it("sets the tokens use-appearance.ts sets for a choice, and the line width", () => {
    expect(editorTypeTokens({
      editorFontSize: 17, sourceFont: "Fira Code", sourceLineHeight: 1.8,
      proseFont: "ui-serif", proseFontSize: 18, proseLineHeight: 1.9, proseLineWidth: "120ch",
      caretBlink: { on: 650, off: 350 },
    })).toEqual({
      "--editor-font-size": "17px",
      "--source-font": "\"Fira Code\", var(--editor-font)",
      "--source-line-height": "1.8",
      "--prose-font": "ui-serif, var(--reading-font)",
      "--prose-font-size": "18px",
      "--prose-line-height": "1.9",
      "--prose-reading-line-height": "1.9",
      "--prose-wide-line-height": "1.9",
      "--prose-measure": "120ch",
      "--editor-caret-blink": "1000ms",
      "--editor-caret-blink-on": "650ms",
      "--editor-caret-blink-off": "350ms",
    });
  });
});

// The ask: the native app's carets blink as the system caret does.
describe("caretBlinkTokens", () => {
  it("keeps the system's phases and their cycle, and theme.css's blink without both", () => {
    expect(caretBlinkTokens({ on: 300, off: 700 })).toEqual({
      "--editor-caret-blink": "1000ms",
      "--editor-caret-blink-on": "300ms",
      "--editor-caret-blink-off": "700ms",
    });
    const themes = { "--editor-caret-blink": null, "--editor-caret-blink-on": null, "--editor-caret-blink-off": null };
    expect(caretBlinkTokens(undefined)).toEqual(themes);
    expect(caretBlinkTokens({ on: 650, off: 0 })).toEqual(themes);
  });
});

describe("applyEditorType", () => {
  it("has the page's root follow Check spelling, on unless it is off", () => {
    vi.stubGlobal("document", {});
    const root = { spellcheck: false, style: { setProperty: () => {}, removeProperty: () => {} } } as unknown as HTMLElement;
    applyEditorType({ ...defaults, spellcheck: true }, root);
    expect(root.spellcheck).toBe(true);
    applyEditorType({ ...defaults, spellcheck: false }, root);
    expect(root.spellcheck).toBe(false);
    applyEditorType(defaults, root);
    expect(root.spellcheck).toBe(true);
    vi.unstubAllGlobals();
  });
});

describe("proseMeasure", () => {
  it("reads a width in characters, the full width, and nothing else", () => {
    expect(proseMeasure("60ch")).toBe("60ch");
    expect(proseMeasure("140ch")).toBe("140ch");
    expect(proseMeasure("full")).toBe("100%");
    expect(proseMeasure("default")).toBeNull();
    expect(proseMeasure("1px; color: red")).toBeNull();
    expect(proseMeasure("")).toBeNull();
  });
});
