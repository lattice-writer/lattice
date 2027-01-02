/**
 * Selecting part of a formula (spec R-INL-2, R-BLK-4). The ask: a formula can
 * be selected in part, as in a PDF. Two rules hold for any formula and any two
 * ends of a selection, checked over generated formulas with a fixed seed:
 * the copied LaTeX draws exactly the selected symbols, and a deletion leaves
 * exactly the other symbols, each script still on its own base.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import fc from "fast-check";
import katex from "katex";
import { describe, expect, it } from "vitest";
import { copiedTex, isHeld, readFormula, remainder, type Formula, type Reading } from "./formula-glyphs";
import { removePiece, pieceBetween, type End } from "./tex-piece";

const formulaOf = (tex: string, display = false, macros: Formula["macros"] = {}): Formula => ({ tex, display, macros });

function drawn(tex: string, display: boolean, output: "html" | "mathml" = "html", macros: Formula["macros"] = {}): Element {
  const target = document.createElement("span");
  katex.render(tex, target, { displayMode: display, strict: "ignore", output, throwOnError: true, macros: { ...macros } });
  return target;
}

function read(tex: string, display = false, macros: Formula["macros"] = {}): Reading {
  const reading = readFormula(drawn(tex, display, "html", macros).querySelector(".katex-html")!, formulaOf(tex, display, macros));
  if (!reading) throw new Error(`not readable: ${tex}`);
  return reading;
}

/** The symbols a piece of TeX draws, in the page's order. */
const symbols = (tex: string, display = false, macros: Formula["macros"] = {}) => (drawn(tex, display, "html", macros).querySelector(".katex-html")!.textContent ?? "").replace(/[\s\u200b]/g, "");

/** The first end drawing `char`, or the last. */
function end(reading: Reading, char: string, which: "first" | "last" = "first"): End {
  const found = reading.ink.filter((ink) => ink.char === char && ink.end);
  return (which === "first" ? found[0] : found.at(-1))!.end!;
}

const FIT = "L = 1.65 + 117.8\\,C^{-0.0966}";

function between(tex: string, from: [string, ("first" | "last")?], to: [string, ("first" | "last")?], macros: Formula["macros"] = {}) {
  const reading = read(tex, false, macros);
  const piece = pieceBetween(reading.tree, end(reading, ...from), end(reading, ...to));
  const removal = remainder(reading, piece, formulaOf(tex, false, macros));
  return { reading, piece, copy: copiedTex(reading, piece), rest: removal && removal !== "all" ? removal.tex : removal };
}

describe("a piece of a fitted formula", () => {
  it("copies from the plus to the C without the exponent, and will not leave the exponent without it", () => {
    const { copy, rest } = between(FIT, ["+"], ["C"]);
    expect(copy).toBe("+ 117.8\\,C");
    expect(rest).toBeNull();
  });

  it("takes a run of the exponent alone, and the whole exponent with its ^", () => {
    expect(between(FIT, ["0"], ["9"]).copy).toBe("0.09");
    expect(between(FIT, ["−"], ["6", "last"]).rest).toBe("L = 1.65 + 117.8\\,C");
  });

  it("takes the whole structure once the drag crosses out of it", () => {
    const tex = "x + \\frac{a+b}{c} + \\sqrt{n}";
    expect(between(tex, ["a"], ["b"]).copy).toBe("a+b");
    expect(between(tex, ["a"], ["b"]).rest).toBeNull();
    expect(between(tex, ["a"], ["c"]).copy).toBe("\\frac{a+b}{c}");
    expect(between(tex, ["x"], ["a"]).copy).toBe("x + \\frac{a+b}{c}");
    expect(between(tex, ["x"], ["a"]).rest).toBe("+ \\sqrt{n}");
  });

  it("keeps the fonts around a piece", () => {
    expect(between("\\mathbf{uv} + w", ["v"], ["v"]).copy).toBe("\\mathbf{v}");
  });

  it("never joins a script to the symbol before it", () => {
    expect(between("x y {}_{k}", ["y"], ["y"]).rest).toBe("x  {}_{k}");
    expect(between("x^{2} + y", ["x"], ["x"]).rest).toBeNull();
  });

  // A prime left behind would move, so the rest of the formula is then not whole.
  it("takes the letter under a prime alone, or with it", () => {
    expect(between("x' + y", ["x"], ["x"])).toMatchObject({ copy: "x", rest: null });
    expect(between("x' + y", ["x"], ["′"])).toMatchObject({ copy: "x'", rest: "+ y" });
  });

  // A script written as one mark cannot be told from its base, so the two go together.
  it("takes a base with its unicode script or a command that writes one", () => {
    expect(between("ba²", ["a"], ["a"])).toMatchObject({ copy: "a²", rest: "b" });
    expect(between("BA\\T", ["A"], ["A"], { "\\T": "^\\top" })).toMatchObject({ copy: "A\\T", rest: "B" });
  });
});

