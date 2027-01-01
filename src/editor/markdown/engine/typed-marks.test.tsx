/**
 * Typed or pasted delimiters become formatting (typed-marks.ts) only where
 * Markdown would read them as formatting; `2 * 3 and 4 * 5` stays text.
 */
/* eslint-disable lingui/no-unlocalized-strings -- the Markdown of test documents, never interface text */
import { act, cleanup, render, screen } from "@testing-library/react";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke: vi.fn() }));

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function open(text: string, at: "start" | "end" = "end"): Editor {
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
  const { editor } = screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };
  act(() => {
    editor.commands.focus(at);
  });
  return editor;
}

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

function paste(editor: Editor, text: string) {
  // jsdom has no ClipboardEvent; ProseMirror's pasteText only needs an event to hand its handlers.
  vi.stubGlobal("ClipboardEvent", class extends Event {});
  act(() => {
    editor.view.pasteText(text);
  });
}

/** The text shown, and each formatted run as `mark:text`. */
function shown(editor: Editor) {
  const marked: string[] = [];
  editor.state.doc.descendants((node) => {
    for (const mark of node.marks) marked.push(`${mark.type.name}:${node.text}`);
  });
  return { text: editor.state.doc.textContent, marked };
}

const KEPT = [
  "2 * 3 and 4 * 5",
  "if a == b and c == d",
  "2 ** 3 and 4 ** 5",
  "a ~~ b and c ~~ d",
  "a _ b and c _ d",
  "a __ b and c __ d",
  "计算 2 * 3 和 4 * 5",
  "如果 a == b 且 c == d",
  "one *space before the closer *",
  "one ** space after the opener**",
];

const FORMATTED = [
  ["*one two*", "italic"],
  ["_a_", "italic"],
  ["**one two**", "bold"],
  ["__a__", "bold"],
  ["~~one two~~", "strike"],
  ["==one two==", "highlight"],
  // Chinese emphasis that closes after punctuation, as the reader takes it.
  ["**好。**", "bold"],
] as const;

describe("typed delimiters", () => {
  it.each(KEPT)("keeps %s as typed", (line) => {
    const editor = open("x\n");
    type(editor, ` ${line}`);
    expect(shown(editor)).toEqual({ text: `x ${line}`, marked: [] });
  });

  it.each(FORMATTED)("formats %s", (written, mark) => {
    const editor = open("x\n");
    type(editor, ` ${written}`);
    const inner = written.replace(/^[*_~=]+|[*_~=]+$/g, "");
    expect(shown(editor)).toEqual({ text: `x ${inner}`, marked: [`${mark}:${inner}`] });
  });

  it("reads the character after the closer too", () => {
    // `*a.*b` is literal asterisks in Markdown: the closer follows punctuation and precedes a letter.
    const editor = open("b\n", "start");
    type(editor, "*a.*");
    expect(shown(editor)).toEqual({ text: "*a.*b", marked: [] });
  });
});

describe("pasted delimiters", () => {
  it.each(KEPT)("keeps %s as pasted", (line) => {
    const editor = open("x\n");
    paste(editor, ` ${line}`);
    expect(shown(editor)).toEqual({ text: `x ${line}`, marked: [] });
  });

  it("still formats a run after delimiters that stayed text", () => {
    const editor = open("x\n");
    paste(editor, " a * b *real* c");
    expect(shown(editor)).toEqual({ text: "x a * b real c", marked: ["italic:real"] });
  });
});
