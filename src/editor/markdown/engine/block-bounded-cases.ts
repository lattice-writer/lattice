/**
 * The document and the cases of the bounded checks on dragging blocks
 * (block-move.bounded.test.ts) and copying them (block-copy.bounded.test.ts):
 * one block of each kind the editor draws, its source hand-aligned the way a
 * writer leaves it, each with a word of its own, so where it went and how often
 * it occurs are read off the file alone.
 */
/* eslint-disable lingui/no-unlocalized-strings -- the Markdown of a test document, never interface text */
import type { Node as PmNode } from "@tiptap/pm/model";
import { sameListKind, type Drop } from "./block-move";
import { engineSchema } from "./engine-schema";
import { isItem, isList } from "./list-fold-model";
import { dropOptions, listRows, rootListPositions } from "./list-relocate";
import { openMarkdown } from "./markdown-document";

export const SOURCE = [
  "---",
  "title: rho",
  "---",
  "",
  "# Title here",
  "",
  "Intro paragraph with a [link](https://example.com).",
  "",
  "- alpha item",
  "  - beta nested",
  "- gamma item",
  "",
  "  gammamore continuation",
  "",
  "> quoted first",
  ">",
  "> second quoted",
  "",
  "| Name   |   Score |",
  "|:-------|--------:|",
  "| delta  |       1 |",
  "",
  '<iframe src="https://example.com/frameone"   width="600"></iframe>',
  "",
  "![epsilon](a.png)",
  "",
  "1. zeta one",
  "2. eta two",
  "",
  "- [ ] theta task",
  "",
  "```python",
  "iota = 1",
  "```",
  "",
  "Last   kappa paragraph.",
  "",
  "",
  "> sigma alone",
  "",
  "> - tau only",
  "",
  "- lambda one",
  "",
  "mu between",
  "",
  "- nu two",
  "",
  "omicron middle",
  "",
  "- [ ] pi boxed",
  "",
  "chi middle",
  "",
  "- upsilon",
  "",
  "1. psi",
  "",
  "- omega",
  "",
  "phi middle",
  "",
  "- beth",
  "",
  "gimel between",
  "",
  "* daleth",
  "",
].join("\n");

export const WORDS = ["Title", "Intro", "alpha", "beta", "gamma", "gammamore", "quoted", "second", "Name", "delta", "frameone", "epsilon", "zeta", "eta", "theta", "iota", "kappa", "sigma", "tau", "lambda", "mu", "nu", "omicron", "pi", "chi", "upsilon", "psi", "omega", "phi", "beth", "gimel", "daleth"];

const PATTERNS = WORDS.map((word) => new RegExp(`(^|[^A-Za-z])${word}(?![A-Za-z])`));
export const wordsIn = (text: string) => WORDS.filter((_word, index) => PATTERNS[index]!.test(text));
/** A line without its place: quote markers, indentation and a list marker. */
export const content = (line: string) => line.replace(/^[\s>]*(?:(?:\d+[.)]|[-*+])\s+)?/, "");
export const numbered = (line: string) => line.replace(/^([\s>]*)\d+([.)])/, "$1#$2");
const isBlank = (line: string) => /^[\s>]*$/.test(line);
export const written = (text: string) => text.split(/\r?\n/).filter((line) => !isBlank(line));
/** The blank lines under each written line. */
export const gaps = (text: string) => {
  const under: string[] = [];
  for (const line of text.split(/\r?\n/)) {
    if (!isBlank(line)) under.push("");
    else if (under.length) under[under.length - 1] += `${line}\n`;
  }
  return under;
};

export const open = (source: string) => {
  const opened = openMarkdown(source, engineSchema());
  if ("unavailable" in opened) throw new Error(opened.unavailable);
  return opened;
};

/** Every block and item a drag can pick up. */
export function movable(doc: PmNode): number[] {
  const found: number[] = [];
  doc.descendants((node, pos, parent, index) => {
    if (isItem(node)) found.push(pos);
    else if (node.isBlock && parent && (parent.type.name === "doc" || parent.type.name === "blockquote" || (isItem(parent) && index > 0))) found.push(pos);
    return node.isBlock && !node.isTextblock && node.type.name !== "table";
  });
  return found;
}

/** Every place a drag may drop it, as drop-slots.ts offers them, without their places on screen. */
export function drops(doc: PmNode, position: number): Drop[] {
  const node = doc.nodeAt(position)!;
  const list = isItem(node) ? doc.resolve(position).parent : isList(node) ? node : null;
  const lists = !!list;
  const end = position + node.nodeSize;
  const found: Drop[] = [];
  const walk = (parent: PmNode, start: number) => {
    let at = start;
    for (let index = 0; index <= parent.childCount; index += 1) {
      const before = index > 0 ? parent.child(index - 1) : null;
      const after = index < parent.childCount ? parent.child(index) : null;
      const beside = !!list && [before, after].some((other) => other && isList(other) && sameListKind(other, list));
      if ((!isItem(parent) || (index > 0 && !lists)) && !beside && !(at > position && at < end)) found.push({ kind: "gap", pos: at });
      if (after && !isList(parent) && !after.isTextblock && after.type.name !== "table" && !(at >= position && at < end)) walk(after, at + 1);
      if (after && isList(parent) && !(at >= position && at < end)) walk(after, at + 1);
      at += after?.nodeSize ?? 0;
    }
  };
  walk(doc, 0);
  if (lists) {
    for (const root of rootListPositions(doc)) {
      for (const boundary of dropOptions(listRows(doc, root), { from: position, to: end })) found.push(...boundary.levels.map((level) => level.destination));
    }
  }
  return found;
}
