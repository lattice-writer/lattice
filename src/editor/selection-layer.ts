/**
 * The source and visual editors' text selection, painted as the PDF reader
 * paints its own (lib/selection-shape): one rounded block with room around the
 * text, rows that stack joined, never past the end of a line. CodeMirror's
 * `drawSelection` fills a line the range runs past out to the editor's edge;
 * its rectangles are made clear (workspace-panels.css) and this layer under the
 * text draws the shape instead.
 */
import { Facet, type EditorState, type Extension } from "@codemirror/state";
import { layer, type EditorView, type LayerMarker } from "@codemirror/view";
import { neighbourBox, textLineBoxes } from "../lib/selection-shape/measure";
import { selectionPath, type Rect, type SelectedBox } from "../lib/selection-shape/shape";

type Range = { from: number; to: number };

/** Passages that stay looking selected while the keyboard is elsewhere: a note's draft. */
export const keptSelections = Facet.define<readonly Range[]>();

/** How wide the piece of a selected blank line is, in its font size: about a space. */
const EMPTY_PIECE_EM = 0.3;
/** The deepest space closed between two rows: the PDF's in source, a heading's room in Visual mode. */
const SOURCE_LINE_GAP = 1.65;
const VISUAL_LINE_GAP = 3.5;

const boxOf = ({ left, right, top, bottom }: DOMRect): Rect => ({ left, right, top, bottom });

/** The part of `[from, to]` on each line, its end cut before the spaces a selected line ends with. */
export function selectedLines(state: EditorState, from: number, to: number): Range[] {
  const lines: Range[] = [];
  for (let pos = from; pos <= to; ) {
    const line = state.doc.lineAt(pos);
    const start = Math.max(from, line.from);
    let end = Math.min(to, line.to);
    if (to > line.to) end = Math.max(start, line.from + line.text.trimEnd().length);
    lines.push({ from: start, to: end });
    pos = line.to + 1;
  }
  return lines;
}

type Selected = { boxes: SelectedBox[]; unselected: Rect[] };

/** The boxes `range` selects in the lines the view has drawn, in client pixels. */
function selectedContent(view: EditorView, range: Range, metrics: (element: Element) => { em: number; pitch: number }): Selected {
  const boxes: SelectedBox[] = [];
  const unselected: Rect[] = [];
  const content = view.contentDOM;
  const lineOf = (node: Node): Element => (node instanceof Element ? node : node.parentElement!).closest(".cm-line") ?? content;
  for (const visible of view.visibleRanges) {
    const from = Math.max(range.from, visible.from);
    const to = Math.min(range.to, visible.to);
    if (from >= to) continue;
    for (const line of selectedLines(view.state, from, to)) {
      const start = view.domAtPos(line.from, 1);
      const end = view.domAtPos(line.to, -1);
      const part = document.createRange();
      part.setStart(start.node, start.offset);
      part.setEnd(end.node, end.offset);
      // A blank line inside the range: a small piece, so it is seen.
      if (line.from === line.to) {
        const docLine = view.state.doc.lineAt(line.from);
        if (docLine.length === 0 && docLine.to < range.to) {
          const element = lineOf(start.node);
          const rect = element.getBoundingClientRect();
          const style = getComputedStyle(element);
          const left = rect.left + (parseFloat(style.paddingLeft) || 0);
          const { em, pitch } = metrics(element);
          boxes.push({ left, right: left + em * EMPTY_PIECE_EM, top: rect.top, bottom: rect.top + pitch, block: element, em, pitch });
        }
        continue;
      }
      const container = part.commonAncestorContainer;
      // A widget (a drawn formula, a chip) counts whole, by its own box: what
      // is inside it is not walked.
      const widgetOf = (node: Node) => {
        const element = node instanceof Element ? node : node.parentElement;
        const widget = element?.closest('[contenteditable="false"]');
        return widget && widget !== content && content.contains(widget) ? widget : null;
      };
      const walker = document.createTreeWalker(container, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT, {
        acceptNode: (node) => {
          const widget = widgetOf(node);
          return part.intersectsNode(node) && (!widget || widget === node) ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT;
        },
      });
      for (let node: Node | null = container; node; node = walker.nextNode()) {
        const widget = widgetOf(node);
        if (widget) {
          if (widget === node || node === container) {
            const block = lineOf(widget);
            const { em, pitch } = metrics(block);
            boxes.push({ ...boxOf(widget.getBoundingClientRect()), block: block === content ? widget : block, em, pitch, whole: true });
          }
          continue;
        }
        if (node instanceof Element) continue;
        const text = node as Text;
        const a = text === part.startContainer ? part.startOffset : 0;
        const b = text === part.endContainer ? part.endOffset : text.length;
        if (a >= b) continue;
        const block = lineOf(text);
        const { em, pitch } = metrics(block);
        for (const rect of textLineBoxes(text, a, b, em, true)) boxes.push({ ...rect, block, em, pitch });
      }
      for (const [at, step] of [[line.from, -1], [line.to, 1]] as const) {
        if (at !== (step < 0 ? range.from : range.to)) continue;
        const element = lineOf(start.node);
        const glyph = element !== content ? neighbourBox(element, part, step) : null;
        if (glyph) unselected.push(glyph);
      }
    }
  }
  return { boxes, unselected };
}

