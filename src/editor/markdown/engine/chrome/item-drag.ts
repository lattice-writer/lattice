/**
 * Moving a block or list item by pointer drag (block-controls.tsx's grip,
 * list-folds.ts's bullet, an image, an HTML block's label and a task's box).
 * The drag is ProseMirror transactions, not native drag and drop, so it
 * behaves the same in WebKit. Without a move of more than 4 px a press and
 * release is a click, which the caller decides what it means. A block selected
 * together with others (block-selection.ts) takes them along, and the ghost
 * shows them all.
 *
 * The drop line shows where the blocks land (drop-slots.ts): the pointer's
 * height picks the gap, its sideways move from where the block was picks the
 * level, and the line starts at that level's left edge. Near the pane's top or
 * bottom the page scrolls. Escape, a lost window or a cancelled pointer moves
 * nothing.
 */
import type { EditorView } from "@tiptap/pm/view";
import { BLOCK_MOVE, moveInlineImage, moveRun, runAt } from "../block-move";
import { BlockSelection, selectedBlocks } from "../block-selection";
import { edgeScrollStep } from "../edge-scroll";
import { isItem, isList } from "../list-fold-model";
import { rememberMove } from "../source-move";
import { scrollerOf } from "../viewport-anchor";
import { gapSlots, itemSlots, pickSlot, type Slot } from "./drop-slots";

/** A block the drag moves: its DOM, its position, and what kind it is; an `image` is one inside a line of text. */
export type DragTarget = { element: HTMLElement; position: number; kind: "block" | "item" | "list" | "image" };

/** A press that moves less than this is a click. */
const DRAG_THRESHOLD = 4;

/** The target a drag of the block at `position` itself takes (not its grip): an item's first block stands for the item. */
export function blockDragTarget(view: EditorView, position: number): DragTarget | null {
  const $at = view.state.doc.resolve(position);
  const item = $at.depth > 0 && $at.index() === 0 && isItem($at.parent);
  const at = item ? $at.before() : position;
  const element = view.nodeDOM(at);
  return element instanceof HTMLElement ? { element, position: at, kind: item ? "item" : "block" } : null;
}

/** An image alone on its line is dragged as that block; one among text leaves the line. */
export function imageDragTarget(view: EditorView, position: number): DragTarget | null {
  const $at = view.state.doc.resolve(position);
  if ($at.parent.type.name === "paragraph" && $at.parent.childCount === 1) return blockDragTarget(view, $at.before());
  const element = view.nodeDOM(position);
  return element instanceof HTMLElement ? { element, position, kind: "image" } : null;
}

const dragging = new WeakSet<EditorView>();

/** Whether a press started by `beginItemDrag` is being followed on this editor (its controls and hover stay still meanwhile). */
export function isItemDragging(view: EditorView): boolean {
  return dragging.has(view);
}

/** The click a drag's release would make on what was pressed (an image's zoom, a task's box) is not one. */
function swallowClick(): void {
  const swallow = (event: MouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
  };
  window.addEventListener("click", swallow, { capture: true, once: true });
  setTimeout(() => window.removeEventListener("click", swallow, { capture: true }), 0);
}

/**
 * Follow the pointer from a press at `start` until its release. `finish` hears
 * whether the release ended a drag (the block moved if it was dropped on a
 * boundary) or was a click, which moved nothing. A cancelled press calls
 * nothing.
 */
