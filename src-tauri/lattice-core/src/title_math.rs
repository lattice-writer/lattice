//! A paper's title, written into BibTeX so that a document using pdfLaTeX
//! prints it. A `$…$` formula stays the author's LaTeX
//! except where it would stop such a document: Unicode symbols become
//! commands, a command from a package gets a stand-in the package overrides,
//! and the whole formula is braced so a style cannot recase it. A symbol
//! typed outside a formula becomes `{{\ensuremath{…}}}`, which reads back as
//! the symbol.

use crate::web_metadata::bib_text;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

mod letters;
mod symbols;
pub use symbols::{title_search_chars, title_search_key, title_symbols};

enum Part<'a> {
    Text(&'a str),
    /// What stands between a pair of dollars, and the whole of it as written.
    Math(&'a str, &'a str),
}

/// A title's text and formulas. A dollar opens a formula when a non-space
/// follows it and the next unescaped dollar closes it after a non-space; a
/// price ("$5.82", "$100-$200", "$5 ($x$)") is text.
fn parts(title: &str) -> Vec<Part<'_>> {
    let bytes = title.as_bytes();
    let next_dollar = |mut at: usize| {
        while at < bytes.len() {
            match bytes[at] {
                b'\\' => at += 2,
                b'$' => return Some(at),
                _ => at += 1,
            }
        }
        None
    };
    let mut parts = Vec::new();
    let (mut text, mut from) = (0, 0);
    while let Some(open) = next_dollar(from) {
        let width = if bytes.get(open + 1) == Some(&b'$') { 2 } else { 1 };
        from = open + width;
        let Some(close) = next_dollar(from) else { break };
        let math = &title[from..close];
        if (width == 2 && bytes.get(close + 1) != Some(&b'$'))
            || math.is_empty()
            || math.starts_with(char::is_whitespace)
            || math.ends_with(char::is_whitespace)
            || price_dollar(math, &title[close + width..])
        {
            continue;
        }
        parts.push(Part::Text(&title[text..open]));
        parts.push(Part::Math(math, &title[open..close + width]));
        from = close + width;
        text = from;
    }
    parts.push(Part::Text(&title[text..]));
    parts
}

/// Whether the dollar before `math` is a price's rather than a formula's: an
/// amount follows it, and what would close the formula starts the next price
/// or opens something ("$5 {$x$}"). Where that is unsure the text stays.
fn price_dollar(math: &str, after: &str) -> bool {
    let digit = |text: &str| text.starts_with(|c: char| c.is_ascii_digit());
    if !(digit(math) || math.strip_prefix('.').is_some_and(digit)) {
        return false;
    }
    // The next amount, or an old escaped formula glued to this one.
    if digit(math) && digit(after) || after.starts_with("\\textbackslash{}") {
        return true;
    }
    // "$0^-$" ends in a charge, not a dash.
    let dash = math.strip_suffix(['-', '–', '—']);
    if math.ends_with(['(', '[', '/', '~', '`', '"', '“', '‘'])
        || dash.is_some_and(|before| !before.ends_with(['^', '_']))
    {
        return true;
    }
    // Braces a formula cannot leave open or close: "200 {".
    let (mut depth, mut chars) = (0i32, math.chars());
    while let Some(c) = chars.next() {
        match c {
            '\\' => _ = chars.next(),
            '{' => depth += 1,
            '}' if depth == 0 => return true,
            '}' => depth -= 1,
            _ => {}
        }
    }
    depth != 0
}

const GREEK: [(char, &str); 40] = [
    ('α', "alpha"),
    ('β', "beta"),
    ('γ', "gamma"),
    ('δ', "delta"),
    ('ε', "varepsilon"),
    ('ϵ', "epsilon"),
    ('ζ', "zeta"),
    ('η', "eta"),
    ('θ', "theta"),
    ('ϑ', "vartheta"),
    ('ι', "iota"),
    ('κ', "kappa"),
    ('λ', "lambda"),
    ('μ', "mu"),
    ('ν', "nu"),
    ('ξ', "xi"),
    ('π', "pi"),
    ('ϖ', "varpi"),
    ('ρ', "rho"),
    ('ϱ', "varrho"),
    ('σ', "sigma"),
    ('ς', "varsigma"),
    ('τ', "tau"),
    ('υ', "upsilon"),
    ('φ', "varphi"),
    ('ϕ', "phi"),
    ('χ', "chi"),
    ('ψ', "psi"),
    ('ω', "omega"),
    ('Γ', "Gamma"),
    ('Δ', "Delta"),
    ('Θ', "Theta"),
    ('Λ', "Lambda"),
    ('Ξ', "Xi"),
    ('Π', "Pi"),
    ('Σ', "Sigma"),
    ('Υ', "Upsilon"),
    ('Φ', "Phi"),
    ('Ψ', "Psi"),
    ('Ω', "Omega"),
];

