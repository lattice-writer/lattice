/**
 * Moving a block or list item by pointer drag (block-controls.tsx's grip,
 * list-folds.ts's bullet, an image, an HTML block's label and a task's box).
 * A picture or page dragged to the side of another joins it in a row
 * (media-drop.ts), and any block dragged to the side of another stands beside
 * it in columns (column-drop.ts), shown by an upright drop line.
 * The drag is ProseMirror transactions, not native drag and drop, so it
 * behaves the same in WebKit. Without a move of more than 4 px a press and
 * release is a click, which the caller decides what it means. A block selected
 * together with others (block-selection.ts) takes them along, and the ghost
 * shows them all.
 *
 * The drop line shows where the blocks land (drop-slots.ts): the pointer's
 * height picks the gap, its sideways move from where the block was picks the
 * level, and the line starts at that level's edge. Near the pane's top or
 * bottom the page scrolls. Escape, a lost window or a cancelled pointer moves
 * nothing. With ⌥ held at the release the blocks stay and a copy lands there.
 */
import type { Editor } from "@tiptap/core";
import type { EditorView } from "@tiptap/pm/view";
import { dispatchBlocks } from "../block-copy";
import { chooseBlock } from "../block-keys";
import { childrenOf, moveInlineImage, moveRun, runAt } from "../block-move";
import { joinMediaColumns, staysOutOfColumns } from "../columns-edit";
import { BlockSelection, selectedBlocks } from "../block-selection";
import { edgeScrollStep } from "../edge-scroll";
import { leaveRestingSource } from "../resting-source";
import { isItem, isList } from "../list-fold-model";
import { scrollerOf } from "../viewport-anchor";
import { dropOutOfRow } from "../media-move";
import { columnSlot, dropColumnSlot, type ColumnSlot } from "./column-drop";
import { besideSlot, draggedMedia, dropBesideSlot, ratioIn, type SideSlot } from "./media-drop";
import { gapSlots, isRightToLeft, itemSlots, pickSlot, startEdge, type Slot } from "./drop-slots";

/**
 * A block the drag moves: its DOM, its position, and what kind it is; an `image`
 * is one inside a line of text, a `media` item `index` of the row at `position`.
 */
export type DragTarget = BlockTarget | { element: HTMLElement; position: number; kind: "media"; index: number };
/** `picture` is the image pressed itself, where its drag moves the block around it (an item's grip or box carries none). */
type BlockTarget = { element: HTMLElement; position: number; kind: "block" | "item" | "list" | "image"; picture?: number };

/** A press that moves less than this is a click. */
const DRAG_THRESHOLD = 4;

/** The target a drag of the block at `position` itself takes (not its grip): an item's first block stands for the item. */
export function blockDragTarget(view: EditorView, position: number): BlockTarget | null {
  const $at = view.state.doc.resolve(position);
  const item = $at.depth > 0 && $at.index() === 0 && isItem($at.parent);
  const at = item ? $at.before() : position;
  const element = view.nodeDOM(at);
  return element instanceof HTMLElement ? { element, position: at, kind: item ? "item" : "block" } : null;
}

