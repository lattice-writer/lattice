/**
 * Writing `==highlight==` so it reads back as one (inline-syntax.ts): neither
 * delimiter may touch a space, or another `=` that would lengthen its run.
 */
import { reference, referenceLast } from "./attention-syntax";

/** A space or tab. A line break is left as it is: a reference to one is not a break. */
const BLANK = /^[^\S\r\n]$/u;

/** `inside`, the written content of a highlight, ready to stand between its delimiters. */
export function highlighted(inside: string): string {
  let written = inside;
  const head = written.charAt(0);
  if (BLANK.test(head)) written = reference(head) + written.slice(1);
  else if (head === "=") written = `\\${written}`;
  const tail = written.slice(-1);
  if (BLANK.test(tail)) written = referenceLast(written);
  else written = escapedLast(written);
  return `==${written}==`;
}

/** `written` with a bare `=` at its end escaped: one already is after an odd number of backslashes. */
function escapedLast(written: string): string {
  return written.endsWith("=") && /\\*(?==$)/.exec(written)![0].length % 2 === 0 ? `${written.slice(0, -1)}\\=` : written;
}

/** Text as written, parted from a highlight beside it: a `=` against one would lengthen its `==`. */
export function besideHighlight(written: string, previous: string | undefined, next: string | undefined): string {
  const headed = previous === "latticeHighlight" && written.startsWith("=") ? `\\${written}` : written;
  return next === "latticeHighlight" ? escapedLast(headed) : headed;
}