/// The math command for a symbol a title holds as itself.
fn command_for(symbol: char) -> Option<&'static str> {
    if let Some((_, name)) = GREEK.iter().find(|(letter, _)| *letter == symbol) {
        return Some(name);
    }
    Some(match symbol {
        '×' => "times",
        '·' | '⋅' => "cdot",
        '∞' => "infty",
        '≤' => "le",
        '≥' => "ge",
        '≠' => "ne",
        '≈' => "approx",
        '±' => "pm",
        '∓' => "mp",
        '→' => "to",
        '←' => "leftarrow",
        '↔' => "leftrightarrow",
        '⇒' => "Rightarrow",
        '∘' => "circ",
        '√' => "surd",
        '∑' => "sum",
        '∏' => "prod",
        '∫' => "int",
        '∂' => "partial",
        '∇' => "nabla",
        '∈' => "in",
        '⊂' => "subset",
        '⊆' => "subseteq",
        '∪' => "cup",
        '∩' => "cap",
        '∀' => "forall",
        '∃' => "exists",
        '⊗' => "otimes",
        '⊕' => "oplus",
        '†' => "dagger",
        '⋆' => "star",
        '∼' => "sim",
        '≃' => "simeq",
        '≡' => "equiv",
        '∝' => "propto",
        'ℓ' => "ell",
        '‖' => "Vert",
        '∅' => "emptyset",
        '⟨' => "langle",
        '⟩' => "rangle",
        '…' => "ldots",
        '⟶' => "longrightarrow",
        '↦' => "mapsto",
        '∗' => "ast",
        '★' => "bigstar",
        '∙' => "bullet",
        '≪' => "ll",
        '≫' => "gg",
        '≅' => "cong",
        '≜' => "triangleq",
        '⊤' => "top",
        '⊥' => "bot",
        '∧' => "wedge",
        '∨' => "vee",
        '⊖' => "ominus",
        '⊙' => "odot",
        '∥' => "parallel",
        '∣' => "mid",
        '∖' => "setminus",
        '∉' => "notin",
        '⊃' => "supset",
        '⊇' => "supseteq",
        '⊓' => "sqcap",
        '⊔' => "sqcup",
        '⋄' => "diamond",
        '⋯' => "cdots",
        '⋮' => "vdots",
        '↑' => "uparrow",
        '↓' => "downarrow",
        '⇐' => "Leftarrow",
        '⇔' => "Leftrightarrow",
        '⟵' => "longleftarrow",
        '⟷' => "longleftrightarrow",
        '⟹' => "Longrightarrow",
        '≲' => "lesssim",
        '≳' => "gtrsim",
        '⩽' => "leqslant",
        '⩾' => "geqslant",
        '⌊' => "lfloor",
        '⌋' => "rfloor",
        '⌈' => "lceil",
        '⌉' => "rceil",
        '∠' => "angle",
        '△' => "triangle",
        '♯' => "sharp",
        '♭' => "flat",
        'ℏ' => "hbar",
        'ℵ' => "aleph",
        '℘' => "wp",
        '✓' => "checkmark",
        'ℜ' => "Re",
        'ℑ' => "Im",
        _ => return None,
    })
}

const SUPERSCRIPTS: &str = "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁱⁿᵀᵃᵇᶜᵈᵉᵏᵐᵒᵖᵗᵘ";
const SUBSCRIPTS: &str = "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₐₑₒₓₕₖₗₘₙₚₛₜᵢⱼᵣᵤᵥ";

