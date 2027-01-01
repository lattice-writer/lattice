/**
 * The round-trip core of Lattice's visual Markdown engine.
 *
 * Opening splits a file into its envelope (BOM, line endings), top-level
 * blocks, and the exact bytes between them. Every block becomes one node, and
 * the baseline remembers which source bytes each node came from. Saving walks
 * the current document against that baseline: a node that still equals its
 * baseline node writes its original bytes, so an untouched file is reproduced
 * byte for byte and an edit changes only the blocks it touched. Changed runs of
 * blocks are serialized, then re-parsed and compared with what the editor
 * shows; a run whose authored-style output would read back differently is
 * written in the escaped `safe` style instead.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { JSONContent } from "@tiptap/core";
import { Fragment, type Node as PmNode, type Schema } from "@tiptap/pm/model";
import { markdownFrontmatterEnd } from "../../../app-utils";
import { carryEdit, changedBlocks, holdsList } from "./authored-bytes";
import { keepBlockIndents } from "./block-indents";
import { holdsRow, keptSources, type KeptSource } from "./columns-kept";
import { COLUMN } from "./columns-schema";
import { documentToMarkdownTree } from "./document-to-markdown";
import { parseMarkdownTree, stringifyMarkdownTree } from "./markdown-syntax";
import { documentBlocks, rawBlock, type BlockRange, type ParseOptions } from "./markdown-to-document";
import { semanticKey } from "./semantic-key";
import { spliceFence } from "./fence-splice";
import { movedBodies } from "./source-move";

export { semanticKey } from "./semantic-key";

/** Beyond this many characters the engine declines a file; source mode handles it. */
const ENGINE_TEXT_LIMIT = 4_000_000;

export type UnavailableReason = "mixed-line-endings" | "too-large" | "parse-failed";

type Envelope = { bom: boolean; crlf: boolean };

type BaselineEntry = {
  node: PmNode;
  /** The block's exact Markdown (LF line endings). */
  source: string;
  /** Exact bytes between the previous block (or the file start) and this one. */
  gapBefore: string;
};

/** How a document is read; fixed for the life of its baseline. */
export type OpenOptions = {
  /** Paper reading mode: infer merged cells in converted tables (R-BLK-11). */
  paperSpans?: boolean;
  /**
   * Read `<span style="color: …">` runs as colour marks (inline-color.ts).
   * Only the native app's editor asks for it; elsewhere they stay raw HTML.
   */
  textColors?: boolean;
};

/** What the last accepted Markdown looked like, block by block. */
export type MarkdownBaseline = {
  envelope: Envelope;
  options: OpenOptions;
  entries: readonly BaselineEntry[];
  /** Bytes after the last block (or the whole body when there are no blocks). */
  trailing: string;
  /** Link and footnote labels defined anywhere in the file; references depend on them. */
  labels: { links: ReadonlySet<string>; footnotes: ReadonlySet<string> };
};

export type OpenedMarkdown = { doc: PmNode; baseline: MarkdownBaseline };

export type SerializedMarkdown = {
  text: string;
  baseline: MarkdownBaseline;
  /** False when a changed run could not be verified to read back as shown. */
  verified: boolean;
};

function openEnvelope(text: string): { envelope: Envelope; body: string } | null {
  const bom = text.startsWith("\uFEFF");
  const body = bom ? text.slice(1) : text;
  if (!body.includes("\r")) return { envelope: { bom, crlf: false }, body };
  // Every line ending must be CRLF; anything mixed would be rewritten on save.
  if (/\r(?!\n)|(?<!\r)\n/.test(body)) return null;
  return { envelope: { bom, crlf: true }, body: body.replace(/\r\n/g, "\n") };
}

function closeEnvelope(body: string, envelope: Envelope): string {
  return `${envelope.bom ? "\uFEFF" : ""}${envelope.crlf ? body.replace(/\n/g, "\r\n") : body}`;
}

type Labels = { links: Set<string>; footnotes: Set<string> };

