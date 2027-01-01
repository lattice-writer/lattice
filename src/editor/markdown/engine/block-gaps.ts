/** The bytes between two blocks: which of the file's a rewritten or moved block takes. */
export const BLANK_LINE = /\n[ \t]*\n/;

/** The gap beside a rewritten block is the file's, down to a single line break; `serializeBlocks`
 * widens one the two blocks would not read apart across. */
export const separatorNear = (authored: string | undefined, tight: boolean) =>
  authored && (tight ? authored.includes("\n") : BLANK_LINE.test(authored)) ? authored : "\n\n";

// A moved block takes the blank lines of its destination, but its own
// first-line indentation: changing just the first marker can nest a list.
export const blankLines = (gap: string) => gap.slice(0, gap.lastIndexOf("\n") + 1);
export const firstIndent = (gap: string) => gap.slice(gap.lastIndexOf("\n") + 1);

export function withGap<Entry extends { gapBefore: string }>(entry: Entry, gapBefore: string): Entry {
  if (entry.gapBefore === gapBefore) return entry;
  return { ...entry, gapBefore: blankLines(gapBefore) + firstIndent(entry.gapBefore) };
}
