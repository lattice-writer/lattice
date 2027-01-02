/**
 * The writing surface's text selection, drawn. WebKit paints a range from
 * each line's selection box, not its glyphs: a lower line of a block reaches
 * up through the leading to the line above, and a line the range runs past is
 * filled to the selection root's edge, as is the gap between blocks
 * (LEO-272). This layer paints the PDF reader's selection instead
 * (lib/selection-shape): one rounded path with the same room around the text
 * on every line, rows that stack joined into one block, across paragraphs
 * too. The native highlight is made transparent while it shows. An empty
 * block inside the range gets a small piece, so a selected blank line is still
 * seen.
 *
 * A selected block (a NodeSelection, from the grip beside it) is drawn as one
 * box instead: the block's border box outset by NODE_OUTSET on every side
 * (a list's reaching left over its bullets or numbers), with no text
 * highlight inside it. Several selected blocks (block-selection.ts) are a box
 * each, neighbours cut back to meet with BLOCK_GAP between them, and so are
 * the blocks a box being dragged over them would select
 * (chrome/block-marquee.ts). Cell and gap selections, inline nodes and a range
 * moved out to another field paint as before.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Extension } from "@tiptap/core";
import { AllSelection, Plugin, PluginKey, TextSelection } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";
import { neighbourBox, textLineBoxes } from "../../../lib/selection-shape/measure";
import { selectionPath, within, type Rect, type SelectedBox } from "../../../lib/selection-shape/shape";
import { blockMarqueeKey, selectedBlocks } from "./block-selection";
import { draggedSelection, partRects } from "./formula-part/formula-parts";
import { PartSelection } from "./formula-part/part-selection";
import { commentDraft } from "./source-overlays";

/** A box on the page, in client pixels. */
export type Box = Rect;
/** A text block's type metrics: its font size and its line's height. */
type BlockMetrics = { fontSize: number; lineHeight: number };

/** How wide the piece of a selected empty block is, in its font size: about a space. */
const EMPTY_BAND_EM = 0.3;
/**
 * The deepest space painted over between two selected rows, in the body's ems:
 * enough for the room a heading keeps above it, so a selection over several
 * blocks reads as one.
 */
const LINE_GAP_EM = 3.5;
/** The elements a line of text belongs to. */
const TEXT_BLOCKS = ["p", "h1", "h2", "h3", "h4", "h5", "h6", "pre", "td", "th", "li", "dt", "dd", "figcaption", "summary"].join();

/** How far a selected block's box reaches past its border box on every side, in px. */
const NODE_OUTSET = 4;
/** The room left between the boxes of two selected neighbours whose outsets would overlap, in px. */
const BLOCK_GAP = 2;

/** `box` grown by `by` on every side. */
function outsetBox(box: Box, by: number): Box {
  return { left: box.left - by, right: box.right + by, top: box.top - by, bottom: box.bottom + by };
}

/**
 * The box a selected block is drawn around: its border box, a list item's
 * widened over the bullet or number its list's padding holds, then outset.
 */
export function selectedBlockBox(element: HTMLElement): Box {
  const box = boxOf(element.getBoundingClientRect());
  const list = element.tagName === "LI" ? element.parentElement : null;
  if (list) {
    const style = getComputedStyle(list);
    if (style.direction === "rtl") box.right += parseFloat(style.paddingRight) || 0;
    else box.left -= parseFloat(style.paddingLeft) || 0;
  }
  return outsetBox(box, NODE_OUTSET);
}

/**
 * The boxes of selected blocks, in document order, each cut back where it
 * would overlap the next (the gap between two list items is narrower than
 * their outsets): both stop BLOCK_GAP apart, either side of the middle of the
 * gap between the blocks, so each block still reads as its own.
 */
export function separatedBoxes(boxes: readonly Box[]): Box[] {
  const separated = boxes.map((box) => ({ ...box }));
  for (let index = 1; index < separated.length; index += 1) {
    const above = separated[index - 1]!;
    const below = separated[index]!;
    if (above.bottom + BLOCK_GAP <= below.top || above.right <= below.left || above.left >= below.right) continue;
    const middle = (above.bottom + below.top) / 2;
    above.bottom = middle - BLOCK_GAP / 2;
    below.top = middle + BLOCK_GAP / 2;
  }
  return separated;
}

/**
 * A formula symbol's box as the highlight covers it: the browser's box reaches
 * past the ink above and below, a subscript's past the formula itself, and
 * neither may make the highlight taller than the whole formula's. Its middle
 * always stays inside.
 */
function symbolBox(symbol: Box, formula: Box): Box {
  const reach = 0.1 * (symbol.bottom - symbol.top);
  const middle = (symbol.top + symbol.bottom) / 2;
  return {
    ...symbol,
    top: Math.max(symbol.top + reach, Math.min(formula.top, middle)),
    bottom: Math.min(symbol.bottom - reach, Math.max(formula.bottom, middle)),
  };
}

