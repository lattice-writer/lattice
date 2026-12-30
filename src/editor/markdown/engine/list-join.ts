/**
 * A list just made from plain paragraphs becomes one with the list it lands against. Left as two, they are drawn a
 * whole block apart, and Markdown can only keep them two by giving the second another bullet or delimiter, so saving
 * would rewrite lines the person never touched.
 */
import { InputRule, type CommandProps } from "@tiptap/core";
import type { Node as PmNode, NodeType } from "@tiptap/pm/model";
import type { Selection, Transaction } from "@tiptap/pm/state";
import { findWrapping } from "@tiptap/pm/transform";
import { joinListsAt } from "./block-move";

const LISTS = new Set(["bulletList", "orderedList", "taskList"]);

const ordered = (node: PmNode) => node.type.name === "orderedList";

/** The new list has no authored marker or spacing of its own, so it takes its neighbour's. */
function takeStyle(transaction: Transaction, pos: number, from: PmNode): void {
  const list = transaction.doc.nodeAt(pos)!;
  const keys = ordered(list) ? ["spread", "blankBefore", "delimiter", "incrementListMarker"] : ["spread", "blankBefore", "bullet"];
  transaction.setNodeMarkup(pos, undefined, { ...list.attrs, ...Object.fromEntries(keys.map((key) => [key, from.attrs[key]])) });
}

/**
 * Join the new list at `pos` with the list before it and the list after it. A bulleted list and a numbered one stay
 * apart, and so do two neighbours the author marked differently: the new list takes the earlier one's side.
 *
 * `typed` is the number the person typed to make a numbered list, or null for a command, which names none. A typed
 * number joins only a list it continues.
 */
export function joinNewList(transaction: Transaction, pos: number, typed: number | null): void {
  const list = transaction.doc.nodeAt(pos)!;
  const family = (other: PmNode | null): other is PmNode => !!other && LISTS.has(other.type.name) && ordered(other) === ordered(list);
  const before = transaction.doc.resolve(pos).nodeBefore;
  let at = pos;
  if (family(before) && (!ordered(list) || typed === null
    // A list numbered all with one number (`1. 1.`) is continued by that number.
    || typed === before.attrs.start + (before.attrs.incrementListMarker ? before.childCount : 0))) {
    takeStyle(transaction, pos, before);
    joinListsAt(transaction, pos);
    at = pos - before.nodeSize;
  }
  const joined = transaction.doc.nodeAt(at)!;
  const end = at + joined.nodeSize;
  const after = transaction.doc.resolve(end).nodeAfter;
  if (!family(after)) return;
  // What taking an item out of a numbered list leaves below it keeps that list's start.
  if (ordered(joined) && typed !== null && after.attrs.start !== joined.attrs.start && after.attrs.start !== joined.attrs.start + joined.childCount) return;
  if (at === pos) {
    takeStyle(transaction, pos, after);
    if (ordered(joined) && typed === null) transaction.setNodeMarkup(pos, undefined, { ...transaction.doc.nodeAt(pos)!.attrs, start: after.attrs.start });
  }
  joinListsAt(transaction, at + transaction.doc.nodeAt(at)!.nodeSize);
}

/** Typing a list marker (`find`) at the start of a paragraph: it becomes a list of `type`, one with its neighbours. */
export function listInputRule(find: RegExp, type: NodeType): InputRule {
  return new InputRule({
    find,
    handler: ({ state, range, match }) => {
      const number = type.name === "orderedList" ? Number(match[1]) : null;
      const transaction = state.tr.delete(range.from, range.to);
      const block = transaction.doc.resolve(range.from).blockRange();
      const wrapping = block && findWrapping(block, type, number === null ? null : { start: number });
      if (!block || !wrapping) return null;
      transaction.wrap(block, wrapping);
      joinNewList(transaction, block.start, number);
      return undefined;
    },
  });
}

/** Where the list around the selection starts, or null outside any list. */
function listAround(selection: Selection): number | null {
  const { $from } = selection;
  for (let depth = $from.depth; depth > 0; depth -= 1) {
    if (LISTS.has($from.node(depth).type.name)) return $from.before(depth);
  }
  return null;
}

/**
 * A list command on plain paragraphs, in place of TipTap's, which joins any neighbour of the same node type whatever
 * its bullet (rewriting it) and never a checklist with a bulleted list. Inside a list it returns null and TipTap's
 * own command stands: it lifts or retypes that list.
 */
export function wrapInNewList(type: NodeType) {
  return ({ state, tr, chain }: CommandProps): boolean | null => {
    if (!state.selection.$from.parent.isTextblock || listAround(state.selection) !== null) return null;
    return chain()
      // A heading, code block or anything a list item cannot open with becomes plain text first.
      .command(({ can, commands }) => can().wrapInList(type) || commands.clearNodes())
      .wrapInList(type)
      .command(() => {
        const pos = listAround(tr.selection);
        if (pos !== null) joinNewList(tr, pos, null);
        return true;
      })
      .run();
  };
}
