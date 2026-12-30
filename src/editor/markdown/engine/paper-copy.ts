/**
 * The plain text a copy from a paper's full text puts on the clipboard.
 *
 * The converter writes `<a id="S2.E2"></a>` lines as scroll targets. They are
 * not drawn, so whoever copies a paragraph and its equations never selected
 * them. The HTML flavour keeps them, so a paste into the editor keeps the
 * targets.
 */
import { getTextBetween, getTextSerializersFromSchema } from "@tiptap/core";
import type { Node as ProseMirrorNode, Schema } from "@tiptap/pm/model";
import type { EditorView } from "@tiptap/pm/view";
import { rawAnchorId } from "./block-anchors";
import { PartSelection } from "./formula-part/part-selection";

/** `from`–`to` of `doc` as plain text, without the anchor lines, which are not drawn. */
export function passageText(doc: ProseMirrorNode, schema: Schema, from: number, to: number): string {
  const textSerializers = getTextSerializersFromSchema(schema);
  const parts: string[] = [];
  // Read around each anchor: a serializer that printed nothing for it would still leave its block gap.
  let start = from;
  const take = (end: number) => {
    if (end > start) parts.push(getTextBetween(doc, { from: start, to: end }, { textSerializers }));
  };
  doc.nodesBetween(from, to, (node, pos) => {
    if (node.type.name !== "latticeRawBlock" || node.attrs.kind !== "anchor" || !rawAnchorId(node)) return true;
    take(pos);
    start = pos + node.nodeSize;
    return false;
  });
  take(to);
  return parts.filter(Boolean).join("\n\n");
}

export function textWithoutAnchors(view: EditorView): string {
  const { schema, selection } = view.state;
  const doc = selection instanceof PartSelection ? selection.patched(view.state.doc) : view.state.doc;
  return selection.ranges.map(({ $from, $to }) => passageText(doc, schema, $from.pos, $to.pos)).filter(Boolean).join("\n\n");
}
