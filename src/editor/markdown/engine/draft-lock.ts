/**
 * Timed drafting in the visual page: local input may only add at the writing
 * point. The rule is checked on the document each transaction produces, not on
 * the input that caused it, so a command nobody listed here (a toolbar, a
 * keymap, an input rule) cannot get past it. The host checks the Markdown it
 * receives a second time.
 *
 * Documents are compared as tokens: one per textblock opening (with where it
 * nests), character and inline atom. A split then reads as one inserted token,
 * and every token before and after the writing point must stay as it was.
 */
import { Extension, type Editor } from "@tiptap/core";
import type { Node as PmNode } from "@tiptap/pm/model";
import { Plugin, PluginKey, Selection, TextSelection, type EditorState, type Transaction } from "@tiptap/pm/state";
import { Transform } from "@tiptap/pm/transform";
import type { EditorView } from "@tiptap/pm/view";
import { isAccent } from "../../draft-accent";
import { CANONICAL } from "./canonical-meta";
import "./draft-lock.css";

export type DraftRefusal = "delete" | "cut" | "undo" | "image";

/** `pos` is the writing point; `from` is where the open composition began, else `pos`. */
type Lock = { pos: number; from: number };

export const draftKey = new PluginKey<Lock | null>("latticeDraftLock");

/** A textblock opening in a change's text; apart from "\n", which a hard break and code carry as written. */
export const BREAK = "\u2029";

export const drafting = (state: EditorState) => Boolean(draftKey.getState(state));

/**
 * Whether the line at `pos` holds nothing yet: an empty textblock, or what
 * follows a hard break that ends one. Markdown cannot keep such a line, so it
 * is written together with its first words.
 */
export function lineIsEmpty(doc: PmNode, pos: number): boolean {
  const $pos = doc.resolve(pos);
  if (!$pos.parent.isTextblock || $pos.parent.type.spec.code) return false;
  return $pos.parent.content.size === 0 || ($pos.nodeBefore?.type.name === "hardBreak" && !$pos.nodeAfter);
}

/** The end of the textblock before the one `pos` is in, or null at the start. */
export function lineBefore(doc: PmNode, pos: number): number | null {
  const $pos = doc.resolve(pos);
  if (!$pos.depth) return null;
  return Selection.findFrom(doc.resolve($pos.before()), -1, true)?.from ?? null;
}

/** `doc` without the empty textblock at `pos` and whatever held only it, and where that stood; null where there is none. */
export function withoutEmptyLine(doc: PmNode, pos: number): { doc: PmNode; at: number } | null {
  const $pos = doc.resolve(pos);
  if (!$pos.depth || !$pos.parent.isTextblock || $pos.parent.content.size) return null;
  let depth = $pos.depth;
  while (depth > 1 && $pos.node(depth - 1).childCount === 1) depth -= 1;
  return { doc: new Transform(doc).delete($pos.before(depth), $pos.after(depth)).doc, at: $pos.before(depth) };
}

/** Only an empty line went elsewhere, as Enter on an empty item takes it out of its list. */
function movesEmptyLine(before: PmNode, from: number, after: PmNode, to: number): boolean {
  const left = withoutEmptyLine(before, from);
  const right = left && withoutEmptyLine(after, to);
  if (!left || !right) return false;
  const next = tokens(right.doc);
  const old = tokens(left.doc);
  return old.length === next.length && old.every((token, index) => token.key === next[index]!.key);
}

/** A new line outside the code holding `pos` would be past its closing fence, not at the writing point. */
function leavesCode(before: PmNode, pos: number, after: PmNode, to: number): boolean {
  return Boolean(before.resolve(pos).parent.type.spec.code) && !after.resolve(to).parent.type.spec.code;
}

/** A table row and a heading are one line of Markdown each. */
function oneLine(doc: PmNode, pos: number): boolean {
  return inTable(doc, pos) || doc.resolve(pos).parent.type.name === "heading";
}

export function inTable(doc: PmNode, pos: number): boolean {
  const $pos = doc.resolve(pos);
  for (let depth = $pos.depth; depth > 0; depth -= 1) if ($pos.node(depth).type.spec.tableRole === "row") return true;
  return false;
}

