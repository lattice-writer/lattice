/**
 * Selecting part of a formula in the visual engine (spec R-INL-2, R-BLK-4):
 * the drag that starts or ends on one, the click that opens its field, and
 * what copy, delete, typing, paste and an input method do with a piece.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Extension } from "@tiptap/core";
import { Fragment, type Slice } from "@tiptap/pm/model";
import { NodeSelection, Plugin, PluginKey, Selection, TextSelection, type EditorState, type Transaction } from "@tiptap/pm/state";
import { Transform } from "@tiptap/pm/transform";
import type { EditorView } from "@tiptap/pm/view";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { drafting } from "../draft-lock";
import { passageText } from "../paper-copy";
import { crossed, endInto, endsBetween, nearestEnd, strokeAt, type Spot } from "./formula-aim";
import { formulaText, isHeld, pieceText, readFormula, remainder, type Reading } from "./formula-glyphs";
import { isFormula, PartSelection, selectionBetween, type Part, type Point, type ReadFormula } from "./part-selection";
import { drawnFormula, pageMacros } from "./drawn-formula";
import { registerPassage } from "./selected-passage";
import { COPY_SYMBOLS_EVENT } from "./copy-symbols-event";
import { join, type End } from "./tex-piece";

/** Open a formula's field on `draft`, with `from`–`to` of it selected. */
export type FieldRequest = { id: number; pos: number; draft: string; from: number; to: number };

/**
 * An input method composing beside a formula: the selection it was over, where it composes, and the
 * paragraph made for it where the document has no line of text. All three move with every change.
 */
type Composing = { selection: Selection; caret: number; temp: number | null };
type State = { request: FieldRequest | null; composing: Composing | null };

const key = new PluginKey<State>("latticeFormulaParts");
const SURFACE = ".lx-md-math, .lx-md-math-display";
/** A press that moves less than this, in px, is a click, unless it passes a symbol's middle after `SHORT_DRAG_PX`. */
const DRAG_PX = 3;
const SHORT_DRAG_PX = 2;
/** How far above or below an inline formula the pointer is still on it, in px: WebKit gives that strip to the line above. */
const STRIP_PX = 6;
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

/** An inline formula's strip is its own line's: past that, the pointer is on the next line's text. */
function ownLine<T extends { element: Element }>(found: T | null, y: number): T | null {
  if (!found?.element.matches(".lx-md-math")) return null;
  const box = found.element.getBoundingClientRect();
  const leading = (parseFloat(getComputedStyle(found.element.parentElement!).lineHeight) - box.height) / 2;
  const away = Math.max(box.top - y, y - box.bottom);
  // No line height to read (`normal`): the whole strip.
  // Rounded up: a pointer's position is a whole pixel, the box's is not.
  return Number.isNaN(leading) || away <= Math.max(Math.ceil(leading), 1) ? found : null;
}

/** The formula the pointer is on, an inline one from its strip too. */
function formulaAt(view: EditorView, event: MouseEvent) {
  if (typeof document.elementFromPoint !== "function") return formulaUnder(view, event.target);
  const at = (dy: number) => formulaUnder(view, document.elementFromPoint(event.clientX, event.clientY + dy));
  return at(0) ?? ownLine(at(STRIP_PX), event.clientY) ?? ownLine(at(-STRIP_PX), event.clientY);
}

/** A point and where the pointer was; `stroke` is the fraction or root a press on its bar or sign starts from. */
type Held = Point & Spot & { stroke?: End | null };

function pointAt(view: EditorView, event: MouseEvent): Held | null {
  const x = event.clientX;
  let y = event.clientY;
  const formula = formulaAt(view, event);
  if (formula) {
    // From the strip, the column decides the symbol, not whichever reaches highest or lowest.
    const box = formula.element.getBoundingClientRect();
    if (box.height > 4) y = Math.min(Math.max(y, box.top + 2), box.bottom - 2);
    const read = readAt(view, formula.pos);
    const end = read && nearestEnd(read.reading, { x, y });
    return { pos: formula.pos, inside: end ? { ...read, end } : "whole", x, y };
  }
  const found = view.posAtCoords({ left: x, top: y });
  return found ? { pos: found.pos, x, y } : null;
}

