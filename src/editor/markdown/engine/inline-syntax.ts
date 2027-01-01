/**
 * Inline syntax the visual engine reads on top of CommonMark and GFM (spec
 * R-FMT-1, R-INL-1, R-INL-6, R-INL-7):
 *
 * - `==highlight==`, as the selection toolbar writes it;
 * - `<u>underline</u>`, the HTML pair that renders as underline everywhere;
 * - bare `<kbd>`, `<sub>`, `<sup>`, `<mark>` and `<small>` pairs;
 * - `[[Page]]` and `[[Page#heading-slug]]` wiki links;
 * - links to a paper in the project library, which edit as citation chips.
 *
 * CommonMark reads the first three as text or inline HTML, so they are found
 * in the parsed phrasing afterwards, and only where the source spells them
 * literally: an escaped `\==` or `\[\[` stays text.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { PhrasingContent } from "mdast";
import { closeColorSpan, spanColor } from "./inline-color";
import { alignTextSource } from "./text-source-alignment";

type Position = { start: { offset?: number }; end: { offset?: number } };
/** Phrasing as parsed, plus this module's own node kinds. */
export type Phrasing = { type: string; value?: string; children?: Phrasing[]; position?: Position; [key: string]: unknown };

const at = (start: number, end: number): Position => ({ start: { offset: start }, end: { offset: end } });
const startOf = (node: Phrasing) => node.position?.start.offset;
const endOf = (node: Phrasing) => node.position?.end.offset;

/** A library paper's reading file, as a citation links it (R-FMT-17, §11.10). */
export const PAPER_HREF = /^(?:\.\.\/)*\.research\/papers\/[^/\s]+\/(?:paper|blog)\.md$/;

/**
 * The phrasing of one parent, with highlight, underline and wiki links
 * recognized. Nested phrasing is extended when the reader reaches it.
 */
export function extendPhrasing(children: PhrasingContent[], source: string, textColors = false): PhrasingContent[] {
  let nodes = children as unknown as Phrasing[];
  if (textColors) nodes = colorSpans(nodes);
  nodes = htmlTags(nodes);
  nodes = underlines(nodes);
  nodes = nodes.flatMap((node) => splitLines(node, source));
  nodes = nodes.flatMap((node) => splitWrittenApart(node, source));
  nodes = wikiLinks(nodes, source);
  nodes = highlights(nodes, source);
  return mergeText(nodes) as unknown as PhrasingContent[];
}

/** Pair every span, including unsupported ones, so an inner close never consumes its parent. */
export function colorSpans(nodes: Phrasing[], onPair?: (open: Phrasing, close: Phrasing) => void): Phrasing[] {
  const result: Phrasing[] = [];
  const opens: number[] = [];
  for (const node of nodes) {
    const tag = node.type === "html" ? node.value ?? "" : "";
    if (/^<span(?=[\s/>])/i.test(tag) && !/\/>$/.test(tag)) opens.push(result.length);
    if (closeColorSpan.test(tag)) {
      const index = opens.pop();
      if (index != null && index + 1 < result.length) {
        const opener = result[index]!;
        const color = spanColor(opener.value ?? "");
        if (color) {
          onPair?.(opener, node);
          const children = result.splice(index + 1);
          result[index] = { type: "latticeColor", color, openTag: opener.value, closeTag: tag, children };
          continue;
        }
      }
    }
    result.push(node);
  }
  return result;
}

/** The inline HTML elements read as formatting when written bare, with no attributes. */
export const INLINE_HTML_TAGS: ReadonlySet<string> = new Set(["kbd", "sub", "sup", "mark", "small"]);
const OPEN_HTML_TAG = /^<(kbd|sub|sup|mark|small)>$/i;
const CLOSE_HTML_TAG = /^<\/(kbd|sub|sup|mark|small)>$/i;

/**
 * Pair each bare `<kbd>`, `<sub>`, `<sup>`, `<mark>` or `<small>` with the
 * close of the same name that follows it among one parent's children. A tag
 * whose partner is missing, misnested or wraps nothing stays raw HTML, so the
 * source is never rewritten. Like `colorSpans`, `onPair` sees each pair's tags.
 */
