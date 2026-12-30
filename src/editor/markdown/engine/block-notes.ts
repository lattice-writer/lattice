/**
 * Notes on the blocks the page draws as a picture of their source (spec
 * R-SRC-7): a mark on the source's words would not be seen there, so the
 * whole block takes the frame and the margin's number.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import { rendersMermaid } from "./code-languages";

export function picturesOnly(node: PmNode): boolean {
  if (node.type.name !== "paragraph") return false;
  let pictures = 0;
  let words = false;
  node.forEach((child) => {
    if (child.type.name === "image") pictures += 1;
    else if (!child.isText || child.text!.trim()) words = true;
  });
  return pictures > 0 && !words;
}

const drawnWhole = (node: PmNode) => node.type.name === "image" || node.type.name === "latticeMathBlock"
  || (node.type.name === "latticeRawBlock" && node.attrs.kind === "html")
  || (node.type.name === "codeBlock" && rendersMermaid(node.attrs));

/** The node drawn as the picture that a passage over `from`–`to` is on, or null for one whose words show. */
export function drawnBlock(doc: PmNode, from: number, to: number): { from: number; to: number } | null {
  const $from = doc.resolve(from);
  const inside = (drawnWhole($from.parent) || picturesOnly($from.parent)) && $from.sameParent(doc.resolve(to));
  const at = inside ? $from.before() : from;
  const node = doc.nodeAt(at);
  if (!node || to > at + node.nodeSize) return null;
  if (picturesOnly(node)) {
    const pictures: number[] = [];
    node.forEach((child, offset) => {
      if (child.type.name === "image") pictures.push(at + 1 + offset);
    });
    const covered = pictures.filter((picture) => picture >= from && picture < to);
    if (covered.length > 1) return { from: at, to: at + node.nodeSize };
    return covered.length ? { from: covered[0]!, to: covered[0]! + 1 } : null;
  }
  return drawnWhole(node) ? { from: at, to: at + node.nodeSize } : null;
}

/**
 * The element whose box the block's picture fills: an embedded page or a lone
 * picture is narrower than its block. comment-marks.css frames the same one.
 */
export function drawnBox(element: Element): Element {
  const picture = element.matches(".node-image") ? ".lx-md-image-frame" : ".lx-md-fit-box, .lx-md-lone-picture .lx-md-image-frame";
  return element.querySelector(picture) ?? element;
}
