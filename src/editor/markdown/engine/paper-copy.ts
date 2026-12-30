/**
 * The plain text a copy from a paper's full text puts on the clipboard.
 *
 * The converter writes `<a id="S2.E2"></a>` lines as scroll targets. They are
 * not drawn, so whoever copies a paragraph and its equations never selected
 * them. The HTML flavour keeps them, so a paste into the editor keeps the
 * targets.
 */
import { getTextBetween, getTextSerializersFromSchema } from "@tiptap/core";
import type { EditorView } from "@tiptap/pm/view";
import { rawAnchorId } from "./block-anchors";
import { PartSelection } from "./formula-part/part-selection";

export function textWithoutAnchors(view: EditorView): string {
  const { schema, selection } = view.state;
  const doc = selection instanceof PartSelection ? selection.patched(view.state.doc) : view.state.doc;
  const textSerializers = getTextSerializersFromSchema(schema);
  const parts: string[] = [];
  for (const { $from, $to } of selection.ranges) {
    // Read around each anchor: a serializer that printed nothing for it would still leave its block gap.
    let from = $from.pos;
    const take = (to: number) => {
      if (to > from) parts.push(getTextBetween(doc, { from, to }, { textSerializers }));
    };
    doc.nodesBetween($from.pos, $to.pos, (node, pos) => {
      if (node.type.name !== "latticeRawBlock" || node.attrs.kind !== "anchor" || !rawAnchorId(node)) return true;
      take(pos);
      from = pos + node.nodeSize;
      return false;
    });
    take($to.pos);
  }
  return parts.filter(Boolean).join("\n\n");
}
