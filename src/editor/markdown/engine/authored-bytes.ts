/**
 * An edit to a block that has to be written again, made in the bytes the file
 * holds. The serializer spells a list as a whole, so one typed letter would
 * otherwise pad its tables, markers, fences and blank lines its own way. What
 * differs between its spelling of the block as opened and as edited is the
 * edit; only that goes into the file's bytes. The caller reads the result back:
 * where the two spellings part from the file, the edit may not fit.
 */
import { changedRuns, splitLines } from "../../../overleaf/changed-runs";
import { preciseOps } from "../../../overleaf/ot";

/** `[from, to)` of one text replaced by `insert`. */
export type Change = { from: number; to: number; insert: string };

export function changes(before: string, after: string): Change[] {
  const result: Change[] = [];
  // Each op is placed in the text the ops before it left.
  let shift = 0;
  for (const { p, d, i = "" } of preciseOps(before, after)) {
    const from = p - shift;
    const last = result.at(-1);
    // A replacement arrives as a deletion, then an insertion where it ended.
    if (last?.to === from) {
      last.insert += i;
      last.to += d?.length ?? 0;
    } else {
      result.push({ from, to: from + (d?.length ?? 0), insert: i });
    }
    shift += i.length - (d?.length ?? 0);
  }
  return result;
}

/** At most this many lines that differ in more than white space are aligned one by one. */
const MAX_UNMATCHED_LINES = 400;

const QUOTE_MARKERS = /^(?:[ \t]*> ?)*/;
/** White space, and the markers a line of a quote opens with. */
const BLANK = /^[\s>]*$/;

/**
 * What turns the serializer's spelling into the file's, line against line:
 * lines that differ only in white space or list marker are the same line, and
 * only lines with text pair up, so the blank lines and indents between them
 * never pull a line away from its own.
 */
function formatting(spelled: string, source: string): Change[] {
  const a = splitLines(spelled);
  const b = splitLines(source);
  // Nor does a list marker: a file may part two lists the other way round.
  const key = (line: string) => line.replace(/^([ \t>]*)(?:[*+]|(\d+)\))(?=\s)/, (_, lead: string, number?: string) => (number ? `${lead}${number}.` : `${lead}-`)).replace(/\s+/g, "");
  // A blank line is like every other: paired by itself, it would outweigh a line of text a loose list parts from its twin.
  const written = (lines: readonly string[]) => lines.flatMap((line, index) => (BLANK.test(line) ? [] : [index]));
  const [ofA, ofB] = [written(a), written(b)];
  const runs = changedRuns(ofA.map((index) => key(a[index]!)), ofB.map((index) => key(b[index]!)), MAX_UNMATCHED_LINES);
  if (!runs) return changes(spelled, source);
  const result: Change[] = [];
  let at = 0;
  let x = 0;
  let y = 0;
  const take = (aTo: number, bTo: number) => {
    const chunk = a.slice(x, aTo).join("");
    for (const { from, to, insert } of changes(chunk, b.slice(y, bTo).join(""))) result.push({ from: at + from, to: at + to, insert });
    at += chunk.length;
    x = aTo;
    y = bTo;
  };
  let m = 0;
  let n = 0;
  for (const run of [...runs, { aFrom: ofA.length, aTo: ofA.length, bFrom: ofB.length, bTo: ofB.length }]) {
    for (; m < run.aFrom; m += 1, n += 1) {
      // What stands between two paired lines, then the pair.
      take(ofA[m]!, ofB[n]!);
      take(ofA[m]! + 1, ofB[n]! + 1);
    }
    [m, n] = [run.aTo, run.bTo];
  }
  take(a.length, b.length);
  return result;
}

/**
 * Extra indent told as standing before the indent the serializer wrote, so
 * what is typed anywhere after that indent lands after the file's.
 */
function atLineStart(change: Change, text: string): Change {
  if (change.to !== change.from || !/^[ \t]+$/.test(change.insert)) return change;
  const { start } = lineAt(text, change.from);
  // Inside a quote the line starts after its markers.
  const inner = start + QUOTE_MARKERS.exec(text.slice(start))![0].length;
  const indent = change.from >= inner && /^[ \t]*$/.test(text.slice(inner, change.from));
  return indent ? { from: inner, to: inner, insert: change.insert } : change;
}

/** An insertion told at an earlier offset that gives the same text, as far back as `stop` allows. */
function slidBack(change: Change, text: string, stop: (from: number) => boolean = () => false): Change {
  let { from, insert } = change;
  if (change.to !== from) return change;
  while (from && !stop(from) && text[from - 1] === insert.at(-1)) {
    insert = insert.at(-1)! + insert.slice(0, -1);
    from -= 1;
  }
  return { from, to: from, insert };
}

/**
 * The same insertion told as whole lines, where it can be: a diff may place a
 * new line after the indent of the next one, and would then move that indent.
 */
const fromLineStart = (change: Change, text: string) => (
  change.insert.includes("\n") ? slidBack(change, text, (from) => text[from - 1] === "\n") : change
);

/** The spaces and tabs that open the line holding `offset`, and where that line starts. */
function lineAt(text: string, offset: number) {
  const start = offset ? text.lastIndexOf("\n", offset - 1) + 1 : 0;
  return { start, indent: /^[ \t]*/.exec(text.slice(start))![0].length };
}

