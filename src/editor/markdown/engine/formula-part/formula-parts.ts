/**
 * Selecting part of a formula in the visual engine (spec R-INL-2, R-BLK-4):
 * the drag that starts or ends on one, the click that opens its field, and
 * what copy, delete, typing, paste and an input method do with a piece.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Extension, getTextBetween, getTextSerializersFromSchema } from "@tiptap/core";
import type { Node as ProseMirrorNode, Slice } from "@tiptap/pm/model";
import { NodeSelection, Plugin, PluginKey, TextSelection, type EditorState, type Selection, type Transaction } from "@tiptap/pm/state";
import { Transform } from "@tiptap/pm/transform";
import type { EditorView } from "@tiptap/pm/view";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { drafting } from "../draft-lock";
import { isHeld, nearestEnd, pieceText, readFormula, remainder, type Reading } from "./formula-glyphs";
import { isFormula, PartSelection, selectionBetween, type Part, type Point, type ReadFormula } from "./part-selection";
import { drawnFormula } from "./drawn-formula";
import { COPY_SYMBOLS_EVENT } from "./copy-symbols-event";
import type { End } from "./tex-piece";

/** Open a formula's field on `draft`, with `from`–`to` of it selected. */
export type FieldRequest = { id: number; pos: number; draft: string; from: number; to: number };

const key = new PluginKey<FieldRequest | null>("latticeFormulaParts");
const SURFACE = ".lx-md-math, .lx-md-math-display";
/** A press that moves less than this, in px, is a click. */
const DRAG_PX = 3;
let requests = 0;

/** The formula at `pos` as the page draws it, or null where its TeX cannot be told apart symbol by symbol. */
export function readAt(view: EditorView, pos: number): ReadFormula | null {
  const node = view.state.doc.nodeAt(pos);
  const dom = isFormula(node) ? view.nodeDOM(pos) : null;
  const drawn = dom instanceof Element ? drawnFormula(dom) : null;
  if (!drawn || drawn.formula.tex !== node!.attrs.tex) return null;
  const reading = readFormula(drawn.element, drawn.formula);
  return reading && { reading, formula: drawn.formula };
}

/** The formula whose drawing `target` is in, and its position. */
function formulaUnder(view: EditorView, target: EventTarget | Element | null): { element: Element; pos: number } | null {
  const element = (target as Element | null)?.closest?.(SURFACE);
  if (!element || !view.dom.contains(element)) return null;
  const node = element.closest(".lx-md-math, .lx-md-math-block")!;
  const at = view.posAtDOM(node, 0);
  // A block's view reports the position inside it or before it.
  const pos = [at, at - 1].find((candidate) => candidate >= 0 && isFormula(view.state.doc.nodeAt(candidate)));
  return pos == null ? null : { element, pos };
}

function pointAt(view: EditorView, event: MouseEvent): Point | null {
  const under = typeof document.elementFromPoint === "function" ? document.elementFromPoint(event.clientX, event.clientY) : event.target as Element;
  const formula = formulaUnder(view, under);
  if (formula) {
    const read = readAt(view, formula.pos);
    const end = read && nearestEnd(read.reading, event.clientX, event.clientY);
    return { pos: formula.pos, inside: end ? { ...read, end } : "whole" };
  }
  const found = view.posAtCoords({ left: event.clientX, top: event.clientY });
  return found ? { pos: found.pos } : null;
}

/** A drag under way; `selection` is what it means while it is over, or started on, a formula. */
type Drag = { anchor: Point; selection: Selection | null };
const drags = new WeakMap<EditorView, Drag>();

function show(view: EditorView, selection: Selection) {
  // Both ways: a plain text selection calls itself equal to a partial one with the same ends.
  const current = view.state.selection;
  if (!selection.eq(current) || !current.eq(selection)) view.dispatch(view.state.tr.setSelection(selection));
}

function press(view: EditorView, event: MouseEvent): boolean {
  if (event.button !== 0 || event.shiftKey || event.ctrlKey || drafting(view.state)) return false;
  const formula = formulaUnder(view, event.target);
  if (!formula) {
    pressText(view, event);
    return false;
  }
  event.preventDefault();
  const { selection } = view.state;
  // A press on the formula already selected keeps its field, so the focus stays there until a drag starts.
  const selected = selection instanceof NodeSelection && selection.from === formula.pos;
  if (view.editable && !selected) view.focus();
  const anchor = pointAt(view, event) ?? { pos: formula.pos, inside: "whole" as const };
  const drag: Drag = { anchor, selection: null };
  drags.set(view, drag);
  let moved = false;
  const move = (next: MouseEvent) => {
    if (!moved && Math.hypot(next.clientX - event.clientX, next.clientY - event.clientY) < DRAG_PX) return;
    if (!moved && view.editable) view.focus();
    moved = true;
    const head = pointAt(view, next);
    if (!head) return;
    drag.selection = selectionBetween(view.state.doc, anchor, head);
    show(view, drag.selection);
  };
  follow(view, move, () => {
    if (!moved) click(view, formula.pos, anchor, event.detail);
  });
  return true;
}