function collectLabels(node: { type: string; label?: string | null; children?: unknown[] }, labels: Labels) {
  if (node.type === "definition" && node.label) labels.links.add(node.label);
  if (node.type === "footnoteDefinition" && node.label) labels.footnotes.add(node.label);
  for (const child of (node.children ?? []) as (typeof node)[]) collectLabels(child, labels);
}

/**
 * Definitions appended after a run parsed on its own, so references inside it
 * resolve exactly as they do in the whole file.
 */
function definitionContext(labels: MarkdownBaseline["labels"]): string {
  const lines = [
    ...[...labels.links].map((label) => `[${label}]: #`),
    ...[...labels.footnotes].map((label) => `[^${label}]: .`),
  ];
  return lines.length ? `\n\n${lines.join("\n\n")}\n` : "";
}

type ParsedBlocks = { entries: BaselineEntry[]; trailing: string; labels: Labels };

/**
 * Parse `body` into baseline entries. `context` is appended for parsing only;
 * `frontmatter` allows a leading frontmatter block (only at the file start).
 */
function parseBlocks(body: string, schema: Schema, context: string, frontmatter: boolean, options: OpenOptions): ParsedBlocks {
  const labels: Labels = { links: new Set(), footnotes: new Set() };
  const entries: BaselineEntry[] = [];
  let cursor = 0;
  const push = (from: number, to: number, json: JSONContent) => {
    entries.push({ node: nodeFromJSON(schema, json, body.slice(from, to)), source: body.slice(from, to), gapBefore: body.slice(cursor, from) });
    cursor = to;
  };
  const frontmatterEnd = frontmatter ? markdownFrontmatterEnd(body) : 0;
  if (frontmatterEnd > 0) {
    const end = body.charAt(frontmatterEnd - 1) === "\n" ? frontmatterEnd - 1 : frontmatterEnd;
    push(0, end, rawBlock("frontmatter", body.slice(0, end)));
  }
  const rest = body.slice(cursor);
  const offset = cursor;
  for (const range of parseRanges(rest, schema, context, options, labels)) {
    push(offset + range.from, offset + Math.min(range.to, rest.length), range.json);
  }
  return { entries, trailing: body.slice(cursor), labels };
}

/** Block ranges of `text` (positions index into `text`), collecting its labels into `labels`. */
function parseRanges(text: string, schema: Schema, context: string, options: OpenOptions, labels: Labels): BlockRange[] {
  const source = text + context;
  const tree = parseMarkdownTree(source);
  // A fence open at EOF swallows the definitions appended for verification.
  // Only the blocks before it need them; read the code at its actual EOF.
  const last = tree.children.at(-1);
  const start = last?.position?.start.offset;
  if (context && last?.type === "code" && start != null && start < text.length && (last.position?.end.offset ?? 0) > text.length) {
    const line = text.lastIndexOf("\n", start - 1) + 1;
    const before = parseRanges(text.slice(0, line), schema, context, options, labels);
    const code = parseRanges(text.slice(line), schema, "", options, labels);
    return before.concat(code.map((range) => ({ ...range, from: line + range.from, to: line + range.to })));
  }
  collectLabels(tree, labels);
  const parseOptions: ParseOptions = {
    paperSpans: Boolean(options.paperSpans),
    textColors: Boolean(options.textColors),
    // A component's body is read like a document of its own, against the same definitions.
    parseBody: (inner) => parseRanges(inner, schema, context, options, labels).map((range) => range.json),
    cellKey: (paragraph) => {
      try {
        return paragraph.content?.length ? semanticKey([schema.nodeFromJSON(paragraph)]) : "";
      } catch {
        return JSON.stringify(paragraph);
      }
    },
    definitions: definitionContext(labels),
  };
  return keepBlockIndents(documentBlocks(tree.children, source, text.length, parseOptions), text);
}

/** One block's Markdown read on its own, with the file's definitions, and not kept. */
export function readFragment(source: string, schema: Schema, baseline: MarkdownBaseline, first: boolean): PmNode[] | null {
  try {
    return parseBlocks(source, schema, definitionContext(baseline.labels), first, baseline.options).entries.map((entry) => entry.node);
  } catch {
    return null;
  }
}

