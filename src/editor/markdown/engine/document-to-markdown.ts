/**
 * ProseMirror → mdast for the visual engine's serializer. Style attributes
 * travel on `data.lattice` so the literal serializer can write each node the
 * way it was authored.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Mark as PmMark, Node as PmNode } from "@tiptap/pm/model";
import { TableMap } from "@tiptap/pm/tables";
import type { Root } from "mdast";
import type { KeptSource } from "./columns-kept";
import { CELL_CLOSE, cellOpen } from "./columns-source";
import { closeColorSpan, foregroundColor, spanColor } from "./inline-color";
import { parseMarkdownTree, stringifyMarkdownTree, UPPERCASE_CHECK, type LatticeNodeStyle } from "./markdown-syntax";
import { imageKey, writeImageTag } from "./html-image";
import { INLINE_HTML_TAGS } from "./inline-syntax";
import { parseRow } from "./media-row";
import { changes } from "./authored-bytes";
import { citationKey, displayMathTex, SINGLE_LINE_DISPLAY } from "./markdown-to-document";
import { writeOpenTag, type ComponentProp } from "./mdx-components";
import { lostAtLineEnd, semanticKey } from "./semantic-key";
import { inferPaperSpans, sameSpans, writeLayoutMarker, type Span } from "./table-spans";
import { escapedOffsets } from "./text-source-alignment";

/** A minimal mdast node shape; see the note on `Positioned` in markdown-to-document. */
export type MdNode = { type: string; children?: MdNode[]; value?: string; data?: { lattice?: LatticeNodeStyle; kept?: MdNode }; [key: string]: unknown };

export type SerializeOptions = {
  paperSpans?: boolean;
  /** False uses lists' `spread` alone and flush-left fences when authored spacing changes the grouping. */
  authoredSpacing?: boolean;
  /** An edited component's body with its unchanged blocks in their own bytes, or null where it cannot be written so. */
  keptBody?: (component: PmNode) => string | null;
  /** Write every column from its blocks, so two spellings differ only where the blocks do (authored-bytes.ts). */
  freshColumns?: boolean;
  /** A fence spliced in place, or the bytes of a block beside a move into or out of a column. */
  kept?: KeptSource;
  /** The lists the file already holds: where a list is added beside one of them, the added one takes another marker. */
  held?: readonly PmNode[];
};

const styled = (node: MdNode, style: LatticeNodeStyle): MdNode => ({ ...node, data: { lattice: style } });

/** A developer-facing refusal: malformed spans are never written (R-FMT-11). */
// eslint-disable-next-line lingui/no-unlocalized-strings -- an exception message, not interface copy
const MALFORMED_SPANS = "Cannot serialize malformed table spans";

/** Top-level nodes as an mdast root. Empty paragraphs have no Markdown and are dropped. */
export function documentToMarkdownTree(nodes: readonly PmNode[], options: SerializeOptions = {}): MdNode {
  return { type: "root", children: blocks(nodes, options) };
}

/** `head` is a list item's first line, which stays a paragraph: the item's box is written only before one. */
function blocks(nodes: readonly PmNode[], options: SerializeOptions, head?: PmNode | null): MdNode[] {
  const written = nodes.filter((node) => !(node.type.name === "paragraph" && node.childCount === 0));
  return keepSourceListsApart(written, written.map((node) => {
    const source = node === head ? null : options.kept?.(node) ?? null;
    if (source === null) return block(node, options);
    // Written as `html` so its bytes go out untouched; the blank lines around it are still those of what it is.
    return spaced(node, { type: "html", value: source, data: { kept: block(node, { ...options, kept: undefined }) } }, options);
  }), options.held);
}

/** The marker a list is written with unless the list above takes it. */
const listMarker = (node: PmNode) => String(node.type.name === "orderedList" ? node.attrs.delimiter ?? "." : node.attrs.bullet ?? "-");