function boxOf(rect: DOMRect): Box {
  return { left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom };
}

type ViewDesc = { node?: { isLeaf: boolean; isInline: boolean } | null };

/**
 * What `range` selects inside `view`'s surface, and the text lying within it
 * that is not selected. Each text node gives a box per line it wraps onto, cut
 * to the sideways scrollers it sits in (a wide table, a long display formula).
 * A leaf node view (an inline formula, a chip, a display formula) counts whole,
 * by its own box, as the native highlight painted it, never its hidden
 * markup's text; a block one is its own block. Other text outside the editable
 * content (a code block's header, a footnote's number) and unselectable text
 * is not selected, so the shape keeps off it.
 */
function selectedContent(range: Range, view: EditorView, metrics: (block: Element) => BlockMetrics): { boxes: SelectedBox[]; unselected: Rect[] } {
  const root = view.dom;
  const boxes: SelectedBox[] = [];
  const unselected: Rect[] = [];
  const atoms = new Set<Element>();
  // A formula the selection takes a piece of shows only that piece.
  const { selection } = view.state;
  const partial = new Map<Element, ReturnType<typeof partRects>>();
  for (const part of selection instanceof PartSelection ? selection.parts : []) {
    const dom = view.nodeDOM(part.pos);
    if (dom instanceof Element) partial.set(dom, partRects(view, part));
  }
  const clips = new Map<Element, Box | null>();
  const clipOf = (element: Element): Box | null => {
    if (element === root || !root.contains(element)) return null;
    const known = clips.get(element);
    if (known !== undefined) return known;
    const outer = element.parentElement ? clipOf(element.parentElement) : null;
    const style = getComputedStyle(element);
    const own = style.overflowX === "visible" && style.overflowY === "visible" ? outer : within(boxOf(element.getBoundingClientRect()), outer) ?? { left: 0, right: 0, top: 0, bottom: 0 };
    clips.set(element, own);
    return own;
  };
  const add = (rect: Rect, block: Element, clip: Box | null, whole: boolean) => {
    const visible = within(rect, clip);
    if (!visible) return;
    const { fontSize, lineHeight } = metrics(block.matches(TEXT_BLOCKS) ? block : root);
    boxes.push({ ...visible, block, em: fontSize, pitch: lineHeight, whole, clip });
  };
  const container = range.commonAncestorContainer;
  const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT);
  const part = document.createRange();
  for (let node = container.nodeType === Node.TEXT_NODE ? container : walker.nextNode(); node; node = walker.nextNode()) {
    if (!range.intersectsNode(node) || !node.nodeValue) continue;
    const parent = node.parentElement;
    if (!parent || !root.contains(parent)) continue;
    const from = node === range.startContainer ? range.startOffset : 0;
    const to = node === range.endContainer ? range.endOffset : node.nodeValue.length;
    if (from >= to) continue;
    const editable = parent.closest("[contenteditable]");
    if (editable && editable !== root && editable.getAttribute("contenteditable") === "false") {
      let atom: Element | null = editable;
      while (atom && atom !== root && !(atom as Element & { pmViewDesc?: ViewDesc }).pmViewDesc?.node) atom = atom.parentElement;
      const leaf = atom && atom !== root ? (atom as Element & { pmViewDesc?: ViewDesc }).pmViewDesc?.node : null;
      if (!atom || !leaf?.isLeaf || getComputedStyle(atom).userSelect === "none") {
        part.selectNodeContents(node);
        unselected.push(...[...part.getClientRects()].map(boxOf));
      } else if (!atoms.has(atom)) {
        atoms.add(atom);
        const block = leaf.isInline ? blockOf(atom, root) : atom;
        const pieces = partial.get(atom);
        if (!pieces) add(boxOf(atom.getBoundingClientRect()), block, clipOf(atom.parentElement ?? root), true);
        else {
          // The drawing itself may scroll sideways (a long display formula); its text also sits in a clipped MathML copy.
          const clip = clipOf(atom.querySelector(".katex-html")?.closest(".lx-md-math-display") ?? atom.parentElement ?? root);
          const formula = boxOf(atom.getBoundingClientRect());
          // Whole: a formula stacks symbols above and below one another, which one row of text height would not reach.
          for (const rect of pieces.selected) add(symbolBox(boxOf(rect), formula), block, clip, true);
          unselected.push(...pieces.clear.map(boxOf));
        }
      }
      continue;
    }
    const block = blockOf(parent, root);
    const { fontSize } = metrics(block.matches(TEXT_BLOCKS) ? block : root);
    for (const rect of textLineBoxes(node as Text, from, to, fontSize, parent.closest("pre") !== null)) add(rect, block, clipOf(parent), false);
  }
  return { boxes, unselected };
}

