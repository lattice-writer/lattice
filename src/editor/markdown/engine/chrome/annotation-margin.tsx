/**
 * Local annotations' numbered pins, in the margin left of the text (right of
 * right-to-left text), each on the line its passage starts on; several on one
 * line show the first, ringed, as the source's gutter does.
 *
 * They are drawn in the editor's layer, not in the document: a pin before its
 * passage would push the words along, and one drawn inside a table or a code
 * block would be clipped by it. The document holds only an empty anchor where
 * each passage starts, or marks the block drawn in its place
 * (source-overlays.ts).
 */
import { useEffect, useReducer } from "react";
import { createPortal } from "react-dom";
import type { Editor } from "@tiptap/core";
import type { AnnotationStatus } from "../../../comments/editor-comment-data";
import { drawnBox } from "../block-notes";

type Pin = { ids: string[]; number: string; status: AnnotationStatus; top: number; left: number; rtl: boolean };

/** The pin's distance from the text; a list's stands clear of the focus icon left of its bullets (list-zoom.ts). */
const PIN_GAP = 6;
const LIST_PIN_GAP = 22;
/** A framed block's pin hangs by its top edge: this far down is the middle of a line of text set there. */
const BLOCK_PIN_CENTER = 11;

function measure(surface: HTMLElement, layer: HTMLElement): Pin[] {
  const origin = layer.getBoundingClientRect();
  const pins: Pin[] = [];
  for (const anchor of surface.querySelectorAll<HTMLElement>("[data-lx-comment-pin], [data-lx-comment-block]")) {
    const column = anchor.closest<HTMLElement>(".lx-md-column") ?? surface;
    const style = getComputedStyle(anchor);
    const rtl = style.direction === "rtl";
    const box = column.getBoundingClientRect();
    const padding = getComputedStyle(column);
    const edge = rtl ? box.right - parseFloat(padding.paddingRight || "0") : box.left + parseFloat(padding.paddingLeft || "0");
    const gap = anchor.closest("ul, ol") ? LIST_PIN_GAP : PIN_GAP;
    const { lxCommentBlock: block, lxCommentPin: passage, annotationNumber: number, annotationStatus: status } = anchor.dataset;
    // A frame further along a passage: its number stands where the passage starts.
    if (!number) continue;
    const line = block ? drawnBox(anchor).getBoundingClientRect() : anchor.getBoundingClientRect();
    const top = Math.round(line.top + (block ? BLOCK_PIN_CENTER : line.height / 2) - origin.top);
    const left = Math.round(edge + (rtl ? gap : -gap) - origin.left);
    const ids = (block ?? passage)!.split(" ");
    const same = pins.find((pin) => pin.left === left && Math.abs(pin.top - top) <= line.height / 2);
    if (same) same.ids.push(...ids);
    else pins.push({ ids, number: number!, status: status as AnnotationStatus, top, left, rtl });
  }
  return pins;
}

export function AnnotationMargin({ editor, layer }: { editor: Editor; layer: HTMLElement | null }) {
  // Keeping the list it has when nothing moved: every keystroke measures again.
  const [pins, setPins] = useReducer(
    (current: Pin[], next: Pin[]) => (JSON.stringify(current) === JSON.stringify(next) ? current : next),
    [],
  );
  useEffect(() => {
    if (!layer) return;
    const surface = editor.view.dom;
    let frame = 0;
    // After the frame that draws what changed: a transaction is heard before its decorations are on the page.
    const update = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        setPins(measure(surface, layer));
      });
    };
    const resized = new ResizeObserver(update);
    resized.observe(surface);
    resized.observe(layer);
    editor.on("transaction", update);
    update();
    return () => {
      cancelAnimationFrame(frame);
      resized.disconnect();
      editor.off("transaction", update);
    };
  }, [editor, layer]);

  if (!layer) return null;
  return createPortal(
    pins.map((pin) => (
      <span
        key={pin.ids[0]}
        className="lx-md-margin-pin"
        data-lx-comment-pin={pin.ids.join(" ")}
        data-direction={pin.rtl ? "rtl" : undefined}
        data-more={pin.ids.length > 1 ? "" : undefined}
        style={{ top: pin.top, left: pin.left }}
        contentEditable={false}
        aria-hidden="true"
        onMouseDown={(event) => event.preventDefault()}
      >
        <span className="annotation-pin" data-annotation-status={pin.status}>{pin.number}</span>
      </span>
    )),
    layer,
  );
}
