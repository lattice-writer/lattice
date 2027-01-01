/** KaTeX for a paper's heading, its own chunk so a title without a formula loads nothing. */
import katex from "katex";
import "katex/dist/katex.min.css";

/** The formula's HTML, or null when KaTeX cannot draw it. */
export function drawTitleFormula(tex: string, macros: Record<string, string>): string | null {
  try {
    // HTML alone: the formula's name is its symbols, and MathML would be read and copied beside them.
    // KaTeX mutates the macro table it is given.
    return katex.renderToString(tex, { output: "html", throwOnError: true, strict: "ignore", trust: false, macros: { ...macros } });
  } catch {
    return null;
  }
}
