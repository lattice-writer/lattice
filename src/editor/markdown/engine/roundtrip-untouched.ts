/**
 * What the round-trip property test holds a save to: the blocks an edit did not
 * touch keep their bytes (spec R-RT-2).
 */
/* eslint-disable lingui/no-unlocalized-strings -- the Markdown of test documents, never interface text */
import type { Node as PmNode } from "@tiptap/pm/model";
import { expect } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, semanticKey, type OpenedMarkdown } from "./markdown-document";
import { TYPED, type Edit } from "./roundtrip-random-cases";

const schema = engineSchema();

export function open(text: string): OpenedMarkdown {
  const opened = openMarkdown(text, schema);
  if ("unavailable" in opened) throw new Error(`unavailable (${opened.unavailable}): ${JSON.stringify(text)}`);
  return opened;
}

/** The containers a generated file holds blocks in: the opening tag, the body, the closing tag. */
const CONTAINER = /^(<details>\n<summary>More<\/summary>|<Callout type="note">)\n\n([\s\S]*)\n\n(<\/details>|<\/Callout>)$/;

/** The text of a block apart from its tables, at the odd places. */
const tables = (text: string) => text.split(/((?:^[ \t>]*\|.*(?:\n|$))+)/m);

/**
 * Every block the edit left alone has its own bytes at its own place in the
 * saved file, inside a container too.
 */
export function untouched(file: string, saved: string, top: number, path: readonly number[], change: Edit, edited: PmNode, context: string) {
  const before = open(file).baseline.entries;
  const after = open(saved).baseline.entries;
  const shift = change.kind === "drop" ? -1 : 0;
  expect(after.length, context).toBe(before.length + shift);
  const isList = (index: number) => {
    const block = edited.maybeChild(index);
    return Boolean(block && (block.type.name.endsWith("List") || (block.type.name === "latticeRawBlock" && /^ *([-*+]|\d+[.)]) /.test(block.textContent))));
  };
  // Deleting what stood between a list and another, or a block indented as if to
  // continue it, makes them neighbours: the two are written again, with another
  // marker or indent, so they still read apart.
  const joined = change.kind === "drop" && isList(top - 1) && (isList(top) || before[top + 1]?.source.startsWith(" "));
  /** The spaces a block is indented by as a whole. */
  const indentOf = (entry: (typeof before)[number]) => /[^\n]*$/.exec(entry.gapBefore)![0].length + /^ */.exec(entry.source)![0].length;
  const dedent = (text: string, by: number) => text.replace(new RegExp(`^ {0,${by}}`, "gm"), "");
  // A list indented as a whole may be written flush when typed in, and a fence
  // indented under it then has to follow, or it would move into the last item.
  const flushed = change.kind !== "drop" && isList(top) && indentOf(after[top]!) < indentOf(before[top]!);

  /**
   * The block's gap in the saved file, or the gap it had where that one reads as
   * something else: Markdown needs the blank line, as above an HTML image line
   * under a table once text is typed in front of it.
   */
  const gapAt = (index: number, had: string) => {
    const now = after[index]!.gapBefore;
    const lines = (gap: string) => gap.split("\n").length;
    if (lines(now) <= lines(had)) return now;
    const tight = after.map((entry, at) => (at === index ? had : entry.gapBefore) + entry.source).join("");
    return semanticKey(open(`${tight}\n`).doc.children) === semanticKey(open(saved).doc.children) ? now : had;
  };
  before.forEach((entry, index) => {
    if (index === top) return;
    const now = after[index < top ? index : index + shift]!;
    const seam = joined && Math.abs(index - top) === 1;
    const follows = index === top + 1;
    const by = seam || (flushed && follows && /^ *(```|~~~)/.test(entry.source)) ? indentOf(entry) : 0;
    // A rewritten list takes another marker, and blank lines around it.
    const compared = (text: string) => (
      seam ? text.replace(/\n+/g, "\n").replace(/^([ \t>]*)(?:[-*+]|\d+[.)]) /gm, "$1• ") : text
    );
    // As the file had it, or flush where the indent may go.
    expect([compared(entry.source), compared(dedent(entry.source, by))], context).toContain(compared(now.source));
    // Only the number of blank lines may change, and only where a block was deleted, or under an image
    // now written as `<img>`, which would take the next line in.
    const spaced = follows && (change.kind === "drop" || (change.kind === "width" && after[top]!.source.startsWith("<img")));
    const gap = (text: string) => (spaced ? text.replace(/\n/g, "") : text);
    expect([gap(entry.gapBefore), gap(dedent(entry.gapBefore, by))], context).toContain(gap(gapAt(index < top ? index : index + shift, entry.gapBefore)));
  });
  if (change.kind === "drop") return;

  const was = before[top]!.source;
  const is = after[top]!.source;
  const container = CONTAINER.exec(was);
  if (container && path.length) {
    const now = CONTAINER.exec(is);
    expect(now && [now[1], now[3]], context).toEqual([container[1], container[3]]);
    // The inner document's edit is the rest of the path.
    const inner = open(`${now![2]!}\n`).doc;
    untouched(`${container[2]!}\n`, `${now![2]!}\n`, path[0]!, path.slice(1), change, inner, context);
    return;
  }
  // Typing a word changes nothing else, inside its own block too. A table that
  // is typed in takes Lattice's own spacing (spec §11.14).
  if (change.kind !== "word") return;
  const parts = tables(is);
  const typed = parts.findIndex((part, index) => index % 2 === 1 && part.includes(TYPED));
  // `_` against the typed letters is no delimiter, so that run is written with `*`.
  const underscored = was.includes("_")
    ? is.replace(new RegExp(`(?<=${TYPED})\\*([^*\n]+)\\*|\\*([^*\n]+)\\*(?=${TYPED})`), "_$1$2_")
    : is;
  // A space left on a blank code line is not a change.
  const apart = (text: string) => tables(text).filter((_, index) => index !== typed).join("");
  const trimmed = (text: string) => text.replace(/ +$/gm, "");
  const compared = (text: string) => trimmed(apart(text).replace(TYPED, ""));
  // A run of its kind touching the one now written with `*` joins it.
  const pairs = /_([^_*\n]+)_\*([^*\n]+)\*|\*([^*\n]+)\*_([^_*\n]+)_/g;
  // Only the pair the typed letters stand against, there and not another spelled alike.
  const together = [...was.matchAll(pairs)].flatMap((match) => {
    const joined = `*${match.slice(1).join("")}*`;
    return [TYPED + joined, joined + TYPED].map((beside) => was.slice(0, match.index) + beside + was.slice(match.index + match[0].length));
  }).find((candidate) => trimmed(apart(candidate)) === trimmed(apart(is))) ?? was;
  // The run kept its marker, only the one beside the typed letters changed, or it joined its neighbour.
  const either = [compared(is), compared(underscored)];
  expect(either, context).toContain(compared(together));
  expect(gapAt(top, before[top]!.gapBefore), context).toBe(before[top]!.gapBefore);
}