export function beginItemDrag(view: EditorView, target: DragTarget, start: { clientX: number; clientY: number }, finish: (dragged: boolean) => void): void {
  if (dragging.has(view)) return;
  const frame = view.dom.closest<HTMLElement>(".lx-md-editor");
  const scroller = scrollerOf(view.dom);
  const line = document.createElement("div");
  line.className = "lx-md-drop-line";
  line.hidden = true;
  document.body.append(line);
  let ghost: HTMLElement | null = null;
  let slot: Slot | null = null;
  let pointer = { x: start.clientX, y: start.clientY };
  let scrolling: number | null = null;
  let captured: number | null = null;
  const startLeft = (target.kind === "image" ? target.element.parentElement ?? target.element : target.element).getBoundingClientRect().left;
  dragging.add(view);
  // An iframe's page takes the pointer's moves and its release from this one, from the press on.
  frame?.setAttribute("data-lx-item-pressed", "");

  const aim = () => {
    if (view.isDestroyed || !ghost) return;
    const run = runAt(view.state, target.position);
    const node = view.state.doc.nodeAt(run.from);
    const items = isList(view.state.doc.resolve(run.from).parent);
    const lists = target.kind !== "image" && (items || (run.first === run.last && !!node && isList(node)));
    const moved = target.kind === "image" ? { ...run, from: target.position, to: target.position } : run;
    const slots = gapSlots(view, moved, lists);
    if (lists) slots.push(...itemSlots(view, run));
    slot = pickSlot(slots, pointer.y, startLeft + pointer.x - start.clientX);
    line.hidden = !slot;
    if (!slot) return;
    line.style.top = `${slot.y - 1}px`;
    line.style.left = `${slot.left}px`;
    line.style.width = `${Math.max(0, slot.right - slot.left)}px`;
  };
  const scrollFrame = () => {
    scrolling = null;
    const step = ghost ? edgeScrollStep(scroller, pointer.y) : 0;
    if (!step || !scroller) return;
    const before = scroller.scrollTop;
    scroller.scrollTop += step;
    if (scroller.scrollTop === before) return;
    aim();
    scrolling = requestAnimationFrame(scrollFrame);
  };
  const move = (event: PointerEvent) => {
    pointer = { x: event.clientX, y: event.clientY };
    if (!ghost && Math.hypot(event.clientX - start.clientX, event.clientY - start.clientY) < DRAG_THRESHOLD) return;
    if (!ghost) {
      frame?.setAttribute("data-lx-item-dragging", "");
      ghost = createGhost(draggedElements(view, target));
      // Held here, the release arrives even over an iframe or outside the window.
      view.dom.setPointerCapture?.(event.pointerId);
      captured = event.pointerId;
    }
    ghost.style.transform = `translate(${event.clientX + 12}px, ${event.clientY - 8}px)`;
    aim();
    if (scrolling === null && edgeScrollStep(scroller, pointer.y)) scrolling = requestAnimationFrame(scrollFrame);
  };
  // A press on the content itself would otherwise start a text selection or WebKit's own drag of an image.
  const hold = (event: Event) => event.preventDefault();
  const stop = () => {
    window.removeEventListener("selectstart", hold, true);
    window.removeEventListener("dragstart", hold, true);
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", release);
    window.removeEventListener("pointercancel", cancel);
    window.removeEventListener("blur", cancel);
    window.removeEventListener("keydown", escape, true);
    scroller?.removeEventListener("scroll", aim);
    if (scrolling !== null) cancelAnimationFrame(scrolling);
    if (captured !== null) view.dom.releasePointerCapture?.(captured);
    dragging.delete(view);
    frame?.removeAttribute("data-lx-item-dragging");
    frame?.removeAttribute("data-lx-item-pressed");
    line.remove();
    ghost?.remove();
  };
  const cancel = () => {
    // The button is still down: its release must not click what it was pressed on.
    if (ghost) window.addEventListener("pointerup", swallowClick, { capture: true, once: true });
    stop();
  };
  const release = () => {
    stop();
    if (view.isDestroyed) return;
    if (!ghost) {
      finish(false);
      return;
    }
    swallowClick();
    if (slot) drop(view, target, slot);
    view.focus();
    finish(true);
  };
  const escape = (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    cancel();
  };
  window.addEventListener("selectstart", hold, true);
  window.addEventListener("dragstart", hold, true);
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", release);
  window.addEventListener("pointercancel", cancel);
  window.addEventListener("blur", cancel);
  window.addEventListener("keydown", escape, true);
  scroller?.addEventListener("scroll", aim, { passive: true });
}