/** What a drag between two points selects. */
function between(doc: EditorState["doc"], anchor: Held, head: Held): Selection {
  const a = anchor.inside;
  const b = head.inside;
  if (a && a !== "whole" && b && b !== "whole" && anchor.pos === head.pos) {
    const ends = anchor.stroke ? [anchor.stroke, b.end] : endsBetween(a.reading, anchor, head);
    if (ends) return selectionBetween(doc, { pos: anchor.pos, inside: { ...a, end: ends[0]! } }, { pos: head.pos, inside: { ...b, end: ends[1]! } });
  }
  // One end in a formula and the other outside it. A formula and the text right before it share a position; the text comes first.
  const forward = anchor.pos < head.pos || (anchor.pos === head.pos && !a);
  const entered = (point: Held, first: boolean): Point => {
    const inside = point.inside;
    if (!inside || inside === "whole") return point;
    const end = point.stroke ?? endInto(inside.reading, point, first);
    return end ? { pos: point.pos, inside: { ...inside, end } } : point;
  };
  return selectionBetween(doc, entered(anchor, forward), entered(head, !forward));
}

/** A drag under way; `selection` is what it means while it is over, or started on, a formula. */
type Drag = { anchor: Held; selection: Selection | null };
const drags = new WeakMap<EditorView, Drag>();
/** Where the last drag over a formula started, for a Shift-press to extend. */
const extents = new WeakMap<EditorView, { anchor: Held; selection: Selection }>();

function drawDrag(view: EditorView, drag: Drag, head: Held) {
  drag.selection = between(view.state.doc, drag.anchor, head);
  extents.set(view, { anchor: drag.anchor, selection: drag.selection });
  show(view, drag.selection);
}

/** What a drag under way on a formula selects, which the browser's own range cannot show on an editable page. */
export function draggedSelection(view: EditorView): Selection | null {
  const selection = drags.get(view)?.selection;
  // Not once the document has changed under the drag: its positions are the old one's.
  return selection && selection.$anchor.doc === view.state.doc ? selection : null;
}

function show(view: EditorView, selection: Selection) {
  // Both ways: a plain text selection calls itself equal to a partial one with the same ends.
  const current = view.state.selection;
  if (!selection.eq(current) || !current.eq(selection)) view.dispatch(view.state.tr.setSelection(selection));
  // A read-only page takes no focus, so the editor writes nothing into the browser's selection; a copy needs one.
  if (view.editable) return;
  const anchor = view.domAtPos(selection.anchor);
  const head = view.domAtPos(selection.head);
  view.dom.ownerDocument.getSelection()?.setBaseAndExtent(anchor.node, anchor.offset, head.node, head.offset);
}

/** The document changed under a drag: what it started on is no longer there. */
function stale(view: EditorView, point: Point): boolean {
  const { doc } = view.state;
  if (point.pos > doc.content.size) return true;
  if (!point.inside) return false;
  const node = doc.nodeAt(point.pos);
  return !isFormula(node) || (point.inside !== "whole" && node!.attrs.tex !== point.inside.formula.tex);
}

/** Shift: from where the selection started to the formula pressed, or from a piece of a formula to anywhere. */
function extend(view: EditorView, event: MouseEvent): boolean {
  const { selection } = view.state;
  const kept = extents.get(view);
  // Both ways, as in `show`.
  const from = kept && kept.selection.eq(selection) && selection.eq(kept.selection) && kept.selection.$anchor.doc === view.state.doc ? kept.anchor : null;
  if (!formulaUnder(view, event.target) && !(from && selection instanceof PartSelection)) return false;
  event.preventDefault();
  if (view.editable) view.focus();
  const drag: Drag = { anchor: from ?? { pos: selection.anchor, x: 0, y: 0 }, selection: null };
  drags.set(view, drag);
  const move = (next: MouseEvent) => {
    const head = pointAt(view, next);
    if (head && !stale(view, drag.anchor)) drawDrag(view, drag, head);
  };
  move(event);
  follow(view, move, () => {});
  return true;
}

