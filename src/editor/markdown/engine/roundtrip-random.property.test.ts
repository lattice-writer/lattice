/**
 * Saving a file the visual editor changed, then opening it again, shows what
 * the editor showed, and the blocks the edit did not touch keep their bytes
 * (spec R-RT-1), over random files and random edits.
 *
 * A failure prints fast-check's seed and the shortest failing case. For a wide
 * search, set LATTICE_ROUNDTRIP_RUNS and LATTICE_ROUNDTRIP_SEED.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Fragment, type Node as PmNode } from "@tiptap/pm/model";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, semanticKey, serializeMarkdown, type OpenedMarkdown } from "./markdown-document";
import { applyEdit, emphasisRunsCollide, edit, FORMATS, markdownFile, TYPED, WIDTH, type Edit } from "./roundtrip-random-cases";

const schema = engineSchema();
const RUNS = Number(process.env.LATTICE_ROUNDTRIP_RUNS ?? 0);
const SEED = Number(process.env.LATTICE_ROUNDTRIP_SEED ?? 1);

function open(text: string): OpenedMarkdown {
  const opened = openMarkdown(text, schema);
  if ("unavailable" in opened) throw new Error(`unavailable (${opened.unavailable}): ${JSON.stringify(text)}`);
  return opened;
}

function check(file: string, change: Edit) {
  const { doc, baseline } = open(file);
  const edited = applyEdit(doc, change);
  if (!edited || emphasisRunsCollide(edited.doc)) return;
  edited.doc.check();
  const saved = serializeMarkdown(edited.doc, baseline).text;
  const context = `\nfile:  ${JSON.stringify(file)}\nsaved: ${JSON.stringify(saved)}\n`;
  expect(semanticKey(open(saved).doc.children), context).toBe(semanticKey(edited.doc.children));

  // Deleting what stood between a list and another, or a block indented as if to
  // continue it, makes them neighbours: the list is written again, with another
  // marker or indent, so the two still read apart.
  const isList = (index: number) => Boolean(edited.doc.maybeChild(index)?.type.name.endsWith("List"));
  const follower = baseline.entries[edited.top + 1]?.source;
  if (change.kind === "drop" && isList(edited.top - 1) && (isList(edited.top) || follower?.startsWith(" "))) return;

  // A list indented as a whole may be written flush when typed in, and a fence
  // indented under it then has to follow, or it would move into the last item.
  const indented = / $/.test(baseline.entries[edited.top]?.gapBefore ?? "");
  const flush = (text: string) => (indented ? text.replace(/^ +/gm, "") : text);

  // The blocks on either side of the edited one are written as the file had them.
  const sources = baseline.entries.map((entry) => entry.gapBefore + entry.source);
  const newline = (text: string) => (file.includes("\r\n") ? text.replace(/\n/g, "\r\n") : text);
  const before = newline(sources.slice(0, edited.top).join(""));
  expect(flush(saved).slice(0, flush(before).length), context).toBe(flush(before));
  for (const entry of baseline.entries.slice(edited.top + 1)) expect(flush(saved), context).toContain(flush(newline(entry.source)));

  // Typing a word changes nothing else anywhere, inside its own block too. A
  // table that is typed in takes Lattice's own spacing (spec §11.14).
  if (change.kind === "word") {
    // A space left on a blank code line is not a change.
    const compared = (text: string) => flush(edited.inTable ? text.split("\n").filter((l) => !l.includes("|")).join("\n") : text).replace(/ +$/gm, "");
    expect(compared(saved.replace(TYPED, "")), context).toBe(compared(file));
  }
  // A width is written where GitHub reads it.
  if (change.kind === "width") expect(saved, context).toContain(`width="${WIDTH}"`);
}

/** What each character of a paragraph is formatted as. */
function formatted(paragraph: PmNode): string[] {
  const result: string[] = [];
  paragraph.forEach((child) => {
    const marks = child.marks.map((mark) => mark.type.name).filter((name) => name !== "latticeSource").sort();
    for (const character of child.text ?? "") result.push(`${character} ${marks.join(" ")}`);
  });
  return result;
}

