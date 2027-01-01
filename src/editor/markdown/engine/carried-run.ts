/**
 * Which changed blocks have their edit made in the file's own bytes
 * (authored-bytes.ts), and the spellings of them to try.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import { carryEdit } from "./authored-bytes";
import { holdsRow } from "./columns-kept";
import { documentToMarkdownTree, type SerializeOptions } from "./document-to-markdown";
import { stringifyMarkdownTree } from "./markdown-syntax";

/** How many blocks of `was` differ in `now`, counted as two where they no longer pair up block for block. */
function changedBlocks(was: PmNode, now: PmNode): number {
  if (was.eq(now)) return 0;
  if (!was.sameMarkup(now)) return 2;
  if (was.isTextblock) return 1;
  if (was.childCount !== now.childCount) return 2;
  return was.children.reduce((count, child, index) => count + changedBlocks(child, now.child(index)), 0);
}

/** Whether a list is, or is inside, `node`. A component's body keeps its bytes block by block. */
function holdsList(node: PmNode): boolean {
  if (node.type.name === "latticeComponent") return false;
  return node.type.name.endsWith("List") || node.children.some(holdsList);
}

/** Whether a quote or another block in `node` holds a table, which typing beside it would pad again. Columns keep theirs another way. */
function holdsTable(node: PmNode): boolean {
  if (node.type.name === "latticeComponent" || holdsRow(node)) return false;
  return node.children.some((child) => child.type.name === "table" || holdsTable(child));
}

/** Every list in `nodes`, at any depth. */
function listsIn(nodes: readonly PmNode[]): PmNode[] {
  const lists: PmNode[] = [];
  const take = (node: PmNode) => {
    if (node.type.name.endsWith("List")) lists.push(node);
  };
  for (const node of nodes) {
    take(node);
    node.descendants(take);
  }
  return lists;
}

/** A block as the file holds it. */
type Held = { node: PmNode; source: string; gapBefore: string };

/** The blocks' bytes, from the first one's indent, which the later lines of an indented list are read against. */
const joined = (held: readonly Held[]) => held.map((entry, index) => (
  (index ? entry.gapBefore : /[^\n]*$/.exec(entry.gapBefore)![0]) + entry.source
)).join("");

/** The block without the indent it has as a whole, a blank line below the one above it. */
function flush({ node, source, gapBefore }: Held): Held {
  const indent = /[^\n]*$/.exec(gapBefore)![0].length + /^ */.exec(source)![0].length;
  return { node, source: source.replace(new RegExp(`^ {0,${indent}}`, "gm"), ""), gapBefore: "\n\n" };
}

/**
 * The bytes of the blocks `replaced`, with the edit that made them `nodes`,
 * where one of them held a list or, inside it, a table, or, with `anyBlock`, whatever they hold: the
 * run would otherwise be escaped as a whole. The caller reads each candidate back.
 */
export function* carriedSources(
  nodes: readonly PmNode[], replaced: readonly Held[], options: SerializeOptions, anyBlock: boolean,
): Generator<string> {
  const was = replaced.map((entry) => entry.node);
  if (!was.length || !(anyBlock || was.some(holdsList) || was.some(holdsTable))) return;
  // A block moved into or out of a column keeps its own bytes another way (columns-kept.ts).
  if ((nodes.some(holdsRow) || was.some(holdsRow))
    && (nodes.length !== was.length || nodes.reduce((count, node, index) => count + changedBlocks(was[index]!, node), 0) > 1)) return;
  const spelled = (blocks: readonly PmNode[], mode: "literal" | "safe", held?: readonly PmNode[]) => (
    stringifyMarkdownTree(documentToMarkdownTree(blocks, { ...options, freshColumns: true, held }) as unknown as Parameters<typeof stringifyMarkdownTree>[0], mode)
  );
  const held = listsIn(was);
  /** How many lines of `before` are not lines of `after`. */
  const lost = (before: string, after: string) => {
    const lines = new Set(after.split("\n"));
    return before.split("\n").filter((line) => !lines.has(line)).length;
  };
  /**
   * `was` and `nodes` spelled. Of two lists that part by their markers, the writer changes the second; the added
   * one takes the other marker instead where that leaves more of the old spelling standing.
   */
  const pair = (mode: "literal" | "safe") => {
    const before = spelled(was, mode);
    const plain = spelled(nodes, mode);
    const kept = spelled(nodes, mode, held);
    return [before, kept !== plain && lost(before, kept) < lost(before, plain) ? kept : plain] as const;
  };
  // Where the typed text is Markdown syntax as it stands, the safe spelling tells which escapes it needs.
  const spellings = (["literal", "safe"] as const).map(pair);
  // Quoted indents last, so an edit that already fits keeps its spelling.
  const tried = new Set<string>();
  // Blocks only deleted around the rest: what stays differs just where it now stands together, as two lists
  // take different markers. Each block spelled alone then shows that change and no other.
  if (nodes.length < was.length && nodes.every((node) => was.includes(node))) {
    const kept = replaced.filter((entry) => nodes.includes(entry.node));
    const apart = (mode: "literal" | "safe") => nodes.map((node) => spelled([node], mode)).join("\n\n");
    for (const source of [joined(kept), joined(kept.map((entry, index) => (index ? flush(entry) : entry)))]) {
      yield carryEdit(source, apart("literal"), spellings[0]![1], false, false, false);
    }
  }
  const source = joined(replaced);
  for (const quoted of [false, true]) {
    for (const early of [false, true]) {
      for (const [before, after] of spellings) {
        for (const overPadding of [false, true]) {
          const text = carryEdit(source, before, after, overPadding, early, quoted);
          if (!tried.has(text)) yield text;
          tried.add(text);
        }
      }
    }
  }
  // Blocks only added below. Carried, they take the indent of the line above them, which under a list puts
  // an added list inside its last item. As the writer spells them they stand outside it, further in where
  // the list is held by an item wider than the writer's.
  for (const [before, after] of spellings) {
    if (!after.startsWith(before)) continue;
    for (let indent = 0; indent <= 4; indent += 1) yield source + after.slice(before.length).replace(/\n(?=[^\n])/g, `\n${" ".repeat(indent)}`);
  }
}
