/**
 * Blocks by the keyboard, as in Notion: Escape selects the block the caret is
 * in, ↑ and ↓ select the block above or below, ⇧ with them takes in the
 * siblings, Enter goes back to the text, and ⌘D copies (block-copy.ts). The
 * blocks are the ones the controls in the margin act on
 * (chrome/block-targets.ts).
 *
 * The arrows walk blocks only while blocks are selected on purpose: arrowing
 * through text also node-selects a rule or an HTML block on the way, and the
 * next arrow must carry the caret on.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Extension, type Editor } from "@tiptap/core";
import type { Node as PmNode } from "@tiptap/pm/model";
import { NodeSelection, Plugin, PluginKey, Selection, type EditorState, type Transaction } from "@tiptap/pm/state";
import { duplicateSelected } from "./block-copy";
import { BlockSelection, blockMarqueeKey, selectBlocks, selectedBlocks } from "./block-selection";
import { COLUMNS } from "./columns-schema";
import { isContainer } from "./containers";
import { ENGINE_SHORTCUTS } from "./engine-shortcuts";
import { foldedItems, isHidden, isItem, isList } from "./list-fold-model";
import { zoomedPos } from "./list-zoom";

type Dispatch = (transaction: Transaction) => void;

/** `chosen`: the selected block was asked for as a block. `anchor`: the block a ⇧ extension grows from. */
type Mode = { chosen: boolean; anchor: number | null };
const blockKeysKey = new PluginKey<Mode>("latticeBlockKeys");

/** The transaction selects its block on purpose (a grip's click, a drop). */
export const chooseBlock = (transaction: Transaction, anchor: number | null = null): Transaction =>
  transaction.setMeta(blockKeysKey, { chosen: true, anchor } satisfies Mode);

const blockNode = (state: EditorState): boolean => state.selection instanceof NodeSelection && state.selection.node.isBlock;

/** Whether blocks are selected as blocks, so the arrows walk them. */
const blocksChosen = (state: EditorState): boolean =>
  state.selection instanceof BlockSelection || (blockNode(state) && blockKeysKey.getState(state)?.chosen === true);

function addBlock(node: PmNode, pos: number, out: number[]): void {
  if (isList(node)) {
    node.forEach((item, offset) => addItem(item, pos + 1 + offset, out));
    return;
  }
  out.push(pos);
  // A row's columns are not blocks of their own; what they hold is.
  if (node.type.name === COLUMNS) {
    node.forEach((column, offset) => column.forEach((child, inner) => addBlock(child, pos + 2 + offset + inner, out)));
    return;
  }
  if (!isContainer(node)) return;
  // A quote's or callout's first line is the container itself.
  node.forEach((child, offset, index) => {
    if (index > 0 || isList(child) || isContainer(child)) addBlock(child, pos + 1 + offset, out);
  });
}

function addItem(item: PmNode, pos: number, out: number[]): void {
  out.push(pos);
  // An item's first line is the item itself.
  item.forEach((child, offset, index) => {
    if (index > 0) addBlock(child, pos + 1 + offset, out);
  });
}

/** Where every block that can be selected starts, in the order drawn; folded and zoomed-out blocks are not. */
function blockStarts(state: EditorState): number[] {
  const all: number[] = [];
  state.doc.forEach((child, offset) => addBlock(child, offset, all));
  const folded = new Set(foldedItems(state));
  const zoomed = zoomedPos(state);
  const end = zoomed === null ? 0 : zoomed + state.doc.nodeAt(zoomed)!.nodeSize;
  return all.filter((pos) => (zoomed === null || (pos > zoomed && pos < end)) && !isHidden(state.doc, pos, folded));
}

/** The innermost block that can be selected around `position`. */
function blockAround(state: EditorState, position: number, starts: ReadonlySet<number>): number | null {
  const $at = state.doc.resolve(position);
  for (let depth = $at.depth; depth > 0; depth -= 1) if (starts.has($at.before(depth))) return $at.before(depth);
  return null;
}

function choose(state: EditorState, dispatch: Dispatch, selection: Selection, anchor: number | null = null): true {
  dispatch(chooseBlock(state.tr.setSelection(selection), anchor).scrollIntoView());
  return true;
}

/** Leave the selected block for a caret at its end (`1`) or start (`-1`); false where it holds no text. */
function leaveBlock(state: EditorState, dispatch: Dispatch, side: -1 | 1): boolean {
  if (!blockNode(state)) return false;
  const { from, to } = state.selection;
  const caret = Selection.findFrom(state.doc.resolve(side > 0 ? to - 1 : from + 1), -side, true);
  if (!caret || caret.from <= from || caret.to >= to) return false;
  dispatch(state.tr.setSelection(caret).scrollIntoView());
  return true;
}

