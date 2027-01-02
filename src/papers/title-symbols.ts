// A title's formulas as the symbols a list, a tab or a card can show:
// `$\pi_{0.5}$` reads "π0.5". Nothing outside a formula changes.
// `src-tauri/lattice-core/src/title_math/symbols.rs` is the same conversion, and
// the two tests hold them to one hash over the same generated titles.

import { typedLetter } from "./title-letters";

/* eslint-disable lingui/no-unlocalized-strings -- LaTeX command and character tables, not interface text */

const pairs = (list: string) => {
  const words = list.split(" ");
  return new Map(words.flatMap((word, index) => (index % 2 ? [] : [[word, words[index + 1]!] as const])));
};
const words = (list: string) => new Set(list.split(" "));

const GREEK_NAMES = pairs("α alpha β beta γ gamma δ delta ε epsilon ϵ epsilon ζ zeta η eta θ theta ϑ theta ι iota κ kappa λ lambda μ mu ν nu ξ xi π pi ϖ pi ρ rho ϱ rho σ sigma ς sigma τ tau υ upsilon φ phi ϕ phi χ chi ψ psi ω omega Γ Gamma Δ Delta Θ Theta Λ Lambda Ξ Xi Π Pi Σ Sigma Υ Upsilon Φ Phi Ψ Psi Ω Omega");
const SYMBOLS = pairs("alpha α beta β gamma γ delta δ epsilon ε varepsilon ε zeta ζ eta η theta θ vartheta ϑ iota ι kappa κ lambda λ mu μ nu ν xi ξ pi π varpi ϖ rho ρ varrho ϱ sigma σ varsigma ς tau τ upsilon υ phi φ varphi φ chi χ psi ψ omega ω Gamma Γ Delta Δ Theta Θ Lambda Λ Xi Ξ Pi Π Sigma Σ Upsilon Υ Phi Φ Psi Ψ Omega Ω ell ℓ infty ∞ times × pm ± mp ∓ le ≤ leq ≤ leqslant ⩽ ge ≥ geq ≥ geqslant ⩾ ne ≠ neq ≠ to → rightarrow → longrightarrow ⟶ gets ← leftarrow ← Rightarrow ⇒ Leftrightarrow ⇔ leftrightarrow ↔ mapsto ↦ uparrow ↑ downarrow ↓ cdot ⋅ circ ∘ star ⋆ ast ∗ bullet ∙ div ÷ in ∈ notin ∉ subset ⊂ subseteq ⊆ supset ⊃ supseteq ⊇ cup ∪ cap ∩ setminus ∖ emptyset ∅ varnothing ∅ nabla ∇ partial ∂ approx ≈ sim ∼ simeq ≃ cong ≅ equiv ≡ propto ∝ ll ≪ gg ≫ lesssim ≲ gtrsim ≳ preceq ⪯ succeq ⪰ prec ≺ succ ≻ mid ∣ perp ⟂ parallel ∥ models ⊧ dots … ldots … cdots ⋯ prime ′ dagger † ddagger ‡ otimes ⊗ oplus ⊕ odot ⊙ langle ⟨ rangle ⟩ lVert ∥ rVert ∥ Vert ∥ vert | lbrace { rbrace } lceil ⌈ rceil ⌉ lfloor ⌊ rfloor ⌋ sum ∑ prod ∏ int ∫ forall ∀ exists ∃ wedge ∧ land ∧ vee ∨ lor ∨ neg ¬ lnot ¬ top ⊤ bot ⊥ hbar ℏ aleph ℵ Re ℜ Im ℑ triangle △ square □ blacksquare ■ checkmark ✓ sharp ♯ flat ♭ surd √ degree ° bigstar ★ triangleq ≜ ominus ⊖ sqcap ⊓ sqcup ⊔ diamond ⋄ vdots ⋮ Leftarrow ⇐ longleftarrow ⟵ longleftrightarrow ⟷ Longrightarrow ⟹ angle ∠ wp ℘");
/** Commands that only choose how their argument looks. */
const STYLES = words("rm bf it sf tt cal mathcal mathfrak mathscr mathbf mathit mathsf mathtt mathnormal boldsymbol bm bold pmb emph ensuremath left right middle big Big bigg Bigg bigl bigr Bigl Bigr displaystyle textstyle scriptstyle scriptscriptstyle limits nolimits relax");
/** Commands whose argument is text, where a hyphen is a hyphen. */
const TEXT = words("text textbf textit textrm textsf texttt textsc textup textnormal mbox hbox mathrm operatorname mathop");
const ACCENTS = new Map([
  ["hat", "\u0302"], ["widehat", "\u0302"], ["tilde", "\u0303"], ["widetilde", "\u0303"], ["bar", "\u0304"],
  ["overline", "\u0304"], ["vec", "\u20d7"], ["dot", "\u0307"], ["ddot", "\u0308"], ["check", "\u030c"],
]);
const DOUBLE_STRUCK: Record<string, string> = { C: "ℂ", H: "ℍ", N: "ℕ", P: "ℙ", Q: "ℚ", R: "ℝ", Z: "ℤ" };
const shiftTable = (list: string) => {
  const characters = [...list];
  return new Map(characters.flatMap((c, index) => (index % 2 ? [] : [[c, characters[index + 1]!] as const])));
};
const SUPERSCRIPTS = shiftTable("0⁰1¹2²3³4⁴5⁵6⁶7⁷8⁸9⁹+⁺−⁻=⁼(⁽)⁾aᵃbᵇcᶜdᵈeᵉfᶠgᵍhʰiⁱjʲkᵏlˡmᵐnⁿoᵒpᵖrʳsˢtᵗuᵘvᵛwʷxˣyʸzᶻAᴬBᴮDᴰEᴱGᴳHᴴIᴵJᴶKᴷLᴸMᴹNᴺOᴼPᴾRᴿTᵀUᵁVⱽWᵂ⊤ᵀβᵝγᵞδᵟθᶿφᵠχᵡ");
const SUBSCRIPTS = shiftTable("0₀1₁2₂3₃4₄5₅6₆7₇8₈9₉+₊−₋=₌(₍)₎aₐeₑhₕiᵢjⱼkₖlₗmₘnₙoₒpₚrᵣsₛtₜuᵤvᵥxₓβᵦγᵧρᵨφᵩχᵪ");

