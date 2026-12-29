/**
 * The column of a drawn row (columns-view.ts) at, or nearest to, a sideways
 * place on screen: what the margin controls and a drag act in.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import type { EditorView } from "@tiptap/pm/view";

export type ColumnBox = { node: PmNode; pos: number; index: number; rect: DOMRect };

export function columnAt(view: EditorView, columns: PmNode, pos: number, x: number): ColumnBox | null {
  let best: ColumnBox | null = null;
  let distance = Infinity;
  columns.forEach((node, offset, index) => {
    const at = pos + 1 + offset;
    const element = view.nodeDOM(at);
    if (!(element instanceof HTMLElement)) return;
    const rect = element.getBoundingClientRect();
    if (!rect.width) return;
    const away = x < rect.left ? rect.left - x : Math.max(0, x - rect.right);
    if (away < distance) {
      distance = away;
      best = { node, pos: at, index, rect };
    }
  });
  return best;
}
