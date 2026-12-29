/**
 * The column of a drawn row (columns-view.ts) at a sideways place on screen:
 * what the margin controls and a drag act in. The space before a column is that
 * column's, since its grip stands there.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import type { EditorView } from "@tiptap/pm/view";

export type ColumnBox = { node: PmNode; pos: number; index: number; rect: DOMRect };

export function columnAt(view: EditorView, columns: PmNode, pos: number, x: number): ColumnBox | null {
  const rightToLeft = getComputedStyle(view.dom).direction === "rtl";
  let found: ColumnBox | null = null;
  let last: ColumnBox | null = null;
  columns.forEach((node, offset, index) => {
    if (found) return;
    const at = pos + 1 + offset;
    const element = view.nodeDOM(at);
    if (!(element instanceof HTMLElement)) return;
    const rect = element.getBoundingClientRect();
    if (!rect.width) return;
    last = { node, pos: at, index, rect };
    if (rightToLeft ? x >= rect.left : x <= rect.right) found = last;
  });
  return found ?? last;
}