// Rust's `char::is_whitespace`, which differs from `\s` in U+0085 and U+FEFF.
const isSpace = (c: string | undefined) => c !== undefined && /^\p{White_Space}$/u.test(c);
const isDigit = (c: string | undefined) => c !== undefined && c >= "0" && c <= "9";
const isAsciiLetter = (c: string | undefined) => c !== undefined && /^[A-Za-z]$/.test(c);
const length = (text: string) => [...text].length;
const alphanumeric = (text: string) => /^[\p{Alphabetic}\p{N}]*$/u.test(text);
const trimEnd = (text: string) => text.replace(/(?<!\p{White_Space})\p{White_Space}+$/u, "");
const trim = (text: string) => trimEnd(text.replace(/^\p{White_Space}+/u, ""));

/** The formula's characters if `table` has them all. */
function shifted(text: string, table: Map<string, string>): string | null {
  let out = "";
  for (const c of text) {
    const moved = table.get(c);
    if (moved === undefined) return null;
    out += moved;
  }
  return out;
}

function superscript(text: string): string {
  if (text === "∘" || text === "°") return "°";
  if (/^[*∗⋆′†‡]*$/u.test(text)) return text;
  return shifted(text, SUPERSCRIPTS) ?? (length(text) === 1 ? `^${text}` : `^(${text})`);
}

function subscript(text: string): string {
  const lowered = shifted(text, SUBSCRIPTS);
  if (lowered !== null) return lowered;
  // A lowered point floats away from its digits in most fonts: π0.5.
  if (/^[0-9.]*$/.test(text) || length(text) === 1) return text;
  return alphanumeric(text) ? `_${text}` : `_(${text})`;
}

/** What a character typed in a formula, or in its `\text`, reads as. */
function character(c: string, text: boolean): string {
  if (c === "~") return " ";
  if (c === "-" && !text) return "−";
  if (c === "'" && !text) return "′";
  return c;
}

class Reader {
  private at = 0;
  private depth = 0;
  private readonly chars: string[];

  constructor(math: string) {
    this.chars = [...math];
  }

  private peek(ahead = 0): string | undefined {
    return this.chars[this.at + ahead];
  }