/// A formula with every symbol pdfLaTeX has no character for spelled as
/// LaTeX, and the characters that would end the line or the field escaped.
fn spelled(math: &str) -> String {
    let mut out = String::new();
    let mut chars = math.chars().peekable();
    // A command just written must not run into a letter that follows it.
    let mut named = false;
    while let Some(symbol) = chars.next() {
        if std::mem::take(&mut named) && symbol.is_ascii_alphabetic() {
            out.push(' ');
        }
        let command = |name: &str, out: &mut String| {
            out.push('\\');
            out.push_str(name);
        };
        let scripts = [(SUPERSCRIPTS, '^'), (SUBSCRIPTS, '_')];
        if symbol == '\\' {
            match chars.next() {
                Some('{') => out.push_str("\\lbrace "),
                Some('}') => out.push_str("\\rbrace "),
                Some(next) => {
                    out.push('\\');
                    out.push(next);
                }
                None => out.push('\\'),
            }
        } else if matches!(symbol, '%' | '#' | '&') {
            out.push('\\');
            out.push(symbol);
        } else if let Some((set, mark)) = scripts.iter().find(|(set, _)| set.contains(symbol)) {
            let plain = |c: char| match c.nfkd().next() {
                Some('−') => '-',
                other => other.unwrap_or(c),
            };
            let mut run = String::from(plain(symbol));
            while let Some(next) = chars.next_if(|next| set.contains(*next)) {
                run.push(plain(next));
            }
            out.push(*mark);
            out.push_str(&format!("{{{run}}}"));
        } else if let Some(letter) = letters::spelling(symbol) {
            // Braced, so that it can be a script's argument.
            out.push_str(&format!("{{\\ensuremath{{{letter}}}}}"));
        } else if let Some(name) = command_for(symbol) {
            // Braced, a Greek letter needs no space before a letter, which the
            // lists would show.
            if GREEK.iter().any(|(letter, _)| *letter == symbol)
                && chars.peek().is_some_and(char::is_ascii_alphabetic)
            {
                out.push_str(&format!("{{\\{name}}}"));
            } else {
                command(name, &mut out);
                named = true;
            }
        } else if symbol == '°' {
            out.push_str(if out.ends_with('^') { "\\circ" } else { "^\\circ" });
            named = true;
        } else if BLACKBOARD.contains(symbol) {
            out.push_str(&format!("\\mathbb{{{}}}", symbol.nfkd().collect::<String>()));
        } else if matches!(symbol, '−' | '–') {
            out.push('-');
        } else if symbol == '′' {
            out.push('\'');
        } else if symbol.is_ascii() {
            out.push(symbol);
        } else {
            // A compatibility form (ﬁ) is its plain letter; an accented one
            // is text inside the formula.
            let plain: String = symbol.nfkc().collect();
            match plain.chars().next() {
                Some(c) if c != symbol && c.is_ascii() => out.push_str(&plain),
                Some(c) if c != symbol && command_for(c).is_some() => {
                    command(command_for(c).unwrap_or_default(), &mut out);
                    named = true;
                }
                _ => out.push_str(&format!("\\mbox{{{symbol}}}")),
            }
        }
    }
    out
}

/// The letters written as a plain `\mathbb`.
const BLACKBOARD: &str = "ℂℍℕℙℚℝℤ";