function rows(doc: PmNode): number {
  let count = 0;
  doc.descendants((node) => {
    if (node.type.spec.tableRole === "row") count += 1;
    return !node.isTextblock;
  });
  return count;
}

type Token = { key: string; pos: number; text: string; block?: PmNode };

/** Text keys carry their marks; `latticeSource` only remembers authored bytes and shows nothing. */
function marksKey(node: PmNode): string {
  return node.marks
    .filter((mark) => mark.type.name !== "latticeSource")
    .map((mark) => `${mark.type.name}${JSON.stringify(mark.attrs)}`)
    .join();
}

/** `markup` and `blankBefore` only remember authored bytes, as `latticeSource` does. */
const attrsKey = (node: PmNode) => JSON.stringify(node.attrs, (name, value: unknown) => (name === "markup" || name === "blankBefore" ? undefined : value));

/** The tokens of the top-level children `first`..`last` of `doc`. */
function tokens(doc: PmNode, first = 0, last = doc.childCount): Token[] {
  const out: Token[] = [];
  const visit = (node: PmNode, pos: number, path: string) => {
    if (node.isText) {
      const marks = marksKey(node);
      let at = pos;
      for (const char of node.text!) {
        out.push({ key: `${char}${marks}`, pos: at, text: char });
        at += char.length;
      }
      return;
    }
    if (node.isLeaf) {
      out.push({ key: `@${path}${node.type.name}${attrsKey(node)}${marksKey(node)}`, pos, text: node.type.name === "hardBreak" ? "\\\n" : "", block: node });
      return;
    }
    // With its attributes: a ticked box or a changed heading level is a change too.
    const own = `${path}${node.type.name}${attrsKey(node)}/`;
    if (node.isTextblock) out.push({ key: `¶${own}`, pos, text: BREAK, block: node });
    let at = pos + 1;
    node.forEach((child) => {
      visit(child, at, own);
      at += child.nodeSize;
    });
  };
  let pos = 0;
  for (let index = 0; index < doc.childCount; index += 1) {
    if (index >= first && index < last) visit(doc.child(index), pos, "");
    pos += doc.child(index).nodeSize;
  }
  return out;
}

export type Insertion = {
  /** The added characters, atoms' text and textblock breaks, in order. */
  text: string;
  /** Characters before the writing point that the addition took the place of. */
  removed: string;
  /** A textblock was opened. */
  breaks: boolean;
};

const emptyParagraph = (token: Token) => token.block?.type.name === "paragraph" && token.block.childCount === 0;

/**
 * What turns `before` into `after` by adding at the writing point `pos`
 * (replacing only what follows `from`), or null when anything else changed.
 */
export function insertionAt(before: PmNode, after: PmNode, from: number, pos: number): Insertion | null {
  // Unchanged top-level blocks are the same objects: only the middle is read.
  const shared = Math.min(before.childCount, after.childCount);
  let head = 0;
  let headSize = 0;
  while (head < shared && before.child(head) === after.child(head) && headSize + before.child(head).nodeSize <= from - 1) {
    headSize += before.child(head).nodeSize;
    head += 1;
  }
  let tail = 0;
  let tailStart = before.content.size;
  while (
    tail < shared - head
    && before.child(before.childCount - 1 - tail) === after.child(after.childCount - 1 - tail)
    && tailStart - before.child(before.childCount - 1 - tail).nodeSize >= pos
  ) {
    tailStart -= before.child(before.childCount - 1 - tail).nodeSize;
    tail += 1;
  }
  const old = tokens(before, head, before.childCount - tail);
  const next = tokens(after, head, after.childCount - tail);
  const start = old.filter((token) => token.pos < from).length;
  const end = old.filter((token) => token.pos < pos).length;
  const stop = next.length - (old.length - end);
  if (stop < start) return null;
  for (let index = end; index < old.length; index += 1) if (next[index - end + stop]!.key !== old[index]!.key) return null;
  for (let index = 0; index < start; index += 1) if (next[index]!.key !== old[index]!.key) return null;
  const added = next.slice(start, stop);
  const removed = old.slice(start, end);
  return {
    text: added.map((token) => token.text).join(""),
    removed: removed.map((token) => token.text).join(""),
    breaks: added.some((token) => token.text === BREAK),
  };
}