type Draw = (next: () => string) => string;
const leaf: fc.Arbitrary<Draw> = fc.constantFrom<Draw>(
  (next) => next(),
  (next) => next(),
  (next) => `${next()}\\,${next()}`,
  (next) => `\\text{${next()}${next()}}`,
  (next) => `\\hat{${next()}}`,
  (next) => `${next()}'`,
  (next) => `${next()}''`,
  // Scripts written as one mark, whose symbol is not one of the pool's.
  (next) => `${next()}⁺`,
  (next) => `${next()}\\D`,
  (next) => `\\mathbf{${next()}${next()}}`,
);
const { row } = fc.letrec<{ row: Draw; node: Draw }>((tie) => ({
  row: fc.array(tie("node"), { minLength: 1, maxLength: 3 }).map((nodes): Draw => (next) => nodes.map((node) => node(next)).join(" ")),
  node: fc.oneof(
    { maxDepth: 3, depthSize: "small", withCrossShrink: true },
    leaf,
    fc.tuple(tie("row"), tie("row")).map(([a, b]): Draw => (next) => `\\frac{${a(next)}}{${b(next)}}`),
    tie("row").map((a): Draw => (next) => `\\sqrt{${a(next)}}`),
    tie("row").map((a): Draw => (next) => `{${a(next)}}`),
    fc.tuple(tie("row"), fc.constantFrom("^", "_")).map(([a, op]): Draw => (next) => `${next()}${op}{${a(next)}}`),
    fc.tuple(tie("row"), tie("row")).map(([a, b]): Draw => (next) => `${next()}_{${a(next)}}^{${b(next)}}`),
    fc.tuple(tie("row"), tie("row")).map(([a, b]): Draw => (next) => `{${a(next)}}^{${b(next)}}`),
    tie("row").map((a): Draw => (next) => `${next()} {}^{${a(next)}}`),
    fc.tuple(tie("row"), fc.constantFrom("^", "_")).map(([a, op]): Draw => (next) => `${next()}'${op}{${a(next)}}`),
    tie("row").map((a): Draw => (next) => `\\sqrt{${a(next)}}'`),
    fc.tuple(tie("row"), tie("row")).map(([a, b]): Draw => (next) => `\\begin{matrix} ${a(next)} & ${b(next)} \\end{matrix}`),
    tie("row").map((a): Draw => (next) => `\\left[ ${a(next)} \\right]`),
    tie("row").map((a): Draw => (next) => `{\\bf ${a(next)}}`),
  ),
}));

// Every letter and digit once, so a symbol says which one it is.
const POOL = [..."abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"];
const generated = fc.record({
  draw: row,
  display: fc.boolean(),
  a: fc.nat(),
  b: fc.nat(),
}).map(({ draw, display, a, b }) => {
  let used = 0;
  const tex = draw(() => POOL[used++] ?? "+");
  return { tex, display, a, b, unique: used <= POOL.length };
}).filter((made) => made.unique);

/** A project command that writes a script. */
const MACROS = { "\\D": "^\\dagger" };

function pick(made: { tex: string; display: boolean; a: number; b: number }) {
  const reading = read(made.tex, made.display, MACROS);
  const ends = reading.ink.flatMap((ink) => (ink.char && ink.end ? [ink.end] : []));
  const [a, b] = [ends[made.a % ends.length]!, ends[made.b % ends.length]!];
  const piece = pieceBetween(reading.tree, a, b);
  const chars = (held: boolean) => reading.ink.filter((ink) => isHeld(piece, ink) === held).map((ink) => ink.char).join("");
  return { reading, piece, a, b, held: chars(true), others: chars(false) };
}

