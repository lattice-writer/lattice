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

/**
 * `source`, the bytes of the blocks `was`, with the edit that made them `nodes`,
 * where one of them held a list, or, with `anyBlock`, whatever they hold: the
 * run would otherwise be escaped as a whole. The caller reads each candidate back.
 */
export function* carriedSources(
  nodes: readonly PmNode[], was: readonly PmNode[], source: string, options: SerializeOptions, anyBlock: boolean,
): Generator<string> {
  if (!was.length || !(anyBlock || was.some(holdsList))) return;
  // A block moved into or out of a column keeps its own bytes another way (columns-kept.ts).
  if ((nodes.some(holdsRow) || was.some(holdsRow))
    && (nodes.length !== was.length || nodes.reduce((count, node, index) => count + changedBlocks(was[index]!, node), 0) > 1)) return;
  const spelled = (blocks: readonly PmNode[], mode: "literal" | "safe") => (
    stringifyMarkdownTree(documentToMarkdownTree(blocks, { ...options, freshColumns: true }) as unknown as Parameters<typeof stringifyMarkdownTree>[0], mode)
  );
  // Where the typed text is Markdown syntax as it stands, the safe spelling tells which escapes it needs.
  const spellings = (["literal", "safe"] as const).map((mode) => [spelled(was, mode), spelled(nodes, mode)] as const);
  // Quoted indents last, so an edit that already fits keeps its spelling.
  const tried = new Set<string>();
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
}