/** A drag that starts in text is the browser's, until it runs onto a formula. */
function pressText(view: EditorView, press: MouseEvent) {
  let drag: Drag | null = null;
  follow(view, (next) => {
    // Folding, zooming and resizing take their presses by preventing them, after this handler has seen them.
    if (press.defaultPrevented) return;
    if (!drag) {
      // Asked at the first move, before the page can have scrolled.
      const anchor = view.posAtCoords({ left: press.clientX, top: press.clientY });
      if (!anchor) return;
      drag = { anchor: { pos: anchor.pos }, selection: null };
      drags.set(view, drag);
    }
    const head = pointAt(view, next);
    if (!head) return;
    if (!head.inside && !drag.selection) return;
    drag.selection = selectionBetween(view.state.doc, drag.anchor, head);
    show(view, drag.selection);
    if (!head.inside) drag.selection = null;
  }, () => {});
}

function follow(view: EditorView, move: (event: MouseEvent) => void, release: () => void) {
  const owner = view.dom.ownerDocument;
  const moved = (event: MouseEvent) => {
    // The release happened where no event reached the page.
    if (event.buttons === 0) end();
    else move(event);
  };
  const end = () => {
    owner.removeEventListener("mousemove", moved);
    owner.removeEventListener("mouseup", up);
    drags.delete(view);
  };
  const up = () => {
    end();
    release();
  };
  owner.addEventListener("mousemove", moved);
  owner.addEventListener("mouseup", up);
}

function click(view: EditorView, pos: number, at: Point, detail: number) {
  if (!view.editable) return;
  const node = view.state.doc.nodeAt(pos)!;
  if (detail >= 2 && at.inside && at.inside !== "whole") {
    const { item, onBase } = at.inside.end;
    const source = onBase && item.base ? item.base : item;
    openField(view, pos, String(node.attrs.tex), source.s, source.e);
    return;
  }
  const { selection } = view.state;
  if (!(selection instanceof NodeSelection) || selection.from !== pos) view.dispatch(view.state.tr.setSelection(NodeSelection.create(view.state.doc, pos)));
}

function openField(view: EditorView, pos: number, draft: string, from: number, to: number) {
  const request: FieldRequest = { id: (requests += 1), pos, draft, from, to };
  view.dispatch(view.state.tr.setSelection(NodeSelection.create(view.state.doc, pos)).setMeta(key, request));
}

/** Open the field with the part's piece replaced by `text`, or selected when there is nothing to put there. */
function replaceInField(view: EditorView, part: Part, text: string | null) {
  const { tex } = part.formula;
  const { from, to } = part.piece;
  if (text == null) return openField(view, part.pos, tex, from, to);
  const head = tex.slice(0, from);
  // A command word must not swallow the letters typed after it.
  const typed = /\\[a-zA-Z@]+$/.test(head) && /^[a-zA-Z@]/.test(text) ? ` ${text}` : text;
  openField(view, part.pos, head + typed + tex.slice(to), from + typed.length, from + typed.length);
}

/** The part whose field must take an edit: the selection lies within one formula, or a formula would not stay whole. */
function fieldPart(selection: PartSelection): Part | null {
  const [first] = selection.parts;
  if (!first) return null;
  if (selection.from === first.pos && selection.to === first.pos + selection.$from.doc.nodeAt(first.pos)!.nodeSize) return first;
  return selection.parts.find((part) => remainder(part.reading, part.piece, part.formula) === null) ?? null;
}

const partSelection = (view: EditorView) =>
  view.editable && !drafting(view.state) && view.state.selection instanceof PartSelection && view.state.selection.parts.length
    ? view.state.selection
    : null;

/** Delete the selected piece, or show it in the field where the formula would not stay whole without it. */
function remove(view: EditorView, selection: PartSelection) {
  const broken = selection.parts.find((part) => remainder(part.reading, part.piece, part.formula) === null);
  if (broken) replaceInField(view, broken, null);
  else view.dispatch(view.state.tr.deleteSelection().scrollIntoView());
}

/**
 * Text arriving over the selection. True when the field took it; false when the
 * selection has been deleted and the text belongs at the caret.
 */