/**
 * A list shown as source holds its indent and markers in its own text, so only
 * the list beside it can be written to stay apart. Where a deletion made them
 * neighbours, that one takes another bullet or number delimiter, or the two
 * would read as one list. The last item of a list above a source list must also
 * hold more than its indent, or the source list would read as its child.
 *
 * A list added beside one the file holds likewise takes the other marker
 * itself: the writer would change the second of the two, rewriting a list
 * nothing was typed in.
 */
function keepSourceListsApart(nodes: readonly PmNode[], trees: MdNode[], held?: readonly PmNode[]): MdNode[] {
  // By content: a component's body is read again, so its lists are not the editor's own nodes.
  const holds = (node: PmNode) => Boolean(held?.some((other) => other.eq(node)));
  let previous: string | undefined;
  nodes.forEach((node, index) => {
    const tree = trees[index]!;
    if (node.type.name === "latticeRawBlock") {
      const indent = /^( +)(?:[-+*]|\d{1,9}[.)])(?=\s|$)/.exec(node.textContent)?.[1];
      const last = trees[index - 1]?.type === "list" ? trees[index - 1]!.children?.at(-1) : undefined;
      if (indent && last) last.data = { ...last.data, lattice: { ...last.data?.lattice, contentColumn: indent.length + 1 } };
    }
    if (tree.type !== "list") {
      previous = undefined;
      return;
    }
    const style = tree.data?.lattice;
    const own = (tree.ordered ? style?.delimiter : style?.bullet) ?? (tree.ordered ? "." : "-");
    const beside = [sourceListMarker(nodes[index - 1], -1), sourceListMarker(nodes[index + 1], 0)];
    if (held && !holds(node)) {
      for (const side of [index - 1, index + 1]) {
        const other = nodes[side];
        if (other && holds(other) && trees[side]!.type === "list" && trees[side]!.ordered === tree.ordered) beside.push(listMarker(other));
      }
    }
    if (!beside.includes(own)) {
      previous = own;
      return;
    }
    // Nor the marker of a list above, which the writer would swap for one of its own choosing.
    previous = (tree.ordered ? [".", ")"] : ["-", "*", "+"]).find((marker) => marker !== previous && !beside.includes(marker));
    tree.data = { ...tree.data, lattice: { ...style, apart: previous } };
  });
  return trees;
}

/** The bullet or number delimiter of the list a source block starts (`at` 0) or ends (-1) with. */
function sourceListMarker(node: PmNode | undefined, at: 0 | -1): string | undefined {
  if (node?.type.name !== "latticeRawBlock") return undefined;
  const list = parseMarkdownTree(node.textContent).children.at(at);
  if (list?.type !== "list") return undefined;
  return /^\s*(?:\d{1,9})?([-+*.)])/.exec(node.textContent.slice(list.children[0]!.position!.start.offset))?.[1];
}

function block(node: PmNode, options: SerializeOptions): MdNode {
  return spaced(node, unspacedBlock(node, options), options);
}

function spaced(node: PmNode, written: MdNode, options: SerializeOptions): MdNode {
  const blankBefore = node.attrs.blankBefore as boolean | null;
  if (blankBefore == null || options.authoredSpacing === false) return written;
  return { ...written, data: { ...written.data, lattice: { ...written.data?.lattice, blankBefore } } };
}