function nodeFromJSON(schema: Schema, json: JSONContent, source: string): PmNode {
  try {
    const node = schema.nodeFromJSON(json);
    node.check();
    return stampComponentBodies(node);
  } catch {
    // A modelled block the schema still rejects (content it cannot hold) is kept verbatim.
    return schema.nodeFromJSON(rawBlock("unsupported", source));
  }
}

/**
 * Record, on every component, what its body meant when it was read: a body
 * that still means the same is written back from its exact source.
 */
function stampComponentBodies(node: PmNode): PmNode {
  if (node.isTextblock || node.isLeaf) return node;
  let changed = false;
  const children: PmNode[] = [];
  node.forEach((child) => {
    const stamped = stampComponentBodies(child);
    changed ||= stamped !== child;
    children.push(stamped);
  });
  const current = changed ? node.copy(Fragment.fromArray(children)) : node;
  if (current.type.name !== "latticeComponent" && current.type.name !== COLUMN) return current;
  return current.type.create({ ...current.attrs, bodyKey: semanticKey(current.children) }, current.content, current.marks);
}

function emptyDocument(schema: Schema): PmNode {
  return schema.topNodeType.create(null, schema.nodes.paragraph!.create());
}

/**
 * The last documents opened, newest first, so opening one again (switching
 * back to a file) does not read it again: reading 2 MB of Markdown takes the
 * best part of a second, and moving the blocks read onto another editor's
 * schema a few milliseconds. Keyed by the exact text and options, so an edit
 * or a changed file is another entry; what is kept is immutable. A short
 * document reads quickly enough not to take a place.
 */
const OPENED_CACHE_ENTRIES = 4;
const OPENED_CACHE_CHARS = ENGINE_TEXT_LIMIT;
const OPENED_CACHE_MIN_CHARS = 20_000;
// `paperSpans` and `textColors` are the whole of OpenOptions; a new option belongs in the key.
const openedCache: { text: string; paperSpans: boolean; textColors: boolean; opened: OpenedMarkdown }[] = [];

/** `node` built again from `schema`'s types, which ProseMirror needs: a document holds only its own schema's nodes. */
function rebuildNode(node: PmNode, schema: Schema): PmNode {
  const marks = node.marks.map((mark) => schema.marks[mark.type.name]!.create(mark.attrs));
  if (node.isText) return schema.text(node.text!, marks);
  const children: PmNode[] = [];
  node.forEach((child) => children.push(rebuildNode(child, schema)));
  return schema.nodes[node.type.name]!.create(node.attrs, children, marks);
}

/** An opened document moved onto `schema`, or null where that schema cannot hold it as read (then it is read again). */
function rebuildOpened(opened: OpenedMarkdown, schema: Schema): OpenedMarkdown | null {
  try {
    const entries = opened.baseline.entries.map((entry) => ({ ...entry, node: rebuildNode(entry.node, schema) }));
    const nodes = entries.map((entry) => entry.node);
    const doc = nodes.length ? schema.topNodeType.create(null, nodes) : emptyDocument(schema);
    doc.check();
    return { doc, baseline: { ...opened.baseline, entries } };
  } catch {
    return null;
  }
}

/** Open Markdown for visual editing, or say why the engine declines it. */
export function openMarkdown(text: string, schema: Schema, options: OpenOptions = {}): OpenedMarkdown | { unavailable: UnavailableReason } {
  const paperSpans = Boolean(options.paperSpans);
  const textColors = Boolean(options.textColors);
  const index = openedCache.findIndex((entry) => entry.text === text && entry.paperSpans === paperSpans && entry.textColors === textColors);
  if (index >= 0) {
    const entry = openedCache.splice(index, 1)[0]!;
    openedCache.unshift(entry);
    const opened = entry.opened.doc.type.schema === schema ? entry.opened : rebuildOpened(entry.opened, schema);
    if (opened) return opened;
  }
  const opened = readMarkdown(text, schema, options);
  if (!("unavailable" in opened) && text.length >= OPENED_CACHE_MIN_CHARS && index < 0) {
    openedCache.unshift({ text, paperSpans, textColors, opened });
    let chars = 0;
    const kept = openedCache.findIndex((entry, position) => (chars += entry.text.length) > OPENED_CACHE_CHARS || position >= OPENED_CACHE_ENTRIES);
    if (kept > 0) openedCache.length = kept;
  }
  return opened;
}

