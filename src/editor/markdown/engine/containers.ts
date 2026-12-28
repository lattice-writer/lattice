/**
 * Which blocks hold other blocks, for the controls, the drag and the grip's
 * menu, and what goes with a block that leaves one of them empty.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Fragment, type Node as PmNode } from "@tiptap/pm/model";
import { isItem, isList } from "./list-fold-model";

/** The components whose body is ordinary blocks, which the controls and a drag may enter. */
// eslint-disable-next-line lingui/no-unlocalized-strings -- component names
const OPEN_COMPONENTS = new Set(["Callout", "Accordion", "details"]);

/** Whether `node` is a quote, callout or fold: a block holding blocks of its own. */
export const isContainer = (node: PmNode): boolean => node.type.name === "blockquote"
  || (node.type.name === "latticeComponent" && OPEN_COMPONENTS.has(String(node.attrs.name)));

/**
 * `from`…`to`, widened over every quote, callout, fold or list that taking it
 * out would leave empty. Nothing else goes: a footnote's label and a table's
 * cell are not the block's to take.
 */
export function emptiedRange(doc: PmNode, from: number, to: number): { from: number; to: number } {
  let $from = doc.resolve(from);
  while (
    $from.depth > 0 && from === $from.start() && to === $from.end() && !$from.parent.canReplace(0, $from.parent.childCount, Fragment.empty)
    && (isList($from.parent) || isItem($from.parent) || isContainer($from.parent))
  ) {
    from = $from.before();
    to = $from.after();
    $from = doc.resolve(from);
  }
  return { from, to };
}
