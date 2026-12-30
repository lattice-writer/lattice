/**
 * CJK spacing and punctuation width (cjk-spacing.ts): the marks a run gets
 * under the CLREQ/JLREQ rules, and that they are drawn without changing a
 * character of the file.
 *
 * Clean implementation for Lattice from the W3C CLREQ and JLREQ notes.
 */
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { cjkMarks } from "./cjk-spacing";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke }));

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };
const classed = (name: string) => [...surface().querySelectorAll("." + name)].map((element) => element.textContent);

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("cjkMarks", () => {
  it("spaces ideographs from Latin letters and digits, both ways", () => {
    expect(cjkMarks("用Rust写3个", true)).toEqual([
      { offset: 0, length: 1, kind: "space" }, { offset: 4, length: 1, kind: "space" }, { offset: 5, length: 1, kind: "space" }, { offset: 6, length: 1, kind: "space" },
      { offset: 6, length: 2, kind: "nowrap" },
    ]);
    expect(cjkMarks("かなKana", true)).toEqual([{ offset: 1, length: 1, kind: "space" }]);
  });

  it("leaves a written space, fullwidth Latin, Hangul and punctuation unspaced", () => {
    expect(cjkMarks("中文 abc", true)).toEqual([]);
    expect(cjkMarks("中ＡＢ", true)).toEqual([]);
    expect(cjkMarks("한국a", true)).toEqual([]);
    expect(cjkMarks("。a", true)).toEqual([]);
  });

  it("leaves the spaces to CSS when the WebKit draws them", () => {
    expect(cjkMarks("中a", false)).toEqual([]);
  });

  it("sets adjacent punctuation at half width (trim-adjacent)", () => {
    // Closing then closing: the first loses its trailing half.
    expect(cjkMarks("」。", true)).toEqual([{ offset: 0, length: 1, kind: "trim-end" }]);
    // Closing or opening then opening: the second loses its leading half.
    expect(cjkMarks("，「", true)).toEqual([{ offset: 1, length: 1, kind: "trim-start" }]);
    expect(cjkMarks("「『", true)).toEqual([{ offset: 1, length: 1, kind: "trim-start" }]);
    // A middle dot is context on either side, never trimmed itself.
    expect(cjkMarks("」・「", true)).toEqual([{ offset: 0, length: 1, kind: "trim-end" }, { offset: 2, length: 1, kind: "trim-start" }]);
    // A lone mark, or opening then closing, keeps its full width.
    expect(cjkMarks("中文。", true)).toEqual([]);
    expect(cjkMarks("（）", true)).toEqual([]);
  });

  it("reads a character past the BMP as one", () => {
    // U+20000, an Extension B ideograph: two UTF-16 units, one mark over both.
    expect(cjkMarks("\u{20000}a", true)).toEqual([{ offset: 0, length: 2, kind: "space" }]);
    expect(cjkMarks("a\u{20000}", true)).toEqual([{ offset: 0, length: 1, kind: "space" }]);
  });

  // The ask (cuvii.dev's typography notes): a number and its unit stay on one line.
  it("holds a number with its unit, at most one space apart", () => {
    const held = (text: string) => cjkMarks(text, false).filter((mark) => mark.kind === "nowrap").map((mark) => text.slice(mark.offset, mark.offset + mark.length));
    expect(held("上下文有 18,282 token，得 4 分，用了 10²¹ FLOPs，提升 3.5% 和 2 分钟")).toEqual(["18,282 token", "4 分", "10²¹ FLOPs", "3.5%", "2 分钟"]);
    expect(held("在 2024 we 看到 3  分，还有 5 months1")).toEqual([]);
  });

  it("never reaches across a break", () => {
    expect(cjkMarks("中￼a", true)).toEqual([]);
    expect(cjkMarks("」￼。", true)).toEqual([]);
  });
});

