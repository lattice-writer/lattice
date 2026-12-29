/**
 * The authored bytes of a block beside a move into or out of a column: moving
 * one block must not rewrite another (a hand-aligned table keeps its padding),
 * even where the list, quote, callout or cell holding it is written again. The
 * serializer (markdown-document.ts) writes such a block as it last read it.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import { COLUMN, COLUMNS } from "./columns-schema";
import { isItem, isList } from "./list-fold-model";
import { parseMarkdownTree } from "./markdown-syntax";

type Read = { node: PmNode; source: string };
export type KeptSource = (node: PmNode) => string | null;
type Parse = (body: string) => readonly Read[];

const rows = new WeakMap<PmNode, boolean>();

/** Whether a row of columns is `node` or stands anywhere in it. */
export function holdsRow(node: PmNode): boolean {
  if (node.isTextblock || node.isLeaf) return false;
  let found = rows.get(node);
  if (found === undefined) rows.set(node, found = node.type.name === COLUMNS || node.content.content.some(holdsRow));
  return found;
}

const QUOTE = /^ {0,3}> ?/;
const MARKER = /^(?:[-+*]|\d{1,9}[.)])(?:[ \t]{1,4}(?![ \t])|[ \t]|$)/;
const TASK_BOX = /^\[[ xX]\](?:[ \t]+|$)/;

/** Each item of a list's source as the Markdown it holds, without its marker, box and indent. */
function itemSources(source: string): string[] {
  const list = parseMarkdownTree(source).children[0];
  if (list?.type !== "list") return [];
  const lines = source.split("\n");
  return list.children.map(({ position }) => {
    const { start, end } = position!;
    const first = lines[start.line - 1]!.slice(start.column - 1);
    const marker = MARKER.exec(first)?.[0] ?? "";
    const indent = new RegExp(`^ {0,${start.column - 1 + marker.length}}`);
    return [first.slice(marker.length).replace(TASK_BOX, ""), ...lines.slice(start.line, end.line).map((line) => line.replace(indent, ""))].join("\n");
  });
}

/** `node`'s children, each with its own source, read from `source`; none where the two do not pair up. */
function childReads({ node, source }: Read, parse: Parse): Read[] {
  let sources: (string | null)[];
  if (isList(node)) sources = itemSources(source);
  else if (node.type.name === COLUMNS) {
    const row = parse(source)[0]?.node;
    sources = row?.type.name === COLUMNS ? row.content.content.map((column) => column.attrs.inner as string | null) : [];
  } else {
    const body = node.type.name === "blockquote" ? source.split("\n").map((line) => line.replace(QUOTE, "")).join("\n")
      : node.type.name === "latticeComponent" ? node.attrs.inner as string | null
        : isItem(node) || node.type.name === COLUMN ? source : null;
    sources = body === null ? [] : parse(body).map((block) => block.source);
  }
  if (sources.length !== node.childCount) return [];
  return node.content.content.flatMap((child, index) => (sources[index] == null ? [] : [{ node: child, source: sources[index] }]));
}

const holds = (node: PmNode, target: PmNode): boolean => !node.isTextblock && node.content.content.some((child) => child.eq(target) || holds(child, target));

/** `parse` reads a container's own source into its blocks; it runs only for one holding the block asked about. */
export function keptSources(read: readonly Read[], parse: Parse): KeptSource {
  const find = (entry: Read, target: PmNode): string | null => {
    if (entry.node.eq(target)) return entry.source;
    if (!holds(entry.node, target)) return null;
    for (const child of childReads(entry, parse)) {
      const source = find(child, target);
      if (source !== null) return source;
    }
    return null;
  };
  return (node) => {
    for (const entry of read) {
      const source = find(entry, node);
      if (source !== null) return source;
    }
    return null;
  };
}
