//! TeX written back from a MathML tree or from a math program's drawing, for a
//! page that kept no source.

use super::{element_text, has_class};
use scraper::ElementRef;

fn is_command(tex: &str) -> bool {
    tex.strip_prefix('\\').is_some_and(|rest| rest.chars().all(|c| c.is_ascii_alphabetic()))
}

/// One token as it is, anything longer in braces.
fn group(tex: &str) -> String {
    // `^'` is a superscript of a superscript to KaTeX, which refuses it.
    if !tex.is_empty() && tex.chars().all(|c| c == '\'') {
        format!("{{{}}}", "\\prime".repeat(tex.len()))
    } else if tex.chars().count() == 1 || is_command(tex) {
        tex.to_string()
    } else {
        format!("{{{tex}}}")
    }
}

fn is_operator(tex: &str) -> bool {
    [
        "\\sum", "\\prod", "\\int", "\\max", "\\min", "\\arg", "\\lim", "\\sup", "\\inf",
        "\\bigcup", "\\bigcap",
    ]
    .iter()
    .any(|operator| tex.trim().starts_with(operator))
}

/// Pieces side by side, spaced only where a command would swallow a letter.
fn join(parts: impl Iterator<Item = String>) -> String {
    let mut out = String::new();
    for part in parts {
        let open_command = out.rsplit_once('\\').is_some_and(|(_, word)| {
            !word.is_empty() && word.chars().all(|c| c.is_ascii_alphabetic())
        });
        if open_command && part.starts_with(|c: char| c.is_ascii_alphabetic()) {
            out.push(' ');
        }
        out.push_str(&part);
    }
    out
}

