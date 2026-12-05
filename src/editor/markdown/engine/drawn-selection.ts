/**
 * The writing surface's text selection, drawn. WebKit paints a range from
 * each line's selection box, not its glyphs: a lower line of a block reaches
 * up through the leading to the line above (a band half again as tall as the
 * first line's), and a line the range runs past is filled to the selection
 * root's edge, as is the gap between blocks (LEO-272). This layer paints one
 * band per line instead, from the first selected glyph to the last and as
 * tall as the glyphs, the same on every line of a block, and the native
 * highlight is made transparent while it shows. An empty block inside the
 * range gets a one-space band, so a selected blank line is still seen.
 *
 * It draws only a text (or whole-document) selection the page itself is
 * showing: a node, cell or gap selection, or a range moved out to another
 * field, paints as before.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Extension } from "@tiptap/core";
import { AllSelection, Plugin, PluginKey, TextSelection } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";

/** A box on the page, in client pixels. */
export type Box = { left: number; right: number; top: number; bottom: number };
/** One selected run's box and the text block it is in. */
export type SelectedRun = { block: Element; box: Box };
/** A text block's type metrics: its font size and its line's height. */
export type BlockMetrics = { fontSize: number; lineHeight: number };

/** How wide the band of a selected empty block is, in its font size: about a space. */
const EMPTY_BAND_EM = 0.3;
/** The elements a line of text belongs to. */
const TEXT_BLOCKS = ["p", "h1", "h2", "h3", "h4", "h5", "h6", "pre", "td", "th", "li", "dt", "dd", "figcaption", "summary"].join();

const centre = (box: Box) => (box.top + box.bottom) / 2;

/**
 * The bands that paint `runs`: per text block, the runs on one visual line
 * joined into one band from its leftmost glyph to its rightmost, as tall as
 * the line's tallest run but never taller than the block's line (a run in
 * a fallback font with a taller ascent stays inside it), centred on that run.
 * Runs on one line are the ones whose middles each fall inside the other's
 * height; empty runs (a collapsed space at a wrap) paint nothing.
 */
export function selectionBands(runs: readonly SelectedRun[], metrics: (block: Element) => BlockMetrics | null): Box[] {
  const byBlock = new Map<Element, Box[]>();
  for (const { block, box } of runs) {
    if (box.right - box.left < 0.5 || box.bottom - box.top < 0.5) continue;
    const boxes = byBlock.get(block);
    if (boxes) boxes.push(box);
    else byBlock.set(block, [box]);
  }
  const bands: Box[] = [];
  for (const [block, boxes] of byBlock) {
    const lines: Box[] = [];
    for (const box of [...boxes].sort((a, b) => a.top - b.top || a.left - b.left)) {
      const line = lines.find((other) => centre(box) > other.top && centre(box) < other.bottom && centre(other) > box.top && centre(other) < box.bottom);
      if (line) {
        line.left = Math.min(line.left, box.left);
        line.right = Math.max(line.right, box.right);
        line.top = Math.min(line.top, box.top);
        line.bottom = Math.max(line.bottom, box.bottom);
      } else lines.push({ ...box });
    }
    const type = metrics(block);
    const limit = type && Number.isFinite(type.lineHeight) && type.lineHeight > 0 ? type.lineHeight : Infinity;
    for (const line of lines) {
      const height = line.bottom - line.top;
      if (height > limit) {
        const middle = centre(line);
        line.top = middle - limit / 2;
        line.bottom = middle + limit / 2;
      }
      bands.push(line);
    }
  }
  return bands;
}

function boxOf(rect: DOMRect): Box {
  return { left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom };
}

/**
 * Every selected run of `range` inside `root`: each text node's part of it,
 * one box per line it wraps onto. An inline atom (a formula, a chip) counts
 * as one run of its own box, as the native highlight painted it, never its
 * hidden markup's text.
 */
function selectedRuns(range: Range, root: HTMLElement): SelectedRun[] {
  const runs: SelectedRun[] = [];
  const atoms = new Set<Element>();
  const blockOf = (node: Element) => {
    const block = node.closest(TEXT_BLOCKS);
    return block && root.contains(block) ? block : root;
  };
  const container = range.commonAncestorContainer;
  const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT);
  const part = document.createRange();
  for (let node = container.nodeType === Node.TEXT_NODE ? container : walker.nextNode(); node; node = walker.nextNode()) {
    if (!range.intersectsNode(node) || !node.nodeValue) continue;
    const parent = node.parentElement;
    if (!parent || !root.contains(parent)) continue;
    const atom = parent.closest('[contenteditable="false"]');
    if (atom && atom !== root && root.contains(atom)) {
      if (atoms.has(atom)) continue;
      atoms.add(atom);
      const box = atom.getBoundingClientRect();
      runs.push({ block: blockOf(atom), box: boxOf(box) });
      continue;
    }
    part.selectNodeContents(node);
    if (range.compareBoundaryPoints(Range.START_TO_START, part) > 0) part.setStart(range.startContainer, range.startOffset);
    if (range.compareBoundaryPoints(Range.END_TO_END, part) < 0) part.setEnd(range.endContainer, range.endOffset);
    if (part.collapsed) continue;
    const block = blockOf(parent);
    for (const rect of part.getClientRects()) runs.push({ block, box: boxOf(rect) });
  }
  return runs;
}

