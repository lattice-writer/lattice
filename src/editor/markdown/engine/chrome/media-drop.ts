/**
 * Where a dragged picture or page may stand beside another: by an edge of one
 * standing alone or of a row's item, or in another place of its own row
 * (item-drag.ts draws the upright drop line there).
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { EditorView } from "@tiptap/pm/view";
import { runAt } from "../block-move";
import { dropBeside, mediaAt, type MediaPlace, type MediaTarget, type RatioOf } from "../media-move";
import type { DragTarget } from "./item-drag";

/** How far inside an edge, and how far outside it, a drop beside it is meant. */
const INSIDE = 26;
const OUTSIDE = 8;

export type SideSlot = { to: MediaTarget; x: number; top: number; height: number };

/** The picture or page a drag carries, or null when it carries anything else. */
export function draggedMedia(view: EditorView, target: DragTarget): MediaPlace | null {
  if (target.kind === "media") return { pos: target.position, index: target.index };
  let pos = target.position;
  if (target.kind !== "image") {
    const run = runAt(view.state, pos);
    if (run.first !== run.last) return null;
    if (target.picture !== undefined) pos = target.picture;
    else {
      // An item dragged by its grip or box moves as an item, its check with it.
      if (target.kind === "item") return null;
      const node = view.state.doc.nodeAt(pos);
      if (node?.type.name === "paragraph" && node.childCount === 1) pos += 1;
      else if (node?.type.name !== "latticeRawBlock") return null;
    }
  }
  const place = { pos, index: null };
  return mediaAt(view.state.doc, place) ? place : null;
}

type Drawn = { place: MediaPlace; element: HTMLElement };

/** Every picture and page in the document that stands alone or in a row, with its drawing. */
function drawn(view: EditorView): Drawn[] {
  const found: Drawn[] = [];
  view.state.doc.descendants((node, pos, parent) => {
    const image = node.type.name === "image" && parent?.childCount === 1 && parent.type.name === "paragraph";
    if (!image && node.type.name !== "latticeRawBlock") return true;
    const dom = view.nodeDOM(pos);
    if (!(dom instanceof HTMLElement)) return false;
    // Read from the drawing, not the source: this runs on every move of a drag.
    const items = image ? [] : [...dom.querySelectorAll<HTMLElement>(".lx-md-row-item")];
    items.forEach((element, index) => found.push({ place: { pos, index }, element }));
    if (items.length) return false;
    const element = dom.querySelector<HTMLElement>(image ? ".lx-md-image-frame" : ".lx-md-iframe, .lx-md-image-frame");
    if (element) found.push({ place: { pos, index: null }, element });
    return false;
  });
  return found;
}

/** The shapes of the pictures as drawn, for a row to stand level. */
export function ratioIn(view: EditorView): RatioOf {
  const all = drawn(view);
  return (place) => {
    const image = all.find((entry) => entry.place.pos === place.pos && entry.place.index === place.index)?.element.querySelector("img");
    return image?.naturalWidth && image.naturalHeight ? image.naturalWidth / image.naturalHeight : null;
  };
}

/**
 * The drop beside something at the pointer; "stay" over an item's own row where
 * no other place in it is meant, so letting go there changes nothing; null
 * where the drag means a place between blocks.
 */
export function besideSlot(view: EditorView, from: MediaPlace, x: number, y: number, copy: boolean): SideSlot | "stay" | null {
  const all = drawn(view);
  for (const { place, element } of all) {
    // A copy may land beside what it was taken from.
    if (!copy && place.pos === from.pos && place.index === from.index) continue;
    const box = element.getBoundingClientRect();
    if (!box.width || y < box.top || y > box.bottom || x < box.left - OUTSIDE || x > box.right + OUTSIDE) continue;
    const own = from.index !== null && place.pos === from.pos;
    // In a column, another picture's side is the column's: the drop adds a column (column-drop.ts).
    if (!own && element.closest(".lx-md-column")) continue;
    // Within its own row the whole item counts: its nearer half says which side.
    const inside = own ? box.width / 2 : Math.min(INSIDE, box.width / 3);
    const side = x <= box.left + inside ? "left" : x >= box.right - inside ? "right" : null;
    if (!side) break;
    const to: MediaTarget = place.index === null ? { pos: place.pos, side } : { pos: place.pos, index: place.index + (side === "right" ? 1 : 0) };
    if (!dropBeside(view.state, from, to, () => null, copy)) break;
    return { to, x: side === "left" ? box.left - 2 : box.right + 2, top: box.top, height: box.height };
  }
  if (from.index === null) return null;
  const row = all.filter((entry) => entry.place.pos === from.pos).map((entry) => entry.element.getBoundingClientRect());
  const over = row.length > 0 && x >= Math.min(...row.map((box) => box.left)) && x <= Math.max(...row.map((box) => box.right))
    && y >= Math.min(...row.map((box) => box.top)) && y <= Math.max(...row.map((box) => box.bottom));
  return over ? "stay" : null;
}

export function dropBesideSlot(view: EditorView, target: DragTarget, slot: SideSlot, copy: boolean) {
  const from = draggedMedia(view, target);
  return from ? dropBeside(view.state, from, slot.to, ratioIn(view), copy) : null;
}