function drop(view: EditorView, target: DragTarget, slot: Slot): void {
  const before = view.state.doc;
  const transaction = target.kind === "image"
    ? (slot.drop.kind === "gap" ? moveInlineImage(view.state, target.position, slot.drop.pos) : null)
    : moveRun(view.state, runAt(view.state, target.position), slot.drop);
  if (!transaction) return;
  view.dispatch(transaction);
  const moved = transaction.getMeta(BLOCK_MOVE) as Parameters<typeof rememberMove>[2] | undefined;
  if (moved) rememberMove(view.state.doc, before, moved);
}

/**
 * What the drag carries on screen: every block selected together with the
 * pressed one, when it is one of them (as `moveBlockTo` moves them all), else
 * the pressed block alone.
 */
function draggedElements(view: EditorView, target: DragTarget): HTMLElement[] {
  const { selection } = view.state;
  if (!(selection instanceof BlockSelection) || target.position < selection.from || target.position >= selection.to) return [target.element];
  if (!view.state.doc.resolve(target.position).sameParent(selection.$from)) return [target.element];
  const elements: HTMLElement[] = [];
  for (const { pos } of selectedBlocks(selection) ?? []) {
    const dom = view.nodeDOM(pos);
    if (dom instanceof HTMLElement) elements.push(dom);
  }
  return elements.length ? elements : [target.element];
}

/** A copy of a dragged block, set in the block's own type. */
function copyOf(element: HTMLElement): HTMLElement {
  const copy = element.cloneNode(true) as HTMLElement;
  const style = getComputedStyle(element);
  copy.removeAttribute("id");
  copy.style.color = style.color;
  // Every text block keeps the metrics it has in place (a list item's
  // paragraphs, a heading's size), whatever the scope outside the surface says.
  // eslint-disable-next-line lingui/no-unlocalized-strings -- a DOM selector
  const TEXT = "p, h1, h2, h3, h4, h5, h6, li, pre, code";
  const sources = [element, ...element.querySelectorAll<HTMLElement>(TEXT)];
  const copies = [copy, ...copy.querySelectorAll<HTMLElement>(TEXT)];
  sources.forEach((source, index) => {
    const target = copies[index];
    if (!target) return;
    const computed = source === element ? style : getComputedStyle(source);
    target.style.fontSize = computed.fontSize;
    target.style.lineHeight = computed.lineHeight;
    target.style.fontFamily = computed.fontFamily;
    target.style.fontWeight = computed.fontWeight;
  });
  return copy;
}

/** A floating copy of the dragged blocks, one card holding them in their order, as wide as the first. */
function createGhost(elements: readonly HTMLElement[]): HTMLElement {
  const copies = elements.map(copyOf);
  // A copied iframe would load its page again under the pointer; a titled box stands for it.
  for (const copy of copies) {
    for (const frame of copy.querySelectorAll("iframe")) {
      const box = document.createElement("div");
      box.className = "lx-md-ghost-frame";
      box.textContent = frame.title || "HTML";
      frame.replaceWith(box);
    }
  }
  let ghost = copies[0]!;
  if (copies.length > 1) {
    ghost = document.createElement("div");
    ghost.append(...copies);
  }
  ghost.classList.add("lx-md-drag-ghost");
  ghost.style.width = `${elements[0]!.getBoundingClientRect().width}px`;
  // Wrap it in the editor's scopes so the blocks keep their look outside the surface.
  const scope = document.createElement("div");
  scope.className = "lx-md-editor lx-md-drag-scope";
  const surface = document.createElement("div");
  surface.className = "lx-md-surface";
  surface.append(ghost);
  scope.append(surface);
  document.body.append(scope);
  return scope;
}