/** Whether two documents show the same writing: empty paragraphs and trailing spaces aside. */
export function showsSame(left: PmNode, right: PmNode): boolean {
  const shown = (doc: PmNode) => {
    const out: string[] = [];
    const all = tokens(doc);
    // Read backwards so each token knows whether its line has anything after it.
    let ended = true;
    let written = false;
    for (let index = all.length - 1; index >= 0; index -= 1) {
      const token = all[index]!;
      if (token.text === BREAK) {
        if (written || !emptyParagraph(token)) out.push(token.key);
        ended = true;
        written = false;
        continue;
      }
      if (ended && (token.text === " " || token.text === "\\\n")) continue;
      ended = false;
      written = true;
      out.push(token.key);
    }
    return out;
  };
  const a = shown(left);
  const b = shown(right);
  return a.length === b.length && a.every((key, index) => key === b[index]);
}

export type DraftLockOptions = {
  refused: (editor: Editor, kind: DraftRefusal) => void;
  /** Plain text for the writing point, taken as Markdown source. */
  paste: (editor: Editor, text: string) => void;
  /** Write what is typed before Enter moves on from it; `paragraph` for a plain Enter. */
  enter: (editor: Editor, paragraph: boolean) => void;
  /** The line at the writing point is not in the file yet, so it may still move. */
  unwritten: (editor: Editor, doc: PmNode) => boolean;
};

/** Marks the text input that replaces what is still open to replacement (`Lock.from`). */
const REPLACES = "latticeDraftReplaces";

/** Turn the lock on at document position `pos`, or off with null. */
export function lockDraft(transaction: Transaction, pos: number | null): Transaction {
  return transaction.setMeta(draftKey, { pos });
}

/** Put the caret back at the writing point before new input lands. */
function caretToPoint(view: EditorView) {
  const lock = draftKey.getState(view.state);
  if (!lock) return;
  const { selection } = view.state;
  if (selection.empty && selection.from === lock.pos) return;
  view.dispatch(view.state.tr.setSelection(TextSelection.near(view.state.doc.resolve(lock.pos), -1)).scrollIntoView());
}

/** A long press swaps the letter just typed for an accented one; nothing else replaces. */
function isAccentSwap(view: EditorView, event: InputEvent, lock: Lock): boolean {
  const range = event.getTargetRanges()[0];
  if (!range) return false;
  const from = view.posAtDOM(range.startContainer, range.startOffset);
  const to = view.posAtDOM(range.endContainer, range.endOffset);
  const text = event.dataTransfer?.getData("text/plain") || event.data || "";
  return to === lock.pos && from === lock.pos - 1 && isAccent(view.state.doc.textBetween(from, to), text);
}

