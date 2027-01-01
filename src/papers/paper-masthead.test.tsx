// @vitest-environment jsdom
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import fc from "fast-check";
import { afterEach, describe, expect, it } from "vitest";
import { PaperMasthead } from "./paper-masthead";
import { titleParts, titleSymbols } from "./title-symbols";

afterEach(cleanup);

/** The title the lists show for a `.bib` value, as `parse_bibliography` reads it. */
const listed = (source: string) => titleSymbols(source).replace(/[{}]/g, "").replace(/\\([&$])/g, "$1").replace(/\s+/g, " ").trim();

describe("a paper's heading", () => {
  it("draws the formulas, reads and copies them as the list's symbols", async () => {
    const source = "{$\\pi_{0.5}$}: a {Vision}-Language-Action {Model} \\& $\\notacommand$";
    const title = listed(source);
    const { container } = render(<PaperMasthead title={title} source={source} macros={{}} />);
    const formula = await screen.findByRole("img", { name: "π0.5" });
    expect(formula.querySelector(".katex")).toBeTruthy();
    expect(screen.getByRole("heading", { level: 1 })).toHaveAttribute("aria-label", title);
    // KaTeX cannot draw the unknown command, which stays as the list spells it.
    expect(screen.getAllByRole("img")).toHaveLength(1);
    expect(container.querySelector("h1")!.textContent).toContain(": a Vision-Language-Action Model & notacommand");

    const selection = window.getSelection()!;
    selection.selectAllChildren(container.querySelector("h1")!);
    let copied = "";
    const event = new Event("copy", { bubbles: true, cancelable: true });
    Object.assign(event, { clipboardData: { setData: (_: string, text: string) => { copied = text; } } });
    container.querySelector("h1")!.dispatchEvent(event);
    await waitFor(() => expect(copied).toBe(title));
  });

  // Titles as `.bib` files hold them: words and formulas, each possibly braced to keep its case.
  it("splits every title into runs that spell the listed title", () => {
    const formula = fc.constantFrom("$\\pi_{0.5}$", "$\\eta_0$", "$S^2$", "$\\tau$", "$\\mathbb{R}^n$",
      "\\(x_i\\)", "\\ensuremath{\\pi_0}", "{\\ensuremath{\\epsilon}}", "\\$\\textbackslash{}eta\\_0\\$",
      "$\\providecommand\\SE{\\mathrm{SE}}\\SE(3)$");
    const word = fc.constantFrom("a", "{BERT}", "Models:", "\\&", "\\$5.82", "{V}ision", "π0", "50\\%");
    const piece = fc.oneof(word, formula, formula.map((tex) => `{${tex}}`));
    const source = fc.array(fc.tuple(piece, fc.constantFrom(" ", "-", "\n  ", "")), { minLength: 1, maxLength: 8 })
      .map((pieces) => pieces.flat().join(""))
      // A price's dollar can pair with an old escaped formula's; that heading shows the symbols (below).
      .filter((written) => !(written.includes("\\$5.82") && written.includes("\\$\\textbackslash")));
    fc.assert(fc.property(source, (written) => {
      const title = listed(written);
      const parts = titleParts(title, written);
      expect(parts?.map((part) => part.text).join("")).toBe(title);
    }), { seed: 1313, numRuns: 5000 });
  });

  it("shows the listed title where it cannot tell a price from a formula", () => {
    const source = "\\$5.82 \\$5.82 {\\$\\textbackslash{}eta\\_0\\$}";
    const title = listed(source);
    expect(titleParts(title, source)).toBeNull();
    render(<PaperMasthead title={title} source={source} macros={{}} />);
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(title);
    expect(screen.queryByRole("img")).toBeNull();
  });
});
