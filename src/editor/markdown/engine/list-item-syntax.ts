/**
 * How one list item is written: what the stock writer's text for it still needs.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { ListItem } from "mdast";

/** The uppercase task box, `[X]`, recorded so an item is written back as typed (R-FMT-14). */
// eslint-disable-next-line lingui/no-unlocalized-strings -- Markdown syntax, not interface copy
export const UPPERCASE_CHECK = "X";

/** `written` is the stock writer's text for `item`; `marker` is how its task box was authored. */
export function writeListItem(written: string, item: ListItem, marker: string | undefined): string {
  // GFM's handler counts a task box's width after any marker but writes the
  // box only after `-`, `*`, `+` or `1.`, so an item of a `1)` list lost it.
  if (typeof item.checked === "boolean" && item.children[0]?.type === "paragraph") {
    written = written.replace(/^\d+\) {1,3}/, (head) => `${head}[${item.checked ? "x" : " "}] `);
  }
  // An authored uppercase task marker stays uppercase (R-FMT-14).
  return marker === UPPERCASE_CHECK ? written.replace(/^(\s*(?:\d{1,9}[.)]|[-+*])\s+)\[x\]/, `$1[${UPPERCASE_CHECK}]`) : written;
}