function readMarkdown(text: string, schema: Schema, options: OpenOptions): OpenedMarkdown | { unavailable: UnavailableReason } {
  if (text.length > ENGINE_TEXT_LIMIT) return { unavailable: "too-large" };
  const opened = openEnvelope(text);
  if (!opened) return { unavailable: "mixed-line-endings" };
  let parsed: ParsedBlocks;
  try {
    parsed = parseBlocks(opened.body, schema, "", true, options);
  } catch {
    return { unavailable: "parse-failed" };
  }
  const rebuilt = parsed.entries.map((entry) => entry.gapBefore + entry.source).join("") + parsed.trailing;
  if (rebuilt !== opened.body) return { unavailable: "parse-failed" };
  const nodes = parsed.entries.map((entry) => entry.node);
  return {
    doc: nodes.length ? schema.topNodeType.create(null, nodes) : emptyDocument(schema),
    baseline: { envelope: opened.envelope, options, entries: parsed.entries, trailing: parsed.trailing, labels: parsed.labels },
  };
}

/**
 * Move a baseline onto the editor's own top-level nodes: a block re-read at
 * publication (or at load) is a new node that means the same as the one the
 * editor shows, so the editor's node takes its place. Blocks then keep their
 * identity across publications: the next save finds them unchanged at once,
 * and the source map can place them (R-SRC-1).
 */
export function adoptNodes(baseline: MarkdownBaseline, doc: PmNode): MarkdownBaseline {
  const index = new Map<PmNode, number>();
  doc.forEach((child, _offset, position) => index.set(child, position));
  let next = 0;
  let changed = false;
  const entries = baseline.entries.map((entry) => {
    const own = index.get(entry.node);
    if (own != null) {
      next = Math.max(next, own + 1);
      return entry;
    }
    // Empty paragraphs have no Markdown, so no entry.
    while (next < doc.childCount && doc.child(next).type.name === "paragraph" && doc.child(next).childCount === 0) next += 1;
    const child = next < doc.childCount ? doc.child(next) : null;
    if (!child || (!child.eq(entry.node) && semanticKey([child]) !== semanticKey([entry.node]))) return entry;
    next += 1;
    changed = true;
    return { ...entry, node: child };
  });
  return changed ? { ...baseline, entries } : baseline;
}

/**
 * Pair each current top-level node with the baseline node it still equals.
 * Common prefix and suffix first; in between, identity wherever the node now
 * stands (ProseMirror reuses a moved node, which then keeps its own bytes) and
 * a short structural look-ahead for a node built again.
 */
function alignBlocks(current: readonly PmNode[], baseline: readonly PmNode[]): number[] {
  const matches = new Array<number>(current.length).fill(-1);
  let prefix = 0;
  while (prefix < current.length && prefix < baseline.length && current[prefix]!.eq(baseline[prefix]!)) {
    matches[prefix] = prefix;
    prefix += 1;
  }
  let suffix = 0;
  while (
    suffix < current.length - prefix && suffix < baseline.length - prefix
    && current[current.length - 1 - suffix]!.eq(baseline[baseline.length - 1 - suffix]!)
  ) {
    matches[current.length - 1 - suffix] = baseline.length - 1 - suffix;
    suffix += 1;
  }
  const baseEnd = baseline.length - suffix;
  const identity = new Map<PmNode, number>();
  for (let index = prefix; index < baseEnd; index += 1) identity.set(baseline[index]!, index);
  const used = new Set<number>();
  for (let index = prefix; index < current.length - suffix; index += 1) {
    const found = identity.get(current[index]!);
    if (found === undefined || used.has(found)) continue;
    matches[index] = found;
    used.add(found);
  }
  let last = prefix - 1;
  for (let index = prefix; index < current.length - suffix; index += 1) {
    if (matches[index]! >= 0) {
      last = matches[index]!;
      continue;
    }
    for (let candidate = last + 1; candidate < Math.min(baseEnd, last + 33); candidate += 1) {
      if (used.has(candidate) || !current[index]!.eq(baseline[candidate]!)) continue;
      matches[index] = candidate;
      used.add(candidate);
      last = candidate;
      break;
    }
  }
  return matches;
}