describe("CJK spacing in the editor", () => {
  const renderEditor = (text: string, cjkSpacing = true, cssAutospace = false) => {
    vi.spyOn(CSS, "supports").mockImplementation((property: string) => cssAutospace && property === "text-autospace");
    render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" cjkSpacing={cjkSpacing} onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
  };

  it("draws the marks across marks and leaves code as written", () => {
    renderEditor("用**Rust**写「引号」。代码 `中a` 结束\n\n```\n中a」。\n```\n");
    expect(surface().dataset.cjkSpacing).toBe("drawn");
    expect(classed("lx-cjk-space")).toEqual(["用", "t"]);
    expect(classed("lx-cjk-trim-end")).toEqual(["」"]);
    expect(surface().querySelector("pre .lx-cjk-space, pre .lx-cjk-trim-end, code .lx-cjk-space")).toBeNull();
  });

  it("leaves the spaces to a WebKit that draws them and still trims punctuation", () => {
    renderEditor("用Rust写「引号」。", true, true);
    expect(surface().dataset.cjkSpacing).toBe("css");
    expect(surface().querySelector(".lx-cjk-space")).toBeNull();
    expect(classed("lx-cjk-trim-end")).toEqual(["」"]);
  });

  it("holds a unit to a formula ending in a digit, leaves code alone and writes nothing", () => {
    renderEditor("约 $10^{21}$ FLOPs，`4 分` 和 **18,282** token\n", true, true);
    const held = classed("lx-cjk-nowrap").join("|");
    expect(held).toContain("FLOPs");
    expect(held).toContain("18,282");
    expect(held).toContain("token");
    expect(surface().querySelector("code .lx-cjk-nowrap")).toBeNull();
    expect(surface().querySelector(".lx-cjk-nowrap .lx-md-math, .lx-md-math.lx-cjk-nowrap, .lx-md-math .lx-cjk-nowrap")).not.toBeNull();
    expect(surface().editor.state.doc.textContent).not.toContain("\u2060");
  });

  it("is off unless the host asks for it", () => {
    renderEditor("用Rust写「引号」。", false);
    expect(surface().dataset.cjkSpacing).toBeUndefined();
    expect(surface().querySelector(".lx-cjk-space, .lx-cjk-trim-end")).toBeNull();
  });

  it("re-reads only what an edit touched and never writes into the file", () => {
    renderEditor("中文\n\n第二段\n");
    const { editor } = surface();
    act(() => {
      editor.commands.insertContentAt(3, "abc」。");
    });
    expect(classed("lx-cjk-space")).toEqual(["文"]);
    expect(classed("lx-cjk-trim-end")).toEqual(["」"]);
    expect(editor.state.doc.textContent).toBe("中文abc」。第二段");
    expect(surface().textContent).toBe("中文abc」。第二段");
  });

  it("follows inline code toggled on and off", () => {
    renderEditor("用a\n");
    const { editor } = surface();
    expect(classed("lx-cjk-space")).toEqual(["用"]);
    act(() => {
      editor.chain().setTextSelection({ from: 1, to: 3 }).toggleCode().run();
    });
    expect(surface().querySelector(".lx-cjk-space")).toBeNull();
    act(() => {
      editor.chain().setTextSelection({ from: 1, to: 3 }).toggleCode().run();
    });
    expect(classed("lx-cjk-space")).toEqual(["用"]);
  });

  it("holds its marks while an IME composes and draws them once it ends", async () => {
    renderEditor("中文\n");
    const { editor } = surface();
    // Pinyin's marked text: Latin letters in the text until the commit.
    act(() => {
      editor.view.dispatch(editor.state.tr.insertText("zh", 3).setMeta("composition", 1));
    });
    expect(surface().querySelector(".lx-cjk-space")).toBeNull();
    act(() => {
      surface().dispatchEvent(new CompositionEvent("compositionend", { bubbles: true }));
    });
    await waitFor(() => expect(classed("lx-cjk-space")).toEqual(["文"]));
  });
});
