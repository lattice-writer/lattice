import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import { openMarkdown, semanticKey } from "./markdown-document";

// R-BLK-19: once the last plain item leaves a mixed list it must behave like the
// checklist its Markdown reads back as, without reopening it before the next key.
function open(text: string) {
  const onChange = vi.fn<VisualMarkdownEditorProps["onChangeMarkdown"]>(() => true);
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" editable listFolds={{ folds: [], onChange: vi.fn() }}
    onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} />);
  const surface = screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };
  const { editor } = surface;
  const start = (word: string) => {
    let found = -1;
    editor.state.doc.descendants((node, pos) => {
      if (node.isText && node.text === word) found = pos;
    });
    expect(found).toBeGreaterThan(0);
    return found;
  };
  const end = (word: string) => start(word) + word.length;
  const select = (from: number, to = from) => act(() => {
    editor.view.focus();
    editor.commands.setTextSelection({ from, to });
  });
  const key = (key: string, extra?: KeyboardEventInit) => act(() => { fireEvent.keyDown(surface, { key, ...extra }); });
  const move = (arrow: string) => {
    select(start("note"));
    key(arrow, { ctrlKey: true, shiftKey: true });
    expect(editor.state.selection.head).toBe(start("note"));
  };
  const type = (word: string) => act(() => { editor.view.dispatch(editor.state.tr.insertText(word)); });
  const written = async (expected: string) => {
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe(expected));
    const reopened = openMarkdown(expected, editor.schema);
    if ("unavailable" in reopened) throw new Error(reopened.unavailable);
    expect(semanticKey(editor.state.doc.children)).toBe(semanticKey(reopened.doc.children));
  };
  return { editor, start, end, select, key, move, type, written };
}

afterEach(cleanup);

describe("removing the last plain item", () => {
  it.each([
    ["tasks", "- [ ] b\n  - note\n- [ ] a\n  - [ ] t", "- [ ] b\n- [ ] a\n\n  note\n  - [ ] t\n  - [ ] new"],
    ["bullets", "- b\n  - note\n- a\n  - [ ] t", "- b\n- a\n- note\n  - [ ] t\n  - new"],
    ["numbers", "1) [X] b\n   - note\n2) [X] a\n   - [ ] t", "1) [X] b\n2) [X] a\n\n   note\n   - [ ] t\n   - new"],
  ])("keeps the checklist Backspace leaves after lifting its first item under %s", async (_kind, source, expected) => {
    const { editor, move, key, select, end, type, written } = open(source);
    move("ArrowDown");
    key("Backspace");
    select(end("t"));
    expect(editor.state.selection.$from.node(-2).type.name).toBe("taskList");
    key("Enter");
    type("new");
    await written(expected);
  });

  it.each(["-", "1."])("continues the outer checklist after Delete from a nested %s item", async (marker) => {
    const { move, key, select, end, type, written } = open(`- [ ] a\n  - [ ] t\n    ${marker} child\n- [ ] b\n  - note`);
    move("ArrowUp");
    select(end("child"));
    key("Delete");
    select(end("t"));
    key(".", { ctrlKey: true, keyCode: 190 });
    key("Enter");
    type("new");
    await written(`- [ ] a\n  - [ ] t\n    ${marker} child\n\n    note\n  - [ ] new\n- [ ] b`);
  });

  it("keeps the deleted range's bold style for the next character", async () => {
    const { start, end, select, key, type, written } = open("- [ ] b **bold**\n- note");
    select(start("bold"), end("note"));
    key("Backspace");
    type("Y");
    await written("- [ ] b **Y**");
  });

  it("continues the checklist after a paste removes an item but grows the document", async () => {
    const { editor, move, select, end, key, type, written } = open("- [ ] a\n  - [ ] t\n- [ ] b\n  - note");
    move("ArrowUp");
    select(end("t"), end("note"));
    // jsdom has no ClipboardEvent; pasteText already has the clipboard text.
    act(() => { editor.view.pasteText("long replacement", new Event("paste") as ClipboardEvent); });
    key("Enter");
    type("new");
    await written("- [ ] a\n  - [ ] tlong replacement\n  - [ ] new\n- [ ] b");
  });
});
