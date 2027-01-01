import { useEffect, useMemo, useReducer, useRef, type ReactNode } from "react";
import { InlineMessage } from "../components/ui/inline-message";
import type { drawTitleFormula } from "./paper-title-katex";
import { titleParts } from "./title-symbols";

type Draw = typeof drawTitleFormula;

const FORMULA = ".paper-title-math";
// Outside the component: the React Compiler skips a function holding an import().
const loadKatex = () => import("./paper-title-katex");

export function PaperMasthead({ notice, title, source, authors, macros }: {
  /** Why the visual editor cannot show this paper's text, when it cannot. */
  notice?: ReactNode;
  title: string;
  source?: string | null;
  authors?: string | null;
  macros: Record<string, string>;
}) {
  return (
    <header className="paper-visual-header">
      <div>
        {notice && <InlineMessage level="warning" className="paper-visual-eligibility">{notice}</InlineMessage>}
        <PaperTitle title={title} source={source} macros={macros} />
        {authors && <p>{authors}</p>}
      </div>
    </header>
  );
}

/**
 * A paper's heading: its formulas drawn, as the outline under it draws them.
 * A screen reader and a copy get `title`, the symbol spelling every list shows.
 * A formula KaTeX cannot draw stays symbols.
 */
function PaperTitle({ title, source, macros }: { title: string; source?: string | null; macros: Record<string, string> }) {
  const parts = useMemo(() => (source ? titleParts(title, source) : null), [title, source]);
  const drawn = Boolean(parts?.some((part) => part.tex !== undefined));
  const [draw, setDraw] = useReducer((_: Draw | null, loaded: Draw) => loaded, null);
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (!drawn) return;
    let disposed = false;
    // A chunk that does not load leaves the symbols.
    void loadKatex().then((module) => {
      if (!disposed) setDraw(module.drawTitleFormula);
    }, () => {});
    return () => { disposed = true; };
  }, [drawn]);
  useEffect(() => {
    if (!drawn) return;
    const copy = (event: ClipboardEvent) => copyTitleSymbols(event, heading.current?.parentElement);
    document.addEventListener("copy", copy);
    return () => document.removeEventListener("copy", copy);
  }, [drawn]);
  // Named outright: a name computed from the runs would space "S²-JEPA" apart.
  return (
    <h1 ref={heading} aria-label={title}>
      {parts && draw ? parts.map((part, index) => {
        const html = part.tex === undefined ? null : draw(part.tex, macros);
        return html === null ? part.text : (
          <span key={index} className="paper-title-math" role="img" aria-label={part.text} dangerouslySetInnerHTML={{ __html: html }} />
        );
      }) : title}
    </h1>
  );
}

/** A copy from the masthead takes each drawn formula as its symbols, not as the glyphs KaTeX laid out. */
function copyTitleSymbols(event: ClipboardEvent, masthead: HTMLElement | null | undefined) {
  const selection = window.getSelection();
  if (!masthead || event.defaultPrevented || !event.clipboardData || !selection || selection.isCollapsed) return;
  const range = selection.getRangeAt(0).cloneRange();
  if (!masthead.contains(range.commonAncestorContainer)) return;
  const formulas = [...masthead.querySelectorAll(FORMULA)].filter((formula) => range.intersectsNode(formula));
  if (!formulas.length) return;
  // A formula is copied whole, however much of it was selected.
  for (const formula of formulas) {
    if (formula.contains(range.startContainer)) range.setStartBefore(formula);
    if (formula.contains(range.endContainer)) range.setEndAfter(formula);
  }
  const copied = range.cloneContents();
  for (const formula of copied.querySelectorAll(FORMULA)) formula.replaceWith(formula.getAttribute("aria-label") ?? "");
  const blocks = [...copied.children].filter((child) => child.matches("h1, p, div"));
  const text = blocks.length > 1 ? blocks.map((block) => block.textContent).join("\n") : copied.textContent ?? "";
  event.preventDefault();
  event.clipboardData.setData("text/plain", text);
}