function blockOf(node: Element, root: Element): Element {
  const block = node.closest(TEXT_BLOCKS);
  return block && root.contains(block) ? block : root;
}

/**
 * What stands beside each end of the range and is not selected: the nearest
 * glyph in the end's block, and an inline formula or chip right against it.
 */
function unselectedBeside(range: Range, view: EditorView, from: number, to: number): Rect[] {
  const rects: Rect[] = [];
  for (const [container, step, pos] of [[range.startContainer, -1, from], [range.endContainer, 1, to]] as const) {
    const element = container instanceof Element ? container : container.parentElement;
    const block = element && blockOf(element, view.dom);
    const glyph = block && block !== view.dom ? neighbourBox(block, range, step) : null;
    if (glyph) rects.push(glyph);
    const $pos = view.state.doc.resolve(pos);
    const node = step < 0 ? $pos.nodeBefore : $pos.nodeAfter;
    if (!node?.isInline || !node.isLeaf || node.isText) continue;
    const dom = view.nodeDOM(step < 0 ? pos - node.nodeSize : pos);
    if (dom instanceof Element) rects.push(boxOf(dom.getBoundingClientRect()));
  }
  return rects;
}

function blockMetrics(block: Element): BlockMetrics {
  const style = getComputedStyle(block);
  const fontSize = parseFloat(style.fontSize) || 16;
  const lineHeight = parseFloat(style.lineHeight);
  return { fontSize, lineHeight: Number.isFinite(lineHeight) && lineHeight > 0 ? lineHeight : fontSize * 1.2 };
}

/**
 * A small piece at the start of each empty text block the selection passes
 * through, on its first line.
 */
function emptyBlockBoxes(view: EditorView, from: number, to: number): SelectedBox[] {
  const boxes: SelectedBox[] = [];
  view.state.doc.nodesBetween(from, to, (node, pos) => {
    if (!node.isTextblock) return true;
    if (node.content.size === 0 && pos + 1 >= from && pos + 1 <= to) {
      // The block's content element: a code block's view also holds its header.
      const { node: content } = view.domAtPos(pos + 1);
      const element = content instanceof HTMLElement ? content : content.parentElement;
      // A block the window has not drawn (block-window.ts) is only its placeholder.
      if (element instanceof HTMLElement && !element.closest("[data-lx-virtual]")) {
        const { fontSize, lineHeight } = blockMetrics(element);
        const style = getComputedStyle(element);
        const rect = element.getBoundingClientRect();
        const left = rect.left + parseFloat(style.paddingLeft || "0") + parseFloat(style.borderLeftWidth || "0");
        const top = rect.top + parseFloat(style.paddingTop || "0") + parseFloat(style.borderTopWidth || "0");
        boxes.push({ left, right: left + fontSize * EMPTY_BAND_EM, top, bottom: top + lineHeight, block: element, em: fontSize, pitch: lineHeight });
      }
    }
    return false;
  });
  return boxes;
}

