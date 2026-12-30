/**
 * Pictures and pages moving into, within and out of a row (media-row.ts), each
 * move one transaction, so one undo puts everything back. A row is a raw HTML
 * block holding the file's own line; an item that leaves it becomes a picture
 * or a page of its own again.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Fragment, type Node as PmNode } from "@tiptap/pm/model";
import { NodeSelection, type EditorState, type Transaction } from "@tiptap/pm/state";
import { isFrontmatter, joinListsAt } from "./block-move";
import { emptiedRange } from "./containers";
import { drawableSource, htmlImage, imageKey, writeImageTag } from "./html-image";
import { iframeSize, resizeIframe } from "./iframe-source";
import { isItem } from "./list-fold-model";
import { evenWidths, parseRow, ROW_MAX, setAttribute, writeRow, type MediaRow, type MediaTag } from "./media-row";

/** A picture or page: one of a row's (`index`), or one standing alone (an image node or a raw block). */
export type MediaPlace = { pos: number; index: number | null };
type Side = "left" | "right";
/** Into a row before item `index`, or beside one standing alone. */
export type MediaTarget = { pos: number; index: number } | { pos: number; side: Side };
export type Media = { tag: MediaTag; source: string };
/** An item's width over its height as drawn, null for a page or a picture not yet read. */
export type RatioOf = (place: MediaPlace) => number | null;

const rowAt = (node: PmNode | null): MediaRow | null => (node?.type.name === "latticeRawBlock" && node.attrs.kind === "html" ? parseRow(node.textContent) : null);

/** A raw block that is one closed iframe, which can stand in a row's line; there the page sizes itself to its share. */
function frameSource(node: PmNode): string | null {
  if (node.type.name !== "latticeRawBlock" || node.attrs.kind !== "html") return null;
  const source = node.textContent.trim();
  // A blank line would end the row's block in the middle of the tag.
  return iframeSize(source) && /<\/iframe\s*>$/i.test(source) && !/\n[ \t]*\n/.test(source) ? resizeIframe(source, { pageWidth: null }) : null;
}

/**
 * A raw block that is one `<img>`: what a row edited down to one picture leaves until the file is read again,
 * when it becomes an image node.
 */
function lonePictureSource(node: PmNode): string | null {
  if (node.type.name !== "latticeRawBlock" || node.attrs.kind !== "html") return null;
  const source = node.textContent.trim();
  return drawableSource(String(htmlImage(source)?.attrs?.src ?? "")) ? setAttribute(source, "align", null) : null;
}

/**
 * An image node's `<img>`, without the alignment a row has no use for. A linked or formatted image is not one, nor
 * is one whose source a row would not load.
 */
function imageSource(node: PmNode): string | null {
  if (node.type.name !== "image" || node.marks.length || !drawableSource(String(node.attrs.src ?? ""))) return null;
  // The authored tag, while the image still reads as it did (engine-schema.ts).
  if (node.attrs.html && typeof node.attrs.source === "string" && node.attrs.sourceKey === imageKey(node.attrs)) return setAttribute(node.attrs.source, "align", null);
  const props = [{ name: "src", kind: "string" as const, value: String(node.attrs.src) }, { name: "alt", kind: "string" as const, value: String(node.attrs.alt ?? "") }];
  if (node.attrs.title) props.push({ name: "title", kind: "string", value: String(node.attrs.title) });
  return writeImageTag(props);
}

/** The picture or page at `place`, or null for anything a row cannot hold. */
export function mediaAt(doc: PmNode, place: MediaPlace): Media | null {
  const node = doc.nodeAt(place.pos);
  if (!node) return null;
  if (place.index !== null) {
    const item = rowAt(node)?.items[place.index];
    return item ? { tag: item.tag, source: item.source } : null;
  }
  const image = imageSource(node) ?? lonePictureSource(node);
  if (image) return { tag: "img", source: image };
  const frame = frameSource(node);
  return frame ? { tag: "iframe", source: frame } : null;
}

const rawRow = (state: EditorState, source: string) => state.schema.nodes.latticeRawBlock!.create({ kind: "html" }, state.schema.text(source));