  private skipSpaces() {
    while (isSpace(this.peek())) this.at += 1;
  }

  /** What one argument reads as: a group, a command or a character. */
  private argument(text: boolean): string {
    this.skipSpaces();
    // A title is from the network: nesting past any real formula is read flat, not recursed into.
    if (this.depth >= 32) return "";
    this.depth += 1;
    const c = this.peek();
    let read = "";
    if (c === "{") {
      this.at += 1;
      read = this.sequence("}", text);
    } else if (c === "\\") read = this.command(text);
    else if (c !== undefined && c !== "}") {
      this.at += 1;
      read = character(c, text);
    }
    this.depth -= 1;
    return read;
  }

  sequence(end: string | null, text: boolean): string {
    let out = "";
    for (let c = this.peek(); c !== undefined; c = this.peek()) {
      if (c === end) {
        this.at += 1;
        break;
      }
      if (c === "{" && this.depth < 32) out += this.argument(text);
      else if (c === "\\") out += this.command(text);
      else if (c === "_" || c === "^") {
        this.at += 1;
        out = trimEnd(out) + this.script(c, text);
      } else {
        this.at += 1;
        if (c === "{" || c === "}" || c === "$") continue;
        out += character(c, text);
      }
    }
    return out;
  }

  private script(mark: string, text: boolean): string {
    this.skipSpaces();
    // `\pi_0.5` is meant as one number, though TeX lowers the 0 alone.
    let read: string;
    if (mark === "_" && isDigit(this.peek()) && this.peek(1) === "." && isDigit(this.peek(2))) {
      const from = this.at;
      this.at += 2;
      while (isDigit(this.peek())) this.at += 1;
      read = this.chars.slice(from, this.at).join("");
    } else read = this.argument(text);
    read = trim(read);
    if (!read) return "";
    return mark === "^" ? superscript(read) : subscript(read);
  }

  private command(text: boolean): string {
    this.at += 1;
    const from = this.at;
    while (isAsciiLetter(this.peek())) this.at += 1;
    if (this.at === from) {
      const symbol = this.peek();
      if (symbol === undefined) return "";
      this.at += 1;
      if (symbol === "!") return "";
      return ",;:\\".includes(symbol) || isSpace(symbol) ? " " : symbol;
    }
    const name = this.chars.slice(from, this.at).join("");
    if (this.peek() === "*" && name === "operatorname") this.at += 1;
    // The spelling of a typed math letter, inside a formula.
    if (name === "ensuremath" && this.peek() === "{") {
      const inside = this.chars.slice(this.at + 1).join("");
      const close = closingBrace(inside);
      const letter = close >= 0 ? typedLetter(inside.slice(0, close)) : undefined;
      if (letter !== undefined) {
        this.at += length(inside.slice(0, close)) + 2;
        return letter;
      }
    }
    const symbol = SYMBOLS.get(name);
    if (symbol !== undefined) return symbol;
    const accent = ACCENTS.get(name);
    if (accent !== undefined) {
      let base = this.argument(text);
      if (length(base) === 1) base += accent;
      return base.normalize("NFC");
    }
    switch (name) {
      // A stand-in Lattice wrote for a package's command.
      case "providecommand":
        this.skipSpaces();
        // The name being defined is not run: it would take the stand-in as its own argument.
        if (this.peek() === "\\") {
          this.at += 1;
          while (isAsciiLetter(this.peek())) this.at += 1;
        }
        this.argument(text);
        return "";
      case "mathbb": case "mathds": case "mathbbm":
        return [...this.argument(text)].map((c) => DOUBLE_STRUCK[c] ?? c).join("");
      case "sqrt": {
        const of = this.argument(text);
        return length(of) === 1 ? `√${of}` : `√(${of})`;
      }
      case "frac": case "dfrac": case "tfrac": case "nicefrac": case "sfrac": {
        const grouped = (part: string) => (alphanumeric(part) ? part : `(${part})`);
        const over = grouped(this.argument(text));
        return `${over}/${grouped(this.argument(text))}`;
      }
      case "quad": case "qquad":
        return " ";
    }
    if (TEXT.has(name)) return this.argument(true);
    // A function ("log") or the author's own macro ("\SE"): its name.
    return STYLES.has(name) ? "" : name;
  }
}

