/**
 * The blank lines an authored list was written with: where CommonMark reads it loose, and what stood before each part.
 */
import type { JSONContent } from "@tiptap/core";
import type { List, ListItem, RootContent } from "mdast";
import { sliceOf, start, type Positioned } from "./source-slices";

/**
 * Whether an item is loose: a blank line between two of its blocks. The one
 * between its text and a nested list that CommonMark would read as more of that
 * text when tight (an empty first item, or a numbered list that starts past 1)
 * is how such a list has to be written (markdown-syntax.ts), so it does not count.
 */
export function looseItem(item: ListItem, context: { source: string }): boolean {
  if (!item.spread) return false;
  const [head, next] = item.children;
  if (head?.type !== "paragraph" || next?.type !== "list" || !standsBelowText(next, context)) return true;
  return item.children.slice(2).some((child, index) => blankBetween(item.children[index + 1]!, child, context));
}

/** `json` recording whether a blank line stood before it, or null where the source does not say (engine-schema.ts). */
export const spaced = (json: JSONContent, blankBefore: boolean | null): JSONContent => ({ ...json, attrs: { ...json.attrs, blankBefore } });

/**
 * The blank line to record before a block in a list item. None for one above a list that could not follow text tight:
 * the file needs it only while the list is that shape, so it must go once the list can sit tight again.
 */
export function authoredBlank(before: RootContent, after: RootContent, context: { source: string }): boolean | null {
  if (before.type === "paragraph" && after.type === "list" && standsBelowText(after, context)) return null;
  return blankBetween(before, after, context);
}

/** Whether a line holding nothing but container prefixes (spaces, `>`) stands between two blocks. */
export function blankBetween(before: Positioned, after: Positioned, context: { source: string }): boolean {
  // A block's position can take in the prefix of a blank line after it: a list in a quote ends on that line's `>`.
  const content = sliceOf(before, context).replace(/(?:\n[ \t>]*)+$/, "");
  return /\n[ \t>]*\n/.test(context.source.slice(start(before)! + content.length, start(after)));
}

/** A list that cannot interrupt a paragraph: its first item's marker line is blank, or it is numbered from other than 1. */
function standsBelowText(list: List, context: { source: string }): boolean {
  if (list.ordered && (list.start ?? 1) !== 1) return true;
  const first = list.children[0];
  return first != null && /^(?:\d{1,9}[.)]|[-+*])[ \t]*(?:\n|$)/.test(sliceOf(first, context));
}