function unspacedBlock(node: PmNode, options: SerializeOptions): MdNode {
  const attrs = node.attrs as Record<string, unknown>;
  switch (node.type.name) {
    case "paragraph": {
      // A whole-paragraph `\[…\]` formula whose edit no longer fits one line stays display math.
      const only = node.childCount === 1 ? node.firstChild! : null;
      if (only?.type.name === "latticeMath" && SINGLE_LINE_DISPLAY.test(String(only.attrs.source)) && formulaSource(only.attrs, String(only.attrs.tex ?? "")) === undefined) {
        return { type: "math", meta: null, value: String(only.attrs.tex ?? "") };
      }
      return { type: "paragraph", children: phrasing(node) };
    }
    case "heading":
      return styled({ type: "heading", depth: attrs.level, children: phrasing(node) }, { setext: Boolean(attrs.setext) });
    case "blockquote":
      return { type: "blockquote", children: blocks(node.children, options) };
    case "bulletList":
    case "taskList":
      return styled(
        { type: "list", ordered: false, start: null, spread: Boolean(attrs.spread), children: node.children.map((item) => spaced(item, listItem(item, options), options)) },
        { bullet: String(attrs.bullet ?? "-") },
      );
    case "orderedList":
      return styled(
        { type: "list", ordered: true, start: attrs.start ?? 1, spread: Boolean(attrs.spread), children: node.children.map((item) => spaced(item, listItem(item, options), options)) },
        { delimiter: String(attrs.delimiter ?? "."), incrementListMarker: attrs.incrementListMarker !== false },
      );
    case "codeBlock":
      return styled(
        { type: "code", lang: attrs.language || null, meta: attrs.meta || null, value: node.textContent },
        {
          fence: (attrs.fence as string | null) ?? undefined,
          closeFence: (attrs.closeFence as string | null) ?? undefined,
          // After a deletion an indented fence can read as part of the preceding list.
          fenceIndent: options.authoredSpacing === false ? undefined : String(attrs.fenceIndent ?? ""),
          indented: Boolean(attrs.indented),
        },
      );
    case "horizontalRule":
      return styled({ type: "thematicBreak" }, { markup: (attrs.markup as string | null) ?? undefined });
    case "table":
      return table(node, options);
    case "latticeMathBlock": {
      const tex = String(attrs.tex ?? "");
      return styled({ type: "math", meta: attrs.meta || null, value: tex }, { source: formulaSource(attrs, tex) });
    }
    case "latticeComponent":
      return component(node, options);
    case "latticeColumns":
      return { type: "latticeColumns", children: node.children.map((cell) => column(cell, options)) };
    case "latticeFootnote": {
      const label = String(attrs.label ?? "");
      return { type: "footnoteDefinition", identifier: label.toLowerCase(), label, children: blocks(node.children, options) };
    }
    default:
      // A row of pictures is read from a paragraph, and written as one so it keeps a blank line after text.
      if (node.type.name === "latticeRawBlock" && parseRow(node.textContent)) return { type: "paragraph", children: [{ type: "latticeRaw", value: node.textContent }] };
      // Raw blocks, and defensively anything unknown: its text is its Markdown.
      return { type: "html", value: node.textContent };
  }
}

function listItem(node: PmNode, options: SerializeOptions): MdNode {
  const children = blocks(node.children, options, node.firstChild);
  if (node.type.name !== "taskItem") return { type: "listItem", spread: Boolean(node.attrs.spread), checked: null, children };
  const uppercase = node.attrs.marker === UPPERCASE_CHECK && node.attrs.checked;
  if (node.firstChild?.childCount === 0) {
    // A task item with no text has no GFM spelling: its box is written alone on
    // the item's line, verbatim in both modes, and read back as an empty task
    // item (markdown-to-document's loneBox).
    const box = `[${node.attrs.checked ? (uppercase ? UPPERCASE_CHECK : "x") : " "}]`;
    const head: MdNode = { type: "paragraph", children: [{ type: "latticeRaw", value: box }] };
    return { type: "listItem", spread: Boolean(node.attrs.spread), checked: null, children: [head, ...children] };
  }
  const item: MdNode = { type: "listItem", spread: Boolean(node.attrs.spread), checked: Boolean(node.attrs.checked), children };
  return uppercase ? styled(item, { marker: UPPERCASE_CHECK }) : item;
}