/** What the generator writes as one mark beside its base: `⁺`, `\D`'s dagger and a prime, as MathML draws them. */
const MARKS = "+†′";

/**
 * Each script symbol of a formula with the base it sits on, as KaTeX's MathML says it. A letter or digit is
 * written once, so it is its own key; a mark repeats, so its key is the mark and its base.
 */
function scripts(tex: string, display: boolean) {
  const found = new Map<string, { kind: "sub" | "sup"; base: string }>();
  // Brackets and hats repeat and are no script of anything.
  const text = (node: Element | undefined) => (node?.textContent ?? "").replace(/[^A-Za-z0-9+†′]/g, "");
  const math = drawn(tex, display, "mathml", MACROS).querySelector("semantics")!;
  // An accent is written over its letter as a script is, and is none.
  math.querySelectorAll('mover[accent="true"] > :last-child').forEach((mark) => mark.remove());
  // Outer scripts first, so each symbol keeps the script it is directly in.
  for (const element of math.querySelectorAll("msub, msup, msubsup, munder, mover, munderover")) {
    const [base, first, second] = [...element.children];
    if (element.getAttribute("accent") === "true") continue;
    const kinds = /msubsup|munderover/.test(element.tagName) ? ["sub", "sup"] as const : /msub|munder/.test(element.tagName) ? ["sub"] as const : ["sup"] as const;
    kinds.forEach((kind, index) => {
      const written = text(index ? second : first);
      // Bases are told apart by their letters and digits.
      const under = text(base).replace(/[+†′]/g, "");
      // A mark counts where it is written directly: a script around it holds it too.
      const alone = [...written].every((char) => MARKS.includes(char));
      // Primes lead the superscript they share with a written one, and are still their base's.
      const primes = kind === "sup" ? /^′*/.exec(written)![0].length : 0;
      [...written].forEach((char, at) => {
        if (!MARKS.includes(char)) found.set(char, { kind, base: under });
        else if (alone || at < primes) found.set(char + under, { kind, base: under });
      });
    });
  }
  return found;
}

const RUNS = { seed: 20261230, numRuns: 600 };

describe("any piece of any formula", () => {
  it("copies LaTeX that draws exactly the selected symbols, both ends among them", () => {
    fc.assert(fc.property(generated, (made) => {
      const { reading, piece, a, b, held } = pick(made);
      expect(symbols(copiedTex(reading, piece), made.display, MACROS)).toBe(held);
      for (const at of [a, b]) expect(reading.ink.some((ink) => ink.end?.item === at.item && ink.end.onBase === at.onBase && isHeld(piece, ink))).toBe(true);
    }), RUNS);
  });

  it("leaves exactly the other symbols once removed, each script still on its base", () => {
    let removed = 0;
    fc.assert(fc.property(generated, (made) => {
      const { reading, piece, held, others } = pick(made);
      const removal = removePiece(reading.tree, piece);
      if (removal === null) return;
      if (removal === "all") return void expect(others).toBe("");
      removed += 1;
      expect(symbols(removal.tex, made.display, MACROS)).toBe(others);
      // Every script that stays is still a script, on what stays of its base, and nothing else became one.
      const kept = new Map<string, { kind: "sub" | "sup"; base: string }>();
      // Letters and digits say which one was taken; a mark goes or stays with its base.
      const taken = (symbol: string) => !MARKS.includes(symbol) && held.includes(symbol);
      for (const [key, script] of scripts(made.tex, made.display)) {
        const mark = MARKS.includes(key[0]!);
        if (!mark && taken(key)) continue;
        const base = [...script.base].filter((symbol) => !taken(symbol)).join("");
        if (mark && script.base && !base) continue;
        // A script written on nothing (`{}^{i}`) stays on nothing; any other keeps a base.
        if (script.base) expect(base).not.toBe("");
        kept.set(mark ? key[0]! + base : key, { kind: script.kind, base });
      }
      expect(scripts(removal.tex, made.display)).toEqual(kept);
    }), RUNS);
    // A rule that only ever refused would pass the above.
    expect(removed).toBeGreaterThan(100);
  });
});
