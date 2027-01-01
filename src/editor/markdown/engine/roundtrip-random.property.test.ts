/**
 * Saving a file the visual editor changed, then opening it again, shows what
 * the editor showed, and the blocks the edit did not touch keep their bytes
 * (spec R-RT-2), over random files and random edits.
 *
 * A failure prints fast-check's seed and the shortest failing case. For a wide
 * search, set LATTICE_ROUNDTRIP_RUNS and LATTICE_ROUNDTRIP_SEED.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Fragment, type Node as PmNode } from "@tiptap/pm/model";
import { Transform } from "@tiptap/pm/transform";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, semanticKey, serializeMarkdown, type OpenedMarkdown } from "./markdown-document";
import { DELIMITERS, saveTyped, WRAPPERS } from "./typed-syntax-test-utils";
import { applyEdit, dividerBelow, edit, FORMATS, listSandwich, markdownFile, TYPED, WIDTH, type Edit } from "./roundtrip-random-cases";

const schema = engineSchema();
const RUNS = Number(process.env.LATTICE_ROUNDTRIP_RUNS ?? 0);
const SEED = Number(process.env.LATTICE_ROUNDTRIP_SEED ?? 1);

function open(text: string): OpenedMarkdown {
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
function untouched(file: string, saved: string, top: number, path: readonly number[], change: Edit, edited: PmNode, context: string) {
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
    expect([gap(entry.gapBefore), gap(dedent(entry.gapBefore, by))], context).toContain(gap(now.gapBefore));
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
  expect(after[top]!.gapBefore, context).toBe(before[top]!.gapBefore);
}

function check(file: string, change: Edit) {
  const { doc, baseline } = open(file);
  const edited = applyEdit(doc, change);
  // A case with no edit to make is not one of the runs.
  fc.pre(edited !== null && !edited.doc.eq(doc));
  edited.doc.check();
  const saved = serializeMarkdown(edited.doc, baseline).text;
  const context = `\nfile:  ${JSON.stringify(file)}\nsaved: ${JSON.stringify(saved)}\n`;
  expect(semanticKey(open(saved).doc.children), context).toBe(semanticKey(edited.doc.children));
  if (file.includes("\r\n")) expect(saved.replace(/\r\n/g, ""), context).not.toContain("\n");
  untouched(file, saved, edited.top, edited.path, change, edited.doc, context);
  // A typed word needs no character reference, except to keep a struck run beside it.
  if (change.kind === "word" && !file.includes("~~")) expect(saved, context).not.toContain("&#x");
  // A width is written where GitHub reads it.
  if (change.kind === "width") expect(saved, context).toContain(`width="${WIDTH}"`);
}

/** A line of words and lone syntax characters, and one of those typed somewhere in it. */
const typedBeside = fc.record({
  wrapper: fc.constantFrom(...WRAPPERS),
  line: fc.array(fc.oneof(fc.constantFrom("a", "bc", "词", "3", " ", "(", "."), fc.constantFrom(...DELIMITERS)), { minLength: 1, maxLength: 12 })
    .map((parts) => parts.join("")),
  at: fc.nat(10_000),
  typed: fc.constantFrom(...DELIMITERS),
});

/** What each character of a paragraph is formatted as, its line breaks too. */
function formatted(paragraph: PmNode): string[] {
  const result: string[] = [];
  paragraph.forEach((child) => {
    const marks = child.marks.map((mark) => mark.type.name).filter((name) => name !== "latticeSource").sort();
    for (const character of child.type.name === "latticeSoftBreak" ? "\n" : child.text ?? "") result.push(`${character} ${marks.join(" ")}`);
  });
  return result;
}

/**
 * Letters of both scripts, the punctuation of both, symbols and a space, with a
 * letter and two emoji outside the BMP, which are two code units each.
 */
