/**
 * LATT-1117's approved rules for a note on one picture or page:
 * 1. it lands on the same block or is not found, never on other content;
 * 2. `resolveCommentAnchor` and `resolve_anchor` give one answer;
 * 3. a note on text is placed as before.
 *
 * Every case of the documents below runs on the real code. The same cases, in
 * the same order, run in `src-tauri/lattice-mcp/tests/note_follows_block.rs`,
 * and both must produce `DIGEST` and `FRAGMENT_DIGEST`.
 */
import { describe, expect, it } from "vitest";
import { imageSource } from "../markdown/engine/document-to-markdown";
import { blockReanchor, resolveCommentAnchor } from "./comment-anchor";
import { contextAround, drawnBlocks } from "./drawn-blocks";
import { createEditorComment } from "./editor-comment-data";

const ITEMS = 4;
const DIGEST = 4_194_067_415;
const FRAGMENT_DIGEST = 1_638_743_920;

/** Text of its own, the same text wherever it stands, two pictures, a page and a sample of a picture's source. */
type Kind = "t" | "r" | "a" | "b" | "p" | "c";
type Item = { id: number; kind: Kind; shows: Kind; sized: boolean; aligned: boolean; moved: boolean };
type Edit = { name: "resize" | "align" | "repath" | "point" | "reword" | "move" | "copy" | "insert" | "delete" | "undo"; at: number; to: number };
type Note = { from: number; to: number; quote: string; prefix: string; suffix: string };

const isBlock = (kind: Kind) => kind === "a" || kind === "b" || kind === "p";
// Long enough that the 32 units a note keeps end before a neighbour's name.
const FOLDER = "figures/of-the-experiment/";
const fileOf = (item: Item) => `${FOLDER}${item.shows}${item.moved ? "-new" : ""}.${item.kind === "p" ? "html" : "png"}`;

function write(item: Item): string {
  // `moved` is a new file for a block and new words for text.
  if (item.kind === "t") return item.moved ? `Now, words 🙂 ${item.id}!` : `Words 🙂 ${item.id}.`;
  if (item.kind === "r") return item.moved ? "Say what that picture shows now." : "Prompt: what is in this picture?";
  if (item.kind === "c") return `\`\`\`\n![x](${FOLDER}a.png)\n\`\`\``;
  const size = `${item.sized ? " width=\"300\"" : ""}${item.aligned ? " align=\"left\"" : ""}`;
  if (item.kind === "p") return `<iframe src="${fileOf(item)}"${size}></iframe>`;
  return size ? `<img src="${fileOf(item)}" alt="x"${size}>` : `![x](${fileOf(item)})`;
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
      // Point this block at the file another one shows.
      doc.forEach((other, to) => {
        if (isBlock(other.kind) && (other.kind === "p") === (item.kind === "p") && fileOf(other) !== fileOf(item)) all.push({ name: "point", at, to });
      });
    }
    if (item.kind === "t" || item.kind === "r") all.push({ name: "reword", at, to: 0 });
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
  else if (edit.name === "repath" || edit.name === "reword") next[edit.at] = { ...item, moved: !item.moved };
  else if (edit.name === "point") next[edit.at] = { ...item, shows: doc[edit.to]!.shows, moved: doc[edit.to]!.moved };
  else if (edit.name === "copy") next.splice(edit.at + 1, 0, { ...item, id: fresh });
  else if (edit.name === "delete") next.splice(edit.at, 1);
  else if (edit.name === "insert") next.splice(edit.at, 0, { id: fresh, kind: "t", shows: "t", sized: false, aligned: false, moved: false });
  else next.splice(edit.to, 0, ...next.splice(edit.at, 1));
  return next;
}

const noteOn = (text: string, from: number, to: number): Note => ({
  from,
  to,
  quote: text.slice(from, to),
  ...contextAround(text, from, to),
});

/** A note on words keeps what stands around it, however that is cut. */
const textNote = (text: string, from: number, to: number): Note => ({
  from,
  to,
  quote: text.slice(from, to),
  prefix: text.slice(Math.max(0, from - 32), from).replace(/^[\udc00-\udfff]/, ""),
  suffix: text.slice(to, to + 32).replace(/[\ud800-\udbff]$/, ""),
});

const document = (list: Kind[]): Item[] => list.map((kind, id) => ({ id, kind, shows: kind, sized: false, aligned: false, moved: false }));

