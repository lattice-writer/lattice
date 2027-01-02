/**
 * What the visual engine paints from source coordinates (spec R-SRC-2,
 * R-SRC-3, R-SRC-6–8, R-SRC-11): collaborators' carets, comment highlights
 * (with where a local annotation's numbered pin belongs) and the comment being written,
 * Overleaf's tracked changes, and the source labels a split view scrolls by.
 *
 * The decorations are built from the source map whenever what they show, or
 * the Markdown they are placed in, changes (a publication, a load, new
 * comments or cursors); between those they follow ordinary edits. Anything
 * the map cannot place is not painted.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { isFormula, PartSelection } from "./formula-part/part-selection";
import { Extension } from "@tiptap/core";
import type { Node as PmNode } from "@tiptap/pm/model";
import { Plugin, PluginKey, type Transaction } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import type { PresenceCursor } from "../../../overleaf/overleaf-editor-extensions";
import { presenceCursorColor } from "../../../overleaf/overleaf-editor-extensions";
import { changeWords } from "../../tracked-changes";
import type { TrackedChange } from "../../../overleaf/use-overleaf-realtime";
import { resolveBodyAnchor } from "../../comments/comment-anchor";
import { annotationStatus, type AnnotationStatus, type EditorComment } from "../../comments/editor-comment-data";
import { commentMarkStyle } from "../../comments/editor-comments";
import type { SourceMap } from "./source-map";
import { drawnBlock } from "./block-notes";
import { localId, placeLocalChanges, textHash, type LocalReview } from "./local-changes";
import { t as tGlobal } from "@lingui/core/macro";
import { joinList } from "../../../i18n";

export type OverlayInputs = {
  cursors: readonly PresenceCursor[];
  comments: readonly EditorComment[];
  frontMatter: string;
  activeComment: string | null;
  changes: readonly TrackedChange[];
  /** Label every top-level block with its source line and range (split-view scroll sync). */
  labels: boolean;
};

/** `selection` is kept for a passage that takes only a piece of a formula, which its two ends cannot say. */
type CommentRange = { from: number; to: number; selection?: PartSelection };
type OverlayState = { decorations: DecorationSet; local: DecorationSet; draft: CommentRange | null };

const sourceOverlaysKey = new PluginKey<OverlayState>("latticeSourceOverlays");

type OverlayMeta = { decorations?: DecorationSet; local?: DecorationSet; draft?: CommentRange | null };

/** The plugin that holds the overlays; `setOverlays` and `setCommentDraft` replace them. */
export const SourceOverlays = Extension.create({
  name: "latticeSourceOverlays",
  addProseMirrorPlugins: () => [new Plugin<OverlayState>({
    key: sourceOverlaysKey,
    state: {
      init: () => ({ decorations: DecorationSet.empty, local: DecorationSet.empty, draft: null }),
      apply(transaction, state) {
        const meta = transaction.getMeta(sourceOverlaysKey) as OverlayMeta | undefined;
        let { decorations, local, draft } = state;
        if (transaction.docChanged) {
          decorations = decorations.map(transaction.mapping, transaction.doc);
          local = local.map(transaction.mapping, transaction.doc);
          if (draft) {
            const from = transaction.mapping.map(draft.from, 1);
            const to = transaction.mapping.map(draft.to, -1);
            const kept = draft.selection?.map(transaction.doc, transaction.mapping);
            draft = to > from ? { from, to, selection: kept instanceof PartSelection ? kept : undefined } : null;
          }
        }
        if (meta?.decorations) decorations = meta.decorations;
        if (meta?.local) local = meta.local;
        if (meta && "draft" in meta) draft = meta.draft ?? null;
        return decorations === state.decorations && local === state.local && draft === state.draft ? state : { decorations, local, draft };
      },
    },
    props: {
      decorations(state) {
        const overlay = sourceOverlaysKey.getState(state);
        if (!overlay) return null;
        // One set, so ProseMirror draws the suggestions' marks and the writer's own together.
        const both = overlay.decorations.add(state.doc, overlay.local.find());
        const decorations = withCurrentChanges(both, state.doc, state.selection.head);
        if (!overlay.draft) return decorations;
        return decorations.add(state.doc, [
          Decoration.inline(overlay.draft.from, overlay.draft.to, { class: "lx-md-comment-draft" }),
        ]);
      },
    },
  })],
});

