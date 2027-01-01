/** Reading a task item that holds a box and nothing else. */
import type { ListItem } from "mdast";
import { sliceOf } from "./source-slices";

/**
 * The box of a task item with no text: `" "`, `"x"` or `"X"`, or null. GFM has no
 * spelling for one, since micromark reads a box with nothing after it, `- [ ]`,
 * as the text `[ ]`. The editor writes an emptied task item that way, and
 * GitHub reads `- [ ] ` as an empty box, so a box alone on the item's first
 * line, typed rather than escaped, is a task item with no text.
 */
export function loneBox(item: ListItem, context: { source: string }): string | null {
  const head = item.children[0];
  if (item.checked != null || head?.type !== "paragraph") return null;
  return /^\[([ \txX])\][ \t]*$/.exec(sliceOf(head, context))?.[1] ?? null;
}