function escape(state: EditorState, dispatch: Dispatch): boolean {
  const { selection } = state;
  if (blockNode(state)) {
    // A rule or an HTML block the arrows walked onto is selected, though not yet as a block.
    if (!blocksChosen(state)) return choose(state, dispatch, selection);
    if (leaveBlock(state, dispatch, -1)) return true;
    dispatch(state.tr.setSelection(Selection.near(state.doc.resolve(selection.from), -1)).scrollIntoView());
    return true;
  }
  const starts = new Set(blockStarts(state));
  const first = blockAround(state, selection.from, starts);
  if (first === null) return false;
  const last = blockAround(state, selection.to, starts);
  const several = last !== null && last > first ? selectBlocks(state.doc, first, last + state.doc.nodeAt(last)!.nodeSize) : null;
  return choose(state, dispatch, several ?? NodeSelection.create(state.doc, first));
}

/** Select the block above or below the selected ones. */
function step(state: EditorState, dispatch: Dispatch, direction: -1 | 1): boolean {
  if (!blocksChosen(state)) return false;
  const { from } = state.selection;
  const starts = blockStarts(state);
  const blocks = selectedBlocks(state.selection)!;
  const next = direction < 0 ? starts.filter((pos) => pos < from).pop() : starts.find((pos) => pos > blocks[blocks.length - 1]!.pos);
  return next === undefined || choose(state, dispatch, NodeSelection.create(state.doc, next));
}

/** ⇧ with an arrow: the run of siblings grows or shrinks by one, from the block it started at. */
function extend(state: EditorState, dispatch: Dispatch, direction: -1 | 1): boolean {
  if (!blocksChosen(state)) return false;
  const blocks = selectedBlocks(state.selection)!;
  const first = blocks[0]!.pos;
  const last = blocks[blocks.length - 1]!.pos;
  const kept = blockKeysKey.getState(state)?.anchor;
  const anchor = kept === first || kept === last ? kept : direction > 0 ? first : last;
  const $head = state.doc.resolve(anchor === first ? last : first);
  const { parent } = $head;
  const index = $head.index() + direction;
  // An item's first block is its own line, which is the item's to select.
  if (index < (isItem(parent) ? 1 : 0) || index >= parent.childCount) return true;
  const head = direction > 0 ? $head.pos + parent.child($head.index()).nodeSize : $head.pos - parent.child(index).nodeSize;
  const from = Math.min(anchor, head);
  const end = Math.max(anchor, head);
  const selection = selectBlocks(state.doc, from, end + state.doc.nodeAt(end)!.nodeSize);
  return !selection || choose(state, dispatch, selection, anchor);
}

const run = (command: (state: EditorState, dispatch: Dispatch) => boolean) => ({ editor }: { editor: Editor }) =>
  editor.isEditable && !editor.view.composing && command(editor.state, editor.view.dispatch);

/** The keys that act on selected blocks, ahead of the text's own. */
export const BlockKeys = Extension.create({
  name: "latticeBlockKeys",
  priority: 1000,
  addKeyboardShortcuts: () => ({
    [ENGINE_SHORTCUTS.duplicate.keys[0]]: ({ editor }) => duplicateSelected(editor),
    [ENGINE_SHORTCUTS.stepBlock.keys[0]]: run((state, dispatch) => step(state, dispatch, -1)),
    [ENGINE_SHORTCUTS.stepBlock.keys[1]]: run((state, dispatch) => step(state, dispatch, 1)),
    [ENGINE_SHORTCUTS.extendBlocks.keys[0]]: run((state, dispatch) => extend(state, dispatch, -1)),
    [ENGINE_SHORTCUTS.extendBlocks.keys[1]]: run((state, dispatch) => extend(state, dispatch, 1)),
    Enter: run((state, dispatch) => blocksChosen(state) && leaveBlock(state, dispatch, 1)),
  }),
  addProseMirrorPlugins: () => [new Plugin<Mode>({
    key: blockKeysKey,
    state: {
      init: () => ({ chosen: false, anchor: null }),
      apply(transaction, mode, _old, state) {
        const meta = transaction.getMeta(blockKeysKey) as Mode | undefined;
        if (meta) return meta;
        // A box let go selects its blocks on purpose.
        if (transaction.getMeta(blockMarqueeKey) && transaction.selectionSet) return { chosen: true, anchor: null };
        // A move sets the selection again along with the document; a selection set alone is another choice.
        if (transaction.selectionSet && !transaction.docChanged) return { chosen: false, anchor: null };
        const anchor = mode.anchor === null ? null : transaction.mapping.map(mode.anchor);
        return { chosen: mode.chosen && (state.selection instanceof NodeSelection || state.selection instanceof BlockSelection), anchor };
      },
    },
  })],
});

/**
 * Escape from the text to its block. Last of all keymaps, so a menu or popup
 * that closes on Escape has the key first.
 */
export const BlockEscapeKey = Extension.create({
  name: "latticeBlockEscape",
  priority: 50,
  addKeyboardShortcuts: () => ({ [ENGINE_SHORTCUTS.selectBlock.keys[0]]: run(escape) }),
});
