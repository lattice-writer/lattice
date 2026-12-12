import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

// What list-indent.bounded.test.tsx does not reach: the reported outline of five items, and numbered lists. Rules:
// R-BLK-19 (a list may mix task and plain items) and the report that Shift-Tab on a plain item nested in a list that
// starts with a task item sent it to the top level instead of one level out.

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

function renderEditor(text: string) {
  const onChange = vi.fn<VisualMarkdownEditorProps["onChangeMarkdown"]>(() => true);
  render(
    <LatticeVisualMarkdownEditor
      text={text} activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} editable
      listFolds={{ folds: [], onChange: () => {} }}
    />,
  );
  return { onChange, get editor() { return surface().editor; } };
}

/** Put the caret at the end of the paragraph whose text is `text`, then press Tab (Shift-Tab with `shift`). */
function tabAt(editor: Editor, text: string, shift: boolean) {
  let end = -1;
  editor.state.doc.descendants((node, pos) => {
    if (end < 0 && node.type.name === "paragraph" && node.textContent === text) end = pos + 1 + node.content.size;
    return end < 0;
  });
  act(() => {
    editor.view.focus();
    editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, end)));
  });
  act(() => { fireEvent.keyDown(surface(), { key: "Tab", shiftKey: shift }); });
}

afterEach(() => cleanup());

describe("Tab and Shift-Tab in lists that mix task and plain items", () => {
  it("move a plain item under a task item one level out on Shift-Tab, to its parent's list, not the top level", async () => {
    const { editor, onChange } = renderEditor("- z\n  - [ ] t\n    - [ ] u\n    - g\n- after\n");
    tabAt(editor, "g", true);
    await waitFor(() => expect(String(onChange.mock.lastCall?.[0])).toBe("- z\n  - [ ] t\n    - [ ] u\n  - g\n- after\n"));
  });

  it("lift a plain item out of a bullet list into the numbered list around it, the task item after it becoming its child", async () => {
    const { editor, onChange } = renderEditor("1. z\n   - [ ] u\n   - g\n   - [ ] h\n2. after\n");
    tabAt(editor, "g", true);
    await waitFor(() => expect(String(onChange.mock.lastCall?.[0])).toBe("1. z\n   - [ ] u\n2. g\n   - [ ] h\n3. after\n"));
  });

  it("start a numbered list for a numbered item put under an item whose nested list has bullets", async () => {
    const { editor, onChange } = renderEditor("1. a\n   - [ ] x\n2. b\n");
    tabAt(editor, "b", false);
    await waitFor(() => expect(String(onChange.mock.lastCall?.[0])).toBe("1. a\n   - [ ] x\n   1. b\n"));
  });
});
