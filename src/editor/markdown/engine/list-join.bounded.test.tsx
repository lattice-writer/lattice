import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

// The report: the first item of a list, taken out with Backspace and made a list again, stood a whole block above the
// items under it. Rule checked: a paragraph made into a list is one list with each neighbour of its kind that the
// author did not mark differently from the other, and no other line of the file changes. The bound is every list kind
// Markdown writes, times the paragraph standing first, between and last, by typed marker and by list command (what the
// toolbar, the slash menu and the keys run).

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

function renderEditor(text: string) {
  const onChange = vi.fn<VisualMarkdownEditorProps["onChangeMarkdown"]>(() => true);
  render(
    <LatticeVisualMarkdownEditor
      text={text} activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} editable
      listFolds={{ folds: [], onChange: () => {} }}
    />,
  );
  return { onChange, editor: surface().editor };
}

/** Put the caret at the start of the paragraph that reads `text`. */
function caretAt(editor: Editor, text: string) {
  let at = -1;
  editor.state.doc.descendants((node, pos) => {
    if (at < 0 && node.isTextblock && node.textContent === text) at = pos + 1;
    return at < 0;
  });
  act(() => {
    editor.view.focus();
    editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, at)));
  });
}

function type(editor: Editor, keys: string) {
  for (const key of keys) {
    act(() => {
      const { from, to } = editor.state.selection;
      const insert = () => editor.state.tr.insertText(key, from, to);
      if (!editor.view.someProp("handleTextInput", (handle) => handle(editor.view, from, to, key, insert))) editor.view.dispatch(insert());
    });
  }
}

type Kind = {
  name: string;
  /** The line of the item numbered `number` (from 1) reading `text`. */
  line: (number: number, text: string) => string;
  typed: (number: number) => string;
  command: "toggleBulletList" | "toggleOrderedList" | "toggleTaskList";
};

const bullet = (marker: string): Kind => ({ name: `${marker} bullets`, line: (_, text) => `${marker} ${text}`, typed: () => "- ", command: "toggleBulletList" });
const numbers = (delimiter: string): Kind => ({ name: `numbers with ${delimiter}`, line: (number, text) => `${number}${delimiter} ${text}`, typed: (number) => `${number}. `, command: "toggleOrderedList" });
const KINDS: Kind[] = [
  bullet("-"), bullet("*"), bullet("+"), numbers("."), numbers(")"),
  { name: "tasks", line: (_, text) => `- [ ] ${text}`, typed: () => "[] ", command: "toggleTaskList" },
];

/** Three items' worth of text, the one at `plain` still a paragraph, and the file once it is an item. */
function around(kind: Kind, plain: 0 | 1 | 2) {
  const texts = ["前沿模型一般用 10T token 以上", "后一步是 mid-train", "Compute efficiency"];
  const lines = texts.map((text, index) => kind.line(index + 1, text));
  // Taking an item out leaves both halves of a numbered list starting where the whole one did.
  const above = texts.slice(0, plain).map((text, index) => kind.line(index + 1, text));
  const below = texts.slice(plain + 1).map((text, index) => kind.line(index + 1, text));
  const source = [above.join("\n"), texts[plain]!, below.join("\n")].filter(Boolean).join("\n\n") + "\n";
  return { source, text: texts[plain]!, number: plain + 1, whole: lines.join("\n") + "\n" };
}

afterEach(() => cleanup());

describe("a paragraph made into a list beside lists of its kind", () => {
  for (const kind of KINDS) {
    it.each([0, 1, 2] as const)(`${kind.name}, typed, paragraph at %i`, async (plain) => {
      const { source, text, number, whole } = around(kind, plain);
      const { editor, onChange } = renderEditor(source);
      caretAt(editor, text);
      type(editor, kind.typed(number));
      await waitFor(() => expect(String(onChange.mock.lastCall?.[0])).toBe(whole));
      expect(editor.state.doc.childCount).toBe(1);
    });

    it.each([0, 1, 2] as const)(`${kind.name}, by command, paragraph at %i`, async (plain) => {
      const { source, text, whole } = around(kind, plain);
      const { editor, onChange } = renderEditor(source);
      caretAt(editor, text);
      act(() => { editor.commands[kind.command](); });
      await waitFor(() => expect(String(onChange.mock.lastCall?.[0])).toBe(whole));
      expect(editor.state.doc.childCount).toBe(1);
      // One change for the host to undo.
      expect(onChange).toHaveBeenCalledTimes(1);
    });
  }

  it("returns the file to its bytes when the first item is taken out with Backspace and typed again", async () => {
    const source = "* 前沿模型\n* 后一步\n* Compute efficiency\n";
    const { editor, onChange } = renderEditor(source);
    caretAt(editor, "前沿模型");
    act(() => { fireEvent.keyDown(surface(), { key: "Backspace" }); });
    await waitFor(() => expect(String(onChange.mock.lastCall?.[0])).toBe("前沿模型\n\n* 后一步\n* Compute efficiency\n"));
    type(editor, "- ");
    await waitFor(() => expect(String(onChange.mock.lastCall?.[0])).toBe(source));
  });

  it.each([
    ["joins nested lists around a paragraph in an item", "- p\n  - a\n\n  x\n\n  - b\n", "- ", "- p\n  - a\n  - x\n  - b\n"],
    ["takes the bullet of the list above, not of one marked differently below", "- a\n\nx\n\n* b\n", "- ", "- a\n- x\n\n* b\n"],
    ["keeps a numbered list apart from the bulleted lists around it", "- a\n\nx\n\n- b\n", "1. ", "- a\n\n1. x\n\n- b\n"],
    ["keeps a bulleted list apart from the numbered list below it", "x\n\n1. a\n", "- ", "- x\n\n1. a\n"],
    ["gives a checklist below a plain item one list, as Markdown reads it", "x\n\n- [ ] a\n", "- ", "- x\n- [ ] a\n"],
  ])("%s", async (_, source, keys, expected) => {
    const { editor, onChange } = renderEditor(source);
    caretAt(editor, "x");
    type(editor, keys);
    await waitFor(() => expect(String(onChange.mock.lastCall?.[0])).toBe(expected));
  });
});