/** An item on its own: a picture and a page at their own size, no wider than the line. */
export function standalone(state: EditorState, media: Media): PmNode {
  if (media.tag === "iframe") return rawRow(state, resizeIframe(media.source, { width: "100%", pageWidth: null }));
  const tag = new DOMParser().parseFromString(media.source, "text/html").body.firstElementChild!;
  const image = state.schema.nodes.image!.create({ src: tag.getAttribute("src"), alt: tag.getAttribute("alt") || null, title: tag.getAttribute("title") });
  return state.schema.nodes.paragraph!.create(null, image);
}

/**
 * Put `block` where the block at `pos` stands. A list item's own line holds
 * text, so a row or page that takes it follows an empty one.
 */
function replaceBlock(transaction: Transaction, pos: number, block: PmNode): boolean {
  const old = transaction.doc.nodeAt(pos)!;
  const $pos = transaction.doc.resolve(pos);
  const head = isItem($pos.parent) && $pos.index() === 0 && block.type.name !== "paragraph";
  const content = head ? Fragment.from([transaction.doc.type.schema.nodes.paragraph!.create(), block]) : Fragment.from(block);
  if (!$pos.parent.canReplace($pos.index(), $pos.index() + 1, content)) return false;
  transaction.replaceWith(pos, pos + old.nodeSize, content);
  return true;
}

/** Take out the block at `pos`, with the list item or container it was all of. */
function removeBlock(transaction: Transaction, pos: number): void {
  const { doc } = transaction;
  const node = doc.nodeAt(pos)!;
  const $pos = doc.resolve(pos);
  const inItem = isItem($pos.parent);
  const onlyBelowEmptyLine = inItem && $pos.parent.childCount === 2 && $pos.index() === 1 && $pos.parent.child(0).type.name === "paragraph" && !$pos.parent.child(0).childCount;
  const range = onlyBelowEmptyLine
    ? emptiedRange(doc, $pos.before(), $pos.after())
    : emptiedRange(doc, pos, pos + node.nodeSize);
  const $from = doc.resolve(range.from);
  const past = doc.resolve(range.to).index($from.depth);
  if ($from.parent.canReplace($from.index(), past, Fragment.empty)) {
    transaction.delete(range.from, range.to);
    joinListsAt(transaction, range.from);
  } else {
    // What must keep a line (an item's own, a footnote) keeps an empty one.
    transaction.replaceWith(range.from, range.to, doc.type.schema.nodes.paragraph!.create());
  }
}

/** Take the item at `from` out of the document, evening what stays of its row. */
export function removeMedia(state: EditorState, transaction: Transaction, from: MediaPlace, pos: number, ratioOf: RatioOf): boolean {
  const node = transaction.doc.nodeAt(pos);
  if (!node) return false;
  if (from.index === null) {
    if (node.type.name !== "image") {
      removeBlock(transaction, pos);
      return true;
    }
    const $pos = transaction.doc.resolve(pos);
    // A picture alone on its line takes the line with it.
    if ($pos.parent.childCount === 1) removeBlock(transaction, $pos.before());
    else transaction.delete(pos, pos + node.nodeSize);
    return true;
  }
  const row = rowAt(node);
  if (!row) return false;
  const rest = row.items.map((item, index) => ({ item, ratio: ratioOf({ pos: from.pos, index }), index })).filter((entry) => entry.index !== from.index);
  if (rest.length > 1) {
    const source = writeRow(rest.map((entry) => entry.item), evenWidths(rest.map((entry) => entry.ratio)), row);
    transaction.replaceWith(pos + 1, pos + 1 + node.content.size, state.schema.text(source));
    return true;
  }
  const left = standalone(state, rest[0]!.item);
  const $pos = transaction.doc.resolve(pos);
  // A lone picture under an item's empty line goes back onto the line.
  if (left.type.name === "paragraph" && isItem($pos.parent) && $pos.index() === 1 && !$pos.parent.child(0).childCount && $pos.parent.child(0).type.name === "paragraph") {
    transaction.replaceWith(pos - $pos.parent.child(0).nodeSize, pos + node.nodeSize, left);
    return true;
  }
  return replaceBlock(transaction, pos, left);
}

