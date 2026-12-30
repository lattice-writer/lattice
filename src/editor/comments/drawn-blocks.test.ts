/**
 * LATT-1117's approved rules for a note on one picture or page:
 * 1. it lands on the same block or is not found, never on other content;
 * 2. `resolveCommentAnchor` and `resolve_anchor` give one answer;
 * 3. a note on text is placed as before.
 *
 * Every case up to the bounds below runs on the real code. The same cases, in
 * the same order, run in `src-tauri/lattice-mcp/tests/note_follows_block.rs`,
 * and both must produce `DIGEST` and `FRAGMENT_DIGEST`.
 */
import { describe, expect, it } from "vitest";
import { blockReanchor, resolveCommentAnchor } from "./editor-comment-data";
import { contextAround, drawnBlocks } from "./drawn-blocks";

const ITEMS = 4;
const DIGEST = 626_361_835;
const FRAGMENT_DIGEST = 1_638_743_920;

type Kind = "t" | "a" | "b" | "p" | "c";
type Item = { id: number; kind: Kind; sized: boolean; aligned: boolean; moved: boolean };
type Edit = { name: "resize" | "align" | "repath" | "move" | "copy" | "insert" | "delete" | "undo"; at: number; to: number };
type Note = { from: number; to: number; quote: string; prefix: string; suffix: string };

const isBlock = (kind: Kind) => kind === "a" || kind === "b" || kind === "p";
const fileOf = (item: Item) => `${item.kind}${item.moved ? "-new" : ""}.${item.kind === "p" ? "html" : "png"}`;

function write(item: Item): string {
  if (item.kind === "t") return `Words 🙂 ${item.id}.`;
  if (item.kind === "c") return "```\n![a](a.png)\n```";
  const size = `${item.sized ? " width=\"300\"" : ""}${item.aligned ? " align=\"left\"" : ""}`;
  if (item.kind === "p") return `<iframe src="${fileOf(item)}"${size}></iframe>`;
  return size ? `<img src="${fileOf(item)}" alt="${item.kind}"${size}>` : `![${item.kind}](${fileOf(item)})`;
}

function render(doc: readonly Item[]) {
  const spans = new Map<number, { from: number; to: number }>();
  let text = "";
  for (const item of doc) {
    if (text) text += "\n\n";
    const from = text.length;
    text += write(item);
    spans.set(item.id, { from, to: text.length });
  }
  return { text, spans };
}

function edits(doc: readonly Item[]): Edit[] {
  const all: Edit[] = [];
  doc.forEach((item, at) => {
    if (isBlock(item.kind)) {
      for (const name of ["resize", "align", "repath", "copy"] as const) all.push({ name, at, to: 0 });
    }
    all.push({ name: "delete", at, to: 0 });
    for (let to = 0; to < doc.length; to += 1) if (to !== at) all.push({ name: "move", at, to });
  });
  for (let at = 0; at <= doc.length; at += 1) all.push({ name: "insert", at, to: 0 });
  return all;
}

/** `before` is the document `edit` follows, which undo goes back to; `fresh` is an id no item has. */
function apply(doc: readonly Item[], edit: Edit, fresh: number, before: readonly Item[]): Item[] {
  if (edit.name === "undo") return [...before];
  const next = [...doc];
  const item = next[edit.at]!;
  if (edit.name === "resize") next[edit.at] = { ...item, sized: !item.sized };
  else if (edit.name === "align") next[edit.at] = { ...item, aligned: !item.aligned };
  else if (edit.name === "repath") next[edit.at] = { ...item, moved: !item.moved };
  else if (edit.name === "copy") next.splice(edit.at + 1, 0, { ...item, id: fresh });
  else if (edit.name === "delete") next.splice(edit.at, 1);
  else if (edit.name === "insert") next.splice(edit.at, 0, { id: fresh, kind: "t", sized: false, aligned: false, moved: false });
  else next.splice(edit.to, 0, ...next.splice(edit.at, 1));
  return next;
}