/// Math commands LaTeX has with no package loaded.
const KERNEL: &str = "alpha beta gamma delta epsilon varepsilon zeta eta theta vartheta iota \
    kappa lambda mu nu xi pi varpi rho varrho sigma varsigma tau upsilon phi varphi chi psi omega \
    Gamma Delta Theta Lambda Xi Pi Sigma Upsilon Phi Psi Omega mathrm mathbf mathit mathsf mathtt \
    mathcal mathnormal textrm textbf textit textsf texttt textsc textup emph mbox hbox ensuremath \
    frac sqrt sum prod int oint lim limsup liminf log ln lg exp sin cos tan cot sec csc arcsin \
    arccos arctan sinh cosh tanh coth max min sup inf det dim ker deg gcd arg hom Pr bmod pmod \
    times cdot div pm mp ast star circ bullet oplus ominus otimes oslash odot dagger ddagger cap \
    cup sqcup sqcap vee wedge setminus wr diamond bigtriangleup bigtriangledown triangleleft \
    triangleright amalg uplus le leq ge geq ne neq equiv sim simeq approx cong asymp doteq propto \
    models perp mid parallel bowtie smile frown prec succ preceq succeq ll gg subset supset \
    subseteq supseteq sqsubseteq sqsupseteq in ni notin vdash dashv to gets rightarrow leftarrow \
    leftrightarrow Rightarrow Leftarrow Leftrightarrow mapsto longrightarrow longleftarrow \
    longleftrightarrow Longrightarrow Longleftarrow Longleftrightarrow longmapsto uparrow \
    downarrow updownarrow Uparrow Downarrow Updownarrow nearrow searrow swarrow nwarrow \
    hookrightarrow hookleftarrow rightharpoonup rightharpoondown leftharpoonup leftharpoondown \
    rightleftharpoons infty nabla partial forall exists neg lnot emptyset top bot angle triangle \
    backslash prime ell hbar imath jmath wp Re Im aleph surd flat natural sharp clubsuit \
    diamondsuit heartsuit spadesuit ldots cdots vdots ddots dots colon langle rangle lfloor \
    rfloor lceil rceil lbrace rbrace lbrack rbrack vert Vert left right big Big bigg Bigg bigl \
    bigr Bigl Bigr hat check breve acute grave tilde bar vec dot ddot widehat widetilde overline \
    underline overbrace underbrace overrightarrow overleftarrow stackrel not limits nolimits \
    quad qquad over atop choose bigcup bigcap bigoplus bigotimes bigvee bigwedge coprod rm bf it \
    sf tt cal scriptstyle scriptscriptstyle textstyle displaystyle phantom vphantom hphantom \
    relax LaTeX TeX S P";

/// What stands in for a command from a package when no package defines it.
const STAND_INS: &[(&str, &str)] = &[
    ("mathbb", "\\mathbf"),
    ("mathds", "\\mathbf"),
    ("mathbbm", "\\mathbf"),
    ("mathfrak", "\\mathbf"),
    ("boldsymbol", "\\mathbf"),
    ("bm", "\\mathbf"),
    ("mathscr", "\\mathcal"),
    ("operatorname", "\\mathrm"),
    ("text", "\\textrm"),
    ("dfrac", "\\frac"),
    ("tfrac", "\\frac"),
    ("lesssim", "\\le"),
    ("gtrsim", "\\ge"),
    ("leqslant", "\\le"),
    ("geqslant", "\\ge"),
    ("varnothing", "\\emptyset"),
    ("checkmark", "\\surd"),
    ("square", "\\diamond"),
    ("triangleq", "="),
    ("bigstar", "\\star"),
    ("coloneqq", "{:=}"),
    // The alphabets and letters `letters` spells.
    ("mathscript", "\\mathit"),
    ("mathbfscr", "\\mathbf"),
    ("mathbffrak", "\\mathbf"),
    ("mathsfbf", "\\mathbf"),
    ("mathsfit", "\\mathsf"),
    ("mathbfsfit", "\\mathbf"),
    ("mathbbit", "\\mathbf"),
    ("mathblackboard", "\\mathbf"),
    ("Alpha", "\\mathrm{A}"),
    ("Beta", "\\mathrm{B}"),
    ("Epsilon", "\\mathrm{E}"),
    ("Zeta", "\\mathrm{Z}"),
    ("Eta", "\\mathrm{H}"),
    ("Iota", "\\mathrm{I}"),
    ("Kappa", "\\mathrm{K}"),
    ("Mu", "\\mathrm{M}"),
    ("Nu", "\\mathrm{N}"),
    ("Omicron", "\\mathrm{O}"),
    ("omicron", "o"),
    ("Rho", "\\mathrm{P}"),
    ("Tau", "\\mathrm{T}"),
    ("Chi", "\\mathrm{X}"),
    ("varkappa", "\\kappa"),
    ("varTheta", "\\Theta"),
    ("Digamma", "\\mathrm{F}"),
    ("digamma", "f"),
];

/// Commands that read or write files or redefine TeX. A title comes from the
/// network, so a formula holding one is printed as text, not run.
const UNSAFE: &str = "input include openin openout closein closeout read write immediate special \
    def edef gdef xdef let futurelet catcode csname usepackage documentclass begin end \
    newcommand renewcommand providecommand newenvironment makeatletter loop expandafter \
    everypar directlua latelua ShellEscape";