/** Both sets go in one call: a second `setMeta` under one key would replace the first. A null `local` keeps what is drawn. */
export const setOverlays = (transaction: Transaction, decorations: DecorationSet, local: DecorationSet | null) =>
  transaction.setMeta(sourceOverlaysKey, { decorations, ...(local && { local }) } satisfies OverlayMeta).setMeta("addToHistory", false);

export const setCommentDraft = (transaction: Transaction, range: { from: number; to: number } | null) => {
  const { selection } = transaction;
  const part = selection instanceof PartSelection && selection.from === range?.from && selection.to === range.to ? selection : undefined;
  const draft = range && { from: range.from, to: range.to, selection: part };
  return transaction.setMeta(sourceOverlaysKey, { draft } satisfies OverlayMeta).setMeta("addToHistory", false);
};

/** The id of the card that shows comment `id`'s thread. */
export const commentCardId = (id: string) => `lx-md-comment-card-${id}`;

export const commentDraft = (state: Parameters<typeof sourceOverlaysKey.getState>[0]) => sourceOverlaysKey.getState(state)?.draft ?? null;

/** The display formulas a passage over `from`–`to` takes in. */
function displayFormulas(doc: PmNode, from: number, to: number): { from: number; to: number }[] {
  const found: { from: number; to: number }[] = [];
  doc.nodesBetween(from, to, (node, pos) => {
    if (node.type.name === "latticeMathBlock") found.push({ from: pos, to: pos + node.nodeSize });
  });
  return found;
}

