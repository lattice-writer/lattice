/**
 * The authored bytes of a block beside a move into or out of a column: moving
 * one block must not rewrite another (a hand-aligned table keeps its padding),
 * even where the list, quote, callout or cell holding it is written again. The
 * serializer (markdown-document.ts) writes such a block as it last read it.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import type { RootContent } from "mdast";
import { COLUMNS } from "./columns-schema";
import { columnsRange } from "./columns-source";
import { isItem, isList } from "./list-fold-model";
import { parseMarkdownTree } from "./markdown-syntax";
import { withoutPrefixes, type Positioned } from "./source-slices";

type Read = { node: PmNode; source: string };
export type KeptSource = (node: PmNode) => string | null;
type Parse = (body: string) => readonly Read[];
type Syntax = Positioned & { type: string; children?: Syntax[] };

const rows = new WeakMap<PmNode, boolean>();

/** Whether a row of columns is `node` or stands anywhere in it. */
export function holdsRow(node: PmNode): boolean {
  if (node.isTextblock || node.isLeaf) return false;
  let found = rows.get(node);
  if (found === undefined) rows.set(node, found = node.type.name === COLUMNS || node.content.content.some(holdsRow));
  return found;
}

/** Whether the syntax tree of a block holds its children, one or several nodes to each. */
export const walks = (node: PmNode) => isList(node) || isItem(node) || node.type.name === "blockquote";

/** Each child of `node` with the nodes of `parts` it was read from, or null where the two do not pair up. */
export function pairSyntax<Part extends Positioned & { type: string }>(node: PmNode, parts: readonly Part[]): { child: PmNode; first: Part; last: Part }[] | null {
  const own: { child: PmNode; first: Part; last: Part }[] = [];
  let next = 0;
  node.forEach((child, _offset, index) => {
    // An item with no text of its own holds an empty paragraph that nothing was read from.
    if (index === 0 && isItem(node) && child.childCount === 0 && parts[0]?.type !== "paragraph") return;
    const first = parts[next];
    if (!first) return;
    // Grouped as the reader groups them: a row is several nodes, and a merged table follows its layout comment.
    const row = child.type.name === COLUMNS ? columnsRange(parts as unknown as RootContent[], next) : null;
    const commented = child.type.name === "table" && first.type === "html" && parts[next + 1]?.type === "table";
    const end = row?.last ?? (commented ? next + 1 : next);
    own.push({ child, first, last: parts[end]! });
    next = end + 1;
  });
  return next === parts.length ? own : null;
}

/** The blocks under `node`, each with its own source, walking the document and `syntax` (parsed from `text`) together. */
function walk(node: PmNode, syntax: Syntax, text: string, parse: Parse, found: Read[]): void {
  // Where the two do not pair up, what stands here is written anew.
  for (const { child, first, last } of pairSyntax(node, syntax.children ?? []) ?? []) {
    const source = withoutPrefixes({ position: { start: first.position!.start, end: last.position!.end } }, { source: text, nested: true });
    found.push({ node: child, source });
    if (walks(child)) walk(child, first, text, parse, found);
    else bodies(child, source, parse, found);
  }
}

/** The blocks in the bodies of a row's columns or of a component, which the syntax tree of `source` does not hold. */
function bodies(node: PmNode, source: string, parse: Parse, found: Read[]): void {
  const columns = node.type.name === COLUMNS;
  if (!columns && node.type.name !== "latticeComponent") return;
  // Read again: the body a node carries is the one it had before its last edit.
  const read = parse(source)[0]?.node;
  if (read?.type !== node.type || read.childCount === 0) return;
  const inner = columns ? read.content.content.map((column) => column.attrs.inner as string | null) : [read.attrs.inner as string | null];
  for (const body of inner) {
    if (body !== null) for (const block of parse(body)) add(block, parse, found);
  }
}

/** A block read on its own, and every block under it. */
function add({ node, source }: Read, parse: Parse, found: Read[]): void {
  found.push({ node, source });
  if (!walks(node)) return bodies(node, source, parse, found);
  const syntax = parseMarkdownTree(source).children as unknown as Syntax[];
  if (syntax.length === 1) walk(node, syntax[0]!, source, parse, found);
}

const holds = (node: PmNode, target: PmNode): boolean => !node.isTextblock && node.content.content.some((child) => child.eq(target) || holds(child, target));

/** `parse` reads Markdown into its blocks. A block of the page is read once, and only when one inside it is asked about. */
export function keptSources(read: readonly Read[], parse: Parse): KeptSource {
  const under = new Map<Read, Read[]>();
  return (target) => {
    for (const entry of read) {
      if (entry.node.eq(target)) return entry.source;
      if (!holds(entry.node, target)) continue;
      let found = under.get(entry);
      if (!found) {
        found = [];
        add(entry, parse, found);
        under.set(entry, found);
      }
      const block = found.find((inner) => inner.node.eq(target));
      if (block) return block.source;
    }
    return null;
  };
}