static COMMAND: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\([A-Za-z]+|.)").unwrap());
static STAND_IN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\providecommand\\[A-Za-z]+\{(?:[^{}]|\{[^{}]*\})*\}").unwrap());

/// A formula as a BibTeX value holds it, dollars included, or `None` when it
/// cannot be run as LaTeX.
fn formula(math: &str) -> Option<String> {
    let math = spelled(math);
    let mut depth = 0i32;
    // BibTeX counts every brace, escaped or not.
    for c in math.chars() {
        depth += match c {
            '{' => 1,
            '}' => -1,
            _ => 0,
        };
        if depth < 0 {
            return None;
        }
    }
    if depth != 0 {
        return None;
    }
    let stand_ins = stand_ins(&math)?;
    Some(format!("${stand_ins}{math}$"))
}

/// The definitions a spelled formula needs before it, or `None` when it holds
/// a command a title may not run.
fn stand_ins(math: &str) -> Option<String> {
    let own = STAND_IN.replace_all(math, "");
    let mut stand_ins = String::new();
    for found in COMMAND.captures_iter(&own) {
        let name = &found[1];
        if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
            continue;
        }
        if UNSAFE.split_whitespace().any(|unsafe_name| unsafe_name == name) {
            return None;
        }
        // `\providecommand` refuses a name beginning with "end".
        if KERNEL.split_whitespace().any(|known| known == name) || name.starts_with("end") {
            continue;
        }
        let stand_in = STAND_INS.iter().find(|(command, _)| *command == name).map_or_else(
            || format!("\\mathrm{{{name}}}"),
            |(_, replacement)| (*replacement).to_string(),
        );
        let provided = format!("\\providecommand\\{name}{{{stand_in}}}");
        if !stand_ins.contains(&provided) && !math.contains(&provided) {
            stand_ins.push_str(&provided);
        }
    }
    Some(stand_ins)
}

/// The symbols above that pdfLaTeX also prints as they are typed in text.
const TEXT_SYMBOLS: &str = "×·±→←†‖⟨⟩…¹²³";

/// `symbol` as text holds it when pdfLaTeX has no text character for it. Two
/// braces, since a style recases the letters a single one holds.
fn in_text(symbol: char) -> Option<String> {
    let math = match letters::spelling(symbol) {
        Some(letter) => letter,
        None => {
            let has_math_spelling = command_for(symbol).is_some()
                || [SUPERSCRIPTS, SUBSCRIPTS, BLACKBOARD, "−′"]
                    .iter()
                    .any(|set| set.contains(symbol));
            if !has_math_spelling || TEXT_SYMBOLS.contains(symbol) {
                return None;
            }
            spelled(&symbol.to_string())
        }
    };
    Some(format!("{{{{\\ensuremath{{{}{math}}}}}}}", stand_ins(&math)?))
}

/// `text` with those symbols rewritten. One after a backslash names a command,
/// not a character.
fn symbols_in_text(text: &str) -> String {
    let mut out = String::new();
    let mut escaped = false;
    for c in text.chars() {
        match in_text(c).filter(|_| !escaped) {
            Some(written) => out.push_str(&written),
            None => out.push(c),
        }
        escaped = c == '\\' && !escaped;
    }
    out
}

/// Commands whose argument may hold `_` and the like as themselves.
const SHIELDING: [&str; 5] = ["url", "href", "nolinkurl", "path", "ensuremath"];

/// Commands only a formula may hold, besides those that name a symbol.
const FORMULA_ONLY: &str =
    "frac sqrt hat bar vec leq geq mathbb mathcal mathrm mathbf mathit mathsf";

/// Those commands and the ones naming a symbol, but for the few text takes.
static MATH_ONLY: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    ('\u{80}'..='\u{2bff}')
        .filter(|symbol| !matches!(symbol, '\u{2026}' | '\u{2713}'))
        .filter_map(command_for)
        .chain(FORMULA_ONLY.split_whitespace())
        .collect()
});

