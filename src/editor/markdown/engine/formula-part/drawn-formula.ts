/**
 * What each rendered formula on the page was rendered from. The formula view
 * records it; the selection reads it back, so it sees the same TeX and macros.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Formula } from "./formula-glyphs";

const rendered = new WeakMap<Element, Formula>();

export function recordFormula(target: Element, formula: Formula) {
  rendered.set(target, formula);
}

/** The project's macros as the formulas under `surface` were drawn with them. */
export function pageMacros(surface: Element): Formula["macros"] {
  const target = surface.querySelector(".lx-md-formula");
  return (target && rendered.get(target)?.macros) ?? {};
}

/** The drawing inside a formula's node view, and its source. */
export function drawnFormula(view: Element): { element: Element; formula: Formula } | null {
  const target = view.querySelector(".lx-md-formula");
  const formula = target && rendered.get(target);
  const element = formula && target.querySelector(".katex-html");
  return element ? { element, formula } : null;
}
