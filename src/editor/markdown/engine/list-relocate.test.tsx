import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import { dropOptions, itemsToMove, listRows, relocateItems, rootListPositions } from "./list-relocate";

// The request: a list item can be dragged to a chosen level of its list, including as a child of another item, and
// "the drop indicator shows the target level". The pointer picks a boundary and a depth from the rows on screen;
// these tests give it the rows the document has and check what dropping at each depth writes.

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

/** Drop the item whose first line is `item` after the item `after` ("" for the top) at `depth`; the Markdown it leaves. */
async function dropped(text: string, item: string, after: string, depth: number): Promise<string | null> {
  const { editor, onChange } = renderEditor(text);
  const { doc } = editor.state;
  let itemPos = -1;
  doc.descendants((node, pos) => {
    if (itemPos < 0 && (node.type.name === "listItem" || node.type.name === "taskItem") && node.firstChild?.textContent === item) itemPos = pos;
    return itemPos < 0;
  });
  const rows = rootListPositions(doc).flatMap((root) => listRows(doc, root));
  const moved = itemsToMove(editor.state, itemPos, null);
  const list = doc.nodeAt(moved.listPos)!;
  let from = moved.listPos + 1;
  for (let index = 0; index < moved.first; index += 1) from += list.child(index).nodeSize;
  const to = from + list.child(moved.first).nodeSize;
  const boundary = dropOptions(rows, { from, to }).find((candidate) => (candidate.row < 0 ? "" : rows[candidate.row]!.node.firstChild!.textContent) === after && candidate.levels.some((level) => level.depth === depth));
  const level = boundary?.levels.find((candidate) => candidate.depth === depth);
  if (!level) return null;
  const transaction = relocateItems(editor.state, moved, level.destination, true);
  if (!transaction) return text;
  act(() => { editor.view.dispatch(transaction); });
  await waitFor(() => expect(onChange).toHaveBeenCalled());
  return String(onChange.mock.lastCall?.[0]);
}

afterEach(() => cleanup());

describe("dropping a list item at a level of its list", () => {
  const outline = "- a\n  - b\n  - c\n  - d\n- e\n- f\n";

  it("drops a top-level item as the last child of the item above it, after that item's children", async () => {
    expect(await dropped(outline, "e", "d", 1)).toBe("- a\n  - b\n  - c\n  - d\n  - e\n- f\n");
  });

  it("drops a top-level item as the first child of the item above it when that item has children", async () => {
    expect(await dropped(outline, "e", "a", 1)).toBe("- a\n  - e\n  - b\n  - c\n  - d\n- f\n");
  });

  it("drops a nested item out to the top level after its parent's last child", async () => {
    expect(await dropped(outline, "c", "d", 0)).toBe("- a\n  - b\n  - d\n- c\n- e\n- f\n");
  });

  it("offers every depth between the next row's and one below the row before", () => {
    const { editor } = renderEditor("- a\n  - b\n    - c\n- e\n");
    const rows = listRows(editor.state.doc, 0);
    const afterC = dropOptions(rows, { from: -1, to: -1 }).find((boundary) => boundary.row === 2)!;
    expect(afterC.levels.map((level) => level.depth)).toEqual([0, 1, 2, 3]);
  });

  it("starts a nested list when the item above has none", async () => {
    expect(await dropped(outline, "f", "e", 1)).toBe("- a\n  - b\n  - c\n  - d\n- e\n  - f\n");
  });

  it("leaves a list that lost its only item out of the item it was in", async () => {
    expect(await dropped("- a\n  - b\n- c\n", "b", "c", 0)).toBe("- a\n- c\n- b\n");
  });

  it("changes nothing for a drop where the item already is", async () => {
    expect(await dropped(outline, "e", "d", 0)).toBe(outline);
  });

  it("keeps its box when a task item drops among plain items", async () => {
    expect(await dropped("- a\n- [ ] t\n", "t", "", 0)).toBe("- [ ] t\n- a\n");
  });

  it("does not offer the dragged item's own children as a place", () => {
    const { editor } = renderEditor("- a\n  - b\n- c\n");
    const rows = listRows(editor.state.doc, 0);
    const from = rows[0]!.pos;
    const to = from + rows[0]!.node.nodeSize;
    const places = dropOptions(rows, { from, to }).flatMap((boundary) => boundary.levels.map((level) => level.destination));
    expect(places.every((place) => place.kind === "slot" ? place.listPos !== rows[1]!.listPos : place.itemPos !== rows[1]!.pos)).toBe(true);
  });

  // The request: "drag a list item freely between different lists", into another list at any level.
  const twoLists = "- a\n  - b\n- c\n\nbetween\n\n1. x\n2. y\n";

  it("drops an item into another list at its top level", async () => {
    expect(await dropped(twoLists, "c", "x", 0)).toBe("- a\n  - b\n\nbetween\n\n1. x\n2. c\n3. y\n");
  });

  it("drops an item into another list as a child of one of its items", async () => {
    expect(await dropped(twoLists, "c", "x", 1)).toBe("- a\n  - b\n\nbetween\n\n1. x\n   - c\n2. y\n");
  });

  it("moves an item with its children to the end of a list that comes after its own", async () => {
    expect(await dropped(twoLists, "a", "y", 0)).toBe("- c\n\nbetween\n\n1. x\n2. y\n3. a\n   - b\n");
  });

  it("lists every top-level list of the document", () => {
    const { editor } = renderEditor(twoLists);
    expect(rootListPositions(editor.state.doc)).toHaveLength(2);
  });
});