export function htmlTags(nodes: Phrasing[], onPair?: (open: Phrasing, close: Phrasing) => void): Phrasing[] {
  const result: Phrasing[] = [];
  const opens: { index: number; name: string }[] = [];
  for (const node of nodes) {
    const tag = node.type === "html" ? node.value ?? "" : "";
    const open = OPEN_HTML_TAG.exec(tag);
    if (open) opens.push({ index: result.length, name: open[1]!.toLowerCase() });
    const close = CLOSE_HTML_TAG.exec(tag);
    const top = opens[opens.length - 1];
    if (close && top?.name === close[1]!.toLowerCase() && top.index + 1 < result.length) {
      opens.pop();
      const opener = result[top.index]!;
      onPair?.(opener, node);
      const children = result.splice(top.index + 1);
      const from = startOf(opener);
      const to = endOf(node);
      result[top.index] = {
        type: "latticeHtmlTag", tag: top.name, openTag: opener.value, closeTag: tag, children,
        position: from != null && to != null ? at(from, to) : undefined,
      };
      continue;
    }
    result.push(node);
  }
  return result;
}

/** A text node whose source is exactly its value: no escapes or references to misplace offsets. */
function literalText(node: Phrasing, source: string): boolean {
  const from = startOf(node);
  const to = endOf(node);
  return node.type === "text" && from != null && to != null && source.slice(from, to) === node.value;
}

const textPiece = (value: string, start: number): Phrasing => ({ type: "text", value, position: at(start, start + value.length) });

/**
 * A text node apart at its line breaks, so each line is still literal text
 * where the source holds more than the break: a quote's `>`, an item's indent.
 * `mergeText` joins the pieces again.
 */
function splitLines(node: Phrasing, source: string): Phrasing[] {
  const from = startOf(node);
  const to = endOf(node);
  if (node.type !== "text" || from == null || to == null || !node.value!.includes("\n")) return [node];
  const written = source.slice(from, to);
  const lines = alignTextSource(node.value!, written);
  if (!lines) return [node];
  const values = node.value!.split("\n");
  const result: Phrasing[] = [];
  let newline = -1;
  let end = 0;
  lines.forEach((line, index) => {
    newline = written.indexOf("\n", newline + 1);
    const start = index ? written.lastIndexOf(line, (newline < 0 ? written.length : newline) - line.length) : 0;
    if (index) result.push({ type: "text", value: "\n", position: at(from + end, from + start) });
    end = start + line.length;
    result.push({ type: "text", value: values[index]!, position: at(from + start, from + end) });
  });
  return result;
}