class DrawnSelectionView {
  private readonly layer: HTMLElement;
  /** The text selection's outline. */
  private readonly shape: SVGPathElement;
  private readonly nodeBox: HTMLElement;
  /** The boxes of a second selected block onwards; the first is `nodeBox`. */
  private readonly moreBoxes: HTMLElement[] = [];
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
    this.nodeBox = document.createElement("div");
    this.nodeBox.className = "lx-md-selection-node";
    this.nodeBox.hidden = true;
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("class", "lx-md-selection-shape");
    this.shape = document.createElementNS("http://www.w3.org/2000/svg", "path");
    this.shape.setAttribute("fill-rule", "evenodd");
    svg.append(this.shape);
    this.layer.append(svg, this.nodeBox);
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
    this.view.dom.removeAttribute("data-drawn-node");
    this.host.removeAttribute("data-lx-md-selection-host");
    this.layer.remove();
  }

  private rangeOf({ from, to }: { from: number; to: number }): Range {
    const range = this.view.dom.ownerDocument.createRange();
    const start = this.view.domAtPos(from, 1);
    const end = this.view.domAtPos(to, -1);
    range.setStart(start.node, start.offset);
    range.setEnd(end.node, end.offset);
    return range;
  }

  /** The range the page shows inside the surface, when it is one this layer paints. */
  private shownRange(): Range | null {
    // The passage a comment is being written on keeps the selection's own
    // shape and colour, though the keyboard is in the comment.
    const draft = commentDraft(this.view.state);
    if (draft) return this.rangeOf(draft);
    // Decided from the page's range: a drag extends it a frame before
    // ProseMirror's own selection follows.
    const { selection } = this.view.state;
    if (!(selection instanceof TextSelection || selection instanceof AllSelection)) return null;
    // But for a drag on a formula: the browser keeps its range at the
    // formula's edge, and puts it back there on every move.
    const dragged = draggedSelection(this.view);
    if (dragged) return this.rangeOf(dragged);
    const page = this.view.dom.ownerDocument.getSelection();
    if (!page || page.rangeCount === 0 || page.isCollapsed) return null;
    const range = page.getRangeAt(0);
    return this.view.dom.contains(range.startContainer) && this.view.dom.contains(range.endContainer) ? range : null;
  }

  /**
   * The blocks drawn as selected, as far as the page has them drawn: those a
   * box being dragged would select, else those a NodeSelection or a
   * BlockSelection holds.
   */
  private selectedBlocks(): HTMLElement[] {
    const marquee = blockMarqueeKey.getState(this.view.state);
    const selection = marquee?.active ? marquee.planned : this.view.state.selection;
    const elements: HTMLElement[] = [];
    for (const { pos } of (selection && selectedBlocks(selection)) ?? []) {
      const dom = this.view.nodeDOM(pos);
      if (dom instanceof HTMLElement && !dom.closest("[data-lx-virtual]")) elements.push(dom);
    }
    return elements;
  }

  private paintNodes(elements: readonly HTMLElement[]) {
    // Written only when it flips: setting `hidden` to the value it already
    // has still sets the attribute, a DOM mutation and a style recalc on
    // every refresh, which runs on each keystroke.
    const shown = elements.length > 0;
    if (this.nodeBox.hidden === shown) {
      this.view.dom.toggleAttribute("data-drawn-node", shown);
      this.nodeBox.hidden = !shown;
    }
    if (!shown) {
      for (const extra of this.moreBoxes.splice(0)) extra.remove();
      return;
    }
    const host = this.host.getBoundingClientRect();
    const boxes = separatedBoxes(elements.map(selectedBlockBox));
    boxes.forEach((box, index) => {
      let element = index === 0 ? this.nodeBox : this.moreBoxes[index - 1];
      if (!element) {
        element = document.createElement("div");
        element.className = "lx-md-selection-node";
        this.layer.append(element);
        this.moreBoxes.push(element);
      }
      element.style.transform = `translate(${Math.round((box.left - host.left) * 2) / 2}px, ${Math.round((box.top - host.top) * 2) / 2}px)`;
      element.style.width = `${box.right - box.left}px`;
      element.style.height = `${box.bottom - box.top}px`;
    });
    for (const extra of this.moreBoxes.splice(Math.max(0, boxes.length - 1))) extra.remove();
  }

  private refresh() {
    const blocks = this.selectedBlocks();
    this.paintNodes(blocks);
    // While a box is dragged, what it would select is all that is drawn.
    if (blocks.length || blockMarqueeKey.getState(this.view.state)?.active) {
      this.paint("");
      return;
    }
    const range = this.shownRange();
    if (!range) {
      this.paint("");
      return;
    }
    let from: number;
    let to: number;
    try {
      from = this.view.posAtDOM(range.startContainer, range.startOffset);
      to = this.view.posAtDOM(range.endContainer, range.endOffset);
    } catch {
      ({ from, to } = this.view.state.selection);
    }
    [from, to] = [Math.min(from, to), Math.max(from, to)];
    this.paint(this.outline(range, from, to));
  }

  /** The path that shows the range as selected, in the layer's pixels. */
  private outline(range: Range, from: number, to: number): string {
    const known = new Map<Element, BlockMetrics>();
    const metrics = (block: Element) => {
      let type = known.get(block);
      if (!type) known.set(block, (type = blockMetrics(block)));
      return type;
    };
    const content = selectedContent(range, this.view, metrics);
    const host = this.host.getBoundingClientRect();
    // Half pixels: the same selection gives the same path wherever the page has scrolled it.
    const half = (value: number) => Math.round(value * 2) / 2;
    const place = <T extends Rect>(rect: T): T => ({ ...rect, left: half(rect.left - host.left), right: half(rect.right - host.left), top: half(rect.top - host.top), bottom: half(rect.bottom - host.top) });
    return selectionPath(
      [...content.boxes, ...emptyBlockBoxes(this.view, from, to)].map((box) => ({ ...place(box), clip: box.clip && place(box.clip) })),
      [...content.unselected, ...unselectedBeside(range, this.view, from, to)].map(place),
      { em: metrics(this.view.dom).fontSize, lineGap: LINE_GAP_EM },
    );
  }

  private paint(path: string) {
    if (path === this.drawn) return;
    this.drawn = path;
    this.view.dom.toggleAttribute("data-drawn-selection", path !== "");
    this.shape.setAttribute("d", path);
  }
}

export const DrawnSelection = Extension.create({
  name: "latticeDrawnSelection",
  addProseMirrorPlugins() {
    return [new Plugin({ key: new PluginKey("latticeDrawnSelection"), view: (view) => new DrawnSelectionView(view) })];
  },
});