const noteOn = (text: string, from: number, to: number): Note => ({
  from,
  to,
  quote: text.slice(from, to),
  ...contextAround(text, from, to),
});

function documents(): Item[][] {
  const kinds: Kind[] = ["t", "a", "b", "p", "c"];
  let level: Kind[][] = [[]];
  const all: Item[][] = [];
  for (let size = 1; size <= ITEMS; size += 1) {
    level = level.flatMap((head) => kinds.map((kind) => [...head, kind]));
    all.push(...level.map((list) => list.map((kind, id) => ({ id, kind, sized: false, aligned: false, moved: false }))));
  }
  return all;
}

/** FNV-1a over UTF-16 units. */
function hash(seed: number, value: string) {
  let out = seed;
  for (let index = 0; index < value.length; index += 1) out = Math.imul(out ^ value.charCodeAt(index), 0x01000193) >>> 0;
  return out;
}

const spanText = (range: { from: number; to: number } | null) => (range ? `${range.from},${range.to};` : "-;");

/** The rules before a picture or page had any of its own. */
function previous(source: string, note: Note): { from: number; to: number } | null {
  if (note.from >= 0 && note.to <= source.length && note.to > note.from && source.slice(note.from, note.to) === note.quote) {
    return { from: note.from, to: note.to };
  }
  if (!note.quote) return null;
  if (note.prefix || note.suffix) {
    const needle = note.prefix + note.quote + note.suffix;
    const at = source.indexOf(needle);
    if (at >= 0) {
      if (source.indexOf(needle, at + 1) >= 0) return null;
      return { from: at + note.prefix.length, to: at + note.prefix.length + note.quote.length };
    }
  }
  const at = source.indexOf(note.quote);
  if (at < 0 || source.indexOf(note.quote, at + 1) >= 0) return null;
  return { from: at, to: at + note.quote.length };
}

