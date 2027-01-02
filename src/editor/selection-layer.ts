/**
 * The source and visual editors' text selection, painted as the PDF reader
 * paints its own (lib/selection-shape): one rounded block with room around the
 * text, rows that stack joined, never past the end of a line. CodeMirror's
 * `drawSelection` fills a line the range runs past out to the editor's edge;
 * its rectangles are made clear (workspace-panels.css) and this layer under the
 * text draws the shape instead.
 */
import { Facet, RangeSet, type EditorState, type Extension } from "@codemirror/state";
import { EditorView, layer, type LayerMarker } from "@codemirror/view";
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

/**
 * The replacements CodeMirror leaves out of `visibleRanges`: those of 20
 * characters or more in the state's own decorations (a formula, a table, a
 * fold). Its 20 is repeated here because it exports no name for it. Long lines'
 * gaps are left out too, but are no decoration of the state, so not listed.
 */
function skippedReplacements(view: EditorView): Range[] {
  const skipped: Range[] = [];
  const decorations = view.state.facet(EditorView.decorations).filter((set) => typeof set !== "function");
  RangeSet.spans(decorations, view.viewport.from, view.viewport.to, {
    span() {},
    point(from, to) {
      skipped.push({ from, to });
    },
  }, 20);
  return skipped;
}

/** What a widget draws: a display formula's box is the page's width, its ink is not. */
function drawnBoxes(widget: Element): Rect[] {
  const parts = [...widget.querySelectorAll(".katex-display > .katex > .katex-html > :is(.katex-base, .katex-tag)")];
  return (parts.length ? parts : [widget]).map((part) => boxOf(part.getBoundingClientRect()));
}

type Selected = { boxes: SelectedBox[]; unselected: Rect[] };

/** The boxes `range` selects in the lines the view has drawn, in client pixels. */
function selectedContent(view: EditorView, range: Range, metrics: (element: Element) => { em: number; pitch: number }): Selected {
  const boxes: SelectedBox[] = [];
  const unselected: Rect[] = [];
  const content = view.contentDOM;
  const lineOf = (node: Node): Element => (node instanceof Element ? node : node.parentElement!).closest(".cm-line") ?? content;
  // A widget (a drawn formula, a chip) counts whole: what is inside it is not walked.
  const widgetOf = (node: Node) => {
    const element = node instanceof Element ? node : node.parentElement;
    const widget = element?.closest('[contenteditable="false"]');
    return widget && widget !== content && content.contains(widget) ? widget : null;
  };
  const boxWidget = (widget: Element) => {
    const line = lineOf(widget);
    const { em, pitch } = metrics(line);
    const block = line === content ? widget : line;
    for (const box of drawnBoxes(widget)) boxes.push({ ...box, block, em, pitch, whole: true });
  };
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
      const walker = document.createTreeWalker(container, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT, {
        acceptNode: (node) => {
          const widget = widgetOf(node);
          return part.intersectsNode(node) && (!widget || widget === node) ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT;
        },
      });
      for (let node: Node | null = container; node; node = walker.nextNode()) {
        const widget = widgetOf(node);
        if (widget) {
          if (widget === node || node === container) boxWidget(widget);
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
  // The loop above never reaches what CodeMirror skipped.
  const skipped = skippedReplacements(view).filter((replaced) => replaced.from < range.to && replaced.to > range.from);
  if (skipped.length) {
    for (const widget of content.querySelectorAll('[contenteditable="false"]')) {
      if (widgetOf(widget.parentElement!)) continue;
      const at = view.posAtDOM(widget);
      if (skipped.some((replaced) => replaced.from === at)) boxWidget(widget);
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