function takeText(view: EditorView, selection: PartSelection, text: string | null): boolean {
  const part = fieldPart(selection);
  if (part) {
    replaceInField(view, part, text);
    return true;
  }
  view.dispatch(view.state.tr.deleteSelection());
  return false;
}

/** TeX copied from the page carries its dollars; the formula's field holds none. */
export function withoutDollars(text: string): string {
  return /^\s*(\$\$?)((?:\\.|[^\\$])+)\1\s*$/.exec(text)?.[2]?.trim() ?? text;
}

/** The selection as the symbols the page shows, formulas included (⇧⌘C). */
function selectionSymbols(state: EditorState, view: EditorView): string {
  const { selection, doc, schema } = state;
  const transform = new Transform(doc);
  const formulas: number[] = [];
  doc.nodesBetween(selection.from, selection.to, (node, pos) => {
    if (isFormula(node)) formulas.push(pos);
    return !isFormula(node);
  });
  const parts = selection instanceof PartSelection ? selection.parts : [];
  for (const pos of formulas.reverse()) {
    const node = doc.nodeAt(pos)!;
    const part = parts.find((candidate) => candidate.pos === pos);
    const read = part ?? readAt(view, pos);
    const text = read ? wholeText(read.reading, part) : String(node.attrs.tex);
    const content = node.isInline ? schema.text(text) : schema.nodes.paragraph!.create(null, schema.text(text));
    transform.replaceWith(pos, pos + node.nodeSize, content);
  }
  return getTextBetween(transform.doc, { from: transform.mapping.map(selection.from, -1), to: transform.mapping.map(selection.to, 1) }, { textSerializers: getTextSerializersFromSchema(schema) });
}

function wholeText(reading: Reading, part?: Part): string {
  if (part) return pieceText(reading, part.piece) || " ";
  let text = "";
  for (const ink of reading.ink) if (ink.char) text += (ink.space && text ? " " : "") + ink.char;
  return text || " ";
}

function copySymbols(view: EditorView): boolean {
  if (view.state.selection.empty) return false;
  void writeText(selectionSymbols(view.state, view));
  return true;
}

/** Where each partial formula's highlight goes, and the symbols of it that stay clear. */
export function partRects(view: EditorView, part: Part): { selected: DOMRect[]; clear: DOMRect[] } {
  // Read again: the page may have redrawn the formula since it was selected.
  const read = readAt(view, part.pos);
  const selected: DOMRect[] = [];
  const clear: DOMRect[] = [];
  if (!read) return { selected, clear };
  for (const ink of read.reading.ink) (ink.end && isHeld(part.piece, { ...ink, end: sameEnd(read.reading, part, ink.end) }) ? selected : clear).push(...ink.rects());
  return { selected, clear };
}

/** `end` of a later reading of the same TeX, as an end of the reading the piece was made from. */
function sameEnd(reading: Reading, part: Part, end: End): End {
  return reading.tree === part.reading.tree ? end : { ...end, item: part.reading.tree.items[end.item.id]! };
}

function keydown(view: EditorView, event: KeyboardEvent): boolean {
  if ((event.metaKey || event.ctrlKey) && event.shiftKey && !event.altKey && event.key.toLowerCase() === "c") return copySymbols(view);
  const selection = partSelection(view);
  if (!selection || event.isComposing || event.keyCode === 229) return false;
  if (event.key === "Backspace" || event.key === "Delete") {
    remove(view, selection);
    return true;
  }
  if (event.metaKey || event.ctrlKey) return false;
  if (event.key === "Enter") return takeText(view, selection, null);
  if (event.key.length !== 1) return false;
  const part = fieldPart(selection);
  if (part) replaceInField(view, part, event.key);
  // Left to the browser, the key then types at the caret the deletion leaves.
  else view.dispatch(view.state.tr.deleteSelection());
  return Boolean(part);
}

function cut(view: EditorView, event: ClipboardEvent): boolean {
  const selection = partSelection(view);
  if (!selection || !event.clipboardData) return false;
  const broken = selection.parts.find((part) => remainder(part.reading, part.piece, part.formula) === null);
  if (!broken) return false;
  const { dom, text } = view.serializeForClipboard(selection.content());
  event.clipboardData.setData("text/html", dom.innerHTML);
  event.clipboardData.setData("text/plain", text);
  event.preventDefault();
  replaceInField(view, broken, null);
  return true;
}

/**
 * An input method composes where the caret is, and over a selected atom would
 * take the whole formula with it. So it composes beside the formula, and what
 * it wrote then moves into the field, or stays as text where the selection
 * could be deleted outright.
 */