/** Every overlay the inputs ask for, placed by `map` in `doc`. */
export function buildOverlays(doc: PmNode, map: SourceMap | null, inputs: OverlayInputs): DecorationSet {
  if (!map) return DecorationSet.empty;
  const decorations: Decoration[] = [];
  if (inputs.labels) {
    // Labels name top-level blocks; finding each by `nodeAt` walks the
    // document's children from its start, which for thousands of blocks made
    // every load of a long document in Split view cost a quarter second.
    const blocks = new Map<number, PmNode>();
    doc.forEach((node, pos) => blocks.set(pos, node));
    for (const label of map.labels()) {
      const node = blocks.get(label.pos) ?? doc.nodeAt(label.pos);
      if (!node) continue;
      decorations.push(Decoration.node(label.pos, label.pos + node.nodeSize, {
        "data-source-line": String(label.line),
        "data-source-offset": String(label.from),
        "data-source-end-offset": String(label.to),
      }));
    }
  }
  // One decoration to a block: a second one's attributes would replace the first's. `pinned` are the notes
  // whose number stands beside the block; a block further along a note's passage takes its frame alone.
  const framed = new Map<number, { to: number; pinned: EditorComment[]; passing: EditorComment[] }>();
  const frame = (block: { from: number; to: number }, comment: EditorComment, pinned: boolean) => {
    const notes = framed.get(block.from) ?? { to: block.to, pinned: [], passing: [] };
    notes[pinned ? "pinned" : "passing"].push(comment);
    framed.set(block.from, notes);
  };
  for (const comment of inputs.comments) {
    if (comment.resolved) continue;
    const anchor = resolveBodyAnchor(inputs.frontMatter, map.text, comment);
    if (!anchor) continue;
    let from = map.offsetToPosition(anchor.from, "forward");
    let to = map.offsetToPosition(anchor.to, "backward");
    // A passage that starts or ends inside a formula's TeX colors the whole formula.
    const before = map.offsetToPosition(anchor.from, "backward");
    const after = map.offsetToPosition(anchor.to, "forward");
    const formulaAt = (pos: number) => isFormula(doc.nodeAt(pos)) ? doc.nodeAt(pos)! : null;
    if (from != null && before != null && before < from && formulaAt(before)) from = before;
    if (to != null && after != null && after > to && formulaAt(to)) to = after;
    if (from == null || to == null || to <= from) continue;
    // Only a local annotation has a number, a status colour and a pin; an
    // Overleaf thread is marked in its author's colour (commentMarkStyle).
    const number = comment.number ?? 0;
    const status = number > 0 ? annotationStatus(comment) : null;
    const block = status ? drawnBlock(doc, from, to) : null;
    if (block) {
      frame(block, comment, true);
      continue;
    }
    const classes = ["lx-md-comment"];
    if (status) classes.push("is-annotation");
    if (comment.id === inputs.activeComment) classes.push("is-active");
    const attributes = {
      class: classes.join(" "),
      "data-lx-comment": comment.id,
      // ProseMirror writes an attribute set to undefined as the word "undefined".
      ...(status ? { "data-annotation-status": status } : {}),
      "aria-describedby": commentCardId(comment.id),
      style: commentMarkStyle(comment),
    };
    // A display formula has no text for an inline mark to color, so it is marked as a block.
    const formulas = displayFormulas(doc, from, to);
    for (const formula of formulas) {
      if (status) frame(formula, comment, formula.from === from);
      else decorations.push(Decoration.node(formula.from, formula.to, attributes));
    }
    if (formulas[0]?.from === from && formulas[0].to === to) continue;
    decorations.push(Decoration.inline(from, to, attributes, { inclusiveStart: false, inclusiveEnd: false }));
    // An anchor before a display formula would be a line of its own: the formula's frame takes the number.
    if (status && formulas[0]?.from !== from) {
      decorations.push(Decoration.widget(from, () => pinAnchor(comment.id, number, status), {
        // Before the passage, outside its highlight.
        side: -1,
        ignoreSelection: true,
        key: `pin:${comment.id}:${number}:${status}`,
      }));
    }
  }
  for (const [from, { to, pinned, passing }] of framed) {
    // The pin is known by its first id (chrome/annotation-margin.tsx): the note whose number it shows.
    const comments = [...pinned, ...passing];
    const first = comments[0]!;
    decorations.push(Decoration.node(from, to, {
      class: comments.some((comment) => comment.id === inputs.activeComment) ? "lx-md-comment-block is-active" : "lx-md-comment-block",
      // Not data-lx-comment: the pointer over the picture opens no card, its number does.
      "data-lx-comment-block": comments.map((comment) => comment.id).join(" "),
      ...(pinned.length ? { "data-annotation-number": String(first.number) } : {}),
      "data-annotation-status": annotationStatus(first),
      style: commentMarkStyle(first),
    }));
  }
  const removedAt = new Set(inputs.changes.filter((change) => change.deletion).map((change) => change.position));
  const insertedAt = new Set(inputs.changes.filter((change) => !change.deletion).map((change) => change.position));
  for (const change of inputs.changes) {
    if (change.deletion) {
      const at = map.offsetToPosition(change.position);
      if (at == null) continue;
      decorations.push(removedWords(at, change, { current: false, paired: insertedAt.has(change.position) }));
      continue;
    }
    const start = map.offsetToPosition(change.position, "forward");
    const end = map.offsetToPosition(change.position + change.text.length, "backward");
    if (start == null || end == null || end <= start) continue;
    decorations.push(...insertedWords(doc, start, end, change, removedAt.has(change.position)));
  }
  for (const [index, cursor] of inputs.cursors.entries()) {
    const at = map.rowColumnToPosition(cursor.row, cursor.column);
    if (at == null) continue;
    const color = presenceCursorColor(cursor);
    decorations.push(Decoration.widget(at, () => peerCaret(cursor.name, color), {
      side: 1,
      // A caret is drawn text, not a widget: never editable, never selected, never in the way of a click.
      raw: true,
      ignoreSelection: true,
      key: `peer:${index}:${cursor.name}:${color}`,
    }));
  }
  return DecorationSet.create(doc, decorations);
}