describe("a note on a picture or a page", () => {
  it(`stays on its block or is unplaced, over every document of up to ${ITEMS} items and every two edits`, () => {
    let digest = 0x811c9dc5;
    let cases = 0;
    const strayed: string[] = [];
    const lost: string[] = [];
    for (const start of documents()) {
      const first = render(start);
      for (const noted of start.filter((item) => isBlock(item.kind))) {
        const span = first.spans.get(noted.id)!;
        const made = noteOn(first.text, span.from, span.to);
        // Blocks written alike between the same words cannot be told apart.
        const distinct = [...first.spans.values()].filter(({ from, to }) => {
          const other = noteOn(first.text, from, to);
          return other.quote === made.quote && other.prefix === made.prefix && other.suffix === made.suffix;
        }).length === 1;
        for (const one of edits(start)) {
          const middle = apply(start, one, 10, start);
          const second = render(middle);
          const found = resolveCommentAnchor(second.text, made);
          const kept = blockReanchor(second.text, made) ?? made;
          digest = hash(digest, spanText(found));
          digest = hash(digest, `${kept.from},${kept.to},${kept.quote},${kept.prefix},${kept.suffix};`);
          for (const two of [...edits(middle), { name: "undo", at: 0, to: 0 } satisfies Edit]) {
            const last = apply(middle, two, 11, start);
            const third = render(last);
            const landed = resolveCommentAnchor(third.text, kept);
            digest = hash(digest, spanText(landed));
            cases += 1;

            for (const [doc, at, got, steps] of [[middle, second, found, [one]], [last, third, landed, [one, two]]] as const) {
              const said = () => `${JSON.stringify(first.text)} note ${noted.id}, ${steps.map((edit) => `${edit.name}@${edit.at}>${edit.to}`).join(" ")}: ${JSON.stringify(at.text)} ${spanText(got)}`;
              const landedOn = got && doc.find((item) => at.spans.get(item.id)?.from === got.from && at.spans.get(item.id)?.to === got.to);
              // Another picture that stands exactly where a deleted one stood
              // reads as the deleted one re-pathed.
              const own = at.spans.get(noted.id);
              const replaced = !own && got && got.from === span.from
                && at.text.slice(0, got.from).endsWith(made.prefix) && at.text.slice(got.to).startsWith(made.suffix);
              // Copies of one picture read alike, so which of them a note is on
              // is only asked while its own size, alignment or file changes.
              if (got && landedOn?.kind !== noted.kind && !replaced) strayed.push(said());
              const alone = ![start, middle, doc].some((list) => list.filter((item) => item.kind === noted.kind).length > 1);
              const inPlace = steps.every((edit, index) => (
                (edit.name === "resize" || edit.name === "align" || edit.name === "repath")
                && [start, middle][index]![edit.at]!.id === noted.id
              ));
              if (own && (alone || (inPlace && distinct)) && landedOn?.id !== noted.id) lost.push(said());
            }
          }
        }
      }
    }
    expect({ strayed: strayed.length, lost: lost.length, first: [...strayed.slice(0, 5), ...lost.slice(0, 5)] })
      .toEqual({ strayed: 0, lost: 0, first: [] });
    expect({ cases, digest }).toEqual({ cases, digest: DIGEST });
  }, 240_000);

  it("leaves a note on text where the earlier rules put it", () => {
    let cases = 0;
    const changed: string[] = [];
    for (const start of documents()) {
      const first = render(start);
      // One text item, and each run from one item's middle into the next.
      const passages = start.flatMap((item, at) => {
        const span = first.spans.get(item.id)!;
        const next = start[at + 1] && first.spans.get(start[at + 1]!.id)!;
        return [
          ...(item.kind === "t" ? [span] : []),
          ...(next ? [{ from: span.from + 2, to: next.to - 2 }, { from: span.from, to: next.to }] : []),
        ];
      });
      for (const { from, to } of passages) {
        const made = noteOn(first.text, from, to);
        for (const one of edits(start)) {
          const { text } = render(apply(start, one, 10, start));
          cases += 1;
          if (spanText(resolveCommentAnchor(text, made)) !== spanText(previous(text, made)) || blockReanchor(text, made)) {
            changed.push(`${JSON.stringify(made.quote)} in ${JSON.stringify(text)}`);
          }
        }
      }
    }
    expect({ changed: changed.length, first: changed.slice(0, 5) }).toEqual({ changed: 0, first: [] });
    expect(cases).toBeGreaterThan(10_000);
  }, 60_000);

  it("finds the same blocks in every run of up to four pieces of markup", () => {
    // Where the two scanners could differ: nesting, escapes, code, comments, wide characters.
    const pieces = [
      "![", "](", ")", "(", "[", "]", "<img ", "<iframe ", "</iframe>", "src=a.png ", "src=\"p.html\"", ">", "/>",
      "a.png", " \"t\"", "`", "```\n", "~~~\n", "> ", "- ", "\\", "<!--", "-->", "\n", " ", "图🙂", "&amp;", "data:x,", "?v#h",
    ];
    let level = [""];
    let digest = 0x811c9dc5;
    let cases = 0;
    for (let size = 1; size <= 4; size += 1) {
      level = level.flatMap((head) => pieces.map((piece) => head + piece));
      for (const text of level) {
        cases += 1;
        for (const block of drawnBlocks(text)) {
          digest = hash(digest, `${cases}:${block.from},${block.to},${block.kind},${block.file};`);
          const quote = text.slice(block.from, block.to);
          const alone = { from: 0, to: 0, quote, prefix: "x", suffix: "y" };
          digest = hash(digest, spanText(resolveCommentAnchor(`${text}\n${text}`, alone)));
          digest = hash(digest, spanText(resolveCommentAnchor(text, noteOn(text, block.from, block.to))));
        }
      }
    }
    expect({ cases, digest }).toEqual({ cases: 732_540, digest: FRAGMENT_DIGEST });
  }, 240_000);
});
