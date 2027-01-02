// @vitest-environment jsdom
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import fc from "fast-check";
import { afterEach, describe, expect, it } from "vitest";
import { PaperMasthead } from "./paper-masthead";
import { titleParts, titleSymbols } from "./title-symbols";

afterEach(cleanup);

/** The title the lists show for a `.bib` value, as `parse_bibliography` reads it. */
const listed = (source: string) => titleSymbols(source).replace(/[{}]/g, "").replace(/\\([&$%])/g, "$1").replace(/\s+/g, " ").trim();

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
      .map((pieces) => pieces.flat().join(""));
    fc.assert(fc.property(source, (written) => {
      const title = listed(written);
      const parts = titleParts(title, written);
      expect(parts?.map((part) => part.text).join("")).toBe(title);
    }), { seed: 1313, numRuns: 5000 });
  });

  it("draws the formula after a price and keeps the price's dollar", () => {
    const source = "\\$5.82 \\$5.82 {\\$\\textbackslash{}eta\\_0\\$}";
    const title = listed(source);
    expect(title).toBe("$5.82 $5.82 η₀");
    expect(titleParts(title, source)?.map((part) => part.text)).toEqual(["$5.82 $5.82 ", "η₀"]);
  });

  // Each character as `bib_text` (web_metadata.rs) writes it in a `.bib` title.
  it("draws the formula in every short title that also holds characters written as commands", () => {
    const commands: Record<string, string> = {
      "~": "\\textasciitilde{}", "\\": "\\textbackslash{}", "{": "\\textbraceleft{}", "}": "\\textbraceright{}",
      "^": "\\textasciicircum{}", "_": "\\_", "#": "\\#", "%": "\\%", "&": "\\&",
    };
    const formula = { typed: "η₀", written: "{$\\eta_0$}" };
    const pieces = [formula, ...["x", " ", ...Object.keys(commands), "textbackslash"]
      .map((typed) => ({ typed, written: commands[typed] ?? typed }))];
    let titles = [{ typed: "", written: "" }];
    for (let length = 1; length <= 4; length += 1) {
      titles = titles.flatMap((title) => pieces.map((piece) => ({
        typed: title.typed + piece.typed, written: title.written + piece.written,
      })));
      for (const { typed, written } of titles) {
        if (!written.includes("$")) continue;
        const title = typed.replace(/\s+/g, " ").trim();
        const parts = titleParts(title, written);
        if (!parts?.some((part) => part.tex === "\\eta_0")) expect.fail(`no formula: ${JSON.stringify(written)}`);
        if (parts.map((part) => part.text).join("") !== title) expect.fail(`reads differently: ${JSON.stringify(written)}`);
      }
    }
  }, 60_000);
});