/** A fence can stand right next to text. Adding a blank line there would
 * turn a word typed inside the fence into more than one source edit. */
const separatorNear = (authored: string | undefined, besideFence: boolean) =>
  authored && (besideFence ? authored.includes("\n") : /\n[ \t]*\n/.test(authored)) ? authored : "\n\n";

// A moved block takes the blank lines of its destination, but its own
// first-line indentation: changing just the first marker can nest a list.
const blankLines = (gap: string) => gap.slice(0, gap.lastIndexOf("\n") + 1);
const firstIndent = (gap: string) => gap.slice(gap.lastIndexOf("\n") + 1);

function withGap(entry: BaselineEntry, gapBefore: string): BaselineEntry {
  if (entry.gapBefore === gapBefore) return entry;
  return { ...entry, gapBefore: blankLines(gapBefore) + firstIndent(entry.gapBefore) };
}

/** A new join: the entry at `at` and the one before it, and the baseline-matched children on either side. */
type Seam = { at: number; children: number[] };

type Assembly = { entries: BaselineEntry[]; labels: Labels; verified: boolean; seams: Seam[] };

/**
 * The document as Markdown, with every block that still equals its baseline
 * written from its original bytes. Each new seam (next to changed content, or
 * between baseline blocks a deletion made neighbours) is re-parsed on its own;
 * where the two blocks would read back merged, the baseline side joins the
 * changed run and is re-serialized with it, so the serializer's join guards
 * keep them apart. `outer` is given for a component's body: the kept bytes of the file it stands in.
 */
export function serializeMarkdown(doc: PmNode, baseline: MarkdownBaseline, outer?: KeptSource): SerializedMarkdown {
  const moved = serializeMoved(doc, baseline);
  if (moved) return moved;
  const matches = alignBlocks(doc.children, baseline.entries.map((entry) => entry.node));
  let assembly = assemble(doc, baseline, matches, outer);
  for (;;) {
    const context = definitionContext(assembly.labels);
    const merged = assembly.seams.find((seam) => !seamHolds(assembly.entries, seam.at, doc.type.schema, context, baseline.options));
    if (!merged) break;
    for (const child of merged.children) matches[child] = -1;
    assembly = assemble(doc, baseline, matches, outer);
  }
  const { entries, labels, verified } = assembly;
  const trailing = baseline.trailing;
  const body = entries.map((entry) => entry.gapBefore + entry.source).join("") + trailing;
  return {
    text: closeEnvelope(body, baseline.envelope),
    baseline: { envelope: baseline.envelope, options: baseline.options, entries, trailing, labels },
    verified,
  };
}

/** A dragged block's move as a move of its own lines (source-move.ts), where one reads back as `doc` shows. */
function serializeMoved(doc: PmNode, baseline: MarkdownBaseline): SerializedMarkdown | null {
  // Empty paragraphs have no Markdown.
  const written = (nodes: readonly PmNode[]) => semanticKey(nodes.filter((node) => node.type.name !== "paragraph" || node.childCount > 0));
  let expected: string | null = null;
  const tried = new Set<string>();
  for (const body of movedBodies(doc, baseline)) {
    if (tried.has(body)) continue;
    tried.add(body);
    expected ??= written(doc.children);
    const { entries, trailing, labels } = parseBlocks(body, doc.type.schema, "", true, baseline.options);
    if (written(entries.map((entry) => entry.node)) !== expected) continue;
    return { text: closeEnvelope(body, baseline.envelope), baseline: { ...baseline, entries, trailing, labels }, verified: true };
  }
  return null;
}