/// A title's text with each character LaTeX would take as markup written as
/// that character, and whether something is left that may be a formula missing
/// its dollars (`x_{i}`, `\alpha`, a lone `$`), which is not guessed at. What
/// stands between two dollars TeX would pair (`$ x $`) is math, left as it is.
fn specials_in_text(text: &str) -> (String, bool) {
    let (mut out, mut unsure, mut math) = (String::new(), false, false);
    let mut rest = text;
    while let Some(next) = rest.chars().next() {
        let mut taken = next.len_utf8();
        let after = &rest[taken..];
        match next {
            '\\' => {
                let name = &after[..after.len()
                    - after.trim_start_matches(|c: char| c.is_ascii_alphabetic()).len()];
                taken += name.len().max(after.chars().next().map_or(0, char::len_utf8));
                let argument = &rest[taken..];
                if let Some(close) = [("(", "\\)"), ("[", "\\]")]
                    .iter()
                    .find(|(open, _)| after.starts_with(open))
                    .and_then(|(_, close)| rest.find(close))
                {
                    taken = close + 2;
                } else if SHIELDING.contains(&name) && argument.starts_with('{') {
                    let mut depth = 0;
                    let close = argument.find(|c| {
                        depth += match c {
                            '{' => 1,
                            '}' => -1,
                            _ => 0,
                        };
                        depth == 0
                    });
                    taken += close.map_or(argument.len(), |at| at + 1);
                } else if matches!(name, "verb" | "begin") {
                    taken = rest.len();
                } else {
                    unsure |= !math && MATH_ONLY.contains(name);
                }
                out.push_str(&rest[..taken]);
            }
            '$' => {
                let lone = !math
                    && after.starts_with(|c: char| c.is_ascii_digit())
                    && !after.replace("\\\\", "").replace("\\$", "").contains('$');
                if lone {
                    // A price's dollar.
                    out.push_str("\\$");
                } else {
                    taken += usize::from(after.starts_with('$'));
                    math = !math;
                    out.push_str(&rest[..taken]);
                }
            }
            _ if math => out.push(next),
            '&' | '%' | '#' => out.extend(['\\', next]),
            '_' | '^' if after.starts_with('{') => {
                unsure = true;
                out.push(next);
            }
            '_' => out.push_str("\\_"),
            '^' => out.push_str("\\textasciicircum{}"),
            _ => out.push(next),
        }
        rest = &rest[taken..];
    }
    (out, unsure || math)
}

