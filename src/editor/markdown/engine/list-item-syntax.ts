/**
 * How one list item is written: what the stock writer's text for it still needs.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { ListItem } from "mdast";

/** The uppercase task box, `[X]`, recorded so an item is written back as typed (R-FMT-14). */
// eslint-disable-next-line lingui/no-unlocalized-strings -- Markdown syntax, not interface copy
export const UPPERCASE_CHECK = "X";

type ItemStyle = {
  /** How the task box was authored. */
  marker?: string;
  /** Where the item's later lines must start at least, in columns from its marker. */
  contentColumn?: number;
};

/** `written` is the stock writer's text for `item`. */
export function writeListItem(written: string, item: ListItem, style: ItemStyle | undefined): string {
  // GFM's handler counts a task box's width after any marker but writes the
  // box only after `-`, `*`, `+` or `1.`, so an item of a `1)` list lost it.
  if (typeof item.checked === "boolean" && item.children[0]?.type === "paragraph") {
    written = written.replace(/^\d+\) {1,3}/, (head) => `${head}[${item.checked ? "x" : " "}] `);
  }
  // An authored uppercase task marker stays uppercase (R-FMT-14).
  if (style?.marker === UPPERCASE_CHECK) written = written.replace(/^(\s*(?:\d{1,9}[.)]|[-+*])\s+)\[x\]/, `$1[${UPPERCASE_CHECK}]`);
  // More spaces after the marker move the item's content column and every line under it alike.
  const head = /^(\d{1,9}[.)]|[-+*]) +/.exec(written);
  const pad = " ".repeat(Math.max(0, (style?.contentColumn ?? 0) - (head?.[0].length ?? 0)));
  return head && pad ? written.replace(head[1]!, `${head[1]!}${pad}`).replace(/\n(?=.)/g, `\n${pad}`) : written;
}
