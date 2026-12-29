/**
 * An item that is only an HTML block shows no line of its own above the block: the empty paragraph it is read with is
 * marked for the stylesheet, and shown only while the caret is in it (spec "Blocks in a list item").
 */
import { act, cleanup, render, screen } from "@testing-library/react";
import { NodeSelection, TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import { leaveRestingSource } from "./resting-source";

const PICTURES = `<p><img src="a.png" width="200"> <img src="b.png" width="200"></p>`;
const CELL = (body: string) => `  <td valign="top" width="49%">\n\n  ${body}\n\n  </td>`;
const COLUMNS = `<table><tr>\n${CELL("![a](a.png)")}\n${CELL("Words")}\n  </tr></table>`;

function open(text: string): Editor {
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
  return (screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor }).editor;
}

const leads = (editor: Editor) => [...editor.view.dom.querySelectorAll("p.lx-md-item-lead")];
const held = (editor: Editor) => leads(editor).map((lead) => lead.classList.contains("lx-md-item-lead-caret"));
const moveTo = (editor: Editor, position: number) => act(() => {
  editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, position)));
});
/** Inside the first item's empty paragraph: past the list, the item and the paragraph itself. */
const LEAD = 3;

afterEach(() => cleanup());

describe("the empty line of an item that is only an HTML block", () => {
  it.each([
    ["pictures in a <p>", `- ${PICTURES}\n`],
    ["a row", `1. <img src="a.png" width="49%" /> <img src="b.png" width="49%" />\n`],
    ["a task item", `- [ ] x\n- <div>Box</div>\n`],
    ["a row of columns", `- ${COLUMNS}\n`],
  ])("is marked for %s", (_name, text) => {
    expect(leads(open(text))).toHaveLength(1);
  });

  it.each([
    ["an item with text", `- Text\n\n  ${PICTURES}\n`],
    ["an item of code", "- ```\n  x\n  ```\n"],
    ["a top-level block", `${PICTURES}\n`],
  ])("leaves %s alone", (_name, text) => {
    expect(leads(open(text))).toHaveLength(0);
  });

  it("is shown while the caret is in it, and stays a line once typed in", () => {
    const editor = open(`- ${PICTURES}\n\nEnd.\n`);
    moveTo(editor, LEAD);
    expect(held(editor)).toEqual([true]);
    moveTo(editor, editor.state.doc.content.size - 1);
    expect(held(editor)).toEqual([false]);
    act(() => { editor.view.dispatch(editor.state.tr.insertText("Curves", LEAD)); });
    expect(leads(editor)).toHaveLength(0);
  });

  it("does not take the caret when the editor takes a focus", () => {
    const editor = open(`- ${PICTURES}\n\nEnd.\n`);
    moveTo(editor, LEAD);
    act(() => leaveRestingSource(editor.view));
    expect(editor.state.selection.$from.parent.textContent).toBe("End.");
  });

  it("leaves the block selected where the file has no text to take the caret", () => {
    const editor = open(`- ${PICTURES}\n`);
    moveTo(editor, LEAD);
    act(() => leaveRestingSource(editor.view));
    expect((editor.state.selection as NodeSelection).node?.type.name).toBe("latticeRawBlock");
  });
});