/// Text outside a formula, where `\$` and the like already mean the character.
fn plain(text: &str) -> String {
    // Escapes pair from the left: in `\\%` the percent is not escaped.
    static ESCAPE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\([\\$%&#_])").unwrap());
    let text = ESCAPE.replace_all(text, |found: &regex::Captures<'_>| match &found[1] {
        "\\" => found[0].to_string(),
        symbol => symbol.to_string(),
    });
    symbols_in_text(&bib_text(&text))
}

/// A paper's title, as its authors wrote it, as the value of a BibTeX field.
pub(crate) fn bib_title(title: &str) -> String {
    let mut out = String::new();
    for part in parts(title) {
        match part {
            Part::Text(text) => out.push_str(&plain(text)),
            Part::Math(math, written) => match formula(math) {
                Some(formula) => out.push_str(&format!("{{{formula}}}")),
                None => out.push_str(&plain(written)),
            },
        }
    }
    out
}

/// A title that already is BibTeX (a resolver's or a pasted record's) with its
/// formulas made to compile. Its text is left as written, but for the symbols
/// pdfLaTeX cannot print and the characters it would take as markup.
pub(crate) fn portable_title(value: &str) -> String {
    let mut out = String::new();
    let parts = parts(value);
    for (index, part) in parts.iter().enumerate() {
        match part {
            Part::Text(text) => out.push_str(&symbols_in_text(&specials_in_text(text).0)),
            Part::Math(math, written) => {
                let Some(formula) = formula(math) else {
                    out.push_str(written);
                    continue;
                };
                let after = match parts.get(index + 1) {
                    Some(Part::Text(text)) => *text,
                    _ => "",
                };
                if out.ends_with('{') && after.starts_with('}') {
                    out.push_str(&formula);
                } else {
                    out.push_str(&format!("{{{formula}}}"));
                }
            }
        }
    }
    out
}

/// What `bib_text` may have written for one character.
const ESCAPED: [(&str, char); 10] = [
    ("\\textbackslash{}", '\\'),
    ("\\textbraceleft{}", '{'),
    ("\\textbraceright{}", '}'),
    ("\\textasciicircum{}", '^'),
    ("\\textasciitilde{}", '~'),
    ("\\$", '$'),
    ("\\_", '_'),
    ("\\&", '&'),
    ("\\%", '%'),
    ("\\#", '#'),
];

/// A value that is a title escaped as plain text, split at the braces a style
/// was later given to keep capitals: each run's text and the brace ending it.
/// `None` for a value holding any other LaTeX.
fn escaped_runs(value: &str) -> Option<Vec<(String, &str)>> {
    let (mut runs, mut run, mut rest) = (Vec::new(), String::new(), value);
    while let Some(next) = rest.chars().next() {
        if next == '\\' {
            let (written, meant) = ESCAPED.iter().find(|(written, _)| rest.starts_with(written))?;
            run.push(*meant);
            rest = &rest[written.len()..];
            continue;
        }
        match next {
            '{' | '}' => runs.push((std::mem::take(&mut run), &rest[..1])),
            '$' | '&' | '%' | '#' | '_' | '^' | '~' => return None,
            _ => run.push(next),
        }
        rest = &rest[next.len_utf8()..];
    }
    runs.push((run, ""));
    Some(runs)
}

/// Whether `title` holds a symbol pdfLaTeX has no character for, in a formula
/// or typed in its text. LaTeX itself defines Latin-1 and the few others let
/// through here.
fn stops_pdflatex(title: &str) -> bool {
    let undefined = |c: char| {
        c > '\u{ff}'
            && !matches!(c, '←' | '↑' | '→' | '↓' | '†' | '‖' | '⟨' | '⟩' | '…')
            && (command_for(c).is_some()
                || SUPERSCRIPTS.contains(c)
                || SUBSCRIPTS.contains(c)
                || BLACKBOARD.contains(c)
                || matches!(c, '−' | '′')
                || letters::spelling(c).is_some())
    };
    parts(title).iter().any(|part| match part {
        Part::Math(math, _) => math.contains(undefined),
        // Only what the writer can spell in text.
        Part::Text(text) => text.contains(|c| undefined(c) && in_text(c).is_some()),
    })
}

/// How a `.bib` title goes wrong in a pdfLaTeX document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TitleFault {
    /// The formula's source is printed.
    Code,
    /// The document does not compile.
    Error,
    /// The document does not compile, and what the title means is not certain
    /// enough to rewrite it.
    Manual,
}

/// A `.bib` title value an earlier add escaped as plain text, or one holding a
/// symbol or a bare `_`, `&` and the like that stops pdfLaTeX, written as adding
/// its paper writes it today. A `Manual` one comes back as it is. `None` when
/// there is nothing of the kind.
pub(crate) fn repaired_title(value: &str) -> Option<(TitleFault, String)> {
    // Each formula with its dollars.
    fn formulas(text: &str) -> impl Iterator<Item = String> + '_ {
        parts(text).into_iter().filter_map(|part| match part {
            Part::Math(_, written) => Some(written.to_string()),
            Part::Text(_) => None,
        })
    }
    if let Some(runs) = escaped_runs(value) {
        let text: String = runs.iter().map(|(run, _)| run.as_str()).collect();
        let inside: Vec<String> = runs.iter().flat_map(|(run, _)| formulas(run)).collect();
        // A formula a brace cuts in two is left for the writer.
        if !inside.is_empty() && inside.iter().cloned().eq(formulas(&text)) {
            let written: String = runs
                .iter()
                .flat_map(|(run, brace)| [bib_title(run), (*brace).to_string()])
                .collect();
            let fault = if stops_pdflatex(&text) { TitleFault::Error } else { TitleFault::Code };
            return (written != value).then_some((fault, written));
        }
    }
    let (mut bare, mut unsure) = (false, false);
    for part in parts(value) {
        if let Part::Text(text) = part {
            let (written, left) = specials_in_text(text);
            bare |= written != text;
            unsure |= left;
        }
    }
    if unsure {
        return Some((TitleFault::Manual, value.to_string()));
    }
    let written = portable_title(value);
    ((bare || stops_pdflatex(value)) && !stops_pdflatex(&written))
        .then_some((TitleFault::Error, written))
}

