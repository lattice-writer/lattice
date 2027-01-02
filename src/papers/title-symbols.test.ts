import { describe, expect, it } from "vitest";
import { bibTextToPlain } from "./bib-document";
import { spelling } from "./title-letters";
import { titleSearchChars, titleSearchKey, titleSymbols } from "./title-symbols";

// `title_math/symbols/tests.rs` generates the same titles and pins the same hash.
const PIECES = ["$", "\\", "{", "}", " ", "a", "5", ".", "-", "_", "^", "π", "\\$", "\\pi", "\\(", "\\)",
  "\\textbackslash{}", "\\frac", "\\mathbb", "\\ensuremath{", "𝜂"];

function* titles(): Generator<string> {
  for (let length = 0; length <= 4; length += 1) {
    const digits = new Array<number>(length).fill(0);
    for (let number = 0; number < PIECES.length ** length; number += 1) {
      let left = number;
      for (let at = 0; at < length; at += 1) {
        digits[at] = left % PIECES.length;
        left = Math.floor(left / PIECES.length);
      }
      yield digits.map((piece) => PIECES[piece]).join("");
    }
  }
  // Longer titles, from a fixed linear congruential sequence.
  let seed = 1312;
  const next = (below: number) => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return (seed >>> 8) % below;
  };
  for (let count = 0; count < 40_000; count += 1) {
    yield Array.from({ length: 5 + next(12) }, () => PIECES[next(PIECES.length)]).join("");
  }
}