/** Whether a formula's authored source (with its delimiters) still spells `tex`. */
function mathSourceMatches(source: string, tex: string): boolean {
  const match = source.match(/^(\$+)([\s\S]*)\1$/) ?? source.match(/^\\\(([\s\S]*)\\\)$/) ?? source.match(/^\\\[([\s\S]*)\\\]$/);
  if (!match) return false;
  const body = match.length === 3 ? match[2]! : match[1]!;
  return body === tex || body.replace(/^\n/, "").replace(/\n$/, "") === tex || body.replace(/^[ \t]*\n/, "").replace(/\n[ \t]*$/, "") === tex;
}

/**
 * The source to write a formula with: its authored source while it still
 * spells `tex`; after an edit, a display formula written with `\[`/`\]` keeps
 * those delimiters when the new TeX still reads back there. Otherwise nothing,
 * so the stock form is written: `$…$` inline, `$$…$$` display (R-FMT-12).
 */
export function formulaSource(attrs: Record<string, unknown>, tex: string): string | undefined {
  const source = attrs.source;
  if (typeof source !== "string") return undefined;
  if (mathSourceMatches(source, tex)) return source;
  if (SINGLE_LINE_DISPLAY.test(source)) {
    const edited = `\\[${tex}\\]`;
    return SINGLE_LINE_DISPLAY.exec(edited)?.[1] === tex ? edited : undefined;
  }
  if (!/^ {0,3}\\\[[ \t]*\n/.test(source)) return undefined;
  const edited = `\\[\n${tex}\n\\]`;
  return displayMathTex(edited) === tex ? edited : undefined;
}

/**
 * A component as one flow node for the `latticeComponent` handler: the exact
 * opening tag while its properties are unchanged, the exact body while its
 * meaning is unchanged, and the exact legacy fence while nothing changed. An
 * edited body keeps the bytes of the blocks the edit left alone (`keptBody`).
 */
function component(node: PmNode, options: SerializeOptions): MdNode {
  const attrs = node.attrs as Record<string, unknown>;
  const name = String(attrs.name);
  const props = (attrs.props ?? []) as ComponentProp[];
  const propsUnchanged = attrs.propsKey === JSON.stringify(props);
  const bodyUnchanged = attrs.bodyKey != null && attrs.bodyKey === semanticKey(node.children);
  if (propsUnchanged && bodyUnchanged && typeof attrs.legacy === "string") return { type: "latticeRaw", value: attrs.legacy, flow: true };
  const openTag = propsUnchanged && typeof attrs.openTag === "string" ? attrs.openTag : writeOpenTag(name, props);
  const closeTag = typeof attrs.closeTag === "string" ? attrs.closeTag : `</${name}>`;
  const inner = typeof attrs.inner === "string" ? attrs.inner : null;
  const kept = bodyUnchanged ? inner : options.keptBody?.(node) ?? null;
  if (kept != null) return { type: "latticeComponent", open: openTag, close: closeTag, inner: kept };
  const lead = inner?.match(/^[ \t]*\n(?:[ \t]*\n)?/)?.[0] ?? "\n\n";
  const trail = inner?.match(/\n(?:[ \t]*\n)?[ \t]*$/)?.[0] ?? "\n\n";
  return { type: "latticeComponent", open: openTag, close: closeTag, lead, trail, children: blocks(node.children, options) };
}

/** One column as a cell of the row's table: its exact body while that still means the same. */
function column(node: PmNode, options: SerializeOptions): MdNode {
  const tags = { type: "latticeComponent", open: cellOpen(Number(node.attrs.width)), close: CELL_CLOSE };
  const inner = node.attrs.inner as string | null;
  if (!options.freshColumns && inner != null && node.attrs.bodyKey === semanticKey(node.children)) return { ...tags, inner };
  return { ...tags, lead: "\n\n", trail: "\n\n", children: blocks(node.children, options) };
}

/**
 * A table with its merged cells written out: every grid slot a span covers
 * repeats the origin cell, and the spans go into a layout comment above the
 * table unless they are exactly what paper inference would read back
 * (R-FMT-10, R-FMT-13).
 */
function table(node: PmNode, options: SerializeOptions): MdNode {
  let map: TableMap;
  try {
    map = TableMap.get(node);
  } catch {
    throw new Error(MALFORMED_SPANS);
  }
  if (map.problems?.length) throw new Error(MALFORMED_SPANS);
  const spans: Span[] = [];
  const slots: PmNode[][] = [];
  const seen = new Set<number>();
  for (let row = 0; row < map.height; row += 1) {
    const cells: PmNode[] = [];
    for (let col = 0; col < map.width; col += 1) {
      const position = map.map[row * map.width + col]!;
      const cell = node.nodeAt(position)!;
      cells.push(cell);
      if (seen.has(position)) continue;
      seen.add(position);
      const rowspan = Number(cell.attrs.rowspan ?? 1);
      const colspan = Number(cell.attrs.colspan ?? 1);
      if (rowspan > 1 || colspan > 1) spans.push([row, col, rowspan, colspan]);
    }
    slots.push(cells);
  }
  const keys = slots.map((cells) => cells.map((cell) => (cell.firstChild?.childCount ? semanticKey([cell.firstChild]) : "")));
  const inferred = options.paperSpans ? inferPaperSpans(keys) : [];
  const layout = node.attrs.layout as string | null;
  let marker: string | undefined;
  if (spans.length) {
    if (layout === "explicit" || !options.paperSpans || !sameSpans(inferred, spans)) marker = writeLayoutMarker(spans);
  } else if (layout === "explicit" || inferred.length) {
    marker = writeLayoutMarker([]);
  }
  return styled({
    type: "table",
    align: node.attrs.align ?? null,
    children: slots.map((cells) => ({
      type: "tableRow",
      children: cells.map((cell) => ({ type: "tableCell", children: cell.firstChild ? phrasing(cell.firstChild) : [] })),
    })),
  }, { layoutMarker: marker });
}

/** One inline node flattened: its mdast form, its formatting marks, and its authored-source mark. */
type Leaf = { node: MdNode; marks: readonly PmMark[]; source?: PmMark };

/** Inline content: flatten to leaves carrying their marks, then nest marks back into mdast parents. */
function phrasing(parent: PmNode): MdNode[] {
  // A backslash written for a break that ends the line would read back as text.
  let end = parent.content.size;
  while (end) {
    const last = parent.childBefore(end).node!;
    if (!lostAtLineEnd(last.type.name, last.attrs.markup, last.text, last.marks.map((mark) => mark.type.name))) break;
    end -= last.nodeSize;
  }
  return nest(collapseSourceRuns(trimLineEnd(leaves(parent.cut(0, end)))), []);
}

/**
 * Whitespace typed at the end of a block has no Markdown form (a parser drops
 * it), so it is not written rather than escaped as `&#x20;` (spec R-ELIG-2).
 */
function trimLineEnd(input: Leaf[]): Leaf[] {
  const last = input[input.length - 1];
  if (!last || last.source || last.node.type !== "text" || last.marks.some((mark) => mark.type.name === "latticeColor" || mark.type.name === "latticeHtmlTag")) return input;
  const value = String(last.node.value).replace(/[ \t]+$/, "");
  const trimmed: Leaf = { ...last, node: { type: "text", value, data: { lattice: { pieces: [{ value }] } } } };
  return value ? [...input.slice(0, -1), trimmed] : input.slice(0, -1);
}

const FORMAT_MARKS = new Set(["bold", "italic", "strike", "link", "highlight", "underline", "latticeColor", "latticeHtmlTag"]);

function leaves(parent: PmNode): Leaf[] {
  const result: Leaf[] = [];
  parent.forEach((child) => {
    const marks = child.marks.filter((mark) => FORMAT_MARKS.has(mark.type.name));
    const source = child.marks.find((mark) => mark.type.name === "latticeSource");
    const attrs = child.attrs as Record<string, unknown>;
    let node: MdNode;
    switch (child.type.name) {
      case "text":
        node = child.marks.some((mark) => mark.type.name === "code")
          ? { type: "inlineCode", value: child.text ?? "" }
          : { type: "text", value: child.text ?? "", data: { lattice: { pieces: [{ value: child.text ?? "" }] } } };
        break;
      case "latticeSoftBreak":
        node = { type: "text", value: "\n", data: { lattice: { pieces: [{ value: "\n" }] } } };
        break;
      case "hardBreak":
        node = styled({ type: "break" }, { markup: (attrs.markup as string | null) ?? undefined });
        break;
      case "image":
        node = image(attrs);
        break;
      case "latticeMath": {
        const tex = String(attrs.tex ?? "");
        node = styled({ type: "inlineMath", value: tex }, { source: formulaSource(attrs, tex) });
        break;
      }
      case "latticeWikiLink": {
        const target = String(attrs.target ?? "");
        node = { type: "latticeRaw", value: typeof attrs.source === "string" && attrs.sourceKey === target ? attrs.source : `[[${target}]]` };
        break;
      }
      case "latticeCitation": {
        const label = String(attrs.label ?? "");
        const href = String(attrs.href ?? "");
        node = typeof attrs.source === "string" && attrs.sourceKey === citationKey(label, href)
          ? { type: "latticeRaw", value: attrs.source }
          : { type: "link", url: href, title: null, children: [{ type: "text", value: label }] };
        break;
      }
      case "latticeFootnoteReference": {
        const label = String(attrs.label ?? "");
        node = { type: "footnoteReference", identifier: label.toLowerCase(), label };
        break;
      }
      default:
        node = { type: "latticeRaw", value: String(attrs.source ?? child.textContent) };
    }
    result.push({ node, marks, source: node.type === "text" ? source : undefined });
  });
  return result;
}

/**
 * An image: its authored source while it still reads the same, else an HTML
 * `<img>` once it has a width or alignment (or was written as HTML), else a
 * Markdown image.
 */
function image(attrs: Record<string, unknown>): MdNode {
  if (typeof attrs.source === "string" && attrs.sourceKey === imageKey(attrs)) return { type: "latticeRaw", value: attrs.source };
  const width = typeof attrs.width === "number" && attrs.width > 0 ? Math.round(attrs.width)
    : typeof attrs.width === "string" && attrs.width.endsWith("%") ? attrs.width : null;
  if (!attrs.html && width == null && !attrs.align) {
    return { type: "image", url: attrs.src ?? "", alt: attrs.alt ?? "", title: attrs.title ?? null };
  }
  const props: ComponentProp[] = [{ name: "src", kind: "string", value: String(attrs.src ?? "") }];
  if (attrs.alt) props.push({ name: "alt", kind: "string", value: String(attrs.alt) });
  if (attrs.title) props.push({ name: "title", kind: "string", value: String(attrs.title) });
  if (width != null) props.push(typeof width === "number" ? { name: "width", kind: "number", value: width } : { name: "width", kind: "string", value: width });
  if (attrs.align) props.push({ name: "align", kind: "string", value: String(attrs.align) });
  return { type: "latticeRaw", value: writeImageTag(props) };
}

/** An image node as the file would write it now, which is not `attrs.source` once it is resized, aligned or re-pathed. */
export function imageSource(attrs: Record<string, unknown>): string {
  const node = image(attrs);
  if (node.type === "latticeRaw") return String(node.value);
  const tree: MdNode = { type: "root", children: [{ type: "paragraph", children: [node] }] };
  return stringifyMarkdownTree(tree as unknown as Root, "literal");
}

/**
 * How a run that read `was`, written as `source`, is written now that it reads
 * `now`: what no edit touched keeps its escapes and references. The mark holds
 * the run as opened, so several edits, saved in turn, may stand in one run.
 */
function editedPieces(was: string, source: string, now: string): { value: string; source?: string }[] {
  if (now === was) return [{ value: now, source }];
  const offsets = escapedOffsets(was, source);
  if (!offsets) return [{ value: now }];
  // No span may cut what one reference spells.
  const inside = (at: number) => at > 0 && offsets[at] === offsets[at - 1];
  const spans: { from: number; to: number; nowFrom: number; nowTo: number }[] = [];
  let grown = 0;
  for (const change of changes(was, now)) {
    let { from, to } = change;
    const shift = grown;
    grown += change.insert.length - (to - from);
    while (inside(from)) from -= 1;
    while (inside(to)) to += 1;
    const last = spans.at(-1);
    if (last && from <= last.to) [last.to, last.nowTo] = [Math.max(last.to, to), Math.max(last.to, to) + grown];
    else spans.push({ from, to, nowFrom: from + shift, nowTo: to + grown });
  }
  const kept = (from: number, to: number) => ({ value: was.slice(from, to), source: source.slice(offsets[from], offsets[to]) });
  return [
    ...spans.flatMap((span, index) => [kept(spans[index - 1]?.to ?? 0, span.from), { value: now.slice(span.nowFrom, span.nowTo) }]),
    kept(spans.at(-1)?.to ?? 0, was.length),
  ];
}

/**
 * A `latticeSource` mark still describes its run only while the run sits under
 * one set of formatting marks; otherwise the run is written from its text.
 */
function collapseSourceRuns(input: Leaf[]): Leaf[] {
  const output: Leaf[] = [];
  for (let index = 0; index < input.length; index += 1) {
    const leaf = input[index]!;
    const mark = leaf.source;
    if (!mark) {
      output.push(leaf);
      continue;
    }
    let last = index;
    while (last + 1 < input.length && input[last + 1]!.source?.eq(mark)) last += 1;
    const run = input.slice(index, last + 1);
    const value = run.map((item) => item.node.value).join("");
    const uniform = run.every((item) => PmMarkSet.same(item.marks, leaf.marks));
    if (uniform) {
      const pieces = editedPieces(String(mark.attrs.value), String(mark.attrs.source), value);
      output.push({ node: { type: "text", value, data: { lattice: { pieces } } }, marks: leaf.marks });
    } else {
      output.push(...run);
    }
    index = last;
  }
  return output;
}

const PmMarkSet = {
  same: (left: readonly PmMark[], right: readonly PmMark[]) => left.length === right.length && left.every((mark, index) => mark.eq(right[index]!)),
  has: (marks: readonly PmMark[], mark: PmMark) => marks.some((candidate) => candidate.eq(mark)),
};

function wrapper(mark: PmMark, children: MdNode[]): MdNode {
  const attrs = mark.attrs as Record<string, unknown>;
  switch (mark.type.name) {
    case "bold": return styled({ type: "strong", children }, { marker: String(attrs.marker ?? "**") });
    case "italic": return styled({ type: "emphasis", children }, { marker: String(attrs.marker ?? "*") });
    case "strike": return styled({ type: "delete", children }, { marker: String(attrs.marker ?? "~~") });
    case "highlight": return { type: "latticeHighlight", children };
    case "underline": return { type: "latticeUnderline", children };
    case "latticeColor": {
      const color = foregroundColor(attrs.color);
      if (!color) throw new Error();
      const openTag = typeof attrs.openTag === "string" && spanColor(attrs.openTag) === color
        // eslint-disable-next-line lingui/no-unlocalized-strings -- Markdown HTML syntax
        ? attrs.openTag : `<span style="color: ${color}">`;
      // eslint-disable-next-line lingui/no-unlocalized-strings -- Markdown HTML syntax
      const closeTag = typeof attrs.closeTag === "string" && closeColorSpan.test(attrs.closeTag) ? attrs.closeTag : "</span>";
      return { type: "latticeColor", openTag, closeTag, children };
    }
    case "latticeHtmlTag": {
      const tag = String(attrs.tag ?? "");
      if (!INLINE_HTML_TAGS.has(tag)) throw new Error();
      // An authored spelling (`<KBD>`) is kept only while it names the same element.
      const spelled = (value: unknown, canonical: string) => (typeof value === "string" && value.toLowerCase() === canonical ? value : canonical);
      const openTag = spelled(attrs.openTag, `<${tag}>`);
      const closeTag = spelled(attrs.closeTag, `</${tag}>`);
      return { type: "latticeHtmlTag", openTag, closeTag, children };
    }
    default:
      return styled(
        { type: "link", url: String(attrs.href ?? ""), title: (attrs.title as string | null) || null, children },
        { autolink: (attrs.autolink as LatticeNodeStyle["autolink"]) ?? undefined },
      );
  }
}

/** Nest leaves under their marks, opening the mark that spans the longest run first. */
function nest(input: Leaf[], open: readonly PmMark[]): MdNode[] {
  const result: MdNode[] = [];
  let index = 0;
  while (index < input.length) {
    const leaf = input[index]!;
    const candidates = leaf.marks.filter((mark) => !PmMarkSet.has(open, mark));
    if (!candidates.length) {
      append(result, leaf.node);
      index += 1;
      continue;
    }
    const spanOf = (mark: PmMark) => {
      let span = 1;
      while (index + span < input.length && PmMarkSet.has(input[index + span]!.marks, mark)) span += 1;
      return span;
    };
    let best = candidates[0]!;
    let bestSpan = spanOf(best);
    // Equal-length marks may only be valid in their authored order: e.g.
    // strike delimiters cannot touch whitespace and autolinks contain text only.
    // Colour spans and HTML tag pairs record the marks outside them as read,
    // so the innermost one (the longest record) says the order they were written in.
    const wrappers = leaf.marks.filter((mark) => mark.type.name === "latticeColor" || mark.type.name === "latticeHtmlTag");
    const outerCount = (mark: PmMark) => String(mark.attrs.outerMarks ?? "").split(" ").filter(Boolean).length;
    const color = wrappers.reduce<PmMark | undefined>((best, mark) => (!best || outerCount(mark) >= outerCount(best) ? mark : best), undefined);
    const names: string[] = color?.attrs.outerMarks?.split(" ") ?? [];
    if (color) names.push(color.type.name);
    const used = new Map<string, number>();
    const authored = names.map((name) => {
      if (name !== "latticeColor" && name !== "latticeHtmlTag") return leaf.marks.find((mark) => mark.type.name === name);
      const depth = used.get(name) ?? 0;
      used.set(name, depth + 1);
      return wrappers.filter((mark) => mark.type.name === name)[depth];
    });
    const rank = (mark: PmMark) => {
      if (!color) return 0;
      const index = authored.indexOf(mark);
      if (index >= 0) return index;
      return authored.length + (mark.type.name === "link" && mark.attrs.autolink ? 1 : 0);
    };
    for (const mark of candidates.slice(1)) {
      const span = spanOf(mark);
      if (span > bestSpan || (span === bestSpan && rank(mark) < rank(best))) {
        best = mark;
        bestSpan = span;
      }
    }
    result.push(wrapper(best, nest(input.slice(index, index + bestSpan), [...open, best])));
    index += bestSpan;
  }
  return result;
}

/** Adjacent text leaves are one mdast text node; adjacent code leaves one inline code span. */
function append(siblings: MdNode[], node: MdNode) {
  const previous = siblings[siblings.length - 1];
  if (previous?.type === "text" && node.type === "text") {
    previous.value = `${previous.value ?? ""}${node.value ?? ""}`;
    previous.data = { lattice: { pieces: [...(previous.data?.lattice?.pieces ?? []), ...(node.data?.lattice?.pieces ?? [])] } };
    return;
  }
  if (previous?.type === "inlineCode" && node.type === "inlineCode") {
    previous.value = `${previous.value ?? ""}${node.value ?? ""}`;
    return;
  }
  siblings.push(node);
}