/** The row `target` would join, or the lone picture or page it would sit beside. */
function targetItems(state: EditorState, target: MediaTarget, ratioOf: RatioOf) {
  const node = state.doc.nodeAt(target.pos);
  if (!node) return null;
  if ("index" in target) {
    const row = rowAt(node);
    if (!row) return null;
    return { row, at: target.index, block: target.pos, items: row.items.map((item, index) => ({ media: item as Media, ratio: ratioOf({ pos: target.pos, index }) })) };
  }
  const media = mediaAt(state.doc, { pos: target.pos, index: null });
  if (!media) return null;
  let block = target.pos;
  if (node.type.name === "image") {
    const $pos = state.doc.resolve(target.pos);
    if ($pos.parent.type.name !== "paragraph" || $pos.parent.childCount !== 1) return null;
    block = $pos.before();
  }
  return { row: undefined, at: target.side === "left" ? 0 : 1, block, items: [{ media, ratio: ratioOf({ pos: target.pos, index: null }) }] };
}

const select = (transaction: Transaction, pos: number): Transaction => {
  // A list item's row follows its empty line. The block is selected rather than entered, so its source stays closed.
  const node = transaction.doc.nodeAt(pos);
  const at = node?.type.name === "paragraph" && !node.childCount ? pos + node.nodeSize : pos;
  return transaction.doc.nodeAt(at) ? transaction.setSelection(NodeSelection.create(transaction.doc, at)).scrollIntoView() : transaction;
};

/**
 * The drop of `from` beside another picture or page, or into another place of
 * its own row; with `copy` the source stays and a second one lands there. Null
 * where nothing would change or the row is full.
 */
export function dropBeside(state: EditorState, from: MediaPlace, to: MediaTarget, ratioOf: RatioOf, copy = false): Transaction | null {
  const moved = mediaAt(state.doc, from);
  if (!moved) return null;
  // A copy adds to the row, so it takes the same path as joining another one.
  if (!copy && from.index !== null && "index" in to && from.pos === to.pos) {
    const row = rowAt(state.doc.nodeAt(from.pos));
    if (!row || to.index === from.index || to.index === from.index + 1) return null;
    // Within its row an item takes its width along, and nothing else changes.
    const items = [...row.items];
    const [item] = items.splice(from.index, 1);
    items.splice(to.index > from.index ? to.index - 1 : to.index, 0, item!);
    const node = state.doc.nodeAt(from.pos)!;
    const source = writeRow(items, items.map((entry) => entry.width), row);
    const transaction = state.tr.replaceWith(from.pos + 1, from.pos + 1 + node.content.size, state.schema.text(source));
    return select(transaction, from.pos);
  }
  if (!copy && from.index === null && from.pos === to.pos) return null;
  const target = targetItems(state, to, ratioOf);
  if (!target || target.items.length >= ROW_MAX) return null;
  const items = [...target.items];
  items.splice(target.at, 0, { media: moved, ratio: ratioOf(from) });
  const source = writeRow(items.map((entry) => entry.media), evenWidths(items.map((entry) => entry.ratio)), target.row);
  const transaction = state.tr;
  if (!replaceBlock(transaction, target.block, rawRow(state, source))) return null;
  if (!copy && !removeMedia(state, transaction, from, transaction.mapping.map(from.pos, 1), ratioOf)) return null;
  // The source's going moved the row only if it stood before it.
  const steps = transaction.mapping.maps.slice(1);
  return select(transaction, steps.reduce((pos, map) => map.map(pos, -1), target.block));
}

/** A row's item dropped between blocks: it becomes a block of its own there. */
export function dropOutOfRow(state: EditorState, from: MediaPlace, gap: number, ratioOf: RatioOf, copy = false): Transaction | null {
  const moved = mediaAt(state.doc, from);
  if (!moved || from.index === null || (gap === 0 && isFrontmatter(state.doc.firstChild))) return null;
  const block = standalone(state, moved);
  const $gap = state.doc.resolve(gap);
  if (!$gap.parent.canReplaceWith($gap.index(), $gap.index(), block.type)) return null;
  const transaction = state.tr.insert(gap, block);
  if (!copy && !removeMedia(state, transaction, from, transaction.mapping.map(from.pos, 1), ratioOf)) return null;
  const at = transaction.mapping.maps.slice(1).reduce((pos, map) => map.map(pos, 1), gap);
  return select(transaction, at);
}