describe("title symbols", () => {
  it("spells real titles and leaves prices alone", () => {
    for (const [written, shown] of [
      ["$\\pi_{0.5}$: a VLA", "π0.5: a VLA"],
      ["$π_0.5$", "π0.5"],
      ["$\\pi_0$", "π₀"],
      ["$J^P=0^-$", "Jᴾ=0⁻"],
      ["$0^{-+}$ and $x_-$", "0⁻⁺ and x₋"],
      ["{$\\eta_0$}-RL", "{η₀}-RL"],
      ["\\$\\textbackslash{}eta\\_0\\$-RL", "η₀-RL"],
      ["L\\$\\textasciicircum{}2\\$WAM", "L²WAM"],
      ["$S^2$-JEPA and $\\tau$-bench", "S²-JEPA and τ-bench"],
      ["$O(\\epsilon^{-7/4})$", "O(ε^(−7/4))"],
      ["Learning on {$\\providecommand\\mathbb{\\mathbf}\\mathbb{R}^n$}", "Learning on {ℝⁿ}"],
      ["Matching for $5.82", "Matching for $5.82"],
      ["\\$100-\\$200 Robots", "\\$100-\\$200 Robots"],
      ["{{\\ensuremath{\\phi}}} {{\\ensuremath{\\ominus}}}", "{{ϕ}} {{⊖}}"],
    ]) expect(titleSymbols(written!), written).toBe(shown);
    for (const query of ["pi0", "π0", "π₀"]) expect(titleSearchKey("π₀: a model")).toContain(titleSearchKey(query));
  });

  // `title_math/symbols/tests.rs` runs the same cases.
  it("keeps every price's dollar before every formula, and spells the formula", () => {
    const prices = ["$5", "$5.82", "$.50", "$100-$200", "$100-$.99", "\\$5", "\\$100-\\$200"];
    const joins = [[" ", ""], [" (", ")"], [" [", "]"], [" {", "}"], [" ({", "})"], ["-", ""], ["--{", "}"],
      ["/", ""], ["~", ""], [" ``", "''"], [" \"", "\""]];
    const formulas = [["$\\pi$", "π"], ["$x$", "x"], ["$S^2$", "S²"], ["$5$", "5"], ["\\$\\textbackslash{}pi\\$", "π"]];
    for (const price of prices) {
      for (const [open, close] of joins) {
        for (const [formula, symbol] of formulas) {
          const written = `${price}${open}${formula}${close}`;
          expect(titleSymbols(written), written).toBe(`${price}${open}${symbol}${close}`);
        }
      }
    }
    for (const title of ["$100/$.50", "\\$5/\\$.50"]) expect(titleSymbols(title), title).toBe(title);
    for (const [written, shown] of [["$0^-$) and $2_-$.", "0⁻) and 2₋."], ["$2\\{x$}", "2{x}"]]) {
      expect(titleSymbols(written!), written).toBe(shown);
    }
  });

  it("reads a one-character script the same with or without braces", () => {
    // Every printable ASCII character that can be a script by itself.
    const alone = Array.from({ length: 94 }, (_, at) => String.fromCharCode(33 + at)).filter((c) => !"{}\\$^_".includes(c));
    for (const c of alone) {
      for (const mark of ["^", "_"]) {
        for (const write of [(script: string) => `$x${mark}${script}$`, (script: string) => `$\\text{x${mark}${script}}$`]) {
          expect(titleSymbols(write(c)), write(c)).toBe(titleSymbols(write(`{${c}}`)));
        }
      }
    }
  });

  it("reads a typed math letter back, in a formula or out, with the table Rust spells them by", () => {
    for (const [written, shown] of [
      ["{{\\ensuremath{\\mathnormal{\\pi}}}}0.5", "{{𝜋}}0.5"],
      ["{{\\ensuremath{\\providecommand\\boldsymbol{\\mathbf}\\boldsymbol{A}}}}", "{{𝑨}}"],
      ["{$x_{\\ensuremath{\\mathcal{H}}}$}", "{xℋ}"],
      ["$\\mathcal{H}$ and \\ensuremath{\\mathbf{AB}}", "H and AB"],
    ]) expect(titleSymbols(written!), written).toBe(shown);
    let hash = 0x811c9dc5;
    let checked = 0;
    for (const [from, to] of [[0x2100, 0x214f], [0x1d400, 0x1d7ff]] as const) {
      for (let at = from; at <= to; at += 1) {
        const written = spelling(String.fromCodePoint(at));
        if (!written) continue;
        for (const byte of new TextEncoder().encode(`${String.fromCodePoint(at)}${written}\u0000`)) hash = Math.imul(hash ^ byte, 0x01000193) >>> 0;
        checked += 1;
      }
    }
    expect([checked, hash]).toEqual([1021, 3_060_654_017]);
  });

  it("keeps a price's dollar and spells a formula in a BibTeX value", () => {
    expect(bibTextToPlain("{$\\pi_{0.5}$} for \\$5.82")).toBe("π0.5 for $5.82");
    expect(bibTextToPlain("Matching for $5.82")).toBe("Matching for $5.82");
    expect(bibTextToPlain("x\\textasciicircum{}2 of x\\_i")).toBe("x^2 of x_i");
  });

  it("converts once, touches only formulas, and matches Rust over every generated title", () => {
    let hash = 0x811c9dc5;
    const encoder = new TextEncoder();
    let checked = 0;
    for (const title of titles()) {
      const shown = titleSymbols(title);
      if (titleSymbols(shown) !== shown) expect.fail(`twice differs: ${JSON.stringify(title)}`);
      if (!title.includes("$") && !title.includes("\\(") && !title.includes("\\ensuremath") && shown !== title) {
        expect.fail(`no formula, yet changed: ${JSON.stringify(title)}`);
      }
      for (const byte of encoder.encode(`${shown}\u0000`)) hash = Math.imul(hash ^ byte, 0x01000193) >>> 0;
      checked += 1;
    }
    expect([checked, hash]).toEqual([244_205, 1_589_082_268]);
  }, 60_000);
});

it("keeps where each character of the search key was read from", () => {
  for (const title of titles()) {
    const chars = titleSearchChars(title);
    if (chars.map(({ c }) => c).join("") !== titleSearchKey(title)) expect.fail(`key differs: ${JSON.stringify(title)}`);
  }
  expect(titleSearchChars("π₀").map(({ c, from }) => `${c}${from}`)).toEqual(["p0", "i0", "01"]);
});

it("reads every short title written as text back as typed", () => {
  // What `bib_text` (web_metadata.rs) writes; `title_math/tests.rs` runs the same titles.
  const commands: Record<string, string> = {
    "~": "\\textasciitilde{}", "\\": "\\textbackslash{}", "{": "\\textbraceleft{}", "}": "\\textbraceright{}", "^": "\\textasciicircum{}",
  };
  const pieces = ["x", " y", "~", "\\", "{", "}", "_", "^", "&", "%", "#", "textbackslash"];
  let titles = ["a"];
  for (let length = 1; length <= 4; length += 1) {
    titles = titles.flatMap((title) => pieces.map((piece) => title + piece));
    for (const title of titles) {
      const written = title.replace(/[~\\{}^&%#_]/g, (c) => commands[c] ?? `\\${c}`);
      const read = bibTextToPlain(written);
      if (read !== title) expect.fail(`${written} reads ${JSON.stringify(read)}`);
    }
  }
}, 60_000);