/** Splice baseline bytes and serialized runs in document order, noting every new seam. */
function assemble(doc: PmNode, baseline: MarkdownBaseline, matches: readonly number[], outer: KeptSource | undefined): Assembly {
  const current = doc.children;
  const base = baseline.entries;
  const labels: Labels = { links: new Set(baseline.labels.links), footnotes: new Set(baseline.labels.footnotes) };
  const entries: BaselineEntry[] = [];
  const seams: Seam[] = [];
  let verified = true;
  let previousBase = -1;
  let previousWasBase = false;
  /** The child written by the last entry when that entry is baseline bytes, else -1. */
  let lastBaseChild = -1;
  let index = 0;
  while (index < current.length) {
    const match = matches[index]!;
    const first = entries.length === 0;
    const afterFence = Boolean(entries.at(-1)?.node.attrs.fence);
    if (match >= 0) {
      const entry = base[match]!;
      const kept = previousWasBase && match === previousBase + 1;
      const gapBefore = first ? (base[0]?.gapBefore ?? "") : kept ? entry.gapBefore : separatorNear(entry.gapBefore, afterFence);
      if (!first && !kept) seams.push({ at: entries.length, children: lastBaseChild >= 0 ? [lastBaseChild, index] : [index] });
      entries.push(withGap(entry, gapBefore));
      previousBase = match;
      previousWasBase = true;
      lastBaseChild = index;
      index += 1;
      continue;
    }
    let end = index;
    while (end < current.length && matches[end]! < 0) end += 1;
    const nextBase = end < current.length ? matches[end]! : base.length;
    const replacedAt = nextBase - previousBase - 1 === end - index ? previousBase + 1 : null;
    const run = serializeRun(current.slice(index, end), doc.type.schema, baseline, first, outer, replacedAt, base.slice(previousBase + 1, nextBase));
    verified &&= run.verified;
    if (run.parsed.entries.length) {
      const replaced = previousBase + 1 < nextBase ? base[previousBase + 1]?.gapBefore : undefined;
      const head = run.parsed.entries[0]!;
      const gap = first ? (base[0]?.gapBefore ?? "") : separatorNear(replaced, afterFence || Boolean(head.node.attrs.fence));
      // A fence, or a run with an indent of its own, takes no other. Any other block keeps the old one only
      // where the run reads the same behind it: a flush list's later lines would leave their item, while one a draft adds to needs it.
      const indent = firstIndent(gap);
      const drops = head.gapBefore || head.node.attrs.fence
        || (indent && !readsAs(indent + run.parsed.entries.map((entry) => entry.gapBefore + entry.source).join(""), run.parsed.entries, doc.type.schema, definitionContext(baseline.labels), first, baseline.options));
      head.gapBefore = drops ? blankLines(gap) + head.gapBefore : gap;
      if (!first) seams.push({ at: entries.length, children: [lastBaseChild] });
      entries.push(...run.parsed.entries);
      for (const label of run.parsed.labels.links) labels.links.add(label);
      for (const label of run.parsed.labels.footnotes) labels.footnotes.add(label);
      previousWasBase = false;
      lastBaseChild = -1;
      previousBase = nextBase - 1;
    } else if (previousBase + 1 === nextBase) {
      previousBase = nextBase - 1;
    }
    index = end;
  }
  return { entries, labels, verified, seams };
}

/** Whether the entry at `seam` and the one before it read back as the same two blocks when written together. */
function seamHolds(entries: readonly BaselineEntry[], seam: number, schema: Schema, context: string, options: OpenOptions): boolean {
  const left = entries[seam - 1]!;
  const right = entries[seam]!;
  const atStart = seam === 1;
  const window = `${atStart ? left.gapBefore : firstIndent(left.gapBefore)}${left.source}${right.gapBefore}${right.source}`;
  return readsAs(window, [left, right], schema, context, atStart, options);
}