function blockMetrics(block: Element): BlockMetrics | null {
  const style = getComputedStyle(block);
  const fontSize = parseFloat(style.fontSize);
  return fontSize > 0 ? { fontSize, lineHeight: parseFloat(style.lineHeight) } : null;
}

/**
 * A one-space band at the start of each empty text block the selection
 * passes through, centred on its first line and as tall as its glyphs would be.
 */
function emptyBlockBands(view: EditorView, from: number, to: number): Box[] {
  const bands: Box[] = [];
  view.state.doc.nodesBetween(from, to, (node, pos) => {
    if (!node.isTextblock) return true;
    if (node.content.size === 0 && pos + 1 >= from && pos + 1 <= to) {
      const element = view.nodeDOM(pos);
      if (element instanceof HTMLElement) {
        const type = blockMetrics(element);
        if (type) {
          const style = getComputedStyle(element);
          const rect = element.getBoundingClientRect();
          const left = rect.left + parseFloat(style.paddingLeft || "0") + parseFloat(style.borderLeftWidth || "0");
          const lineTop = rect.top + parseFloat(style.paddingTop || "0") + parseFloat(style.borderTopWidth || "0");
          const line = Number.isFinite(type.lineHeight) && type.lineHeight > 0 ? type.lineHeight : type.fontSize * 1.2;
          const height = Math.min(type.fontSize * 1.2, line);
          const top = lineTop + (line - height) / 2;
          bands.push({ left, right: left + type.fontSize * EMPTY_BAND_EM, top, bottom: top + height });
        }
      }
    }
    return false;
  });
  return bands;
}

class DrawnSelectionView {
  private readonly layer: HTMLElement;
  private readonly host: HTMLElement;
  private readonly resize: ResizeObserver | null;
  private frame: number | null = null;
  private drawn = "";
  private readonly schedule = () => {
    this.frame ??= requestAnimationFrame(() => {
      this.frame = null;
      this.refresh();
    });
  };

  constructor(private readonly view: EditorView) {
    // The surface's parent, as the drawn caret's: outside ProseMirror's DOM and React's children.
    this.host = view.dom.parentElement ?? view.dom;
    this.host.setAttribute("data-lx-md-selection-host", "");
    this.layer = document.createElement("div");
    this.layer.className = "lx-md-selection";
    this.layer.setAttribute("aria-hidden", "true");
    this.host.append(this.layer);
    // A drag extends the page's selection before ProseMirror reads it.
    document.addEventListener("selectionchange", this.schedule);
    view.dom.addEventListener("scroll", this.schedule, true);
    this.resize = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(this.schedule);
    this.resize?.observe(view.dom);
    this.schedule();
  }

  update() {
    this.schedule();
  }

  destroy() {
    if (this.frame != null) cancelAnimationFrame(this.frame);
    document.removeEventListener("selectionchange", this.schedule);
    this.view.dom.removeEventListener("scroll", this.schedule, true);
    this.resize?.disconnect();
    this.view.dom.removeAttribute("data-drawn-selection");
    this.host.removeAttribute("data-lx-md-selection-host");
    this.layer.remove();
  }

  /** The range the page shows inside the surface, when it is one this layer paints. */
  private shownRange(): Range | null {
    const { selection } = this.view.state;
    if (selection.empty || !(selection instanceof TextSelection || selection instanceof AllSelection)) return null;
    const page = this.view.dom.ownerDocument.getSelection();
    if (!page || page.rangeCount === 0 || page.isCollapsed) return null;
    const range = page.getRangeAt(0);
    return this.view.dom.contains(range.startContainer) && this.view.dom.contains(range.endContainer) ? range : null;
  }

  private refresh() {
    const range = this.shownRange();
    if (!range) {
      this.paint([]);
      return;
    }
    const { from, to } = this.view.state.selection;
    const bands = [...selectionBands(selectedRuns(range, this.view.dom), blockMetrics), ...emptyBlockBands(this.view, from, to)];
    this.paint(bands);
  }

  private paint(bands: Box[]) {
    const host = this.host.getBoundingClientRect();
    const placed = bands.map((band) => ({
      left: Math.round((band.left - host.left) * 2) / 2,
      top: Math.round((band.top - host.top) * 2) / 2,
      width: Math.round((band.right - band.left) * 2) / 2,
      height: Math.round((band.bottom - band.top) * 2) / 2,
    }));
    const key = placed.map((band) => `${band.left},${band.top},${band.width},${band.height}`).join(";");
    if (key === this.drawn) return;
    this.drawn = key;
    this.view.dom.toggleAttribute("data-drawn-selection", placed.length > 0);
    const children = this.layer.children;
    placed.forEach((band, index) => {
      let element = children[index] as HTMLElement | undefined;
      if (!element) {
        element = document.createElement("div");
        element.className = "lx-md-selection-band";
        this.layer.append(element);
      }
      element.style.transform = `translate(${band.left}px, ${band.top}px)`;
      element.style.width = `${band.width}px`;
      element.style.height = `${band.height}px`;
    });
    while (children.length > placed.length) children[children.length - 1].remove();
  }
}

export const DrawnSelection = Extension.create({
  name: "latticeDrawnSelection",
  addProseMirrorPlugins() {
    return [new Plugin({ key: new PluginKey("latticeDrawnSelection"), view: (view) => new DrawnSelectionView(view) })];
  },
});