/** An image alone on its line is dragged as that block; one among text leaves the line. */
export function imageDragTarget(view: EditorView, position: number): DragTarget | null {
  const $at = view.state.doc.resolve(position);
  if ($at.parent.type.name === "paragraph" && $at.parent.childCount === 1) {
    const target = blockDragTarget(view, $at.before());
    return target && { ...target, picture: position };
  }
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

/** A drag given up with the button still held: its release must not click what it was pressed on. */
function swallowHeldRelease(): void {
  const disarm = () => {
    window.removeEventListener("pointerup", release, true);
    window.removeEventListener("pointerdown", disarm, true);
  };
  const release = () => {
    disarm();
    swallowClick();
  };
  window.addEventListener("pointerup", release, true);
  // A release that never arrived must not take the next click.
  window.addEventListener("pointerdown", disarm, true);
}

/**
 * Follow the pointer from a press at `start` until its release. `finish` hears
 * whether the release ended a drag (the block moved if it was dropped on a
 * boundary) or was a click, which moved nothing. A cancelled press calls
 * nothing.
 */
export function beginItemDrag(view: EditorView, target: DragTarget, start: { clientX: number; clientY: number; ctrlKey?: boolean }, finish: (dragged: boolean) => void): void {
  // A Control-click opens the system menu on macOS, which keeps the release.
  if (dragging.has(view) || start.ctrlKey) return;
  const frame = view.dom.closest<HTMLElement>(".lx-md-editor");
  const scroller = scrollerOf(view.dom);
  const line = document.createElement("div");
  line.className = "lx-md-drop-line";
  line.hidden = true;
  document.body.append(line);
  let ghost: HTMLElement | null = null;
  let slot: Slot | null = null;
  let side: SideSlot | ColumnSlot | "stay" | null = null;
  // Every position the drag holds is one in this document; a document changed under it (another writer, the file on
  // disk) would have them name other things.
  const pressed = view.state.doc;
  let pointer = { x: start.clientX, y: start.clientY };
  let scrolling: number | null = null;
  let captured: number | null = null;
  let copying = false;
  const startAt = startEdge((target.kind === "image" ? target.element.parentElement ?? target.element : target.element).getBoundingClientRect(), isRightToLeft(view));
  dragging.add(view);
  // An iframe's page takes the pointer's moves and its release from this one, from the press on.
  frame?.setAttribute("data-lx-item-pressed", "");

  const aim = () => {
    if (view.isDestroyed || !ghost) return;
    if (view.state.doc !== pressed) {
      swallowHeldRelease();
      stop();
      return;
    }
    const media = draggedMedia(view, target);
    side = (media ? besideSlot(view, media, pointer.x, pointer.y, copying) : null) ?? columnSlot(view, target, start.clientX, pointer.x, pointer.y, copying);
    const beside = side === "stay" ? null : side;
    line.classList.toggle("is-side", beside !== null);
    line.style.height = beside ? `${beside.height}px` : "";
    if (side === "stay") {
      slot = null;
      line.hidden = true;
      return;
    }
    if (side) {
      slot = null;
      line.hidden = false;
      line.style.top = `${side.top}px`;
      line.style.left = `${side.x - 1}px`;
      line.style.width = "";
      return;
    }
    const run = runAt(view.state, target.position);
    const node = view.state.doc.nodeAt(run.from);
    const parent = view.state.doc.resolve(run.from).parent;
    const inside = target.kind === "image" || target.kind === "media";
    const list = inside ? null : isList(parent) ? parent : run.first === run.last && node && isList(node) ? node : null;
    // A copy takes nothing out, so no place is ruled out for holding what is carried.
    const moved = inside ? { ...run, from: target.position, to: target.position } : copying ? { ...run, to: run.from } : run;
    const carried = inside ? [] : childrenOf(parent, run.first, run.last);
    // Some blocks stay out of columns, so no place inside one is offered for them.
    const keepsOut = carried.some(staysOutOfColumns);
    // Items keep the list around them wherever they land, which is where they were read.
    const slots = gapSlots(view, moved, list, pointer.x, keepsOut, isList(parent) ? [] : carried);
    if (list) slots.push(...itemSlots(view, moved, pointer.x, keepsOut));
    slot = pickSlot(slots, pointer.y, startAt + pointer.x - start.clientX);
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
  const setCopying = (copy: boolean) => {
    copying = copy;
    frame?.toggleAttribute("data-lx-item-copy", copy);
    ghost?.toggleAttribute("data-copy", copy);
  };
  // ⌥ pressed or let go over a pointer held still changes where the blocks may land.
  const option = (event: KeyboardEvent) => {
    if (event.key !== "Alt" || !ghost) return;
    setCopying(event.type === "keydown");
    aim();
  };
  const move = (event: PointerEvent) => {
    // The release was taken by something else (a system menu, another window).
    if (event.buttons === 0) {
      stop();
      return;
    }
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
    setCopying(event.altKey);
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
    window.removeEventListener("keydown", option, true);
    window.removeEventListener("keyup", option, true);
    scroller?.removeEventListener("scroll", aim);
    if (scrolling !== null) cancelAnimationFrame(scrolling);
    if (captured !== null) view.dom.releasePointerCapture?.(captured);
    dragging.delete(view);
    frame?.removeAttribute("data-lx-item-dragging");
    frame?.removeAttribute("data-lx-item-pressed");
    frame?.removeAttribute("data-lx-item-copy");
    line.remove();
    ghost?.remove();
  };
  const cancel = (event: Event) => {
    // A cancelled pointer releases nothing; Escape and a lost window leave the button down.
    if (ghost && event.type !== "pointercancel") swallowHeldRelease();
    stop();
  };
  const release = (event: PointerEvent) => {
    if (ghost && event.altKey !== copying) {
      setCopying(event.altKey);
      aim();
    }
    stop();
    if (view.isDestroyed) return;
    if (!ghost) {
      finish(false);
      return;
    }
    swallowClick();
    if (view.state.doc === pressed && side !== "stay" && (slot || side)) drop(view, target, slot, side, copying);
    // A drag that wrote nothing leaves the caret where it was, which in a file opening on a row is inside its source.
    leaveRestingSource(view);
    view.focus();
    finish(true);
  };
  const escape = (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    cancel(event);
  };
  window.addEventListener("selectstart", hold, true);
  window.addEventListener("dragstart", hold, true);
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", release);
  window.addEventListener("pointercancel", cancel);
  window.addEventListener("blur", cancel);
  window.addEventListener("keydown", escape, true);
  window.addEventListener("keydown", option, true);
  window.addEventListener("keyup", option, true);
  scroller?.addEventListener("scroll", aim, { passive: true });
}

function drop(view: EditorView, target: DragTarget, slot: Slot | null, side: SideSlot | ColumnSlot | null, copy: boolean): void {
  const editor = (view.dom as HTMLElement & { editor?: Editor }).editor!;
  const pressed = view.state.doc;
  const dropped = dispatchBlocks(editor, (state) => {
    // The pending edit written first may itself have replaced the document.
    if (state.doc !== pressed) return null;
    const gap = slot?.drop.kind === "gap" ? slot.drop.pos : null;
    const transaction = side
      ? ("beside" in side ? dropColumnSlot(state, target, side, ratioIn(view), copy) : dropBesideSlot(view, target, side, copy))
      : target.kind === "image"
        ? (gap === null ? null : moveInlineImage(state, target.position, gap, copy))
        : target.kind === "media"
          ? (gap === null ? null : dropOutOfRow(state, { pos: target.position, index: target.index }, gap, ratioIn(view), copy))
          : moveRun(state, runAt(state, target.position), slot!.drop, copy);
    if (transaction) joinMediaColumns(state, transaction);
    // What landed is selected as blocks, so the arrows go on from it.
    return transaction && chooseBlock(transaction);
  });
  if (dropped) keepSelection(view);
}

/**
 * A press on a picture is the surface's too, and the release that ends the drag
 * would leave the caret under the pointer: inside a row, that opens its source.
 * The window hears that `mouseup` after the surface has.
 */
function keepSelection(view: EditorView): void {
  const { doc, selection } = view.state;
  const keep = () => {
    if (!view.isDestroyed && view.state.doc === doc && !view.state.selection.eq(selection)) view.dispatch(chooseBlock(view.state.tr.setSelection(selection)));
  };
  window.addEventListener("mouseup", keep, { once: true });
  setTimeout(() => window.removeEventListener("mouseup", keep), 0);
}

/**
 * What the drag carries on screen: every block selected together with the
 * pressed one, when it is one of them (as `runAt` moves them all), else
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
