/**
 * A list item whose text is empty and that goes on with an HTML block
 * ("- <img …> <img …>", or a row of columns, which the file writes as an HTML table) is read with an empty paragraph before the block, which
 * every item needs and the file does not have. Shown, it is a blank line with
 * the bullet alone on it, so it is hidden (lattice-visual-blocks.css) until the
 * focused editor's caret is in it, and the bullet stands beside the block.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Extension } from "@tiptap/core";
import type { Node as PmNode, ResolvedPos } from "@tiptap/pm/model";
import { Plugin, PluginKey } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { changedBlockRanges } from "./changed-ranges";
import { COLUMNS } from "./columns-schema";
import { isItem } from "./list-fold-model";

/** Whether `$pos` is inside the empty first paragraph of an item that an HTML block follows. */
export function inItemLead($pos: ResolvedPos): boolean {
  const { depth, parent } = $pos;
  if (depth < 1 || parent.type.name !== "paragraph" || parent.childCount > 0 || $pos.index(depth - 1) !== 0) return false;
  const item = $pos.node(depth - 1);
  return isItem(item) && leads(item);
}

/** Whether an item's first block is an empty paragraph with an HTML block or a row of columns right after it. */
function leads(item: PmNode): boolean {
  const next = item.childCount > 1 ? item.child(1) : null;
  return item.child(0).type.name === "paragraph" && item.child(0).childCount === 0
    && (next?.type.name === COLUMNS || (next?.type.name === "latticeRawBlock" && next.attrs.kind === "html"));
}

function leadsBetween(doc: PmNode, from: number, to: number): Decoration[] {
  const decorations: Decoration[] = [];
  doc.nodesBetween(from, to, (node, pos) => {
    if (isItem(node) && leads(node)) decorations.push(Decoration.node(pos + 1, pos + 1 + node.child(0).nodeSize, { class: "lx-md-item-lead" }));
    return !node.isTextblock;
  });
  return decorations;
}

const leadKey = new PluginKey<DecorationSet>("latticeItemLead");

export const ItemLead = Extension.create({
  name: "latticeItemLead",
  addProseMirrorPlugins: () => [new Plugin<DecorationSet>({
    key: leadKey,
    state: {
      init: (_config, state) => DecorationSet.create(state.doc, leadsBetween(state.doc, 0, state.doc.content.size)),
      // Only the top-level blocks an edit touched are looked at again (R-PERF).
      apply: (transaction, current) => {
        if (!transaction.docChanged) return current;
        const { doc } = transaction;
        let decorations = current.map(transaction.mapping, doc);
        for (const { from, to } of changedBlockRanges(transaction)) {
          decorations = decorations.remove(decorations.find(from, to)).add(doc, leadsBetween(doc, from, to));
        }
        return decorations;
      },
    },
    props: {
      decorations(state) {
        const leading = leadKey.getState(state)!;
        const { $anchor, $head } = state.selection;
        const held = [$head, $anchor].find(inItemLead);
        // A second class on the same paragraph: the stylesheet shows it while the editor has the caret there.
        return held ? leading.add(state.doc, [Decoration.node(held.before(), held.after(), { class: "lx-md-item-lead-caret" })]) : leading;
      },
    },
  })],
});