/**
 * The writer's own changes, or null while `map` is of other text than they
 * were worked out from: what is drawn then stays until they agree.
 */
export function buildLocalOverlays(doc: PmNode, map: SourceMap | null, review: LocalReview | null): DecorationSet | null {
  if (!review?.changes.length) return DecorationSet.empty;
  if (!map) return null;
  const text = review.prefix + map.text;
  if (textHash(text) !== review.hash) return null;
  const { words, blocks } = placeLocalChanges(doc, map, text, review.prefix.length, review.changes);
  const decorations: Decoration[] = [];
  for (const mark of words) {
    const id = localId(review.version, [mark.index]);
    const change: TrackedChange = { id, position: mark.from, text: mark.removed, deletion: true, userId: null, timestamp: null, own: true, hue: 0 };
    if (mark.removed) decorations.push(removedWords(mark.from, change, { current: false, paired: mark.to > mark.from }));
    if (mark.to > mark.from) {
      decorations.push(...insertedWords(doc, mark.from, mark.to, { ...change, text: mark.added, deletion: false }, Boolean(mark.removed)));
    }
  }
  for (const block of blocks) {
    const id = localId(review.version, block.indices);
    const author = joinList([...new Set(block.indices.map((index) => review.changes[index]!.author))]);
    for (const [from, to] of block.nodes) {
      decorations.push(Decoration.node(from, to, { class: `lx-md-change-block is-${block.kind}` }));
    }
    decorations.push(Decoration.widget(block.at, () => blockLabel(id, author, block.kind), {
      side: -1,
      ignoreSelection: true,
      stopEvent: () => true,
      key: `block:${id}:${author}:${block.kind}`,
    }));
  }
  return DecorationSet.create(doc, decorations);
}

/** The label of changes marked on whole blocks: who made them; it opens their popover. */
function blockLabel(id: string, author: string, kind: string): HTMLElement {
  const holder = document.createElement("span");
  holder.className = "lx-md-change-flag";
  holder.contentEditable = "false";
  const button = document.createElement("button");
  button.type = "button";
  // eslint-disable-next-line lingui/no-unlocalized-strings -- class names
  button.className = `lx-md-change-label lx-change is-${kind === "delete" ? "delete" : "insert"} lx-change-start lx-change-end`;
  button.dataset.lxChange = id;
  button.dataset.lxChangeBlock = "";
  button.textContent = tGlobal`Changed by ${author}`;
  button.addEventListener("mousedown", (event) => event.preventDefault());
  holder.append(button);
  return holder;
}

/** Words put in, marked between `start` and `end`; the spaces at either end stay bare. */
function insertedWords(doc: PmNode, start: number, end: number, change: TrackedChange, replaced: boolean): Decoration[] {
  const text = doc.textBetween(start, end);
  const { lead, trail } = changeWords(text.length === end - start ? text : "");
  const from = start + lead.length;
  const to = end - trail.length;
  const spec = { change, inclusiveStart: false, inclusiveEnd: false };
  const replaces = replaced && !lead;
  return [
    Decoration.inline(from, to, {
      class: replaces ? "lx-md-change lx-change is-insert is-replacement" : "lx-md-change lx-change is-insert",
      "data-lx-change": change.id,
      tabindex: "0",
    }, spec),
    ...changeEnds(from, to, change.id, { current: false, replaces }),
  ];
}

function peerCaret(name: string, color: string): HTMLElement {
  const caret = document.createElement("span");
  caret.className = "lx-md-peer-caret";
  caret.setAttribute("aria-hidden", "true");
  caret.style.setProperty("--lx-md-peer-color", color);
  const label = document.createElement("span");
  label.className = "lx-md-peer-caret-label";
  label.textContent = name;
  caret.append(label);
  return caret;
}