const render = (math: string) => trim(new Reader(math).sequence(null, false).replace(/\p{White_Space}+/gu, " "));

/**
 * Whether the dollar before `math` is a price's rather than a formula's: an amount follows it, and what would close
 * the formula starts the next price or opens something ("$5 {$x$}"). Where that is unsure the text stays.
 */
function priceDollar(math: string, after: string): boolean {
  if (!/^\.?[0-9]/.test(math)) return false;
  // The next amount, or an old escaped formula glued to this one.
  if ((isDigit(math[0]) && isDigit(after[0])) || after.startsWith("\\textbackslash{}")) return true;
  // "$0^-$" ends in a charge, not a dash.
  if (/(?:[([/~`"“‘]|(?<![\^_])[-–—])$/u.test(math)) return true;
  // Braces a formula cannot leave open or close: "200 {".
  let depth = 0;
  for (let at = 0; at < math.length; at += 1) {
    if (math[at] === "\\") at += 1;
    else if (math[at] === "{") depth += 1;
    else if (math[at] === "}") {
      if (depth === 0) return true;
      depth -= 1;
    }
  }
  return depth !== 0;
}

/** Arxiv titles once went into `.bib` escaped as text. Each such formula is put back between dollars. */
function unescapedFormulas(title: string): string {
  let out = "";
  let rest = title;
  for (let open = rest.indexOf("\\$"); open >= 0; open = rest.indexOf("\\$")) {
    const inside = rest.slice(open + 2);
    const close = inside.indexOf("\\$");
    if (close < 0) break;
    let math = inside.slice(0, close);
    const after = inside.slice(close + 2);
    // `\\$` is a line break before a real dollar, not an escaped one.
    if (!math || isSpace([...math][0]) || isSpace([...math].at(-1)) || math.includes("$")
      || rest.slice(0, open).endsWith("\\")) {
      out += rest.slice(0, open + 2);
      rest = inside;
      continue;
    }
    for (const [written, meant] of [
      ["\\textbackslash{}", "\\"], ["\\textbraceleft{}", "{"], ["\\textbraceright{}", "}"],
      ["\\textasciicircum{}", "^"], ["\\textasciitilde{}", "~"], ["\\{", "{"], ["\\}", "}"], ["\\_", "_"],
    ] as const) math = math.replaceAll(written, () => meant);
    if (priceDollar(math, after)) {
      out += rest.slice(0, open + 2);
      rest = inside;
      continue;
    }
    out += `${rest.slice(0, open)}$${math}$`;
    rest = after;
  }
  return out + rest;
}

/** The next dollar no backslash escapes, from `at`. */
function nextDollar(text: string, at: number): number {
  while (at < text.length) {
    if (text[at] === "\\") at += 2;
    else if (text[at] === "$") return at;
    else at += 1;
  }
  return -1;
}

function closingBrace(inside: string): number {
  let depth = 0;
  for (let at = 0; at < inside.length; at += 1) {
    if (inside[at] === "{") depth += 1;
    else if (inside[at] === "}") {
      if (depth === 0) return at;
      depth -= 1;
    }
  }
  return -1;
}

/** `\(…\)` and `\ensuremath{…}`, each formula written by `formula`. */
function bracketedFormulas(text: string, formula: (tex: string) => string): string {
  let out = "";
  let rest = text;
  for (let at = rest.indexOf("\\"); at >= 0; at = rest.indexOf("\\")) {
    out += rest.slice(0, at);
    rest = rest.slice(at);
    if (rest.startsWith("\\(")) {
      const close = rest.indexOf("\\)", 2);
      if (close >= 0) {
        out += formula(rest.slice(2, close));
        rest = rest.slice(close + 2);
        continue;
      }
    }
    if (rest.startsWith("\\ensuremath{")) {
      const inside = rest.slice("\\ensuremath{".length);
      const close = closingBrace(inside);
      if (close >= 0) {
        // `bib_title` writes a typed ϵ, ϕ or 𝐀 this way, and it reads back as
        // typed, not as the ε, φ or A a formula shows.
        const math = inside.slice(0, close);
        out += math === "\\epsilon" ? "ϵ" : math === "\\phi" ? "ϕ" : (typedLetter(math) ?? formula(math));
        rest = inside.slice(close + 1);
        continue;
      }
    }
    // The backslash and what it escapes stay together.
    const width = 1 + ([...rest.slice(1, 3)][0]?.length ?? 0);
    out += rest.slice(0, width);
    rest = rest.slice(width);
  }
  return out + rest;
}

/**
 * One pass over a title's text and formulas, split as `title_math.rs` splits them: a dollar opens a formula when a
 * non-space follows it and the next unescaped dollar closes it after a non-space; a price ("$5.82", "$5 ($x$)") is text.
 */
function pass(value: string, formula: (tex: string) => string = render): string {
  const title = unescapedFormulas(value);
  let out = "";
  let text = 0;
  let from = 0;
  for (let open = nextDollar(title, from); open >= 0; open = nextDollar(title, from)) {
    const width = title[open + 1] === "$" ? 2 : 1;
    from = open + width;
    const close = nextDollar(title, from);
    if (close < 0) break;
    const math = title.slice(from, close);
    if ((width === 2 && title[close + 1] !== "$") || !math || isSpace([...math][0]) || isSpace([...math].at(-1))
      || priceDollar(math, title.slice(close + width))) continue;
    out += bracketedFormulas(title.slice(text, open), formula) + formula(math);
    from = close + width;
    text = from;
  }
  return out + bracketedFormulas(title.slice(text), formula);
}

/** `title` with every formula spelled in Unicode. */
export function titleSymbols(title: string): string {
  // A pass removes delimiters, which can leave two dollars that now pair.
  for (let current = title; ;) {
    const next = pass(current);
    if (next === current) return current;
    current = next;
  }
}

// As `parse_bibliography` (bibliography.rs) reads them, braces already gone. The
// backslash comes last, so what the others put back is not read again.
const LISTED = [
  ["\\$", "$"], ["\\_", "_"], ["\\#", "#"], ["\\%", "%"], ["\\textasciitilde", "~"],
  ["\\textbraceleft", "{"], ["\\textbraceright", "}"], ["\\textbackslash", "\\"],
] as const;
const readCommands = (text: string) => LISTED.reduce((out, [written, meant]) => out.replaceAll(written, () => meant), text);

/** A run of a paper's heading: text, or a formula's LaTeX with the symbols that spell it. */
export type TitlePart = { text: string; tex?: string };

/**
 * `source` (a `.bib` title, braces kept) as the runs of the heading `title`, or
 * null when they would not read as `title` does: the heading then shows that.
 */
export function titleParts(title: string, source: string): TitlePart[] | null {
  const formulas: string[] = [];
  const marked = pass(source.replaceAll("\0", ""), (tex) => `\0${formulas.push(tex) - 1}\0`);
  const parts = marked
    .replaceAll("\\textasciicircum{}", "^")
    .replace(/[{}]/g, "")
    .replaceAll("\\&", "&")
    .replace(/\s+/g, " ")
    .trim()
    .split("\0")
    .map((run, index): TitlePart => {
      if (index % 2 === 0) return { text: readCommands(run) };
      const tex = formulas[Number(run)]!;
      return { tex, text: readCommands(render(tex).replace(/[{}]/g, "")) };
    })
    .filter((part) => part.text || part.tex);
  return parts.map((part) => part.text).join("") === title ? parts : null;
}

/** A title as a filter reads it, so "pi0", "π0" and "π₀" are one spelling. */
export function titleSearchKey(text: string): string {
  // eslint-disable-next-line no-control-regex -- the fast path: whole documents pass through here
  if (/^[\x00-\x7f]*$/.test(text)) return text.toLowerCase();
  let out = "";
  for (const c of text.normalize("NFKC").toLowerCase()) {
    if (c === "−") out += "-";
    else if (c === "ϵ") out += "epsilon";
    else out += GREEK_NAMES.get(c) ?? c;
  }
  return out;
}

/** `titleSearchKey`'s code units, each with the range of `text` it was read from, so a row can mark a match. */
export function titleSearchChars(text: string): { c: string; from: number; to: number }[] {
  const out: { c: string; from: number; to: number }[] = [];
  // A letter and its combining marks compose, so they are read together.
  for (const { 0: run, index } of text.matchAll(/\P{M}\p{M}*|\p{M}+/gu)) {
    for (const c of titleSearchKey(run).split("")) out.push({ c, from: index, to: index + run.length });
  }
  return out;
}