const character = fc.constantFrom("a", "Z", "7", "好", "后", "𠮷", ".", ",", "!", "?", ":", ";", ")", "(", "\"", "'", "。", "，", "！", "？", "：", "（", "）", "「", "」", "…", "—", "✅", "😀", "👍", " ", "=", "\\");
const plainRun = fc.record({
  text: fc.array(character, { minLength: 1, maxLength: 4 }).map((characters) => characters.join("")),
  formats: fc.subarray([...FORMATS]),
});
/** Runs of `=` beside asterisks, which take longer texts than the characters above ever line up. */
const equalsRun = fc.record({
  text: fc.array(fc.constantFrom("*", "=", "=", "=", "a"), { minLength: 3, maxLength: 6 }).map((characters) => characters.join("")),
  formats: fc.subarray([...FORMATS]),
});
const run = fc.oneof({ weight: 5, arbitrary: plainRun }, { weight: 1, arbitrary: equalsRun });

/** Where a paragraph stands. In a quote or a list item the later lines of its source start with a prefix. */
const HOLDERS = ["doc", "blockquote", "bulletList"] as const;

function checkFormats(lines: { text: string; formats: readonly string[] }[][], holder: (typeof HOLDERS)[number]) {
  // A line drops the space at its ends, so both ends are letters.
  const content = lines.flatMap((runs, line) => [
    ...(line ? [schema.nodes.latticeSoftBreak!.create()] : []),
    ...[{ text: "x", formats: [] }, ...runs, { text: "y", formats: [] }].map(({ text, formats }) => (
      schema.text(text, formats.map((name) => schema.marks[name]!.create()))
    )),
  ]);
  const paragraph = schema.nodes.paragraph!.create(null, Fragment.from(content));
  const block = holder === "doc" ? paragraph
    : holder === "blockquote" ? schema.nodes.blockquote!.create(null, paragraph)
      : schema.nodes.bulletList!.create(null, schema.nodes.listItem!.create(null, paragraph));
  const { doc, baseline } = open("x\n");
  const saved = serializeMarkdown(doc.copy(Fragment.from(block)), baseline).text;
  let reopened = open(saved).doc;
  while (!reopened.isTextblock) {
    expect(reopened.childCount, saved).toBe(1);
    reopened = reopened.child(0);
  }
  expect(formatted(reopened), `saved: ${JSON.stringify(saved)}`).toEqual(formatted(paragraph));
}

describe("saving and reopening random documents", () => {
  it("keeps what the editor showed and the untouched bytes", () => {
    fc.assert(fc.property(markdownFile, edit, check), { seed: SEED, numRuns: RUNS || 2000 });
  }, RUNS ? 3_600_000 : 90_000);

  it("adds only what is typed when it reads as syntax outside a list", () => {
    fc.assert(fc.property(typedBeside, ({ wrapper: [open, close], line, at, typed }) => {
      const before = "Keep *this\n\n";
      const result = saveTyped(`${before}${open}${line}${close}`, before.length + open.length, line, at % (line.length + 1), typed);
      fc.pre(result !== null);
      expect(result!.expected).toContain(result!.saved);
    }), { seed: SEED, numRuns: RUNS || 1500 });
  }, RUNS ? 3_600_000 : 60_000);

  it("keeps two lists apart when the block between them is deleted", () => {
    // The deleted block is the second one the editor shows: a list shown as source is one block.
    fc.assert(fc.property(listSandwich, (file) => check(file, { kind: "drop", at: 1, pick: 0 })), { seed: SEED, numRuns: RUNS || 300 });
  }, RUNS ? 3_600_000 : 60_000);

  it("keeps dividers as dividers when the block above them is deleted", () => {
    fc.assert(fc.property(dividerBelow, (file) => {
      const { doc, baseline } = open(file);
      const edit = applyEdit(doc, { kind: "drop", at: 0, pick: 0 })!.doc;
      const saved = serializeMarkdown(edit, baseline).text;
      expect(semanticKey(open(saved).doc.children), JSON.stringify([file, saved])).toBe(semanticKey(edit.children));
      // Only the line the file now opens with may be spelled anew.
      const left = file.slice(file.search(/\r?\n\r?\n/)).replace(/^[\r\n]+/, "");
      expect([left, left.replace("---", "----"), left.replace("+++", "\\+++")], JSON.stringify(file)).toContain(saved);
    }), { seed: SEED, numRuns: RUNS || 300 });
  }, RUNS ? 3_600_000 : 60_000);

  it("keeps bold, italic, strikethrough and highlight beside any punctuation and each other", () => {
    const line = fc.array(run, { minLength: 1, maxLength: 3 });
    const lines = fc.array(line, { minLength: 1, maxLength: 2 });
    fc.assert(fc.property(lines, fc.constantFrom(...HOLDERS), checkFormats), { seed: SEED, numRuns: RUNS || 1500 });
  }, RUNS ? 3_600_000 : 60_000);
});