/** Whether `text`, parsed on its own, reads as the blocks of `entries`. */
function readsAs(text: string, entries: readonly BaselineEntry[], schema: Schema, context: string, atStart: boolean, options: OpenOptions): boolean {
  try {
    const parsed = parseBlocks(text, schema, context, atStart, options);
    return semanticKey(parsed.entries.map((entry) => entry.node)) === semanticKey(entries.map((entry) => entry.node));
  } catch {
    return false;
  }
}

/**
 * The blocks of a changed run that held a list, with the edit made in their own
 * bytes (authored-bytes.ts), or null where there is no such run or the result
 * does not read as `expected`.
 */
function carriedRun(
  nodes: readonly PmNode[], replaced: readonly BaselineEntry[], schema: Schema, context: string, atStart: boolean, options: OpenOptions, expected: string,
): ParsedBlocks | null {
  if (!replaced.some((entry) => holdsList(entry.node))) return null;
  // A block moved into or out of a column keeps its own bytes another way (columns-kept.ts).
  if ((nodes.some(holdsRow) || replaced.some((entry) => holdsRow(entry.node)))
    && (nodes.length !== replaced.length || nodes.reduce((count, node, index) => count + changedBlocks(replaced[index]!.node, node), 0) > 1)) return null;
  const spelled = (blocks: readonly PmNode[]) => (
    stringifyMarkdownTree(documentToMarkdownTree(blocks, { ...options, freshColumns: true }) as unknown as Parameters<typeof stringifyMarkdownTree>[0], "literal")
  );
  // With its first line's indent, which the later lines of an indented list are read against.
  const source = replaced.map((entry, index) => (index ? entry.gapBefore : firstIndent(entry.gapBefore)) + entry.source).join("");
  try {
    const before = spelled(replaced.map((entry) => entry.node));
    const after = spelled(nodes);
    for (const overPadding of [false, true]) {
      const parsed = parseBlocks(carryEdit(source, before, after, overPadding), schema, context, atStart, options);
      // As for a serialized run: the bytes are exactly the entries.
      if (parsed.trailing.trim() || semanticKey(parsed.entries.map((entry) => entry.node)) !== expected) continue;
      if (parsed.entries[0]) parsed.entries[0].gapBefore = firstIndent(parsed.entries[0].gapBefore);
      return parsed;
    }
  } catch {
    // Bytes the parser refuses: the run is serialized instead.
  }
  return null;
}

/**
 * The body of an edited component, serialized like a document of its own
 * against the blocks its source holds now. The component's `inner` attribute
 * is not that source: the editor's node keeps the one it was opened with.
 */
function spliceBody(
  component: PmNode, baseline: MarkdownBaseline, replaced: readonly BaselineEntry[], own: BaselineEntry | undefined, outer: KeptSource | undefined,
): string | null {
  // The component it was read from is the one it replaces in place, unless another holds more of its very
  // nodes. Elsewhere it is the one of its name holding the most of its blocks: the very nodes count before
  // equal ones, so of two bodies that mean the same each is written back from its own, and then the replaced.
  let from: BaselineEntry | null = null;
  let best = -1;
  for (const entry of own ? [own, ...baseline.entries] : [...replaced, ...baseline.entries]) {
    const { node } = entry;
    if (node.type.name !== "latticeComponent" || node.attrs.name !== component.attrs.name) continue;
    const same = component.children.filter((child) => node.children.includes(child)).length;
    const equal = component.children.filter((child) => node.children.some((other) => other.eq(child))).length;
    const score = same * (component.childCount + 1) + (own ? 0 : equal);
    if (score > best) [from, best] = [entry, score];
  }
  if (!from) return null;
  const { source } = from as BaselineEntry;
  const schema = component.type.schema;
  const context = definitionContext(baseline.labels);
  const inner: unknown = parseBlocks(source, schema, context, false, baseline.options).entries[0]?.node.attrs.inner;
  if (typeof inner !== "string") return null;
  const body = parseBlocks(inner, schema, context, false, baseline.options);
  const written = serializeMarkdown(schema.topNodeType.create(null, component.content), {
    envelope: { bom: false, crlf: false }, options: baseline.options, entries: body.entries, trailing: body.trailing, labels: baseline.labels,
  }, outer);
  return written.verified ? written.text : null;
}

