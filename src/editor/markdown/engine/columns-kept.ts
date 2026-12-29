/**
 * The authored bytes of a block a move put into a column or took out of one:
 * moving one block must not rewrite another (a hand-aligned table keeps its
 * padding), so the serializer (markdown-document.ts) writes such a block as it
 * last read it.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import { COLUMNS } from "./columns-schema";

type Read = { node: PmNode; source: string };
export type KeptSource = (node: PmNode, inColumn: boolean) => string | null;

/** `parse` reads a cell's own source into its blocks; it runs only for a cell holding the block asked about. */
export function keptSources(read: readonly Read[], parse: (inner: string) => readonly Read[]): KeptSource {
  const cells = read.flatMap(({ node }) => (node.type.name === COLUMNS ? node.content.content.filter((column) => column.attrs.inner != null) : []));
  return (node, inColumn) => {
    // Outside a column a block of the page is matched by the serializer itself.
    const own = inColumn ? read.find((entry) => entry.node.eq(node)) : undefined;
    if (own) return own.source;
    for (const column of cells) {
      const index = column.content.content.findIndex((block) => block.eq(node));
      if (index < 0) continue;
      const blocks = parse(String(column.attrs.inner));
      if (blocks.length === column.childCount && blocks[index]!.node.eq(node)) return blocks[index]!.source;
    }
    return null;
  };
}
