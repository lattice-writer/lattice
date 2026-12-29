/**
 * Blocks moving beside one another: into a new row of columns, or into a row
 * as one more column; and the housekeeping a row needs when a column comes or
 * goes. Each move is one transaction, so one undo puts everything back.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Fragment, type Node as PmNode } from "@tiptap/pm/model";
import { NodeSelection, type EditorState, type Transaction } from "@tiptap/pm/state";
import { BLOCK_COPY, childrenOf, freshNode, isFrontmatter, joinListsAt, type Copied, type Run } from "./block-move";
import { COLUMN, COLUMNS } from "./columns-schema";
import { strays } from "./columns-source";
import { emptiedRange } from "./containers";
import { isItem, isList } from "./list-fold-model";
import { fittingType } from "./list-relocate";
import { evenWidths, fitWidths, parseRow, ROW_MAX, writeRow, type MediaRow } from "./media-row";
import { mediaAt, removeMedia, standalone, type Media, type MediaPlace, type RatioOf } from "./media-move";

/** What is being moved: sibling blocks or list items, a picture in a line of text, or one item of a row. */
export type Carried = { kind: "run"; run: Run } | { kind: "image"; pos: number } | { kind: "media"; place: MediaPlace };

/** Beside the block at `pos`, or, where that is a column, in a new column next to it. */
export type Beside = { pos: number; side: "left" | "right" };

/** Blocks that only mean something on a line of their own, so no column takes them. */
export function staysOutOfColumns(node: PmNode): boolean {
  if (node.type.name === "latticeFootnote") return true;
  if (node.type.name === "latticeRawBlock" && (node.attrs.kind === "definition" || isFrontmatter(node))) return true;
  // Half a table's tags would end or split the row around them.
  if (node.type.name === "latticeRawBlock" && node.attrs.kind === "html" && strays(node.textContent)) return true;
  let row = node.type.name === COLUMNS || node.type.name === COLUMN;
  node.descendants((child) => {
    row ||= child.type.name === COLUMNS;
    return !row;
  });
  return row;
}

/**
 * Whether `node` is, or holds, a block only the page and a component's body read back as one
 * (markdown-to-document.ts): a component, HTML running across a blank line, or an `<svg>` written on one line.
 */
export function readsOnPageOnly(node: PmNode): boolean {
  let found = pageOnly(node);
  node.descendants((child) => {
    found ||= pageOnly(child);
    return !found;
  });
  return found;
}

function pageOnly(node: PmNode): boolean {
  if (node.type.name === "latticeComponent") return true;
  if (node.type.name !== "latticeRawBlock") return false;
  if (node.attrs.kind === "component") return true;
  if (node.attrs.kind !== "html") return false;
  const source = node.textContent;
  // CommonMark itself runs these across blank lines, inside any block.
  if (/^<(?:!--|(?:pre|script|style|textarea)[\s>])/i.test(source)) return false;
  return /\n[ \t]*\r?\n/.test(source) || /^<svg[\s/>][^\n]*<\/svg>$/i.test(source.trimEnd());
}

/**
 * Whether `pos` is inside a list item, quote or footnote: a row there reads its cells as that block reads its own, so
 * what only the page reads whole would open again in pieces or as source.
 */
export function insideContainer(doc: PmNode, pos: number): boolean {
  const $at = doc.resolve(pos);
  for (let depth = $at.depth; depth > 0; depth -= 1) {
    const node = $at.node(depth);
    if (isItem(node) || node.type.name === "blockquote" || node.type.name === "latticeFootnote") return true;
  }
  return false;
}

/** The blocks `carried` is, as they would stand in a column; null where one of them cannot. */
function blocksOf(state: EditorState, carried: Carried): PmNode[] | null {
  const { schema, doc } = state;
  if (carried.kind === "media") {
    const media = mediaAt(state.doc, carried.place);
    return media && [standalone(state, media)];
  }
  if (carried.kind === "image") {
    const image = doc.nodeAt(carried.pos);
    return image && [schema.nodes.paragraph!.create(null, image)];
  }
  const { run } = carried;
  const parent = doc.resolve(run.from).parent;
  const nodes = childrenOf(parent, run.first, run.last);
  if (nodes.some(staysOutOfColumns)) return null;
  // Items leaving their list make a list of their own.
  return isList(parent) ? [fittingType(parent, Fragment.fromArray(nodes)).create(parent.attrs, nodes)] : nodes;
}

