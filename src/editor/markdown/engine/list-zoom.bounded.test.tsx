import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Fragment, Slice, type Node as PmNode } from "@tiptap/pm/model";
import { TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import { hasNestedList, isHidden, isItem, listFoldsKey, type FoldMeta } from "./list-fold-model";
import { zoomTo, zoomedPos } from "./list-zoom";

// Rule, from a reported bug (a zoomed item's children vanished on Backspace or Shift-Tab and the caret jumped to the
// title): while an item is zoomed, Tab, Shift-Tab, Backspace at the start of a line and ⌘⇧↑↓ leave everything outside
// the zoomed item as it was, keep the zoom on that item, and keep every character that was in it.
//
// Bounded check: every outline of up to four items, zoomed into each item in turn, with no item empty or each item of
// the zoom emptied, with nothing folded or every parent inside the zoom folded, and each key pressed with the caret at
// the start of each line drawn in the zoom (Tab, Shift-Tab and ⌘⇧↑↓ also over a selection from the title to the end of
// that line). The expected document is the one before the key with the zoomed item cut out, never the code's answer.

const MAX_ITEMS = 4;
const LABELS = ["a", "b", "c", "d"];
/**
 * The cases the loops below make, counted from the outlines' shapes alone: a zoom of an item with `s` items in its
 * subtree and `c` children has `s + 1` emptied choices; open, it draws `s` lines, folded `1 + c`; the title takes the
 * five keys, every other line the five plus four over a selection.
 */
const CASES = 4814;

/** An item is the list of its children; an outline is a list of items. */
type Item = Item[];

/** Every outline of exactly `count` items, in a fixed order. */
function outlines(count: number): Item[][] {
  if (count === 0) return [[]];
  const all: Item[][] = [];
  for (let first = 1; first <= count; first += 1) {
    for (const children of outlines(first - 1)) {
      for (const rest of outlines(count - first)) all.push([children, ...rest]);
    }
  }
  return all;
}

function markdown(outline: Item[]): string {
  const lines: string[] = [];
  const write = (items: Item[], depth: number) => {
    for (const children of items) {
      lines.push(`${"  ".repeat(depth)}- ${LABELS[lines.length]}`);
      write(children, depth + 1);
    }
  };
  write(outline, 0);
  return `${lines.join("\n")}\n`;
}

/** The items of `doc` in reading order. */
function items(doc: PmNode): { pos: number; node: PmNode }[] {
  const found: { pos: number; node: PmNode }[] = [];
  doc.descendants((node, pos) => {
    if (isItem(node)) found.push({ pos, node });
  });
  return found;
}

const KEYS = [
  { name: "Backspace", init: { key: "Backspace" }, overSelection: false },
  { name: "Tab", init: { key: "Tab" }, overSelection: true },
  { name: "Shift-Tab", init: { key: "Tab", shiftKey: true }, overSelection: true },
  // jsdom is not a Mac, so the engine's Mod is Control.
  { name: "⌘⇧↑", init: { key: "ArrowUp", ctrlKey: true, shiftKey: true }, overSelection: true },
  { name: "⌘⇧↓", init: { key: "ArrowDown", ctrlKey: true, shiftKey: true }, overSelection: true },
];

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

afterEach(() => cleanup());

describe("list zoom, over every outline of up to four items", () => {
  it("never changes anything outside the zoomed item, moves the zoom or loses a character on Tab, Shift-Tab, Backspace or ⌘⇧↑↓", () => {
    const failures: string[] = [];
    let cases = 0;
    for (let count = 1; count <= MAX_ITEMS; count += 1) {
      for (const outline of outlines(count)) {
        const text = markdown(outline);
        render(
          <LatticeVisualMarkdownEditor
            text={text} activePath="notes.md" onChangeMarkdown={vi.fn(() => true)} onUndo={() => true} onRedo={() => true} editable
            listFolds={{ folds: [], onChange: () => {}, zoom: null, onZoom: () => {}, fileName: "notes.md" }}
          />,
        );
        const editor = surface().editor;
        const original = editor.state.doc;
        const dispatch = (build: (state: Editor["state"]) => Editor["state"]["tr"]) => act(() => { editor.view.dispatch(build(editor.state)); });
        for (let zoomedIndex = 0; zoomedIndex < count; zoomedIndex += 1) {
          const size = items(original.nodeAt(items(original)[zoomedIndex]!.pos)!).length + 1;
          const inZoom = Array.from({ length: size }, (_, offset) => zoomedIndex + offset);
          for (const emptied of [null, ...inZoom]) {
            for (const fold of [false, true]) {
              const setUp = () => {
                dispatch((state) => state.tr.replaceWith(0, state.doc.content.size, original.content).setMeta("addToHistory", false));
                if (emptied !== null) {
                  const { pos, node } = items(editor.state.doc)[emptied]!;
                  dispatch((state) => state.tr.delete(pos + 2, pos + 2 + node.firstChild!.content.size));
                }
                act(() => { zoomTo(editor.view, items(editor.state.doc)[zoomedIndex]!.pos); });
                const all = items(editor.state.doc);
                const folded = fold ? inZoom.slice(1).filter((index) => hasNestedList(all[index]!.node)).map((index) => all[index]!.pos) : [];
                dispatch((state) => state.tr.setMeta(listFoldsKey, { folded } satisfies FoldMeta));
                return new Set(folded);
              };
              for (const line of inZoom) {
                for (const key of KEYS) {
                  for (const overSelection of key.overSelection && line !== zoomedIndex ? [false, true] : [false]) {
                    const folded = setUp();
                    const all = items(editor.state.doc);
                    const target = all[line]!;
                    if (isHidden(editor.state.doc, target.pos + 2, folded)) continue;
                    const lineEnd = target.pos + 2 + target.node.firstChild!.content.size;
                    const anchor = overSelection ? all[zoomedIndex]!.pos + 2 : target.pos + 2;
                    dispatch((state) => state.tr.setSelection(TextSelection.create(state.doc, anchor, overSelection ? lineEnd : anchor)));
                    const before = editor.state.doc;
                    const zoomed = zoomedPos(editor.state)!;
                    const zoomedBefore = before.nodeAt(zoomed)!;
                    act(() => { fireEvent.keyDown(surface(), key.init); });
                    cases += 1;
                    const after = editor.state.doc;
                    const zoomedAfter = after.nodeAt(zoomed);
                    const label = `${JSON.stringify(text)} zoomed into ${LABELS[zoomedIndex]}, ${emptied === null ? "none" : LABELS[emptied]} emptied, ${fold ? "folded" : "open"}: ${key.name} ${overSelection ? "over the title to" : "at"} ${LABELS[line]}`;
                    if (zoomedPos(editor.state) !== zoomed || !zoomedAfter || !isItem(zoomedAfter)) {
                      failures.push(`${label}: the zoom moved`);
                      continue;
                    }
                    // The document with the zoomed item swapped for one placeholder item: what is around the zoom.
                    const placeholder = new Slice(Fragment.from(zoomedBefore.type.createAndFill()!), 0, 0);
                    const outside = (doc: PmNode, node: PmNode) => doc.replace(zoomed, zoomed + node.nodeSize, placeholder);
                    if (!outside(after, zoomedAfter).eq(outside(before, zoomedBefore))) failures.push(`${label}: changed outside the zoom`);
                    const characters = (node: PmNode) => [...node.textContent].sort().join("");
                    if (characters(zoomedAfter) !== characters(zoomedBefore)) failures.push(`${label}: lost or gained characters`);
                  }
                }
              }
            }
          }
        }
        cleanup();
      }
    }
    expect(failures.slice(0, 20)).toEqual([]);
    // Every outline, zoom, emptied item, fold state, line and key above is a case; a change that skips some fails here.
    expect(cases).toBe(CASES);
  }, 240_000);
});
