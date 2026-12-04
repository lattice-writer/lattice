/**
 * Smart typography (smart-typography.ts): typed quotes, dashes and ellipses
 * take their typographic form when the host turns it on, and never in code,
 * math, a paste or at a block's start.
 */
import { act, cleanup, render, screen } from "@testing-library/react";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke }));

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

/** Routes typed text through handleTextInput like the DOM input path, so input rules fire. */
function type(editor: Editor, text: string) {
  act(() => {
    for (const character of text) {
      const { from, to } = editor.state.selection;
      const insert = () => editor.state.tr.insertText(character, from, to);
      if (!editor.view.someProp("handleTextInput", (handle) => handle(editor.view, from, to, character, insert))) editor.view.dispatch(insert());
    }
  });
}

function open(text: string, smartTypography = true): Editor {
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" smartTypography={smartTypography} onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
  const { editor } = surface();
  act(() => {
    editor.commands.focus("end");
  });
  return editor;
}

function typedInto(text: string, typed: string, smartTypography = true): string {
  const editor = open(text, smartTypography);
  type(editor, typed);
  return editor.state.doc.textContent;
}

describe("smart typography", () => {
  it("curls quotes, opening after a space and closing after a word", () => {
    expect(typedInto("Say\n", " \"it's\" and 'so'")).toBe("Say \u201Cit\u2019s\u201D and \u2018so\u2019");
  });

  it("makes en and em dashes and an ellipsis", () => {
    expect(typedInto("a\n", " -- b --- c...")).toBe("a \u2013 b \u2014 c\u2026");
  });

  it("leaves dashes at a block's start for rules and lists", () => {
    const editor = open("\n");
    type(editor, "--");
    expect(editor.state.doc.textContent).toBe("--");
  });

  it("is off unless the host turns it on", () => {
    expect(typedInto("Say\n", " \"x\" -- ...", false)).toBe("Say \"x\" -- ...");
  });

  it("leaves code blocks as typed", () => {
    const editor = open("\u0060\u0060\u0060\nx\n\u0060\u0060\u0060\n");
    type(editor, " \"q\" -- ...");
    expect(editor.state.doc.textContent).toBe("x \"q\" -- ...");
  });

  it("stays off while inline math is being typed", () => {
    expect(typedInto("Let\n", " $a'' -- b")).toBe("Let $a'' -- b");
  });

  it("never touches pasted text", () => {
    const editor = open("x\n");
    // jsdom has no ClipboardEvent; ProseMirror's pasteText only needs an event to hand its handlers.
    vi.stubGlobal("ClipboardEvent", class extends Event {});
    act(() => {
      editor.view.pasteText(" \"q\" -- ...");
    });
    expect(editor.state.doc.textContent).toBe("x \"q\" -- ...");
  });

  it("gives the straight characters back on Backspace right after", () => {
    const editor = open("a\n");
    type(editor, " --");
    expect(editor.state.doc.textContent).toBe("a \u2013");
    act(() => {
      editor.commands.undoInputRule();
    });
    expect(editor.state.doc.textContent).toBe("a --");
  });

  it("leaves code and math being typed, and link targets, as typed", () => {
    expect(typedInto("a\n", " \u0060x -- \"y\"")).toBe("a \u0060x -- \"y\"");
    cleanup();
    expect(typedInto("a\n", " [t](https://a.com/x--y")).toBe("a [t](https://a.com/x--y");
    cleanup();
    expect(typedInto("a\n", " https://a.com/?q='b'")).toBe("a https://a.com/?q='b'");
    cleanup();
    expect(typedInto("a\n", " [[It's")).toBe("a [[It's");
    cleanup();
    expect(typedInto("a\n", " $x--y")).toBe("a $x--y");
  });

  it("reads a dollar before a digit as a price", () => {
    expect(typedInto("It\n", " costs $5, it's")).toBe("It costs $5, it\u2019s");
  });

  it("curls quotes in CJK text by the quotes before them", () => {
    expect(typedInto("他说\n", "\"好\"，\"行\"")).toBe("他说\u201C好\u201D，\u201C行\u201D");
  });

  it("opens a quote after emphasis markers and closes one before them", () => {
    // The closing `*` makes the run italic, so only the quotes stay as text.
    expect(typedInto("a\n", " *\"x\"*")).toBe("a \u201Cx\u201D");
  });

  it("keeps typing plain after Backspace gave the characters back", () => {
    const editor = open("a\n");
    type(editor, " --");
    act(() => {
      editor.commands.undoInputRule();
    });
    type(editor, "-");
    expect(editor.state.doc.textContent).toBe("a ---");
  });
});
