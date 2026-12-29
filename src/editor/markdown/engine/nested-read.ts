/**
 * Whether a block means the same inside a list item, quote or footnote as on
 * the page. The reader takes some things only on the page and in a component's
 * body (a component, HTML across a blank line, a multi-line `\[ … \]`, an
 * inline tag or reference link broken across lines), so a drag offers no place
 * in a container to what would open again as something else
 * (markdown-to-document.ts).
 *
 * The block is written and read back both ways rather than matched against a
 * list of kinds, so whatever the reader learns or forgets is followed.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import { documentToMarkdownTree } from "./document-to-markdown";
import { isItem } from "./list-fold-model";
import { openMarkdown } from "./markdown-document";
import { stringifyMarkdownTree } from "./markdown-syntax";
import { semanticKey } from "./semantic-key";

/** Whether `pos` is inside a list item, quote or footnote, whose blocks are not read as the page's are. */
function insideContainer(doc: PmNode, pos: number): boolean {
  const $at = doc.resolve(pos);
  for (let depth = $at.depth; depth > 0; depth -= 1) {
    const node = $at.node(depth);
    if (isItem(node) || node.type.name === "blockquote" || node.type.name === "latticeFootnote") return true;
  }
  return false;
}

// A drag asks on every move of the pointer, about the same nodes of the same document.
const answers = new WeakMap<PmNode, WeakMap<PmNode, boolean>>();

/** What `node` reads back as, written as `doc` would write it; `quoted` writes and reads it inside a quote. */
function readBack(doc: PmNode, node: PmNode, quoted: boolean): string | null {
  const { schema } = doc.type;
  const written = quoted ? schema.nodes.blockquote!.create(null, node) : node;
  const tree = documentToMarkdownTree([written]) as unknown as Parameters<typeof stringifyMarkdownTree>[0];
  // A reference link or footnote mark reads as one only beside its definition.
  const definitions: string[] = [];
  doc.descendants((child) => {
    if (child.type.name === "latticeRawBlock" && child.attrs.kind === "definition") definitions.push(child.textContent);
    if (child.type.name === "latticeFootnote") definitions.push(`[^${String(child.attrs.label)}]: .`);
    return !child.isTextblock;
  });
  const opened = openMarkdown([stringifyMarkdownTree(tree, "literal").trimEnd(), ...definitions].join("\n\n"), schema);
  if ("unavailable" in opened) return null;
  const first = opened.doc.firstChild!;
  if (quoted && first.type.name !== "blockquote") return null;
  return semanticKey(quoted ? first.content.content : [first]);
}

function reads(doc: PmNode, node: PmNode): boolean {
  // An empty line writes nothing to read back.
  if (node.type.name === "paragraph" && node.childCount === 0) return true;
  let known = answers.get(doc);
  if (!known) answers.set(doc, known = new WeakMap());
  let answer = known.get(node);
  if (answer === undefined) {
    const plain = readBack(doc, node, false);
    known.set(node, answer = plain !== null && plain === readBack(doc, node, true));
  }
  return answer;
}

/** Whether every one of `nodes` may stand at `pos`: anywhere on the page, in a container only what reads there as here. */
export function readsAt(doc: PmNode, nodes: readonly PmNode[], pos: number): boolean {
  if (!insideContainer(doc, pos)) return true;
  return nodes.every((node) => reads(doc, node));
}