export function draftLockExtension(options: DraftLockOptions) {
  return Extension.create({
    name: "latticeDraftLock",
    // Ahead of input rules and keymaps, which would rewrite or delete.
    priority: 2000,
    addProseMirrorPlugins() {
      const { editor } = this;
      const refused = (kind: DraftRefusal) => options.refused(editor, kind);
      return [new Plugin<Lock | null>({
        key: draftKey,
        state: {
          init: () => null,
          apply(transaction, lock) {
            const meta = transaction.getMeta(draftKey) as { pos?: number | null; from?: number } | undefined;
            if (meta && meta.pos !== undefined) return meta.pos == null ? null : { pos: meta.pos, from: meta.pos };
            if (!lock) return null;
            let pos = transaction.mapping.map(lock.pos, 1);
            const composing = transaction.getMeta("composition") !== undefined;
            const { selection } = transaction;
            // Enter and lifting can put the new line elsewhere than where the point maps: it goes with the caret.
            if (transaction.docChanged && !composing && !transaction.getMeta(CANONICAL) && transaction.scrolledIntoView
              && selection.empty && lineIsEmpty(transaction.doc, selection.from)) pos = selection.from;
            if (meta?.from !== undefined) return { pos, from: meta.from };
            // A composition keeps its start, and so does the repair that may follow it.
            const composed = !transaction.docChanged || composing;
            return { pos, from: composed ? transaction.mapping.map(lock.from, -1) : pos };
          },
        },
        filterTransaction(transaction, state: EditorState) {
          const lock = draftKey.getState(state);
          if (!lock || !transaction.docChanged || transaction.getMeta(CANONICAL)) return true;
          // Once chosen, a composed word is written: only the input method itself may still change it.
          const from = transaction.getMeta("composition") !== undefined || transaction.getMeta(REPLACES) ? lock.from : lock.pos;
          const added = insertionAt(state.doc, transaction.doc, from, lock.pos);
          // A new table row would land after the rest of this one, not at the writing point.
          if (added && !(added.breaks && leavesCode(state.doc, lock.pos, transaction.doc, transaction.selection.from))) {
            return !(added.breaks && rows(state.doc) !== rows(transaction.doc)) && !(added.text.includes("\\\n") && oneLine(state.doc, lock.pos));
          }
          // A line the file already holds stays where it is.
          if (options.unwritten(editor, state.doc) && movesEmptyLine(state.doc, lock.pos, transaction.doc, transaction.selection.from)) return true;
          refused("delete");
          return false;
        },
        props: {
          attributes: (state): Record<string, string> => (drafting(state) ? { "data-drafting": "" } : {}),
          handleTextInput(view, from, to, text) {
            const lock = draftKey.getState(view.state);
            if (!lock || view.composing) return false;
            // A held key's accent, or a composition's last word read after its end.
            const replaces = view.state.selection.empty && lock.from <= from && from < to && to === lock.pos;
            const transaction = view.state.tr.insertText(text, replaces ? from : lock.pos, lock.pos);
            view.dispatch(transaction.setMeta(REPLACES, replaces).scrollIntoView());
            return true;
          },
          handleKeyDown(view, event) {
            if (!draftKey.getState(view.state) || event.isComposing || event.keyCode === 229) return false;
            if (event.key === "Backspace" || event.key === "Delete") {
              refused("delete");
              return true;
            }
            const typing = event.key === "Enter" || (event.key.length === 1 && !event.metaKey && !event.ctrlKey);
            if (typing) caretToPoint(view);
            if (event.key === "Enter") options.enter(editor, !event.shiftKey);
            return false;
          },
          handlePaste(view, event) {
            if (!draftKey.getState(view.state)) return false;
            const text = event.clipboardData?.getData("text/plain");
            if (text) options.paste(editor, text.replace(/\r\n?/g, "\n"));
            else if (Array.from(event.clipboardData?.items ?? []).some((item) => item.type.startsWith("image/"))) refused("image");
            return true;
          },
          handleDrop(view) {
            return Boolean(draftKey.getState(view.state));
          },
          handleDOMEvents: {
            cut(view, event) {
              if (!draftKey.getState(view.state)) return false;
              event.preventDefault();
              refused("cut");
              return true;
            },
            dragstart(view, event) {
              if (!draftKey.getState(view.state)) return false;
              event.preventDefault();
              return true;
            },
            compositionstart(view) {
              caretToPoint(view);
              const lock = draftKey.getState(view.state);
              // A new composition starts here, whatever the last one left.
              if (lock) view.dispatch(view.state.tr.setMeta(draftKey, { from: lock.pos }));
              return false;
            },
            beforeinput(view, event) {
              const lock = draftKey.getState(view.state);
              const type = (event as InputEvent).inputType;
              // An input method edits its own marked text; the filter holds it to that.
              if (!lock || view.composing || (event as InputEvent).isComposing || type === "deleteCompositionText") return false;
              if (type === "insertReplacementText" && isAccentSwap(view, event as InputEvent, lock)) {
                view.dispatch(view.state.tr.setMeta(draftKey, { from: lock.pos - 1 }));
                return false;
              }
              const kind: DraftRefusal | null = type.startsWith("history") ? "undo"
                : type === "deleteByCut" ? "cut"
                  : type.startsWith("delete") || type === "insertReplacementText" || type === "insertFromDrop" ? "delete"
                    : null;
              if (!kind) return false;
              event.preventDefault();
              refused(kind);
              return true;
            },
          },
        },
      })];
    },
  });
}