function documents(): Item[][] {
  const kinds: Kind[] = ["t", "a", "b", "p", "c"];
  let level: Kind[][] = [[]];
  const all: Item[][] = [];
  for (let size = 1; size <= ITEMS; size += 1) {
    level = level.flatMap((head) => kinds.map((kind) => [...head, kind]));
    all.push(...level.map(document));
  }
  // Two pictures between the same words, further apart than the bounds reach.
  const shown: Kind[] = ["a", "b", "p"];
  for (const one of shown) for (const two of shown) all.push(document(["r", one, "r", "r", two, "r"]));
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

            // `stored` is the note as it was saved when that document was read.
            for (const [doc, at, got, steps, stored] of [[middle, second, found, [one], made], [last, third, landed, [one, two], kept]] as const) {
              const said = () => `${JSON.stringify(first.text)} note ${noted.id}, ${steps.map((edit) => `${edit.name}@${edit.at}>${edit.to}`).join(" ")}: ${JSON.stringify(at.text)} ${spanText(got)}`;
              const landedOn = got && doc.find((item) => at.spans.get(item.id)?.from === got.from && at.spans.get(item.id)?.to === got.to);
              // Another picture that stands exactly where the noted one was last saved
              // reads as the noted one re-pathed; with the noted one still
              // shown elsewhere, only when it was not the one beside it.
              const own = at.spans.get(noted.id);
              const mine = doc.find((item) => item.id === noted.id);
              const saved = stored === made ? start : middle;
              // The block the note was saved on, which among copies need not be
              // the noted one; past the end where there is none.
              const savedAt = (saved === start ? first : second).spans;
              const inSaved = saved.findIndex((item) => savedAt.get(item.id)!.from === stored.from);
              const place = inSaved < 0 ? saved.length + 1 : inSaved;
              const beside = landedOn && [saved[place - 1], saved[place + 1]].some((item) => item && write(item) === write(landedOn));
              // Pointed at its neighbour's file while a copy of it stays, it
              // reads as that neighbour moved into its place, and the copy takes the
              // note.
              const unsure = steps.some((edit) => edit.name === "point") && mine
                && [saved[place - 1], saved[place + 1]].some((item) => item && write(item) === write(mine))
                && doc.some((item) => item.id !== noted.id && write(item) === stored.quote);
              // Pointing one block at another's file can leave two written alike
              // between the same words, as no new document does.
              const read = stored === made ? first : second;
              const twins = [...read.spans.values()].filter(({ from, to }) => {
                const other = noteOn(read.text, from, to);
                return other.quote === stored.quote && other.prefix === stored.prefix && other.suffix === stored.suffix;
              }).length > 1;
              // The noted one gone and its neighbour copied into its place reads
              // exactly as the noted one pointed at that neighbour's file.
              const repointed = beside && landedOn
                && render(saved.map((item) => (item.id === noted.id ? { ...item, shows: landedOn.shows, moved: landedOn.moved } : item))).text === at.text;
              // With the neighbour written twice, saved or now, one of the two
              // in the noted one's place is followed by what followed that one.
              const doubled = beside && [saved, doc].some((list) => list.filter((item) => write(item) === write(landedOn!)).length > 1);
              const replaced = (!beside || repointed || doubled) && got && got.from === stored.from
                && at.text.slice(0, got.from).endsWith(stored.prefix) && at.text.slice(got.to).startsWith(stored.suffix);
              // Copies of one picture read alike, so which of them a note is on
              // is only asked while its own size, alignment or file changes.
              const last = mine ?? middle.find((item) => item.id === noted.id) ?? noted;
              const copy = landedOn && (write(landedOn) === stored.quote || write(landedOn) === write(last)
                || landedOn.kind === noted.kind || fileOf(landedOn) === fileOf(last));
              const alone = !steps.some((edit) => edit.name === "point")
                && ![start, middle, doc].some((list) => list.filter((item) => item.kind === noted.kind).length > 1);
              const inPlace = steps.every((edit, index) => (
                (edit.name === "resize" || edit.name === "align" || edit.name === "repath" || edit.name === "point")
                && [start, middle][index]![edit.at]!.id === noted.id
              ));
              // One change to the noted block's own file or look never hands the
              // note to another.
              if (got && ((!copy && !replaced) || (steps.length === 1 && inPlace && distinct && !unsure && !twins && landedOn?.id !== noted.id))) {
                strayed.push(said());
              }
              // Words written beside the noted block leave it where it was.
              const held = own && own.from === span.from && steps.every((edit) => edit.name === "reword")
                && (at.text.slice(0, own.from).endsWith(made.prefix) || at.text.slice(own.to).startsWith(made.suffix));
              if (own && (alone || held || (inPlace && distinct && !unsure && !twins)) && landedOn?.id !== noted.id) lost.push(said());
              // The note is saved on that other picture now, and follows it.
              if ((replaced && landedOn?.kind !== noted.kind) || (unsure && landedOn?.id !== noted.id)) break;
            }
          }
        }
      }
    }
    expect({ strayed: strayed.length, lost: lost.length, first: [...strayed.slice(0, 4), ...lost.slice(0, 4), ...lost.filter((_, at) => at % 41 === 0)] })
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
          ...(item.kind === "t" || item.kind === "r" ? [span] : []),
          ...(next ? [{ from: span.from + 2, to: next.to - 2 }, { from: span.from, to: next.to }] : []),
        ];
      });
      // A sample of a picture's source keeps its note while the words around it stand.
      for (const item of start.filter((one) => one.kind === "c")) {
        const span = first.spans.get(item.id)!;
        const made = textNote(first.text, span.from + 4, span.to - 4);
        for (const one of edits(start)) {
          const { text } = render(apply(start, one, 10, start));
          const needle = made.prefix + made.quote + made.suffix;
          const at = text.indexOf(needle);
          // A side shorter than 31 units had reached that end of the file.
          const head = text.slice(0, made.from);
          const tail = text.slice(made.from + made.quote.length);
          const oneSide = (made.prefix.length >= 31 ? head.endsWith(made.prefix) : head === made.prefix)
            || (made.suffix.length >= 31 ? tail.startsWith(made.suffix) : tail === made.suffix);
          const here = text.startsWith(made.quote, made.from) && !drawnBlocks(text).some((block) => block.from === made.from);
          const whole = made.from >= made.prefix.length && text.startsWith(needle, made.from - made.prefix.length);
          const stands = here && (whole || oneSide)
            ? made.from
            : at >= 0 && text.indexOf(needle, at + 1) < 0 ? at + made.prefix.length : null;
          if (stands === null) continue;
          cases += 1;
          if (spanText(resolveCommentAnchor(text, made)) !== spanText({ from: stands, to: stands + made.quote.length })) {
            changed.push(`sample in ${JSON.stringify(text)}`);
          }
        }
      }
      for (const { from, to } of passages) {
        const made = textNote(first.text, from, to);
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

  // LATT-1117's approved table: a deleted picture's note is unplaced, and undo
  // brings it back. The note is as the editor makes it, then as it is saved
  // once the text has settled.
  it("is unplaced when its page is deleted from a row of alike ones in one folder", () => {
    const [one, two, three] = ["a", "b", "c"].map((name) => `<iframe src="demo/experiments/${name}.html" width="100%"></iframe>`);
    const source = `${one}\n\n${two}\n\n${three}`;
    const made = createEditorComment({ path: "notes.md", source, from: 0, to: one!.length, body: "Check", authorId: "me", authorName: "Me" })!;
    const saved = blockReanchor(source, made) ?? made;
    expect(resolveCommentAnchor(`${two}\n\n${three}`, saved)).toBeNull();
    expect(resolveCommentAnchor(source, saved)).toEqual({ from: 0, to: one!.length });
  });

  // Each new source is what the editor writes for the picture under another file.
  it.each([
    ["![label](<figures/loss curve.png>)", { src: "figures/new.png", alt: "label" }, "![label](figures/new.png)"],
    ["<img src=\"a.png\" width=\"300\">", { src: "b.png", width: 300, html: true }, "<img src=\"b.png\" width=\"300\" />"],
    ["![figures/a.png](figures/a.png)", { src: "figures/b.png", alt: "figures/a.png" }, "![figures/a.png](figures/b.png)"],
    ["![A &amp; B](a.png 'Run')", { src: "b.png", alt: "A & B", title: "Run" }, "![A & B](b.png \"Run\")"],
    ["![*label*](a.png)", { src: "b.png", alt: "label" }, "![label](b.png)"],
    ["![$x^2$ `loss`](a.png)", { src: "b.png", alt: "x^2 loss" }, "![x^2 loss](b.png)"],
  ])("stays on %j when the editor writes it anew under another file", (old, attrs, written) => {
    expect(imageSource(attrs)).toBe(written);
    const around = (block: string) => `Before.\n\n${block}\n\nAfter.`;
    const made = noteOn(around(old), 9, 9 + old.length);
    expect(resolveCommentAnchor(around(written), made)).toEqual({ from: 9, to: 9 + written.length });
  });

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