/**
 * Take what is carried out of the document, with every list, container or column it leaves empty. `seam` is where
 * blocks were taken from between others, null where removing did its own joining (media-move.ts).
 */
function take(state: EditorState, transaction: Transaction, carried: Carried, ratioOf: RatioOf): { seam: number | null } | null {
  if (carried.kind !== "run") {
    const place = carried.kind === "media" ? carried.place : { pos: carried.pos, index: null };
    return removeMedia(state, transaction, place, place.pos, ratioOf) ? { seam: null } : null;
  }
  const { doc } = state;
  const { run } = carried;
  const $from = doc.resolve(run.from);
  const whole = isList($from.parent) && run.first === 0 && run.last === $from.parent.childCount - 1;
  const range = emptiedRange(doc, whole ? $from.before() : run.from, whole ? $from.after() : run.to);
  const $range = doc.resolve(range.from);
  const past = doc.resolve(range.to).index($range.depth);
  if ($range.parent.canReplace($range.index(), past, Fragment.empty)) {
    transaction.delete(range.from, range.to);
    return { seam: range.from };
  }
  // What must keep a line (an item's own, a footnote) keeps an empty one.
  transaction.replaceWith(range.from, range.to, state.schema.nodes.paragraph!.create());
  return { seam: null };
}

/** Whether `carried` comes out of the block at `pos` or is it. */
function within(carried: Carried, pos: number): boolean {
  if (carried.kind !== "run") return false;
  return pos >= carried.run.from && pos < carried.run.to;
}

/**
 * Move `carried` beside the block or column at `to.pos`; with `copy` it stays
 * and a second one lands there. Null where nothing may happen: the target is
 * what is carried, a fifth column, a fifth picture in a row of pictures only, or
 * a block that keeps its own line.
 */
export function moveBeside(state: EditorState, carried: Carried, to: Beside, ratioOf: RatioOf, copy = false): Transaction | null {
  const target = state.doc.nodeAt(to.pos);
  if (!target || within(carried, to.pos)) return null;
  const intoRow = target.type.name === COLUMN;
  if (!intoRow && (staysOutOfColumns(target) || inColumn(state.doc, to.pos))) return null;
  let moved = blocksOf(state, carried);
  if (!moved || ((readsOnPageOnly(target) || moved.some(readsOnPageOnly)) && insideContainer(state.doc, to.pos))) return null;
  if (copy) moved = moved.map(freshNode);
  // A column moved whole within its row only changes places, and keeps its width.
  const whole = !copy && carried.kind === "run" ? columnOf(state.doc, carried.run) : null;
  const transaction = state.tr;
  const taken = copy ? { seam: null } : take(state, transaction, carried, ratioOf);
  if (!taken) return null;
  const steps = transaction.steps.length;
  const at = transaction.mapping.mapResult(to.pos, 1);
  const stands = transaction.doc.nodeAt(at.pos);
  if (at.deletedAfter || !stands || stands.type !== target.type) return null;
  const { nodes } = state.schema;
  const column = nodes[COLUMN]!.create({}, moved);
  let landed: number;
  if (intoRow) {
    const $column = transaction.doc.resolve(at.pos);
    if ($column.parent.childCount >= ROW_MAX) return null;
    landed = to.side === "left" ? at.pos : at.pos + stands.nodeSize;
    transaction.insert(landed, column);
    const row = transaction.doc.resolve(landed);
    // The row's start before the column left is where it starts now: only what follows moved.
    const kept = whole && whole.row === row.before() && row.node().childCount === whole.count;
    if (kept) transaction.setNodeAttribute(landed, "width", whole.width);
    // Else the widths are laid out again (columns-tidy.ts).
    else transaction.setNodeAttribute(row.before(), "count", 0);
  } else {
    const beside = nodes[COLUMN]!.create({}, stands);
    const columns = to.side === "left" ? [column, beside] : [beside, column];
    const $at = transaction.doc.resolve(at.pos);
    if (!$at.parent.canReplaceWith($at.index(), $at.index() + 1, nodes[COLUMNS]!)) return null;
    transaction.replaceWith(at.pos, at.pos + stands.nodeSize, nodes[COLUMNS]!.create({ count: 0 }, columns));
    landed = at.pos + 1 + (to.side === "left" ? 0 : beside.nodeSize);
  }
  const $landed = transaction.doc.resolve(landed);
  if ((mediaOf(transaction.doc, $landed.parent, $landed.before())?.length ?? 0) > ROW_MAX) return null;
  // Lists of one kind that what left no longer parts read as one.
  if (taken.seam !== null) {
    const before = transaction.steps.length;
    joinListsAt(transaction, transaction.mapping.slice(steps).map(taken.seam));
    landed = transaction.mapping.slice(before).map(landed);
  }
  transaction.setSelection(NodeSelection.create(transaction.doc, landed + 1)).scrollIntoView();
  if (copy && carried.kind === "run") {
    const originals = childrenOf(state.doc.resolve(carried.run.from).parent, carried.run.first, carried.run.last);
    transaction.setMeta(BLOCK_COPY, { originals, copies: moved } satisfies Copied);
  }
  return transaction;
}

