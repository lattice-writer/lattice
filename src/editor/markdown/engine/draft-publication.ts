/**
 * Writing a drafted edit back: the characters typed are added to the Markdown
 * at the writing point's offset, so nothing around it can be reflowed or
 * re-escaped, and what is typed reads as it would in the source editor.
 * Where the page made structure (a new block, a table cell, code), the
 * serializer's text is used instead, but only if it too is a pure addition at
 * that offset.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import { Selection } from "@tiptap/pm/state";
import { Transform } from "@tiptap/pm/transform";
import { afterChild, blockAbove } from "./draft-caret";
import { BREAK, insertionAt, type Insertion } from "./draft-lock";
import { serializeMarkdown, type MarkdownBaseline } from "./markdown-document";
import type { SourceMap } from "./source-map";

/** The writing point as last published: in the Markdown, and in the document shown then. */
/** `lead` is what the line at the point still lacks before its first words. */
export type DraftPoint = { at: number; doc: PmNode; pos: number; lead?: string; guard?: boolean };

/** What was typed since `point`, or null for nothing. A long press also takes back one letter. */
export function draftChange(point: DraftPoint, doc: PmNode): Insertion | null {
  const change = insertionAt(point.doc, doc, point.pos, point.pos) ?? insertionAt(point.doc, doc, point.pos - 1, point.pos);
  return change && (change.text || change.removed) ? change : null;
}

const isPureInsertion = (before: string, after: string, at: number) =>
  after.length >= before.length && after.startsWith(before.slice(0, at)) && after.endsWith(before.slice(at));

/** A drafted write: the new Markdown, the point after it, and the letter a long press took back. */
export type DraftWrite = { next: string; at: number; replaced: string };

/** `accepted` with `text` added at `at`, in the file's line endings. */
export function addAt(accepted: string, at: number, text: string, removed = ""): DraftWrite | null {
  const from = at - removed.length;
  if (accepted.slice(from, at) !== removed) return null;
  const added = accepted.includes("\r\n") ? text.replace(/\n/g, "\r\n") : text;
  return { next: accepted.slice(0, from) + added + accepted.slice(at), at: from + added.length, replaced: removed };
}

/** A change's text as Markdown: outside code, a new textblock is a new paragraph. */
export const asMarkdown = (text: string, code = false) =>
  // A line break that ends its paragraph would read back as a stray backslash.
  text.replace(new RegExp(`(\\\\\n[ \t]*)+(?=${BREAK})`, "g"), "").replaceAll(BREAK, code ? "\n" : "\n\n");

/**
 * The page with each run of text typed between `from` and `to` stood in for, so
 * the serializer supplies the structure around it (blank lines, list and quote
 * prefixes) and none of its escapes: what is typed is Markdown source.
 */
function standIn(doc: PmNode, from: number, to: number) {
  const spans: { from: number; to: number; text: string }[] = [];
  doc.nodesBetween(from, to, (node, pos, parent) => {
    if (!node.isText || parent?.type.spec.code) return;
    const span = { from: Math.max(from, pos), to: Math.min(to, pos + node.nodeSize), text: "" };
    if (span.from >= span.to) return;
    span.text = node.text!.slice(span.from - pos, span.to - pos);
    const last = spans.at(-1);
    if (last?.to !== span.from) spans.push(span);
    else Object.assign(last, { to: span.to, text: last.text + span.text });
  });
  const transform = new Transform(doc);
  for (let index = spans.length - 1; index >= 0; index -= 1) {
    transform.replaceWith(spans[index]!.from, spans[index]!.to, doc.type.schema.text(`\uE000${index}\uE001`));
  }
  return { doc: transform.doc, texts: spans.map((span) => span.text) };
}

/** A pipe ends a table cell unless it is already escaped, by a backslash typed now or `before`. */
function inCell(text: string, before = "") {
  const slashed = /\\*$/.exec(before)![0];
  return (slashed + text).replace(/(\\*)\|/g, (pipe, slashes: string) => (slashes.length % 2 ? pipe : `${slashes}\\|`)).slice(slashed.length);
}

/** `text` as it goes into the Markdown at `point`: after what its line lacks, and within its cell. */
export function atPoint(accepted: string, point: DraftPoint, text: string, cell: boolean): string {
  // Punctuation other than emphasis markers leaves the formatting before the point as it is.
  const needless = /^\s/.test(text) || (point.guard && /^(?![*_])[\p{P}\p{S}]/u.test(text));
  const lead = point.lead && !(point.lead === " " && needless) ? point.lead : "";
  return lead + (cell ? inCell(text, accepted.slice(0, point.at)) : text);
}

/** The Markdown with `change` in it, and the writing point after it. */
export function draftMarkdown(accepted: string, baseline: MarkdownBaseline, doc: PmNode, pos: number, point: DraftPoint, change: Insertion) {
  const { at } = point;
  const $pos = doc.resolve(Math.min(pos, doc.content.size));
  let code = false;
  let table = false;
  for (let depth = $pos.depth; depth > 0; depth -= 1) {
    code ||= Boolean($pos.node(depth).type.spec.code);
    table ||= $pos.node(depth).type.spec.tableRole === "table";
  }
  // Written on an empty line of the source, its breaks are partly there already.
  const before = accepted.slice(0, at).replace(/\r\n/g, "\n");
  if (change.text.startsWith(BREAK) && (at === 0 || before.endsWith("\n"))) {
    const missing = at === 0 ? 0 : Math.max(0, 2 - (before.length - before.replace(/\n+$/, "").length));
    return addAt(accepted, at, "\n".repeat(missing) + asMarkdown(change.text.replace(new RegExp(`^${BREAK}+`), ""), code), change.removed);
  }
  // A line break too: inside a list or quote its next line takes their prefix.
  if (!change.removed && (change.breaks || change.text.includes("\\\n") || code || table)) {
    try {
      const stood = standIn(doc, point.pos, pos);
      const text = serializeMarkdown(stood.doc, baseline).text.replace(/\uE000(\d+)\uE001/g, (_, index: string) => {
        const typed = stood.texts[Number(index)]!;
        return table ? inCell(typed) : typed;
      });
      if (text !== accepted && isPureInsertion(accepted, text, at)) return { next: text, at: at + text.length - accepted.length, replaced: "" };
    } catch {
      // The typed characters below are written whatever the serializer refuses.
    }
  }
  return addAt(accepted, at, atPoint(accepted, point, asMarkdown(change.text, code), table), change.removed);
}

/** The document position to show for Markdown offset `at`. The offset, not this, decides where text is written. */
export function draftPosition(doc: PmNode, map: SourceMap | null, at: number): number {
  const bom = map?.text.startsWith("\uFEFF") ? 1 : 0;
  const offset = at - bom;
  let pos = map?.offsetToPosition(offset, "backward") ?? map?.offsetToPosition(offset, "forward") ?? null;
  if (pos == null && map) {
    // An empty heading or item, or a rule, holds nothing to map to: the end of its own block, else of the one above.
    const block = blockAbove(doc, map, (child) => map.blockRange(child)!.from - bom <= offset, true);
    if (block) pos = Selection.findFrom(doc.resolve(afterChild(doc, block.child)), -1, true)?.from ?? null;
  }
  return Selection.near(doc.resolve(pos ?? Selection.atEnd(doc).from), -1).from;
}
