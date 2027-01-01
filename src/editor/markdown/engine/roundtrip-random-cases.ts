/**
 * Random Markdown files and random single edits for the round-trip property
 * test. The files are built from the shapes real notes take, spelled by hand
 * in ways the serializer would not choose, so a block it rewrites shows.
 */
/* eslint-disable lingui/no-unlocalized-strings -- the Markdown of test documents, never interface text */
import { Fragment, Slice, type Node as PmNode } from "@tiptap/pm/model";
import fc from "fast-check";
import { engineSchema } from "./engine-schema";
import { openMarkdown, semanticKey } from "./markdown-document";

const word = fc.constantFrom("a", "bc", "def", "词", "中文", "x1", "3", "R");
const inline = fc.oneof(
  { weight: 4, arbitrary: word },
  word.map((w) => `**${w}**`), word.map((w) => `*${w}*`), word.map((w) => `_${w}_`), word.map((w) => `~~${w}~~`), word.map((w) => `\`${w}\``), word.map((w) => `==${w}==`),
  fc.constantFrom("$x$", "$ab$", "$y^2$", "[a](b.md)", "a&b", "好。", "(x)", "a\\b", "a=b"),
  // Two formulas a single cut makes adjacent.
  { weight: 2, arbitrary: fc.constant("$x$+$y$") },
);
const line = fc.array(fc.tuple(inline, fc.constantFrom(" ", " ", " ", "")), { minLength: 1, maxLength: 4 })
  .map((parts) => parts.map(([text, gap], index) => {
    const next = parts[index + 1]?.[0];
    if (next === undefined) return text;
    // Two runs of delimiters that touch (`**a****b**`) are not something a writer
    // types, and two of one link that touch are one link to the editor. `$x$3`
    // is not a formula but the letters, which typing in them escapes. `_` beside a letter is no delimiter,
    // though a run of asterisks may touch it.
    const touching = (/[*~`)=]$/.test(text) && /^[*~`[=]/.test(next)) || (text.endsWith("$") && /^\d/.test(next)) || (text.endsWith("_") && !next.startsWith("*")) || (next.startsWith("_") && !text.endsWith("*"));
    return text + (touching ? " " : gap);
  }).join(""));
const indent = fc.constantFrom("", "", " ", "  ", "   ");
const pad = (text: string, by: string) => text.split("\n").map((l) => (l ? by + l : l)).join("\n");
const code = fc.array(fc.constantFrom("x", "  y", "", "    z"), { minLength: 1, maxLength: 3 });
const flushFence = fc.tuple(code, fc.constantFrom("", "js")).map(([lines, lang]) => `\`\`\`${lang}\n${lines.join("\n")}\n\`\`\``);
const fence = fc.tuple(indent, flushFence).map(([by, text]) => pad(text, by));
const cell = line.filter((l) => !l.includes("|"));
/** Hand-aligned: the serializer would pad these cells differently. */
const table = cell.map((l) => `| h    |   k |\n|:-----|----:|\n| ${l} |   2 |`);
const html = fc.constantFrom(
  '<img src="a.png" />', '<img src="a.png?x=1&amp;y=2" alt="r&amp;d" width="80">',
  '<iframe src="https://example.com/frame"   width="600"></iframe>',
);
const image = fc.oneof(html, fc.constantFrom("![a&b](x.png)", "![r](x.png \"t & u\")", "![p](x.png)"));
const quoted = (text: string) => text.split("\n").map((l) => (l ? `> ${l}` : ">")).join("\n");

/** Each item has its own gap before it, so one list mixes tight and loose rows. */
const { list } = fc.letrec<{ list: string; item: string }>((tie) => ({
  item: fc.oneof(
    { maxDepth: 2 },
    line,
    // A table comes last: a line written under one is another of its rows.
    fc.tuple(
      line,
      fc.array(fc.oneof(
        fc.tuple(fc.constantFrom("\n", "\n\n", "\n\n\n"), fc.oneof(tie("list"), fence)),
        // Text or HTML written tight under a nested list continues it, which a rewrite spells out.
        fc.tuple(fc.constant("\n\n"), fc.oneof(line, html)),
      // Two held lists in a row would merge and be numbered again.
      ), { maxLength: 1 }),
      fc.option(table),
    ).map(([first, held, last]) => first + held.map(([gap, block]) => gap + block).join("") + (last ? `\n\n${last}` : "")),
  ),
  list: fc.tuple(
    fc.constantFrom("- ", "* ", "1. ", "- [ ] ", "-   ", "1.  "),
    fc.array(fc.tuple(tie("item"), fc.constantFrom("\n", "\n", "\n\n", "\n\n\n")), { minLength: 1, maxLength: 3 }),
  ).map(([mark, items]) => items.map(([text, gap], index) => {
    const m = mark.startsWith("1.") ? `${index + 1}${mark.slice(1)}` : mark;
    const by = " ".repeat(mark === "- [ ] " ? 2 : m.length);
    return (index ? gap : "") + m + pad(text, by).slice(by.length);
  }).join("")),
}));

/**
 * A list with two spaces after its marker above a list the editor shows as
 * source, indented less than the first list holds (LATT-1243): written with
 * one space, the first list would take the second in.
 */
const widePair = fc.tuple(word, fc.constantFrom(["1.  ", "-"], ["-  ", "1."]), indent).map(([text, [wide, marker], by]) => {
  const lead = by.slice(0, wide!.length - 1);
  return `${wide}${text}\n\n${lead}${marker} T\n${lead}${" ".repeat(marker!.length + 1)}---\n${lead}${marker} b`;
});

// Inside a container an indented fence after a list would be part of its last item.
const plain = fc.oneof(line, list, flushFence, table, image);
/**
 * Two lists in a row read as one, which typing in it writes again numbered and
 * indented alike, and an indented block after a list is part of its last item.
 */
const listsApart = (blocks: string[]) => blocks.every((text, index) => (
  !index || !LIST.test(blocks[index - 1]!) || (!LIST.test(text) && !text.startsWith(" "))
));
const LIST = /^ *([-*]|1\.) /;
const block = fc.oneof(
  { weight: 2, arbitrary: line },
  line.map((l) => `## ${l}`),
  fence,
  { weight: 3, arbitrary: fc.tuple(indent, list).map(([by, l]) => pad(l, by)) },
  fc.oneof(line, list).map(quoted),
  { weight: 2, arbitrary: fc.array(plain, { minLength: 1, maxLength: 3 }).filter(listsApart).map((held) => `<details>\n<summary>More</summary>\n\n${held.join("\n\n")}\n\n</details>`) },
  plain.map((held) => `<Callout type="note">\n\n${held}\n\n</Callout>`),
  table,
  image,
  fc.constant("$$\nx\n$$"),
  widePair,
);

const lineEnding = fc.constantFrom("\n", "\n", "\n", "\r\n");
const fileOf = ([blocks, ending]: [string[], string]) => `${blocks.join("\n\n")}\n`.replace(/\n/g, ending);
/** Each block a blank line below the one above it, or on the very next line. */
const written = fc.tuple(block, fc.constantFrom("\n\n", "\n\n", "\n"));

const schema = engineSchema();
const shown = (file: string) => {
  const opened = openMarkdown(file, schema);
  return "unavailable" in opened ? file : semanticKey(opened.doc.children);
};

/** Nothing, or a file's header: its first block a blank line below, or tight under it. */
const header = fc.constantFrom("", "", "---\ntitle: x\n---\n\n", "---\ntitle: x\n---\n", "+++\nt = 1\n+++\n");
export const markdownFile = fc.tuple(header, fc.array(written, { minLength: 1, maxLength: 3 }).filter((parts) => listsApart(parts.map(([text]) => text))), lineEnding)
  .map(([head, parts, ending]) => {
    const joined = (tight: boolean) => `${head}${parts.map(([text, gap], index) => (index ? (tight ? gap : "\n\n") : "") + text).join("")}\n`;
    // Blocks on consecutive lines only where that reads as the same blocks: an HTML block takes a fence under it in.
    const tight = joined(true);
    return (shown(tight) === shown(joined(false)) ? tight : joined(false)).replace(/\n/g, ending);
  });

/** A list the editor shows as source wherever it stands: its item's text is a heading. */
const sourceList = fc.constantFrom(["-", "-"], ["*", "*"], ["1.", "1."], ["1)", "1)"]).map(([first, next]) => (
  `${first} T\n${" ".repeat(first!.length + 1)}---\n${next} b`
));
const aList = word.chain((text) => fc.constantFrom(`- ${text}`, `* ${text}`, `1. ${text}`, `1) ${text}`, `- [ ] ${text}`));
const between = fc.constantFrom("x", "## h", "$$\nx\n$$", "> q", "```\nx\n```");

/**
 * A block between two lists, for the edit that deletes it. One of the two may be a list shown as source; two of
 * those would have to be respelled in their own text to stay apart, so they are not put side by side.
 */
export const listSandwich = fc.tuple(
  fc.oneof(fc.tuple(aList, between, fc.oneof(aList, sourceList)), fc.tuple(sourceList, between, aList)),
  lineEnding,
).map(fileOf);

/**
 * A block above dividers, for the edit that deletes it: the file may then start with a divider, or a `+++` line,
 * and hold a second one, which is how frontmatter is spelled.
 */
export const dividerBelow = fc.tuple(
  fc.oneof(aList, word),
  fc.array(fc.constantFrom("---", " ---", "***", "+++", "x"), { minLength: 1, maxLength: 4 }),
  lineEnding,
).map(([first, rest, ending]) => [[first, ...rest], ending] as [string[], string]).map(fileOf);

/** Typed text that no generated file holds, so removing it must give the file back. */
export const TYPED = "qzj";
export const WIDTH = 120;
const PUNCTUATION = ["。", "，", "：", "）", ".", "*", "_", "`", "$", "#", "|", "&", "<", "[", "~", "-", "+", ")", "=", "\\"];
export const FORMATS = ["bold", "italic", "strike", "highlight"] as const;

export type Edit = { kind: "word" | "punctuation" | "digit" | "format" | "cut" | "drop" | "width"; at: number; pick: number };

export const edit: fc.Arbitrary<Edit> = fc.record({
  kind: fc.constantFrom<Edit["kind"]>("word", "word", "punctuation", "digit", "format", "cut", "cut", "drop", "width"),
  at: fc.nat(10_000),
  pick: fc.nat(10_000),
});

export type Edited = {
  doc: PmNode;
  /** The top-level block the edit fell in. */
  top: number;
  /** The blocks it fell in on the way down from there, outermost first. */
  path: number[];
};

/** The edited document, or null where `doc` has nothing to take the edit. */
export function applyEdit(doc: PmNode, { kind, at, pick }: Edit): Edited | null {
  if (kind === "drop") {
    if (doc.childCount < 2) return null;
    const top = at % doc.childCount;
    return { doc: doc.copy(Fragment.from(doc.children.filter((_, index) => index !== top))), top, path: [] };
  }
  const spots: { pos: number; node: PmNode; top: number }[] = [];
  doc.descendants((node, pos) => {
    const fits = kind === "width" ? node.type.name === "image" : node.isTextblock && node.type.name !== "latticeRawBlock";
    if (fits) spots.push({ pos, node, top: doc.resolve(pos).index(0) });
  });
  const spot = spots[at % spots.length];
  if (!spot) return null;
  const { pos, node, top } = spot;
  const resolved = doc.resolve(pos);
  const path = Array.from({ length: resolved.depth }, (_, depth) => resolved.index(depth + 1));
  const replace = (from: number, to: number, content: Fragment) => ({ doc: doc.replace(from, to, new Slice(content, 0, 0)), top, path });
  if (kind === "width") return replace(pos, pos + 1, Fragment.from(node.type.create({ ...node.attrs, width: WIDTH }, null, node.marks)));
  const start = pos + 1;
  const size = node.content.size;
  if (kind === "cut" || kind === "format") {
    if (!size || (kind === "format" && node.type.spec.code)) return null;
    const from = pick % size;
    const to = Math.min(size, from + 1 + (pick % 3));
    // Emptied blocks have their own tests; an empty paragraph has no Markdown.
    if (kind === "cut") {
      // Markdown has no form for a space at either end of a block or table cell.
      const left = node.content.cut(0, from).append(node.content.cut(to));
      const bare = !left.size || /^\s|\s$/.test(left.textBetween(0, left.size, "", "x"));
      return bare ? null : replace(start + from, start + to, Fragment.empty);
    }
    const mark = doc.type.schema.marks[FORMATS[at % FORMATS.length]!]!.create();
    const marked: PmNode[] = [];
    node.content.cut(from, to).forEach((child) => marked.push(child.isText && !child.marks.some((own) => own.type.name === "code") ? child.mark(mark.addToSet(child.marks)) : child));
    return replace(start + from, start + to, Fragment.from(marked));
  }
  const offset = pick % (size + 1);
  const text = kind === "word" ? TYPED : kind === "digit" ? "7" : PUNCTUATION[pick % PUNCTUATION.length]!;
  const marks = node.type.spec.code ? [] : doc.resolve(start + offset).marks();
  return replace(start + offset, start + offset, Fragment.from(doc.type.schema.text(text, marks)));
}