/**
 * Where an annotation's passage starts: an empty box a line of the passage's
 * type tall, which the pin in the margin is set level with
 * (chrome/annotation-margin.tsx).
 */
function pinAnchor(id: string, number: number, status: AnnotationStatus): HTMLElement {
  const anchor = document.createElement("span");
  anchor.className = "lx-md-annotation-anchor";
  anchor.dataset.lxCommentPin = id;
  anchor.dataset.annotationNumber = String(number);
  anchor.dataset.annotationStatus = status;
  anchor.contentEditable = "false";
  anchor.setAttribute("aria-hidden", "true");
  return anchor;
}

/** Text a suggestion would remove, shown at its place: it is not in the document. */
function removedWords(at: number, change: TrackedChange, drawn: { current: boolean; paired: boolean }): Decoration {
  const toDOM = () => {
    const removed = document.createElement("span");
    removed.className = "lx-md-change is-delete";
    removed.dataset.lxChange = change.id;
    removed.tabIndex = 0;
    const { lead, words, trail } = changeWords(change.text);
    const painted = document.createElement("span");
    // eslint-disable-next-line lingui/no-unlocalized-strings -- class names
    painted.className = ["lx-change is-delete lx-change-start lx-change-end", drawn.current && "is-current", drawn.paired && !trail && "is-replaced"]
      .filter(Boolean)
      .join(" ");
    painted.textContent = words;
    removed.append(lead, painted, trail);
    return removed;
  };
  return Decoration.widget(at, toDOM, {
    side: -1,
    ignoreSelection: true,
    key: `delete:${change.id}:${change.text}:${drawn.current}:${drawn.paired}`,
    change,
    paired: drawn.paired,
  });
}

/**
 * The two ends of an insertion's block, reaching past its words without
 * moving them (tracked-changes.css). Widgets rather than decorations on the
 * first and last characters, which would split the change into three spans,
 * each a tab stop and an anchor for its card.
 */
function changeEnds(from: number, to: number, id: string, { current, replaces }: { current: boolean; replaces: boolean }): Decoration[] {
  const end = (at: number, edge: "start" | "end") => Decoration.widget(at, () => {
    const cap = document.createElement("span");
    // eslint-disable-next-line lingui/no-unlocalized-strings -- class names
    cap.className = `lx-change is-insert lx-change-cap lx-change-${edge}${current ? " is-current" : ""}`;
    cap.setAttribute("aria-hidden", "true");
    return cap;
  }, { side: edge === "start" ? 1 : -1, ignoreSelection: true, key: `cap:${edge}:${id}:${current}`, capOf: id });
  // A replacement's new words start where the old ones end: no green under those.
  return replaces ? [end(to, "end")] : [end(from, "start"), end(to, "end")];
}

/** `decorations` with the changes the caret is on drawn stronger. */
function withCurrentChanges(decorations: DecorationSet, doc: PmNode, head: number): DecorationSet {
  const hits = decorations.find(head, head, (spec) => Boolean(spec.change));
  if (!hits.length) return decorations;
  const redrawn: Decoration[] = [];
  const replaced: Decoration[] = [];
  for (const hit of hits) {
    const change = hit.spec.change as TrackedChange;
    if (hit.from === hit.to) {
      replaced.push(hit);
      redrawn.push(removedWords(hit.from, change, { current: true, paired: Boolean(hit.spec.paired) }));
      continue;
    }
    const caps = decorations.find(hit.from, hit.to, (spec) => spec.capOf === change.id);
    replaced.push(...caps);
    redrawn.push(
      Decoration.inline(hit.from, hit.to, { class: "is-current" }),
      ...changeEnds(hit.from, hit.to, change.id, { current: true, replaces: caps.length === 1 }),
    );
  }
  return decorations.remove(replaced).add(doc, redrawn);
}