// The shortest cases the searches above found, kept whatever the seed.
describe("cases the random documents found", () => {
  const strike = (text: string) => schema.text(text, [schema.marks.strike!.create()]);
  const marked = (text: string, ...formats: string[]) => schema.text(text, formats.map((name) => schema.marks[name]!.create()));
  const formula = (tex: string) => schema.nodes.latticeMath!.create({ tex });

  it.each([
    ["Chinese punctuation before a letter", [strike("好。"), schema.text("后")], "~~好。~~&#x540E;\n"],
    ["English punctuation before a letter", [strike("done."), schema.text("next")], "~~done.~~&#x6E;ext\n"],
    ["punctuation on both sides", [schema.text("前"), strike("（甲）"), schema.text("后")], "&#x524D;~~（甲）~~&#x540E;\n"],
    ["a space alone between formulas", [formula("x"), strike(" "), formula("y")], "$x$~~&#x20;~~$y$\n"],
    ["punctuation on the left only", [schema.text("x"), strike("（a"), schema.text("ay")], "&#x78;~~（a~~ay\n"],
    ["a Han character outside the BMP after", [strike("好。"), schema.text("𠮷")], "~~好。~~&#x20BB7;\n"],
    ["a Han character outside the BMP before", [schema.text("𠮷"), strike("（甲）")], "&#x20BB7;~~（甲）~~\n"],
    ["an emoji after nested bold", [strike("a"), marked("a", "bold", "strike"), schema.text("😀")], "~~a**a**~~&#x1F600;\n"],
    ["an emoji before a lone letter beside nested bold", [schema.text("😀"), strike("a"), marked("😀", "bold", "strike")], "&#x1F600;~~&#x61;**😀**~~\n"],
  ])("keeps strikethrough: %s", (_name, content, written) => {
    const { doc, baseline } = open("x\n");
    const edited = doc.copy(Fragment.from(schema.nodes.paragraph!.create(null, content)));
    const saved = serializeMarkdown(edited, baseline).text;
    expect(saved).toBe(written);
    expect(semanticKey(open(saved).doc.children)).toBe(semanticKey(edited.children));
    expect(formatted(open(saved).doc.child(0))).toEqual(formatted(edited.child(0)));
  });

  it.each([
    ["italic with punctuation before bold", [marked("x"), marked("7", "italic"), marked("…", "bold"), marked("y")], "&#x78;_7_**…**&#x79;\n"],
    ["a bold space beside italic", [marked("a", "italic"), marked(" ", "bold"), marked("b")], "_a_**&#x20;**&#x62;\n"],
    ["a bold space alone between formulas", [formula("x"), marked(" ", "bold"), formula("y")], "$x$**&#x20;**$y$\n"],
    ["bold italic closing in two steps", [marked("「a「", "italic"), marked("。", "bold"), marked("」", "bold", "italic")], "_「a「_**。_」_**\n"],
    ["a letter between two italic runs inside bold", [marked("，", "bold", "italic"), marked("Z", "bold"), marked("…", "bold", "italic")], "**_，_&#x5A;_…_**\n"],
    ["a backslash before the referenced letter", [marked("a\\x"), marked("…", "italic"), marked("c", "bold")], "a\\\\&#x78;_…_**c**\n"],
    ["an emoji alone in bold between letters", [marked("x"), marked("😀", "bold"), marked("y")], "&#x78;**😀**&#x79;\n"],
    ["italic ending in an emoji before a letter", [marked("a😀", "italic"), marked("b")], "*a😀*&#x62;\n"],
    ["italic starting with an emoji after a letter", [marked("a"), marked("😀b", "italic")], "&#x61;*😀b*\n"],
    ["underscore italic of an emoji beside bold", [marked("x"), marked("😀", "italic"), marked("c", "bold")], "&#x78;_😀_**c**\n"],
    ["a Han character outside the BMP before bold punctuation", [marked("𠮷"), marked("。", "bold")], "&#x20BB7;**。**\n"],
  ])("keeps bold and italic: %s", (_name, content, written) => {
    const { doc, baseline } = open("x\n");
    const edited = doc.copy(Fragment.from(schema.nodes.paragraph!.create(null, content)));
    const saved = serializeMarkdown(edited, baseline).text;
    expect(saved).toBe(written);
    expect(formatted(open(saved).doc.child(0))).toEqual(formatted(edited.child(0)));
  });

  it.each([
    ["after", "好。后 ==重点== [[页]]\n", 1, 3, "~~好。~~&#x540E; ==重点== [[页]]\n"],
    ["before", "==重点== [[页]] 前（甲）\n", 7, 10, "==重点== [[页]] &#x524D;~~（甲）~~\n"],
  ])("keeps the highlight and wiki link beside the reference written %s a struck run", (_side, file, from, to, written) => {
    const { doc, baseline } = open(file);
    const edited = new Transform(doc).addMark(from, to, schema.marks.strike!.create()).doc;
    const saved = serializeMarkdown(edited, baseline).text;
    expect(saved).toBe(written);
    expect(semanticKey(open(saved).doc.children)).toBe(semanticKey(edited.children));
  });

  it.each([
    ["a bold space after a backslash", [marked("a\\ ", "bold"), marked("y")]],
    ["a highlighted space alone", [marked("x"), marked(" ", "highlight"), marked("y")]],
    ["a highlight starting with a space", [marked("x"), marked(" a", "highlight"), marked("y")]],
    ["a highlight ending with a space after a backslash", [marked("x"), marked("a\\ ", "highlight"), marked("y")]],
    ["a highlighted equals sign", [marked("="), marked("=", "highlight"), marked("=")]],
    ["equals signs before a highlight", [marked("x=="), marked("a", "highlight"), marked("=y")]],
    ["a highlighted backslash", [marked("x"), marked("\\", "highlight"), marked("y")]],
    ["a backslash before the letter beside struck punctuation", [marked("a\\x"), marked("。", "strike")]],
    ["text holding = after a highlight", [marked("a", "highlight"), marked("=b")]],
    ["a highlighted backslash before punctuation", [marked("\\;", "highlight")]],
    ["a highlight of asterisks around three equals signs", [marked("x"), marked("*===*", "highlight"), marked("y")]],
    ["a bold highlight holding three equals signs", [marked("x"), marked("*===a", "bold", "highlight"), marked("y")]],
    ["three equals signs before another pair", [marked("===a b===")]],
  ])("keeps %s", (_name, content) => {
    const { doc, baseline } = open("x\n");
    const edited = doc.copy(Fragment.from(schema.nodes.paragraph!.create(null, content)));
    const saved = serializeMarkdown(edited, baseline).text;
    expect(formatted(open(saved).doc.child(0)), JSON.stringify(saved)).toEqual(formatted(edited.child(0)));
  });

  it.each([
    ["a highlight in a quote", "> ==a==\n> b\n", "a highlight|\n |b "],
    ["a highlight in a list item", "- ==a==\n  b\n", "a highlight|\n |b "],
    ["a highlight after an indented line", "==a==\n  b\n", "a highlight|\n |b "],
    ["a highlight on the second line", "> a\n> ==b==\n", "a |\n |b highlight"],
    ["a highlight across the lines", "> ==a\n> b==\n", "a highlight|\n highlight|b highlight"],
    ["a highlight beside an escape", "> ==a==\\*\n> b\n", "a highlight|* |\n |b "],
    ["no delimiter at the start of a line", "> ==a\n> == b\n", "= |= |a |\n |= |= |  |b "],
  ])("reads %s over two lines", (_name, file, shown) => {
    let paragraph = open(file).doc;
    while (!paragraph.isTextblock) paragraph = paragraph.child(0);
    expect(formatted(paragraph).join("|")).toBe(shown);
  });

  it("reads a wiki link in a quoted paragraph of two lines", () => {
    const paragraph = open("> [[a]]\n> b\n").doc.child(0).child(0);
    expect(paragraph.child(0).type.name).toBe("latticeWikiLink");
  });

  it("keeps a wiki link in a paragraph that needs an escape", () => {
    const { doc, baseline } = open("[[页]] a\n");
    const edited = new Transform(doc).insert(doc.content.size - 1, schema.text("\\*b*")).doc;
    const saved = serializeMarkdown(edited, baseline).text;
    expect(semanticKey(open(saved).doc.children), JSON.stringify(saved)).toBe(semanticKey(edited.children));
  });

  // The writer spells a highlighted space at an edge this way.
  it.each(["==&#x20;==\n", "==&#x20;a==\n"])("reads a highlight where a referenced space touches the delimiter: %j", (file) => {
    expect(formatted(open(file).doc.child(0))).toEqual(Array.from(file.trim().slice(2, -2).replace("&#x20;", " "), (character) => `${character} highlight`));
  });

  /** `file` with `z` typed after the first `after` in the text the editor shows. */
  function typedAfter(file: string, after: string): string {
    const { doc, baseline } = open(file);
    let at = -1;
    doc.descendants((node, pos) => {
      if (at < 0 && node.text?.includes(after)) at = pos + node.text.indexOf(after) + after.length;
    });
    return serializeMarkdown(new Transform(doc).insert(at, schema.text("z", doc.resolve(at).marks())).doc, baseline).text;
  }

  it.each([
    ["a hand-aligned table in an item", "- a\n\n  | h    |   k |\n  |:-----|----:|\n  | y |   2 |\n", "- az\n\n  | h    |   k |\n  |:-----|----:|\n  | y |   2 |\n"],
    ["markers padded with several spaces", "1.  a\n2.  b\n", "1.  az\n2.  b\n"],
    ["a fence indented under an item", "- a\n\n   ```\n   x\n   ```\n", "- az\n\n   ```\n   x\n   ```\n"],
    ["a blank-line code block in an item", "- a\n\n  ```\n\n  ```\n", "- az\n\n  ```\n\n  ```\n"],
    ["double blank lines inside an item", "- a\n\n\n  c\n- b\n", "- az\n\n\n  c\n- b\n"],
    ["a quoted list", "> -   a\n> -   b\n", "> -   az\n> -   b\n"],
    ["a list tight under frontmatter", "---\ntitle: x\n---\n- a\n", "---\ntitle: x\n---\n- az\n"],
    ["a heading tight under frontmatter", "---\ntitle: x\n---\n## a\n", "---\ntitle: x\n---\n## az\n"],
    ["a paragraph tight under TOML frontmatter", "+++\nt = 1\n+++\na\n", "+++\nt = 1\n+++\naz\n"],
    ["a paragraph tight under a heading", "# H\na\n\nb\n", "# H\naz\n\nb\n"],
    ["a paragraph tight above a list", "a\n- b\n- c\n", "az\n- b\n- c\n"],
    ["a heading tight above a paragraph", "## a\nb\n", "## az\nb\n"],
    ["a list tight under a heading", "## h\n- a\n", "## h\n- az\n"],
    ["a quote tight under a paragraph", "b\n> a\n", "b\n> az\n"],
    ["a paragraph tight under a table", "| h |\n| - |\n| b |\n## a\nc\n", "| h |\n| - |\n| b |\n## az\nc\n"],
  ])("keeps every other byte of %s", (_name, file, written) => {
    expect(typedAfter(file, "a")).toBe(written);
  });

  it("types into a fence holding one blank line without rewriting the list", () => {
    const file = "- a\n\n  ```\n\n  ```\n\n  | h    |   k |\n  |:-----|----:|\n  | y |   2 |\n";
    const { doc, baseline } = open(file);
    let at = -1;
    doc.descendants((node, pos) => {
      if (node.type.name === "codeBlock") at = pos + 1;
    });
    const saved = serializeMarkdown(new Transform(doc).insert(at, schema.text("z")).doc, baseline).text;
    expect(saved).toBe(file.replace("```\n\n", "```\n  z\n"));
  });

  it("types into that fence in a list indented as a whole", () => {
    const file = " - a\n   ```\n\n   ```\n - b\n";
    const { doc, baseline } = open(file);
    let at = -1;
    doc.descendants((node, pos) => {
      if (node.type.name === "codeBlock") at = pos + 1;
    });
    const saved = serializeMarkdown(new Transform(doc).insert(at, schema.text("z")).doc, baseline).text;
    expect(saved).toBe(file.replace("```\n\n", "```\n   z\n"));
  });

  it("types at the start of a code line in a fence indented more than Lattice writes it", () => {
    const file = "-   a\n    ```\n        x\n    ```\n";
    const { doc, baseline } = open(file);
    let at = -1;
    doc.descendants((node, pos) => {
      if (node.type.name === "codeBlock") at = pos + 1;
    });
    const saved = serializeMarkdown(new Transform(doc).insert(at, schema.text("z")).doc, baseline).text;
    expect(saved).toBe(file.replace("        x", "    z    x"));
  });

  it("types into a further-indented fence in a quoted list", () => {
    const file = "> -   a\n>     ```\n>       y\n>     ```\n";
    const { doc, baseline } = open(file);
    let at = -1;
    doc.descendants((node, pos) => {
      if (node.type.name === "codeBlock") at = pos + 1;
    });
    const saved = serializeMarkdown(new Transform(doc).insert(at, schema.text("z")).doc, baseline).text;
    expect(saved).toBe(file.replace("  y", "z  y"));
  });

  it.each([
    ["above a table", "> - a\n>\n>   ```\n>\n>   ```\n>\n>   | h    |   k |\n>   |:-----|----:|\n>   | y |   2 |\n", ">   z\n"],
    ["in a list with padded markers", "> -   a\n>\n>     ```\n>\n>     ```\n", ">     z\n"],
  ])("types into a blank-line fence in a quoted list, %s", (_name, file, line) => {
    const { doc, baseline } = open(file);
    let at = -1;
    doc.descendants((node, pos) => {
      if (node.type.name === "codeBlock") at = pos + 1;
    });
    const saved = serializeMarkdown(new Transform(doc).insert(at, schema.text("z")).doc, baseline).text;
    expect(saved).toBe(file.replace("```\n>\n", `\`\`\`\n${line}`));
  });

  it("types on the empty first line of a fence in a list indented as a whole", () => {
    const file = "  - a\n    ```\n\n    x\n    ```\n";
    const { doc, baseline } = open(file);
    let at = -1;
    doc.descendants((node, pos) => {
      if (node.type.name === "codeBlock") at = pos + 1;
    });
    const saved = serializeMarkdown(new Transform(doc).insert(at, schema.text("z")).doc, baseline).text;
    expect(saved).toBe(file.replace("```\n\n", "```\n    z\n"));
  });

  it("keeps a list's bytes in the second of two components when its only block is typed in", () => {
    const callout = (body: string) => `<Callout type="note">\n\n${body}\n\n</Callout>\n`;
    const file = `${callout("a")}\n${callout("- b\n\n\n- c")}`;
    expect(typedAfter(file, "b")).toBe(file.replace("- b", "- bz"));
  });

  it.each([
    ["emphasis", "ab _it_\n", "ab z*it*\n"],
    ["strong emphasis", "ab __it__\n", "ab z**it**\n"],
  ])("writes no character reference for typing before underscored %s", (_name, file, written) => {
    expect(typedAfter(file, "ab ")).toBe(written);
  });

  it.each([
    ["before a list shown as source", "- a\n\nx\n\n- T\n  ---\n- b\n", 1, "* a\n\n- T\n  ---\n- b\n"],
    ["after a list shown as source", "1.  a\n\n- T\n  ---\n- b\n\n$$\nx\n$$\n\n- a\n", 2, "1.  a\n\n- T\n  ---\n- b\n\n* a\n"],
    ["after a numbered list shown as source", "1. T\n   ---\n1. b\n\nx\n\n1. a\n", 1, "1. T\n   ---\n1. b\n\n1) a\n"],
  ])("keeps two lists apart when the block is deleted %s", (_name, file, at, written) => {
    const { doc, baseline } = open(file);
    const edited = applyEdit(doc, { kind: "drop", at, pick: 0 })!.doc;
    const saved = serializeMarkdown(edited, baseline).text;
    expect(saved).toBe(written);
    expect(semanticKey(open(saved).doc.children)).toBe(semanticKey(edited.children));
  });

  it.each([
    ["the block above two dividers is deleted", "- a\n\n---\n\n ---\n\n- b\n", "----\n\n ---\n\n- b\n"],
    ["the block above two `+++` lines is deleted", "a\n\n+++\n\n+++\n", "\\+++\n\n+++\n"],
    ["the frontmatter above two dividers is deleted", "---\na: 1\n---\n\n---\n\n---\n", "----\n\n---\n"],
  ])("keeps the text below as body when %s", (_name, file, written) => {
    const { doc, baseline } = open(file);
    const edited = applyEdit(doc, { kind: "drop", at: 0, pick: 0 })!.doc;
    const saved = serializeMarkdown(edited, baseline).text;
    expect(saved).toBe(written);
    expect(semanticKey(open(saved).doc.children)).toBe(semanticKey(edited.children));
  });

  it("writes dividers put into an empty file so that they do not read as frontmatter", () => {
    const { doc, baseline } = open("");
    const divider = schema.nodes.horizontalRule!.create();
    const edited = doc.copy(Fragment.from([divider, schema.nodes.paragraph!.create(null, schema.text("a")), divider]));
    const saved = serializeMarkdown(edited, baseline);
    expect(saved).toMatchObject({ text: "----\n\na\n\n---", verified: true });
    expect(semanticKey(open(saved.text).doc.children)).toBe(semanticKey(edited.children));
  });

  it("keeps frontmatter as it is when the text under it changes", () => {
    const { doc, baseline } = open("---\na: 1\n---\n\nb\n\n---\n");
    const edited = new Transform(doc).insert(doc.child(0).nodeSize + 1, schema.text("z")).doc;
    expect(serializeMarkdown(edited, baseline).text).toBe("---\na: 1\n---\n\nzb\n\n---\n");
  });

  it("rejects a save that drops the next block's indent", () => {
    const edited = open("a7\n\n## b\n").doc;
    expect(() => untouched("a\n\n  ## b\n", "a7\n\n## b\n", 0, [], { kind: "digit", at: 0, pick: 0 }, edited, "")).toThrow();
  });

  const typedInList = (file: string, saved: string) => () => (
    untouched(file, saved, 0, [], { kind: "word", at: 0, pick: 0 }, open(saved).doc, "")
  );

  it.each([
    ["away from the typed letters", "- _it_*more* tail\n", `- *itmore* tail${TYPED}\n`],
    ["spelled like the ones beside them", "- _it_*more* x *itmore*\n", `- *itmore* x ${TYPED}*itmore*\n`],
  ])("rejects a save that joins italic runs %s", (_name, file, saved) => {
    expect(typedInList(file, saved)).toThrow();
  });

  it("accepts a save that joins the italic runs the typed letters stand against", () => {
    expect(typedInList("- a _it_*more* x\n", `- a ${TYPED}*itmore* x\n`)).not.toThrow();
  });

  it("rejects a save that flushes a fence no list is written flush above", () => {
    const edited = open("```\na7\n```\n\n```\nb\n```\n").doc;
    expect(() => untouched("  ```\na\n  ```\n\n  ```\nb\n  ```\n", "```\na7\n```\n\n```\nb\n```\n", 0, [], { kind: "digit", at: 0, pick: 0 }, edited, "")).toThrow();
  });

  it.each([
    ["a blank line before the closing tag", "![p](x.png)\n\n</details>"],
    ["the closing tag on the next line", "![p](x.png)\n</details>"],
    ["an embedded page after it", "![p](x.png)\n\n<iframe src=\"https://example.com/frame\"></iframe>\n\n</details>"],
    ["an embedded page before it", "<iframe src=\"page.html\"></iframe>\n\n![p](x.png)\n\n</details>"],
  ])("keeps a details block whose only picture is resized, with %s", (_name, tail) => {
    const file = `<details>\n<summary>More</summary>\n\n${tail}\n`;
    const { doc, baseline } = open(file);
    const resized = applyEdit(doc, { kind: "width", at: 0, pick: 0 })!.doc;
    const saved = serializeMarkdown(resized, baseline).text;
    expect(saved).toBe(file.replace("![p](x.png)", '<img src="x.png" alt="p" width="120" />'));
    expect(semanticKey(open(saved).doc.children)).toBe(semanticKey(resized.children));
  });
});