/** How far the line holding `offset` is indented, inside its quotes where `quoted`. */
function indentAt(text: string, offset: number, quoted: boolean): number {
  const line = text.slice(lineAt(text, offset).start);
  return lineAt(quoted ? line.slice(QUOTE_MARKERS.exec(line)![0].length) : line, 0).indent;
}

/** `text` with `extra` before what each of its lines holds, inside its quotes. The first line of `text` is one only where `wholeLines`. */
const indentedInQuotes = (text: string, extra: string, wholeLines: boolean) => (
  text.replace(/^((?:[ \t]*> ?)*)(.?)/gm, (line, markers: string, first: string, at: number) => (
    first && (wholeLines || at) ? markers + extra + first : line
  ))
);

/** How far the last line before `offset` that holds text is indented, inside its quotes. */
function indentAbove(text: string, offset: number): number {
  for (const line of text.slice(0, lineAt(text, offset).start).split("\n").reverse()) {
    const inner = line.slice(QUOTE_MARKERS.exec(line)![0].length);
    if (inner.trim()) return inner.length - inner.trimStart().length;
  }
  return 0;
}

/** Whether nothing but quote markers is on the line up to and after `offset`, as on a blank line of a code block. */
function onEmptyLine(text: string, offset: number): boolean {
  const before = text.slice(lineAt(text, offset).start, offset);
  return (text[offset] ?? "\n") === "\n" && QUOTE_MARKERS.exec(before)![0] === before;
}

/**
 * `source` with what turned `before` into `after`. Where the file has white
 * space the serializer would not write and the edit lands beside it, the edit
 * goes after it; `overPadding` puts the edit in its place, as typing into a
 * fence that holds one blank line needs. `early` puts an insertion at the first
 * offset that gives the same spelling rather than the last: among characters
 * alike, the file may read it only there (`\\$a` typed into `$a`). `quoted`
 * indents new lines inside their quote markers; a `>` that is code looks the
 * same, so the caller tries both.
 */
export function carryEdit(source: string, before: string, after: string, overPadding: boolean, early: boolean, quoted: boolean): string {
  const authored = formatting(before, source).map((change) => atLineStart(change, before));
  /** Where an offset of `before` stands in `source`; `end` closes a replaced range, so it takes no bytes added there. */
  const place = (offset: number, end: boolean) => {
    let shift = 0;
    for (const { from, to, insert } of authored) {
      if (from > offset || (end && from === offset)) break;
      if (to > offset) return from + shift + (end ? insert.length : 0);
      shift += insert.length - (to - from);
    }
    return offset + shift;
  };
  const splices: Change[] = [];
  for (const change of changes(before, after)) {
    const { from, to, insert } = early ? slidBack(change, before) : fromLineStart(change, before);
    let start = place(from, false);
    const end = to === from ? start : Math.max(start, place(to, true));
    // New lines take the indent the file gives the line they are written at.
    const line = lineAt(source, start);
    const wholeLines = to === from && insert.endsWith("\n") && (!from || before[from - 1] === "\n");
    // An empty line has no indent to go by, so the line above it tells the file's.
    const empty = to === from && !wholeLines && onEmptyLine(before, from) && onEmptyLine(source, start);
    const extra = " ".repeat(Math.max(0, empty
      ? indentAbove(source, start) - indentAbove(before, from)
      : indentAt(source, start, quoted) - indentAt(before, from, quoted)));
    let text = quoted ? indentedInQuotes(insert, extra, wholeLines) : insert.replace(/\n(?=[^\n])/g, `\n${extra}`);
    if (wholeLines) [start, text] = [line.start, quoted ? text : extra + text];
    else if (empty && !insert.startsWith("\n")) text = extra + text;
    // Typed between a backslash the file does not have and what it escaped, the text takes
    // that escape; one it ends with was for what followed, which the file has bare.
    if (to === from && before[from - 1] === "\\" && place(from - 1, false) === start) text = `\\${text.replace(/\\$/, "")}`;
    const splice = { from: start, to: wholeLines ? start : end, insert: text };
    splices.push(splice);
    if (to !== from) continue;
    for (const padding of authored) {
      // A quote's blank line holds its markers too.
      if (padding.from !== padding.to || !BLANK.test(padding.insert)) continue;
      if (!BLANK.test(before.slice(Math.min(from, padding.from), Math.max(from, padding.from)))) continue;
      // The space written before text where the file already ends its line with some, as after an empty item's marker, is there.
      const typedSpace = padding.from === from && /^[ \t]/.test(insert) && /^[ \t]+$/.test(padding.insert)
        && (before[from] ?? "\n") === "\n";
      if (typedSpace) splice.insert = splice.insert.slice(1);
      if (typedSpace || !(overPadding && padding.insert.includes("\n"))) continue;
      const at = place(padding.from, true);
      splices.push({ from: at, to: at + padding.insert.length, insert: "" });
    }
  }
  // From the end, so the offsets before stay; of two at one offset, the removal goes first.
  return splices.sort((a, b) => b.from - a.from || b.to - a.to)
    .reduce((result, { from, to, insert }) => result.slice(0, from) + insert + result.slice(to), source);
}