function press(view: EditorView, event: MouseEvent): boolean {
  if (event.button !== 0 || event.ctrlKey || drafting(view.state)) return false;
  if (event.shiftKey) return extend(view, event);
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
  const anchor: Held = pointAt(view, event) ?? { pos: formula.pos, inside: "whole", x: event.clientX, y: event.clientY };
  const reading = anchor.inside && anchor.inside !== "whole" ? anchor.inside.reading : null;
  anchor.stroke = reading && strokeAt(reading, anchor);
  const drag: Drag = { anchor, selection: null };
  drags.set(view, drag);
  let moved = false;
  const move = (next: MouseEvent) => {
    const far = Math.hypot(next.clientX - event.clientX, next.clientY - event.clientY);
    if (!moved && far < DRAG_PX && !(far >= SHORT_DRAG_PX && reading && crossed(reading, anchor, next.clientX))) return;
    if (!moved && view.editable) view.focus();
    moved = true;
    const head = pointAt(view, next);
    if (head && !stale(view, anchor)) drawDrag(view, drag, head);
  };
  follow(view, move, () => {
    if (!moved && !stale(view, anchor)) click(view, formula.pos, anchor, event.detail);
  });
  return true;
}

/** A drag that starts in text is the browser's, until it runs onto a formula; from a formula's strip it starts on the formula. */
function pressText(view: EditorView, press: MouseEvent) {
  let drag: Drag | null = null;
  follow(view, (next) => {
    // Folding, zooming and resizing take their presses by preventing them, after this handler has seen them.
    if (press.defaultPrevented) return;
    if (!drag) {
      // A click that slips stays a click.
      if (Math.hypot(next.clientX - press.clientX, next.clientY - press.clientY) < DRAG_PX) return;
      // Asked at the first move, before the page can have scrolled.
      const anchor = pointAt(view, press);
      if (!anchor) return;
      drag = { anchor, selection: null };
      drags.set(view, drag);
    }
    const head = pointAt(view, next);
    if (!head || stale(view, drag.anchor)) return;
    const text = !head.inside && !drag.anchor.inside;
    if (text && !drag.selection) return;
    drawDrag(view, drag, head);
    if (text) drag.selection = null;
  }, () => {});
}

/** Stops the drag a view is following. */
const following = new WeakMap<EditorView, () => void>();

function follow(view: EditorView, move: (event: MouseEvent) => void, release: () => void) {
  following.get(view)?.();
  const owner = view.dom.ownerDocument;
  const moved = (event: MouseEvent) => {
    // The release happened where no event reached the page.
    if (event.buttons === 0) end();
    else move(event);
  };
  const end = () => {
    owner.removeEventListener("mousemove", moved);
    owner.removeEventListener("mouseup", up, true);
    drags.delete(view);
    following.delete(view);
  };
  following.set(view, end);
  const up = (event: MouseEvent) => {
    // Where the button is let go, which may be past the last move.
    move(event);
    end();
    release();
  };
  owner.addEventListener("mousemove", moved);
  // Captured: the selection is settled before anything on the page reads it at this release.
  owner.addEventListener("mouseup", up, true);
}

function click(view: EditorView, pos: number, at: Point, detail: number) {
  if (!view.editable) {
    // Nothing to open: a double-click selects the symbol itself.
    if (detail >= 2 && at.inside && at.inside !== "whole") show(view, selectionBetween(view.state.doc, at, at));
    return;
  }
  const node = view.state.doc.nodeAt(pos)!;
  if (detail >= 2 && at.inside && at.inside !== "whole") {
    const { item, onBase } = at.inside.end;
    // A base opens alone only beside scripts with rows of their own: a mark (a prime too) opens with it.
    const source = onBase && item.base && item.scripts!.every((script) => script.row) ? item.base : item;
    openField(view, pos, String(node.attrs.tex), source.s, source.e);
    return;
  }
  const { selection } = view.state;
  if (!(selection instanceof NodeSelection) || selection.from !== pos) view.dispatch(view.state.tr.setSelection(NodeSelection.create(view.state.doc, pos)));
}