/**
 * Letters of both scripts, the punctuation of both, a symbol and a space. An
 * emoji outside the BMP is a known gap: the parser reads its halves as letters.
 */
const character = fc.constantFrom("a", "Z", "7", "好", "后", ".", ",", "!", "?", ":", ";", ")", "(", "\"", "'", "。", "，", "！", "？", "：", "（", "）", "「", "」", "…", "—", "✅", " ");
const run = fc.record({
  text: fc.array(character, { minLength: 1, maxLength: 4 }).map((characters) => characters.join("")),
  formats: fc.subarray([...FORMATS]),
});

function checkFormats(runs: { text: string; formats: readonly string[] }[]) {
  // A paragraph drops the space at its ends, so both ends are letters.
  const all = [{ text: "x", formats: [] }, ...runs, { text: "y", formats: [] }];
  const paragraph = schema.nodes.paragraph!.create(null, Fragment.from(all.map(({ text, formats }) => (
    schema.text(text, formats.map((name) => schema.marks[name]!.create()))
  ))));
  const { doc, baseline } = open("x\n");
  if (emphasisRunsCollide(doc.copy(Fragment.from(paragraph)))) return;
  const saved = serializeMarkdown(doc.copy(Fragment.from(paragraph)), baseline).text;
  const reopened = open(saved).doc;
  expect(reopened.childCount, saved).toBe(1);
  expect(formatted(reopened.child(0)), `saved: ${JSON.stringify(saved)}`).toEqual(formatted(paragraph));
}

describe("saving and reopening random documents", () => {
  it("keeps what the editor showed and the untouched bytes", () => {
    fc.assert(fc.property(markdownFile, edit, check), { seed: SEED, numRuns: RUNS || 4000 });
  }, RUNS ? 3_600_000 : 90_000);

  it("keeps bold, italic and strikethrough beside any punctuation", () => {
    fc.assert(fc.property(fc.array(run, { minLength: 1, maxLength: 3 }), checkFormats), { seed: SEED, numRuns: RUNS || 2000 });
  }, RUNS ? 3_600_000 : 60_000);
});

// The shortest cases the searches above found, kept whatever the seed.
describe("cases the random documents found", () => {
  const strike = (text: string) => schema.text(text, [schema.marks.strike!.create()]);

  it.each([
    ["Chinese punctuation before a letter", [strike("好。"), schema.text("后")], "~~好。~~&#x540E;\n"],
    ["English punctuation before a letter", [strike("done."), schema.text("next")], "~~done.~~&#x6E;ext\n"],
    ["punctuation on both sides", [schema.text("前"), strike("（甲）"), schema.text("后")], "&#x524D;~~（甲）~~&#x540E;\n"],
  ])("keeps strikethrough: %s", (_name, content, written) => {
    const { doc, baseline } = open("x\n");
    const edited = doc.copy(Fragment.from(schema.nodes.paragraph!.create(null, content)));
    const saved = serializeMarkdown(edited, baseline).text;
    expect(saved).toBe(written);
    expect(formatted(open(saved).doc.child(0))).toEqual(formatted(edited.child(0)));
  });

  it("keeps a details block whose only picture is resized", () => {
    const file = "<details>\n<summary>More</summary>\n\n![p](x.png)\n\n</details>\n";
    const { doc, baseline } = open(file);
    const resized = applyEdit(doc, { kind: "width", at: 0, pick: 0 })!.doc;
    const saved = serializeMarkdown(resized, baseline).text;
    expect(saved).toBe(file.replace("![p](x.png)", '<img src="x.png" alt="p" width="120" />'));
    expect(semanticKey(open(saved).doc.children)).toBe(semanticKey(resized.children));
  });
});