const composing = new WeakMap<EditorView, { part: Part; caret: number; selection: Selection }>();

function compositionstart(view: EditorView) {
  const selection = partSelection(view);
  if (!selection) return false;
  const part = fieldPart(selection);
  if (!part) {
    view.dispatch(view.state.tr.deleteSelection());
    return false;
  }
  const after = part.pos + view.state.doc.nodeAt(part.pos)!.nodeSize;
  const caret = TextSelection.near(view.state.doc.resolve(after));
  view.dispatch(view.state.tr.setSelection(caret));
  composing.set(view, { part, caret: caret.from, selection });
  return false;
}

function compositionend(view: EditorView, event: CompositionEvent) {
  const under = composing.get(view);
  if (!under) return false;
  composing.delete(view);
  const written = event.data;
  // After the editor has read the composed text from the page.
  setTimeout(() => {
    if (view.isDestroyed) return;
    const { state } = view;
    const to = under.caret + written.length;
    if (written && to <= state.doc.content.size && state.doc.textBetween(under.caret, to) === written) view.dispatch(state.tr.delete(under.caret, to));
    if (view.state.doc.nodeAt(under.part.pos)?.attrs.tex !== under.part.formula.tex) return;
    if (written) replaceInField(view, under.part, written);
    else show(view, under.selection.map(view.state.doc, new Transform(view.state.doc).mapping));
  }, 60);
  return false;
}

function requested(state: EditorState, tr: Transaction, previous: FieldRequest | null): FieldRequest | null {
  const next = tr.getMeta(key) as FieldRequest | undefined;
  if (next) return next;
  if (!previous || !(state.selection instanceof NodeSelection)) return null;
  const pos = tr.mapping.map(previous.pos);
  return state.selection.from === pos ? { ...previous, pos } : null;
}

/** The field the last click, key or paste asked for, while its formula stays selected. */
export const fieldRequest = (state: EditorState) => key.getState(state) ?? null;

function formulaPartsPlugin(): Plugin<FieldRequest | null> {
  return new Plugin<FieldRequest | null>({
    key,
    view(view) {
      const copy = () => {
        if (view.hasFocus()) copySymbols(view);
      };
      window.addEventListener(COPY_SYMBOLS_EVENT, copy);
      return { destroy: () => window.removeEventListener(COPY_SYMBOLS_EVENT, copy) };
    },
    state: {
      init: () => null,
      apply: (tr, previous, _old, state) => requested(state, tr, previous),
    },
    props: {
      // The page's own reading of the range would forget which piece is meant.
      createSelectionBetween(view, $anchor, $head) {
        const drag = drags.get(view);
        if (drag?.selection) return drag.selection;
        const { selection } = view.state;
        return selection instanceof PartSelection && selection.anchor === $anchor.pos && selection.head === $head.pos ? selection : null;
      },
      clipboardTextSerializer(_slice: Slice, view: EditorView) {
        const { selection, doc, schema } = view.state;
        if (!(selection instanceof PartSelection)) return "";
        const patched: ProseMirrorNode = selection.patched(doc);
        return getTextBetween(patched, { from: selection.from, to: selection.to }, { textSerializers: getTextSerializersFromSchema(schema) });
      },
      handleKeyDown: keydown,
      handleTextInput(view, _from, _to, text) {
        const selection = partSelection(view);
        if (!selection) return false;
        if (!takeText(view, selection, text)) view.dispatch(view.state.tr.insertText(text));
        return true;
      },
      handlePaste(view, event) {
        const selection = partSelection(view);
        const text = event.clipboardData?.getData("text/plain");
        // False after a deletion: the editor then pastes at the caret, as it would anywhere.
        return selection && text ? takeText(view, selection, withoutDollars(text)) : false;
      },
      handleDOMEvents: {
        mousedown: press,
        cut,
        compositionstart,
        compositionend,
        beforeinput(view, event) {
          const selection = partSelection(view);
          if (!selection || !event.inputType.startsWith("delete") || event.inputType === "deleteByCut") return false;
          event.preventDefault();
          remove(view, selection);
          return true;
        },
        // Dragging the selection would move whole formulas.
        dragstart(view, event) {
          if (!(view.state.selection instanceof PartSelection)) return false;
          event.preventDefault();
          return true;
        },
      },
    },
  });
}

export const FormulaParts = Extension.create({
  name: "latticeFormulaParts",
  // Before the editor's own Backspace and Delete, and before the text serializer for a copy.
  priority: 1500,
  addProseMirrorPlugins: () => [formulaPartsPlugin()],
});