function inColumn(doc: PmNode, pos: number): boolean {
  const $at = doc.resolve(pos);
  for (let depth = $at.depth; depth > 0; depth -= 1) if ($at.node(depth).type.name === COLUMN) return true;
  return false;
}

/** The column `run` is all of: its width, and where its row starts and how many columns it has. */
function columnOf(doc: PmNode, run: Run): { width: number; row: number; count: number } | null {
  const $from = doc.resolve(run.from);
  const column = $from.parent;
  if (column.type.name !== COLUMN || run.first !== 0 || run.last !== column.childCount - 1) return null;
  const depth = $from.depth - 1;
  return { width: Number(column.attrs.width), row: $from.before(depth), count: $from.node(depth).childCount };
}

/** The pictures and pages a column is nothing but, or null. */
function mediaIn(doc: PmNode, column: PmNode, pos: number): Media[] | null {
  if (column.childCount !== 1) return null;
  const block = column.firstChild!;
  const at = pos + 1;
  const row: MediaRow | null = block.type.name === "latticeRawBlock" && block.attrs.kind === "html" ? parseRow(block.textContent) : null;
  if (row) return row.items;
  const media = mediaAt(doc, { pos: block.type.name === "paragraph" && block.childCount === 1 ? at + 1 : at, index: null });
  return media && [media];
}

/** Every picture and page of a row of columns that holds nothing else, or null. */
function mediaOf(doc: PmNode, row: PmNode, pos: number): Media[] | null {
  const items: Media[] = [];
  let offset = pos + 1;
  for (const column of row.content.content) {
    const found = mediaIn(doc, column, offset);
    if (!found) return null;
    items.push(...found);
    offset += column.nodeSize;
  }
  return items;
}

/**
 * A row of columns that a move left holding only pictures and pages is written
 * as the one line of tags such a row has always been (media-row.ts), up to the
 * four a line takes. Rows the move did not touch stay as they are.
 */
export function joinMediaColumns(state: EditorState, transaction: Transaction): void {
  const untouched = new Set<PmNode>();
  state.doc.descendants((node) => { if (node.type.name === COLUMNS) untouched.add(node); });
  const rows: { node: PmNode; pos: number }[] = [];
  transaction.doc.descendants((node, pos) => {
    if (node.type.name === COLUMNS && node.childCount > 1 && !untouched.has(node)) rows.push({ node, pos });
  });
  for (const { node, pos } of rows.reverse()) {
    const items = mediaOf(transaction.doc, node, pos);
    if (!items || items.length > ROW_MAX) continue;
    const widths = node.content.content.map((column) => Number(column.attrs.width));
    // One picture to a column keeps the widths on screen; else the row is laid out again.
    const kept = items.length === node.childCount && node.attrs.count === node.childCount;
    const source = writeRow(items, kept ? fitWidths(widths) : evenWidths(items.map(() => null)));
    const { from, to } = transaction.selection;
    const selected = from >= pos && to <= pos + node.nodeSize;
    transaction.replaceWith(pos, pos + node.nodeSize, state.schema.nodes.latticeRawBlock!.create({ kind: "html" }, state.schema.text(source)));
    // What was dropped outside the row stays selected.
    if (selected) transaction.setSelection(NodeSelection.create(transaction.doc, pos));
  }
}
