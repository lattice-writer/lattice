/**
 * The selection as the Markdown it was written as (R-SRC-12), which the host
 * hears as `onSelectionMarkdown`: a selected top-level block is its whole
 * source, a range the source between its ends, and where neither has an
 * exact place in the source, its text.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { NodeSelection, type EditorState } from "@tiptap/pm/state";
import type { SourceMap } from "./source-map";

/**
 * `mapOf` is asked only for a selection that is not empty: a source map is
 * rebuilt for each new document, and a caret is all a keystroke leaves.
 */
export function selectionMarkdown(state: EditorState, mapOf: () => SourceMap | null): string {
  const { selection, doc } = state;
  if (selection.empty) return "";
  const map = mapOf();
  if (map && selection instanceof NodeSelection && selection.$from.depth === 0) {
    const range = map.blockRange(selection.$from.index(0));
    if (range) return map.text.slice(range.from, range.to);
  }
  const from = map?.positionToOffset(selection.from);
  const to = map?.positionToOffset(selection.to, "before");
  if (map && from != null && to != null && to > from) return map.text.slice(from, to);
  return doc.textBetween(selection.from, selection.to, "\n\n", " ");
}
