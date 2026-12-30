/**
 * Which TeX wrote each thing a drawn formula shows. The formula is rendered a
 * second time, off the page, with every item of its source marked; the marks
 * carry over to the page's rendering by order. A formula whose two renderings
 * do not match symbol for symbol is selected whole.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
/* eslint-disable lingui/no-unlocalized-strings -- TeX command names and DOM selectors, never shown */
import katex from "katex";
import { markedTex, parseTex, type Tree } from "./tex-parse";
import { pieceTex, removePiece, holds, type End, type Piece, type Removal } from "./tex-piece";

export type Formula = { tex: string; display: boolean; macros: Readonly<Record<string, string>> };

/** One thing drawn: a symbol, or a rule or stretched sign (`char` is then empty). */
type Mark = { char: string; node: Node; offset: number; item: string | null; space: boolean };

export type Ink = {
  char: string;
  /** Null for what no item wrote (an equation's number). */
  end: End | null;
  /** A space stands before it on the page. */
  space: boolean;
  rects: () => DOMRect[];
};

export type Reading = { tree: Tree; ink: Ink[] };

const BLANK = /[\s\u200b]/;
const RULES = ".frac-line, .overline-line, .underline-line, .rule, .hline, .hdashline";

/** Every thing drawn under `root`, in document order. */
function marks(root: Element): Mark[] {
  const found: Mark[] = [];
  let space = false;
  const itemOf = (element: Element | null) => element?.closest("[data-i]")?.getAttribute("data-i") ?? null;
  const visit = (node: Node) => {
    if (node instanceof Text) {
      let offset = 0;
      for (const char of node.data) {
        if (!BLANK.test(char)) {
          found.push({ char, node, offset, item: itemOf(node.parentElement), space });
          space = false;
        }
        offset += char.length;
      }
      return;
    }
    if (!(node instanceof Element)) return;
    if (node.classList.contains("mspace") && parseFloat((node as HTMLElement).style.marginRight) > 0) space = true;
    if (node.tagName.toLowerCase() === "svg" || node.matches(RULES)) {
      found.push({ char: "", node: node.tagName.toLowerCase() === "svg" ? node.parentElement! : node, offset: 0, item: itemOf(node), space: false });
      return;
    }
    node.childNodes.forEach(visit);
  };
  visit(root);
  return found;
}

/** Renders off the page. A marked rendering lets `\htmlData` through and no other command that reaches outside. */
function render(tex: string, formula: Formula, marking: boolean): Element | null {
  const target = document.createElement("span");
  katex.render(tex, target, { displayMode: formula.display, throwOnError: false, strict: "ignore", trust: marking && ((context) => context.command === "\\htmlData"), macros: { ...formula.macros } });
  return target.querySelector(".katex-error") ? null : target.querySelector(".katex-html");
}

const marked = new WeakMap<Readonly<Record<string, string>>, Map<string, { tree: Tree; marks: Mark[] } | null>>();

function markedRendering(formula: Formula) {
  let known = marked.get(formula.macros);
  if (!known) marked.set(formula.macros, (known = new Map()));
  const key = `${formula.display ? "D" : "I"}${formula.tex}`;
  let result = known.get(key);
  if (result === undefined) {
    const tree = parseTex(formula.tex, formula.macros);
    const rendering = tree && render(markedTex(tree), formula, true);
    result = tree && rendering ? { tree, marks: marks(rendering) } : null;
    if (known.size > 500) known.clear();
    known.set(key, result);
  }
  return result;
}

/** `drawn` is the formula's `.katex-html` as the page has it. */
export function readFormula(drawn: Element, formula: Formula): Reading | null {
  const reference = markedRendering(formula);
  if (!reference) return null;
  const shown = marks(drawn);
  if (shown.length !== reference.marks.length || shown.some((mark, index) => mark.char !== reference.marks[index]!.char)) return null;
  const ink = shown.map((mark, index): Ink => {
    const id = reference.marks[index]!.item;
    const item = id == null ? undefined : reference.tree.items[Number(id)];
    return {
      char: mark.char,
      // A scripted item's own marks are its base's; its scripts hold items of their own.
      end: item ? { item, onBase: item.kind === "scripted" } : null,
      space: mark.space,
      rects: () => {
        if (!(mark.node instanceof Text)) return [(mark.node as Element).getBoundingClientRect()];
        const range = document.createRange();
        range.setStart(mark.node, mark.offset);
        range.setEnd(mark.node, mark.offset + mark.char.length);
        return [...range.getClientRects()];
      },
    };
  });
  return ink.some((entry) => entry.end) ? { tree: reference.tree, ink } : null;
}

export const isHeld = (piece: Piece, ink: Ink) => Boolean(ink.end && holds(piece, ink.end.item, ink.end.onBase));

/** The symbol nearest a point: the end a press or a drag over the formula means. */
export function nearestEnd(reading: Reading, x: number, y: number): End | null {
  let best: End | null = null;
  let distance = Infinity;
  for (const ink of reading.ink) {
    if (!ink.char || !ink.end) continue;
    for (const rect of ink.rects()) {
      const dx = Math.max(rect.left - x, 0, x - rect.right);
      // Rows are told apart before columns: a numerator from its denominator.
      const dy = Math.max(rect.top - y, 0, y - rect.bottom);
      const from = dx * dx + 4 * dy * dy + Math.hypot(x - (rect.left + rect.right) / 2, y - (rect.top + rect.bottom) / 2) / 1000;
      if (from < distance) [best, distance] = [ink.end, from];
    }
  }
  return best;
}

/** The piece's symbols as plain text, spaced as the page spaces them. */
export const pieceText = (reading: Reading, piece: Piece) => spelled(reading.ink.filter((ink) => isHeld(piece, ink)));

function spelled(all: readonly { char: string; space: boolean }[]): string {
  let text = "";
  for (const { char, space } of all) if (char) text += (space && text ? " " : "") + char;
  return text;
}

/** A whole formula as plain text, from its drawing or else a fresh rendering; null when KaTeX cannot draw it. */
export function formulaText(formula: Formula, drawn?: Element): string | null {
  const root = drawn ?? render(formula.tex, formula, false);
  return root && spelled(marks(root));
}

const symbols = (all: readonly { char: string }[]) => all.map((entry) => entry.char).join("");

/**
 * The formula with the piece taken out: `"all"` when nothing visible is left,
 * null when what is left would not draw exactly the other symbols.
 */
export function remainder(reading: Reading, piece: Piece, formula: Formula): Removal {
  const removal = removePiece(reading.tree, piece);
  if (removal === null || removal === "all") return removal;
  const rendering = render(removal.tex, formula, false);
  if (!rendering) return null;
  return symbols(marks(rendering)) === symbols(reading.ink.filter((ink) => !isHeld(piece, ink))) ? removal : null;
}

export const copiedTex = (reading: Reading, piece: Piece) => pieceTex(reading.tree, piece);