/// `value` as a title to show, compare or make a key from: the stand-ins and
/// the spelling of a symbol in text are for TeX alone.
pub(crate) fn without_stand_ins(value: &str) -> std::borrow::Cow<'_, str> {
    static WRAPPED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\{\{\\ensuremath\{((?:[^{}]|\{[^{}]*\})*)\}\}\}").unwrap());
    // What `in_text` writes, stand-ins removed, under the symbol it stands for.
    static SYMBOLS: LazyLock<HashMap<String, char>> = LazyLock::new(|| {
        ('\u{80}'..='\u{2fff}')
            .chain('\u{1d400}'..='\u{1d7ff}')
            .filter_map(|symbol| {
                Some((STAND_IN.replace_all(&in_text(symbol)?, "").into_owned(), symbol))
            })
            .collect()
    });
    let value = STAND_IN.replace_all(value, "");
    if !value.contains("\\ensuremath") {
        return value;
    }
    let restored = WRAPPED.replace_all(&value, |found: &regex::Captures<'_>| {
        SYMBOLS.get(&found[0]).map_or_else(|| found[0].to_string(), char::to_string)
    });
    restored.into_owned().into()
}

/// A title as two spellings of it compare: formulas spelled the same way, no
/// stand-ins or braces, and a Greek letter under its name.
pub(crate) fn comparable_title(value: &str) -> String {
    // A math alphabet's letter, typed or spelled, compares as its plain one.
    let value: String = without_stand_ins(value).as_ref().into();
    let value: String = letters::restored(&value)
        .chars()
        .map(|c| match letters::spelling(c) {
            Some(_) => c.nfkc().collect(),
            None => c.to_string(),
        })
        .collect();
    let mut spelled_out = String::new();
    for part in parts(&value) {
        match part {
            Part::Text(text) => spelled_out.push_str(text),
            Part::Math(math, _) => {
                // `{\pi}x` and `\pi x` are one spelling.
                static BRACED: LazyLock<Regex> =
                    LazyLock::new(|| Regex::new(r"\{(\\[A-Za-z]+)\}([A-Za-z])").unwrap());
                let math = spelled(math);
                spelled_out.push_str(&format!("${}$", BRACED.replace_all(&math, "$1 $2")));
            }
        }
    }
    let mut out = String::new();
    // A parsed entry's title has lost its braces; the title asked for has not.
    let braces = |c: &char| !matches!(c, '{' | '}');
    for c in without_stand_ins(&spelled_out).chars().filter(braces) {
        match GREEK.iter().find(|(letter, _)| *letter == c) {
            Some((_, name)) => out.push_str(name),
            None => out.push(c),
        }
    }
    out
}

/// The words of a title a citation key is made from: no markup, so `$\eta_0$`
/// reads "eta0".
pub(crate) fn key_title(value: &str) -> String {
    let value = without_stand_ins(value);
    let named = |math: &str| {
        let math = COMMAND.replace_all(math, |found: &regex::Captures<'_>| {
            let name = &found[1];
            // A Greek letter is read by its name, and so is a command of the
            // author's own, which prints as its name without their macros.
            let markup = !GREEK.iter().any(|(_, greek)| *greek == name)
                && (KERNEL.split_whitespace().any(|known| known == name)
                    || STAND_INS.iter().any(|(command, _)| *command == name)
                    || name.len() == 1 && !name.starts_with(|c: char| c.is_ascii_alphabetic()));
            if markup {
                " ".to_string()
            } else {
                name.to_string()
            }
        });
        // `\mathrm{SE}(3)` is one word; `\sqrt T` is the letter.
        math.replace(['_', '^', '{', '}', ' '], "")
    };
    static TEXT_ESCAPE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\text[a-z]+(\{\})?").unwrap());
    let mut out = String::new();
    for part in parts(&value) {
        match part {
            Part::Text(text) => out.push_str(&TEXT_ESCAPE.replace_all(text, "")),
            Part::Math(math, _) => out.push_str(&named(math)),
        }
    }
    out
}

#[cfg(test)]
mod tests;