function serializeRun(
  nodes: readonly PmNode[], schema: Schema, baseline: MarkdownBaseline, atStart: boolean, outer: KeptSource | undefined,
  replacedAt: number | null, replaced: readonly BaselineEntry[],
) {
  const expected = semanticKey(nodes);
  const context = definitionContext(baseline.labels);
  const carried = carriedRun(nodes, replaced, schema, context, atStart, baseline.options, expected);
  if (carried) return { parsed: carried, verified: true };
  let fallback: { text: string; parsed: ParsedBlocks } | null = null;
  // Only try an in-place edit for blocks paired one-to-one in this changed run.
  // If the new code itself closes the fence, the next attempt lengthens it.
  const fences = new Map<PmNode, string>();
  const paired = new Map<PmNode, BaselineEntry>();
  if (replacedAt != null) nodes.forEach((node, index) => {
    paired.set(node, baseline.entries[replacedAt + index]!);
    if (!node.attrs.fence) return;
    const source = spliceFence(node, baseline.entries[replacedAt + index]!);
    if (source != null) fences.set(node, source);
  });
  // Only a move involving columns needs to find blocks across the file. A component's body
  // takes the whole file's: a block moved into it was never among its own.
  const kept = outer ?? (nodes.some(holdsRow) || baseline.entries.some((entry) => holdsRow(entry.node))
    ? keptSources(baseline.entries, (body) => parseBlocks(body, schema, context, false, baseline.options).entries)
    : undefined);
  // Try spliced components and fences first; then authored spacing, which can change the grouping after an edit.
  // A column's kept bytes are given up only where the run would not read back with them.
  const spacings = [["literal", true, true], ["literal", true, false], ["literal", false, false]] as const;
  const keeps = kept ? [true, false] : [false];
  const attempts = [...keeps.flatMap((keep) => spacings.map((attempt) => [...attempt, keep] as const)), ["safe", false, false, false] as const];
  for (const [mode, authoredSpacing, splice, keep] of attempts) {
    // Each stringify consumes its tree (safe mode rewrites raw nodes in place).
    const given = keep ? kept : undefined;
    const keptBody = splice ? (component: PmNode) => spliceBody(component, baseline, replaced, paired.get(component), given) : undefined;
    const source = splice && fences.size ? (node: PmNode) => fences.get(node) ?? given?.(node) ?? null : given;
    const options = { ...baseline.options, authoredSpacing, keptBody, kept: source };
    const tree = documentToMarkdownTree(nodes, options);
    // stringify strips one final LF. On an unclosed fence it was the
    // author's, not one appended by remark, and belongs in the read-back.
    const last = tree.children?.at(-1);
    const finalLf = last?.data?.kept?.type === "code" && last.value?.endsWith("\n");
    const text = stringifyMarkdownTree(tree as unknown as Parameters<typeof stringifyMarkdownTree>[0], mode) + (finalLf ? "\n" : "");
    const parsed = parseBlocks(text, schema, context, atStart, baseline.options);
    // The run's bytes are exactly its entries: no leading or trailing blank lines. An indent
    // before the first is the text's own, typed in a source block that now reads as a list.
    parsed.entries.forEach((entry, position) => {
      if (position === 0) entry.gapBefore = firstIndent(entry.gapBefore);
    });
    if (semanticKey(parsed.entries.map((entry) => entry.node)) === expected) return { parsed, verified: true };
    fallback = { text, parsed };
  }
  return { parsed: fallback!.parsed, verified: false };
}