/** A character escaped with a backslash, or written as a hex character reference. */
const WRITTEN_APART = /(\\[!-/:-@[-`{-~]|&#x[0-9A-F]{1,6};)/;

/**
 * A text node apart at its escapes and references, which the writer puts
 * beside a formatting run and wherever a character could be misread, so the
 * words around one are still literal text.
 */
function splitWrittenApart(node: Phrasing, source: string): Phrasing[] {
  const from = startOf(node);
  const to = endOf(node);
  if (node.type !== "text" || from == null || to == null) return [node];
  const parts = source.slice(from, to).split(WRITTEN_APART);
  if (parts.length === 1) return [node];
  const values = parts.map((part, index) => {
    if (!(index % 2)) return part;
    if (part.startsWith("\\")) return part.slice(1);
    const code = Number.parseInt(part.slice(3, -1), 16);
    return code <= 0x10ffff ? String.fromCodePoint(code) : part;
  });
  if (values.join("") !== node.value) return [node];
  let offset = from;
  return values.flatMap((value, index) => {
    const start = offset;
    offset += parts[index]!.length;
    return value ? [{ type: "text", value, position: at(start, offset) }] : [];
  });
}

/** `<u>` … `</u>` among one parent's children becomes an underline around them. */
function underlines(nodes: Phrasing[]): Phrasing[] {
  const result: Phrasing[] = [];
  for (let index = 0; index < nodes.length; index += 1) {
    const node = nodes[index]!;
    if (node.type === "html" && /^<u>$/i.test(node.value ?? "")) {
      const close = nodes.findIndex((candidate, position) => position > index && candidate.type === "html" && /^<\/u>$/i.test(candidate.value ?? ""));
      if (close > index + 1) {
        const from = startOf(node);
        const to = endOf(nodes[close]!);
        result.push({ type: "latticeUnderline", children: nodes.slice(index + 1, close), position: from != null && to != null ? at(from, to) : undefined });
        index = close;
        continue;
      }
    }
    result.push(node);
  }
  return result;
}

const WIKI = /\[\[([^[\]\n|]+)\]\]/g;

/** `[[Page]]` in literal text becomes a wiki link. */
function wikiLinks(nodes: Phrasing[], source: string): Phrasing[] {
  const result: Phrasing[] = [];
  for (const node of nodes) {
    if (!literalText(node, source) || !node.value!.includes("[[")) {
      result.push(node);
      continue;
    }
    const value = node.value!;
    const base = startOf(node)!;
    let cursor = 0;
    for (const match of value.matchAll(WIKI)) {
      const target = match[1]!.trim();
      if (!target) continue;
      if (match.index > cursor) result.push(textPiece(value.slice(cursor, match.index), base + cursor));
      result.push({ type: "latticeWiki", target, value: match[0], position: at(base + match.index, base + match.index + match[0].length) });
      cursor = match.index + match[0].length;
    }
    if (cursor < value.length) result.push(cursor ? textPiece(value.slice(cursor), base + cursor) : node);
  }
  return result;
}

type Token = { node: Phrasing } | { delimiter: number; before: string; after: string };

/**
 * The character a neighbouring node puts against a delimiter: its own where it
 * is literal text. An escape or reference is not a space, even one that spells
 * a space, as CommonMark reads it beside `**`.
 */
function beside(node: Phrasing | undefined, end: 0 | -1, source: string): string {
  if (!node) return "";
  // A line break is one whatever the next line's prefix; one written as a reference has no newline here.
  if (node.value === "\n" && source.slice(startOf(node), endOf(node)).includes("\n")) return "\n";
  return (literalText(node, source) ? Array.from(node.value!).at(end) : undefined) ?? "x";
}

/**
 * `==text==` becomes a highlight: an opening `==` followed by a non-space, a
 * closing one after a non-space, neither part of a longer run of `=`.
 */
function highlights(nodes: Phrasing[], source: string): Phrasing[] {
  if (!nodes.some((node) => literalText(node, source) && node.value!.includes("=="))) return nodes;
  const tokens: Token[] = [];
  nodes.forEach((node, index) => {
    if (!literalText(node, source) || !node.value!.includes("==")) {
      tokens.push({ node });
      return;
    }
    const value = node.value!;
    const base = startOf(node)!;
    let cursor = 0;
    for (const match of value.matchAll(/=+/g)) {
      if (match[0].length !== 2) continue;
      if (match.index > cursor) tokens.push({ node: textPiece(value.slice(cursor, match.index), base + cursor) });
      const before = match.index > 0 ? value[match.index - 1]! : beside(nodes[index - 1], -1, source);
      const afterIndex = match.index + 2;
      const after = afterIndex < value.length ? value[afterIndex]! : beside(nodes[index + 1], 0, source);
      tokens.push({ delimiter: base + match.index, before, after });
      cursor = afterIndex;
    }
    if (cursor < value.length) tokens.push({ node: textPiece(value.slice(cursor), base + cursor) });
  });
  const result: Phrasing[] = [];
  let opener = -1;
  const flush = (upTo: number, from: number) => {
    for (let index = from; index < upTo; index += 1) {
      const token = tokens[index]!;
      result.push("node" in token ? token.node : textPiece("==", token.delimiter));
    }
  };
  let emitted = 0;
  tokens.forEach((token, index) => {
    if ("node" in token) return;
    const opens = token.after !== "" && !/\s/.test(token.after);
    const closes = token.before !== "" && !/\s/.test(token.before);
    if (opener >= 0 && closes && index > opener + 1) {
      flush(opener, emitted);
      const open = tokens[opener] as { delimiter: number };
      const inner: Phrasing[] = [];
      for (let position = opener + 1; position < index; position += 1) {
        const item = tokens[position]!;
        inner.push("node" in item ? item.node : textPiece("==", item.delimiter));
      }
      result.push({ type: "latticeHighlight", children: inner, position: at(open.delimiter, token.delimiter + 2) });
      emitted = index + 1;
      opener = -1;
    } else if (opens) {
      opener = index;
    }
  });
  flush(tokens.length, emitted);
  return mergeText(result);
}

/** Adjacent text pieces read as one text node, as the parser gives them. */
function mergeText(nodes: Phrasing[]): Phrasing[] {
  const result: Phrasing[] = [];
  for (const node of nodes) {
    const previous = result[result.length - 1];
    if (previous?.type === "text" && node.type === "text" && endOf(previous) === startOf(node)) {
      result[result.length - 1] = { ...previous, value: `${previous.value}${node.value}`, position: at(startOf(previous)!, endOf(node)!) };
    } else {
      result.push(node);
    }
  }
  return result;
}