/// The MathML children, looking through drawing groups that name none.
fn node_children(e: ElementRef) -> Vec<ElementRef> {
    if e.attr("data-mml-node").is_none() {
        return e.child_elements().collect();
    }
    fn walk<'a>(e: ElementRef<'a>, out: &mut Vec<ElementRef<'a>>) {
        for child in e.child_elements() {
            if child.attr("data-mml-node").is_some() {
                out.push(child);
            } else {
                walk(child, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(e, &mut out);
    out
}

fn accent(base: &str, mark: &str) -> Option<String> {
    let command = match mark.trim() {
        "~" | "\\sim" | "˜" | "\u{303}" => "tilde",
        "^" | "ˆ" | "\u{302}" => "hat",
        "¯" | "‾" | "―" | "ˉ" | "\\bar" | "\u{304}" | "\u{305}" => "bar",
        "\\to" | "→" | "\u{20d7}" => "vec",
        "˙" | "\u{307}" => "dot",
        "¨" | "\u{308}" => "ddot",
        "⏞" => "overbrace",
        _ => return None,
    };
    Some(format!("\\{command}{{{base}}}"))
}

/// TeX from a MathML tree, or from MathJax's SVG drawing, whose groups name
/// the same MathML nodes and whose glyphs name their characters.
pub(super) fn from_tree(e: ElementRef) -> String {
    let kind = e.attr("data-mml-node").unwrap_or(e.value().name()).to_string();
    let children = node_children(e);
    let at = |i: usize| children.get(i).map(|c| from_tree(*c)).unwrap_or_default();
    let all = || children.iter().map(|c| from_tree(*c)).collect::<Vec<_>>();
    match kind.as_str() {
        "annotation" | "annotation-xml" | "mphantom" => String::new(),
        "mi" | "mn" | "mo" | "mtext" | "ms" => token(e, &kind),
        "msub" | "munder" => {
            let (base, under) = (at(0), at(1));
            if kind == "munder" && under.contains('⏟') {
                format!("\\underbrace{{{base}}}")
            } else if kind == "msub" || base == "\\lim" || is_operator(&base) {
                format!("{base}_{}", group(&under))
            } else {
                format!("\\underset{{{under}}}{{{base}}}")
            }
        }
        "msup" => {
            let base = at(0);
            let base = if base.contains('^') { format!("{{{base}}}") } else { base };
            format!("{base}^{}", group(&at(1)))
        }
        "mover" => {
            let (base, over) = (at(0), at(1));
            match accent(&base, &over) {
                Some(accented) => accented,
                None if is_operator(&base) => format!("{base}^{}", group(&over)),
                None => format!("\\overset{{{over}}}{{{base}}}"),
            }
        }
        // The drawing lists a script pair upper first, MathML lower first.
        "msubsup" | "munderover" => {
            let (low, high) =
                if e.attr("data-mml-node").is_some() { (at(2), at(1)) } else { (at(1), at(2)) };
            format!("{}_{}^{}", at(0), group(&low), group(&high))
        }
        "mfrac" => format!("\\frac{{{}}}{{{}}}", at(0), at(1)),
        "msqrt" => format!("\\sqrt{{{}}}", join(all().into_iter())),
        "mroot" => format!("\\sqrt[{}]{{{}}}", at(1), at(0)),
        "mtable" => format!("\\begin{{aligned}}{}\\end{{aligned}}", all().join(" \\\\ ")),
        "mtr" | "mlabeledtr" => all().join(" & "),
        "mspace" => " ".to_string(),
        _ => join(all().into_iter()),
    }
}

fn token(e: ElementRef, kind: &str) -> String {
    let raw: String = if e.attr("data-mml-node").is_some() {
        e.descendent_elements()
            .filter_map(|x| x.attr("data-c"))
            .filter_map(|code| u32::from_str_radix(code, 16).ok())
            .filter_map(char::from_u32)
            .collect()
    } else {
        element_text(e).trim().to_string()
    };
    if kind == "mtext" {
        return format!("\\text{{{raw}}}");
    }
    let mut plain = String::new();
    let mut style = "";
    for c in raw.chars() {
        let (letter, styled) = unstyle(c);
        plain.push(letter);
        if !styled.is_empty() {
            style = styled;
        }
    }
    let mapped =
        join(plain.chars().map(|c| symbol(c).map_or_else(|| c.to_string(), str::to_string)));
    if matches!(e.attr("mathvariant"), Some("bold" | "bold-upright")) || style == "bf" {
        return format!("\\mathbf{{{mapped}}}");
    }
    match style {
        "bb" => return format!("\\mathbb{{{mapped}}}"),
        "cal" => return format!("\\mathcal{{{mapped}}}"),
        "bs" => return format!("\\boldsymbol{{{mapped}}}"),
        _ => {}
    }
    if kind == "mi" && plain.chars().count() > 1 && plain.chars().all(char::is_alphabetic) {
        const FUNCTIONS: &[&str] = &[
            "log", "exp", "sin", "cos", "tan", "max", "min", "lim", "sup", "inf", "det", "arg",
            "ln", "dim", "ker", "Pr", "tanh", "sinh", "cosh",
        ];
        return if FUNCTIONS.contains(&plain.as_str()) {
            format!("\\{plain}")
        } else {
            format!("\\mathrm{{{plain}}}")
        };
    }
    mapped
}

/// A styled mathematical letter's plain letter and its TeX style.
fn unstyle(c: char) -> (char, &'static str) {
    let code = c as u32;
    // Each styled alphabet is 26 capitals then 26 small letters.
    let letter = |start: u32| {
        let index = (code - start) % 52;
        char::from_u32(if index < 26 { 65 + index } else { 71 + index }).unwrap_or(c)
    };
    let shifted = |from: u32, to: u32| char::from_u32(to + code - from).unwrap_or(c);
    match code {
        0x1D400..=0x1D433 => (letter(0x1D400), "bf"),
        0x1D434..=0x1D467 => (letter(0x1D434), ""),
        0x210E => ('h', ""),
        0x1D468..=0x1D49B => (letter(0x1D468), "bs"),
        0x1D49C..=0x1D4CF => (letter(0x1D49C), "cal"),
        0x1D4D0..=0x1D503 => (letter(0x1D4D0), "cal"),
        0x1D538..=0x1D56B => (letter(0x1D538), "bb"),
        0x211D => ('R', "bb"),
        0x2115 => ('N', "bb"),
        0x2124 => ('Z', "bb"),
        0x211A => ('Q', "bb"),
        0x2102 => ('C', "bb"),
        0x2112 => ('L', "cal"),
        0x2130 => ('E', "cal"),
        0x2131 => ('F', "cal"),
        0x210B => ('H', "cal"),
        0x1D6FC..=0x1D714 => (shifted(0x1D6FC, 0x3B1), ""),
        0x1D6E2..=0x1D6FA => (shifted(0x1D6E2, 0x391), ""),
        0x1D715 => ('∂', ""),
        0x1D716 => ('ϵ', ""),
        0x1D719 => ('ϕ', ""),
        0x1D7CE..=0x1D7D7 => (shifted(0x1D7CE, 48), "bf"),
        _ => (c, ""),
    }
}

fn symbol(c: char) -> Option<&'static str> {
    Some(match c {
        'α' => "\\alpha",
        'β' => "\\beta",
        'γ' => "\\gamma",
        'δ' => "\\delta",
        'ε' => "\\varepsilon",
        'ϵ' => "\\epsilon",
        'ζ' => "\\zeta",
        'η' => "\\eta",
        'θ' => "\\theta",
        'ι' => "\\iota",
        'κ' => "\\kappa",
        'λ' => "\\lambda",
        'μ' => "\\mu",
        'ν' => "\\nu",
        'ξ' => "\\xi",
        'π' => "\\pi",
        'ρ' => "\\rho",
        'σ' => "\\sigma",
        'τ' => "\\tau",
        'φ' => "\\varphi",
        'ϕ' => "\\phi",
        'χ' => "\\chi",
        'ψ' => "\\psi",
        'ω' => "\\omega",
        'Γ' => "\\Gamma",
        'Δ' | '∆' => "\\Delta",
        'Θ' => "\\Theta",
        'Λ' => "\\Lambda",
        'Π' => "\\Pi",
        'Σ' => "\\Sigma",
        'Φ' => "\\Phi",
        'Ψ' => "\\Psi",
        'Ω' => "\\Omega",
        '∑' => "\\sum",
        '∏' => "\\prod",
        '∫' => "\\int",
        '∂' => "\\partial",
        '∇' => "\\nabla",
        '∞' => "\\infty",
        '∈' => "\\in",
        '≤' => "\\le",
        '≥' => "\\ge",
        '≠' => "\\ne",
        '≈' => "\\approx",
        '∼' => "\\sim",
        '×' => "\\times",
        '⋅' | '·' => "\\cdot",
        '…' => "\\ldots",
        '⋯' => "\\cdots",
        '→' => "\\to",
        '←' => "\\leftarrow",
        '⊤' => "\\top",
        '∣' => "\\mid",
        '∥' | '‖' => "\\|",
        '−' => "-",
        '′' => "'",
        '{' => "\\{",
        '}' => "\\}",
        '⟨' => "\\langle",
        '⟩' => "\\rangle",
        '∝' => "\\propto",
        '±' => "\\pm",
        '⊙' => "\\odot",
        '⊗' => "\\otimes",
        '⊕' => "\\oplus",
        'ℓ' => "\\ell",
        '∀' => "\\forall",
        '∃' => "\\exists",
        '⊂' => "\\subset",
        '∪' => "\\cup",
        '∩' => "\\cap",
        '≜' => "\\triangleq",
        '≡' => "\\equiv",
        '%' => "\\%",
        '\u{2061}' | '\u{2062}' | '\u{2063}' | '\u{200b}' => "",
        '\u{a0}' => "\\ ",
        _ => return None,
    })
}

fn characters(text: &str) -> String {
    join(
        text.chars()
            .filter(|c| *c != '\u{200b}')
            .map(|c| symbol(c).map_or_else(|| c.to_string(), str::to_string)),
    )
}

/// TeX from KaTeX's own layout. Its boxes are named, and a script pair, a
/// fraction and an accent each stack their parts bottom to top in one "vlist".
pub(super) fn from_layout(e: ElementRef) -> String {
    fn stack(e: ElementRef) -> Vec<String> {
        e.descendent_elements()
            .find(|x| has_class(x, &["vlist"]))
            .map(|v| v.child_elements().map(from_layout).collect())
            .unwrap_or_default()
    }
    const SPACING: &[&str] =
        &["pstrut", "strut", "vlist-s", "nulldelimiter", "frac-line", "katex-mathml", "mspace"];
    if has_class(&e, SPACING) {
        return String::new();
    }
    let first = |v: &[String]| v.first().cloned().unwrap_or_default();
    if has_class(&e, &["mfrac"]) {
        let v = stack(e);
        return format!("\\frac{{{}}}{{{}}}", v.last().cloned().unwrap_or_default(), first(&v));
    }
    if has_class(&e, &["accent"]) {
        let v = stack(e);
        let mark = v.get(1).map(String::as_str).unwrap_or("");
        return accent(&first(&v), mark).unwrap_or_else(|| format!("\\overline{{{}}}", first(&v)));
    }
    if has_class(&e, &["sqrt"]) {
        return format!("\\sqrt{{{}}}", first(&stack(e)));
    }
    if has_class(&e, &["msupsub"]) {
        let v = stack(e);
        // KaTeX marks a box reaching below the baseline with a second row.
        let low = e.descendent_elements().any(|x| has_class(&x, &["vlist-t2"]));
        return match v.as_slice() {
            [] => String::new(),
            [only] if low => format!("_{}", group(only)),
            [only] => format!("^{}", group(only)),
            [under, over, ..] => format!("_{}^{}", group(under), group(over)),
        };
    }
    if e.child_elements().next().is_none() {
        let text: String = element_text(e).chars().filter(|c| *c != '\u{200b}').collect();
        for style in ["mathbf", "mathbb", "mathcal", "mathrm", "boldsymbol", "text"] {
            if has_class(&e, &[style]) {
                return format!("\\{style}{{{text}}}");
            }
        }
        return characters(&text);
    }
    join(e.children().filter_map(|child| match ElementRef::wrap(child) {
        Some(element) => Some(from_layout(element)),
        None => child.value().as_text().map(|text| characters(text)),
    }))
}
