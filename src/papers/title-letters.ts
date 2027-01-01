// The spelling of a math alphabet's letter (𝜋, 𝐀, ℋ) typed in a title.
// `src-tauri/lattice-core/src/title_math/letters.rs` is the same table.

/* eslint-disable lingui/no-unlocalized-strings -- LaTeX command and character tables, not interface text */

// One style per alphabet of U+1D400–U+1D7FF, in the order of its code points.
const LATIN = "mathbf mathnormal boldsymbol mathcal mathbfscr mathfrak mathbb mathbffrak mathsf mathsfbf mathsfit mathbfsfit mathtt".split(" ");
const GREEK = "mathbf mathnormal boldsymbol mathsfbf mathbfsfit".split(" ");
const DIGITS = "mathbf mathbb mathsf mathsfbf mathtt".split(" ");
/** Those Unicode had already encoded elsewhere, but for ℂ, ℍ, ℕ, ℙ, ℚ, ℝ and ℤ. */
const LETTERLIKE = [
  ["ℎ", "mathnormal"], ["ℬℰℱℊℋℐℒℳℯℛℴ", "mathcal"], ["ℭℌℨ", "mathfrak"], ["ℼℽℾℿ⅀", "mathbb"], ["ⅅⅆⅇⅈⅉ", "mathbbit"],
] as const;
const GREEK_ORDER = [..."ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡϴΣΤΥΦΧΨΩ∇αβγδεζηθικλμνξοπρςστυφχψω∂ϵϑϰϕϱϖ"];
/** The command for each letter a plain one cannot spell, as `command_for` and `plain` in Rust name them. */
const NAMES = new Map(
  ("Α Alpha Β Beta Γ Gamma Δ Delta Ε Epsilon Ζ Zeta Η Eta Θ Theta Ι Iota Κ Kappa Λ Lambda Μ Mu Ν Nu Ξ Xi Ο Omicron "
    + "Π Pi Ρ Rho ϴ varTheta Σ Sigma Τ Tau Υ Upsilon Φ Phi Χ Chi Ψ Psi Ω Omega ∇ nabla α alpha β beta γ gamma δ delta "
    + "ε varepsilon ζ zeta η eta θ theta ι iota κ kappa λ lambda μ mu ν nu ξ xi ο omicron π pi ρ rho ς varsigma σ sigma "
    + "τ tau υ upsilon φ varphi χ chi ψ psi ω omega ∂ partial ϵ epsilon ϑ vartheta ϰ varkappa ϕ phi ϱ varrho ϖ varpi "
    + "Ϝ Digamma ϝ digamma ı imath ȷ jmath ∑ sum")
    .split(" ")
    .flatMap((word, index, all) => (index % 2 ? [] : [[word, all[index + 1]!] as const])),
);

export function spelling(symbol: string): string | undefined {
  const at = symbol.codePointAt(0)!;
  let style: string | undefined;
  if (at >= 0x1d400 && at <= 0x1d6a3) style = LATIN[Math.floor((at - 0x1d400) / 52)];
  else if (at === 0x1d6a4 || at === 0x1d6a5) style = "mathnormal";
  else if (at >= 0x1d6a8 && at <= 0x1d7c9) style = GREEK[Math.floor((at - 0x1d6a8) / 58)];
  else if (at === 0x1d7ca || at === 0x1d7cb) style = "mathbf";
  else if (at >= 0x1d7ce && at <= 0x1d7ff) style = DIGITS[Math.floor((at - 0x1d7ce) / 10)];
  else style = LETTERLIKE.find(([set]) => set.includes(symbol))?.[1];
  if (style === undefined) return undefined;
  let base: string;
  if (at >= 0x1d6a8 && at <= 0x1d7c9) base = GREEK_ORDER[(at - 0x1d6a8) % 58]!;
  else {
    // A code point the block leaves empty decomposes to itself.
    base = symbol.normalize("NFKC");
    if (base === symbol) return undefined;
  }
  // The math fonts have no lower-case script, and blackboard capitals only.
  if (style === "mathcal" && /^[a-z]$/.test(base)) style = "mathscript";
  if (style === "mathbb" && !/^[A-Z]$/.test(base)) style = "mathblackboard";
  const name = NAMES.get(base);
  const plain = /^[A-Za-z0-9]$/.test(base) ? base : name && `\\${name}`;
  return plain ? `\\${style}{${plain}}` : undefined;
}

let letters: Map<string, string> | undefined;

function table(): Map<string, string> {
  const found = new Map<string, string>();
  for (const [from, to] of [[0x2100, 0x214f], [0x1d400, 0x1d7ff]] as const) {
    for (let at = from; at <= to; at += 1) {
      const symbol = String.fromCodePoint(at);
      const written = spelling(symbol);
      if (written) found.set(written, symbol);
    }
  }
  return found;
}

const STAND_IN = /\\providecommand\\[A-Za-z]+\{(?:[^{}]|\{[^{}]*\})*\}/g;

/** The letter `\ensuremath{math}` stands for, when `math` is such a spelling. */
export function typedLetter(math: string): string | undefined {
  letters ??= table();
  return letters.get(math.replace(STAND_IN, ""));
}