class Shape implements LayerMarker {
  constructor(private readonly path: string, private readonly kept: boolean) {}
  eq(other: Shape) {
    return other.path === this.path && other.kept === this.kept;
  }
  draw() {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("class", this.kept ? "cm-lx-selection-shape cm-lx-selection-kept" : "cm-lx-selection-shape");
    const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
    path.setAttribute("fill-rule", "evenodd");
    path.setAttribute("d", this.path);
    svg.append(path);
    // LayerMarker.draw is typed for HTML elements; CodeMirror only appends it.
    const holder = document.createElement("div");
    holder.className = "cm-lx-selection-holder";
    holder.append(svg);
    return holder;
  }
  // Without this CodeMirror swaps the whole node on every step of a drag. A
  // write that changes nothing would still count as a DOM mutation.
  update(dom: HTMLElement, old: Shape) {
    const svg = dom.firstElementChild!;
    if (old.kept !== this.kept) svg.setAttribute("class", this.kept ? "cm-lx-selection-shape cm-lx-selection-kept" : "cm-lx-selection-shape");
    if (old.path !== this.path) svg.firstElementChild!.setAttribute("d", this.path);
    return true;
  }
}

function shapes(view: EditorView): Shape[] {
  const kept = view.state.facet(keptSelections).flat();
  const own = view.state.selection.ranges.filter(
    (range) => !range.empty && !kept.some((other) => other.from === range.from && other.to === range.to),
  );
  if (!own.length && !kept.length) return [];
  const known = new Map<Element, { em: number; pitch: number }>();
  const metrics = (element: Element) => {
    let type = known.get(element);
    if (!type) {
      const style = getComputedStyle(element);
      const em = parseFloat(style.fontSize) || 16;
      type = { em, pitch: parseFloat(style.lineHeight) || view.defaultLineHeight };
      known.set(element, type);
    }
    return type;
  };
  const scroller = view.scrollDOM.getBoundingClientRect();
  const originX = scroller.left - view.scrollDOM.scrollLeft * view.scaleX;
  const originY = scroller.top - view.scrollDOM.scrollTop * view.scaleY;
  // Half pixels: the same selection gives the same path wherever the page has scrolled it.
  const half = (value: number) => Math.round(value * 2) / 2;
  const place = <T extends Rect>(rect: T): T => ({
    ...rect,
    left: half(rect.left - originX),
    right: half(rect.right - originX),
    top: half(rect.top - originY),
    bottom: half(rect.bottom - originY),
  });
  const { em } = metrics(view.contentDOM);
  const lineGap = view.dom.classList.contains("cm-latex-visual") ? VISUAL_LINE_GAP : SOURCE_LINE_GAP;
  return ([[own, false], [kept, true]] as const).flatMap(([ranges, held]) => {
    const parts = ranges.map((range) => selectedContent(view, range, metrics));
    const path = selectionPath(
      parts.flatMap((part) => part.boxes.map(place)),
      parts.flatMap((part) => part.unselected.map(place)),
      { em, lineGap },
    );
    return path ? [new Shape(path, held)] : [];
  });
}

export const selectionShape: Extension = layer({
  above: false,
  class: "cm-lx-selection",
  markers: shapes,
  update: (update) =>
    update.docChanged || update.selectionSet || update.viewportChanged || update.geometryChanged
    || update.startState.facet(keptSelections) !== update.state.facet(keptSelections),
});