function openField(view: EditorView, pos: number, draft: string, from: number, to: number) {
  const request: FieldRequest = { id: (requests += 1), pos, draft, from, to };
  view.dispatch(view.state.tr.setSelection(NodeSelection.create(view.state.doc, pos)).setMeta(key, { request }));
}

/** Open the field with the part's piece replaced by `text`, or selected when there is nothing to put there. */
function replaceInField(view: EditorView, part: Part, text: string | null) {
  const { tex } = part.formula;
  const { from, to } = part.piece;
  if (text == null) return openField(view, part.pos, tex, from, to);
  // A command word, typed or already there, must not swallow the letters after it.
  const head = join(tex.slice(0, from), text);
  openField(view, part.pos, join(head, tex.slice(to)), head.length, head.length);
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
    const text = symbolsAt(view, pos, parts.find((candidate) => candidate.pos === pos));
    if (!text) transform.delete(pos, pos + node.nodeSize);
    else transform.replaceWith(pos, pos + node.nodeSize, Fragment.from(node.isInline ? schema.text(text) : schema.nodes.paragraph!.create(null, schema.text(text))));
  }
  return passageText(transform.doc, schema, transform.mapping.map(selection.from, -1), transform.mapping.map(selection.to, 1));
}

/** The formula at `pos`, or the selected piece of it, as plain text. A formula never drawn or read is rendered. */
function symbolsAt(view: EditorView, pos: number, part?: Part): string {
  if (part) return pieceText(part.reading, part.piece);
  const node = view.state.doc.nodeAt(pos)!;
  const tex = String(node.attrs.tex);
  const dom = view.nodeDOM(pos);
  const drawn = dom instanceof Element ? drawnFormula(dom) : null;
  const formula = drawn?.formula ?? { tex, display: !node.isInline, macros: pageMacros(view.dom) };
  return formulaText(formula, drawn?.element) ?? tex;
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
function compositionstart(view: EditorView) {
  const selection = partSelection(view);
  if (!selection) return false;
  const part = fieldPart(selection);
  if (!part) {
    view.dispatch(view.state.tr.deleteSelection());
    return false;
  }
  const { doc, schema, tr } = view.state;
  const after = part.pos + doc.nodeAt(part.pos)!.nodeSize;
  // A text caret only: a block beside the formula would be selected, and composed over, instead.
  const beside = Selection.findFrom(doc.resolve(after), 1, true) ?? Selection.findFrom(doc.resolve(part.pos), -1, true);
  let temp: number | null = null;
  if (!beside) tr.insert((temp = after), schema.nodes.paragraph!.create()).setMeta("addToHistory", false);
  const caret = beside ? beside.from : after + 1;
  view.dispatch(tr.setSelection(TextSelection.create(tr.doc, caret)).setMeta(key, { composing: { selection, caret, temp } }));
  return false;
}

function compositionend(view: EditorView, event: CompositionEvent) {
  if (!key.getState(view.state)?.composing) return false;
  const written = event.data;
  // After the editor has read the composed text from the page.
  setTimeout(() => {
    if (view.isDestroyed) return;
    const under = key.getState(view.state)!.composing;
    // Gone with its formula or its place: what was written stays where it is.
    if (!under) return;
    const { caret } = under;
    const to = caret + written.length;
    if (written && to <= view.state.doc.content.size && view.state.doc.textBetween(caret, to) === written) view.dispatch(view.state.tr.delete(caret, to));
    const { composing } = key.getState(view.state)!;
    if (!composing) return;
    const made = composing.temp == null ? null : view.state.doc.nodeAt(composing.temp);
    if (made?.type.name === "paragraph" && !made.content.size) view.dispatch(view.state.tr.delete(composing.temp!, composing.temp! + made.nodeSize).setMeta("addToHistory", false));
    const { selection } = key.getState(view.state)!.composing ?? composing;
    view.dispatch(view.state.tr.setMeta(key, { composing: null }));
    const part = selection instanceof PartSelection ? fieldPart(selection) : null;
    if (part && written) replaceInField(view, part, written);
    else if (!written) show(view, selection);
  }, 60);
  return false;
}

function applied(tr: Transaction, previous: State, state: EditorState): State {
  const meta = (tr.getMeta(key) ?? {}) as Partial<State>;
  return { request: meta.request ?? keptRequest(tr, previous.request, state), composing: "composing" in meta ? meta.composing! : movedComposing(tr, previous.composing) };
}

function keptRequest(tr: Transaction, previous: FieldRequest | null, state: EditorState): FieldRequest | null {
  if (!previous || !(state.selection instanceof NodeSelection)) return null;
  const pos = tr.mapping.map(previous.pos);
  return state.selection.from === pos ? { ...previous, pos } : null;
}

/** Null once the formula it was over is gone or rewritten, or the place it composes at is. */
function movedComposing(tr: Transaction, previous: Composing | null): Composing | null {
  if (!previous || !tr.docChanged) return previous;
  const selection = previous.selection.map(tr.doc, tr.mapping);
  const caret = tr.mapping.mapResult(previous.caret, -1);
  if (!(selection instanceof PartSelection) || caret.deleted) return null;
  return { selection, caret: caret.pos, temp: previous.temp == null ? null : tr.mapping.map(previous.temp, -1) };
}

/** The field the last click, key or paste asked for, while its formula stays selected. */
export const fieldRequest = (state: EditorState) => key.getState(state)?.request ?? null;

/** The selected pieces as a quote says them, and where the last one ends on screen. */
function passage(view: EditorView) {
  const { selection, schema, doc } = view.state;
  if (!(selection instanceof PartSelection) || !selection.parts.length) return null;
  const last = selection.parts.at(-1)!;
  const ends = last.pos + doc.nodeAt(last.pos)!.nodeSize === selection.to;
  return {
    text: passageText(selection.patched(doc), schema, selection.from, selection.to),
    end: ends ? partRects(view, last).selected.at(-1) : undefined,
  };
}

function formulaPartsPlugin(): Plugin<State> {
  return new Plugin<State>({
    key,
    view(view) {
      const copy = () => {
        // A read-only page takes no focus: its selection says where the person is.
        const at = view.dom.ownerDocument.getSelection()?.anchorNode;
        if (view.hasFocus() || (!view.editable && at && view.dom.contains(at))) copySymbols(view);
      };
      registerPassage(view.dom, () => passage(view));
      window.addEventListener(COPY_SYMBOLS_EVENT, copy);
      return {
        destroy: () => {
          following.get(view)?.();
          window.removeEventListener(COPY_SYMBOLS_EVENT, copy);
        },
      };
    },
    state: {
      init: () => ({ request: null, composing: null }),
      apply: (tr, previous, _old, state) => applied(tr, previous, state),
    },
    props: {
      // The page's own reading of the range would forget which piece is meant.
      createSelectionBetween(view, $anchor, $head) {
        const drag = drags.get(view);
        if (drag?.selection && drag.selection.$anchor.doc === $anchor.doc) return drag.selection;
        const { selection } = view.state;
        return selection instanceof PartSelection && selection.anchor === $anchor.pos && selection.head === $head.pos ? selection : null;
      },
      clipboardTextSerializer(_slice: Slice, view: EditorView) {
        const { selection, doc, schema } = view.state;
        if (!(selection instanceof PartSelection)) return "";
        return passageText(selection.patched(doc), schema, selection.from, selection.to);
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
