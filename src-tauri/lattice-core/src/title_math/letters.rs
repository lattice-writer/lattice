//! Letters of a math alphabet (𝜋, 𝐀, ℋ) typed in a title. Each has its own
//! spelling, a style command on the plain letter, so that `\ensuremath{…}`
//! holding it reads back as that letter and no other.
//! `src/papers/title-letters.ts` is the same table.

use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

// One style per alphabet of U+1D400–U+1D7FF, in the order of its code points.
const LATIN: [&str; 13] = [
    "mathbf",
    "mathnormal",
    "boldsymbol",
    "mathcal",
    "mathbfscr",
    "mathfrak",
    "mathbb",
    "mathbffrak",
    "mathsf",
    "mathsfbf",
    "mathsfit",
    "mathbfsfit",
    "mathtt",
];
const GREEK: [&str; 5] = ["mathbf", "mathnormal", "boldsymbol", "mathsfbf", "mathbfsfit"];
const DIGITS: [&str; 5] = ["mathbf", "mathbb", "mathsf", "mathsfbf", "mathtt"];

/// Those Unicode had already encoded elsewhere. ℂ, ℍ, ℕ, ℙ, ℚ, ℝ and ℤ are
/// not here: they stay a plain `\mathbb`.
const LETTERLIKE: [(&str, &str); 5] = [
    ("ℎ", "mathnormal"),
    ("ℬℰℱℊℋℐℒℳℯℛℴ", "mathcal"),
    ("ℭℌℨ", "mathfrak"),
    ("ℼℽℾℿ⅀", "mathbb"),
    ("ⅅⅆⅇⅈⅉ", "mathbbit"),
];

/// What each of the Greek alphabets holds, in the order of its code points.
/// NFKC would fold ϵ, ϑ and the other variants into their plain letters.
const GREEK_ORDER: &str = "ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡϴΣΤΥΦΧΨΩ∇αβγδεζηθικλμνξοπρςστυφχψω∂ϵϑϰϕϱϖ";

/// The LaTeX for the letter `symbol` is a styling of.
fn plain(symbol: char) -> Option<String> {
    if symbol.is_ascii_alphanumeric() {
        return Some(symbol.into());
    }
    if let Some(name) = super::command_for(symbol) {
        return Some(format!("\\{name}"));
    }
    // Those LaTeX has no command for: most look like a Latin letter.
    let name = match symbol {
        'Α' => "Alpha",
        'Β' => "Beta",
        'Ε' => "Epsilon",
        'Ζ' => "Zeta",
        'Η' => "Eta",
        'Ι' => "Iota",
        'Κ' => "Kappa",
        'Μ' => "Mu",
        'Ν' => "Nu",
        'Ο' => "Omicron",
        'ο' => "omicron",
        'Ρ' => "Rho",
        'Τ' => "Tau",
        'Χ' => "Chi",
        'ϰ' => "varkappa",
        'ϴ' => "varTheta",
        'Ϝ' => "Digamma",
        'ϝ' => "digamma",
        'ı' => "imath",
        'ȷ' => "jmath",
        _ => return None,
    };
    Some(format!("\\{name}"))
}

/// A math alphabet letter's spelling, without the `\ensuremath` around it.
pub(super) fn spelling(symbol: char) -> Option<String> {
    let at = u32::from(symbol);
    let style = match at {
        0x1d400..=0x1d6a3 => LATIN[(at - 0x1d400) as usize / 52],
        0x1d6a4..=0x1d6a5 => "mathnormal",
        0x1d6a8..=0x1d7c9 => GREEK[(at - 0x1d6a8) as usize / 58],
        0x1d7ca..=0x1d7cb => "mathbf",
        0x1d7ce..=0x1d7ff => DIGITS[(at - 0x1d7ce) as usize / 10],
        _ => LETTERLIKE.iter().find(|(set, _)| set.contains(symbol))?.1,
    };
    let base = match at {
        0x1d6a8..=0x1d7c9 => GREEK_ORDER.chars().nth((at - 0x1d6a8) as usize % 58)?,
        // A code point the block leaves empty decomposes to itself.
        _ => symbol.nfkc().next().filter(|base| *base != symbol)?,
    };
    // The math fonts have no lower-case script, and blackboard capitals only.
    let style = match style {
        "mathcal" if base.is_ascii_lowercase() => "mathscript",
        "mathbb" if !base.is_ascii_uppercase() => "mathblackboard",
        _ => style,
    };
    Some(format!("\\{style}{{{}}}", plain(base)?))
}

/// The letter `\ensuremath{math}` stands for, when `math` is such a spelling,
/// with or without the stand-ins written before it.
pub(super) fn typed(math: &str) -> Option<char> {
    static LETTERS: LazyLock<HashMap<String, char>> = LazyLock::new(|| {
        ('\u{2100}'..='\u{214f}')
            .chain('\u{1d400}'..='\u{1d7ff}')
            .filter_map(|symbol| Some((spelling(symbol)?, symbol)))
            .collect()
    });
    LETTERS.get(super::STAND_IN.replace_all(math, "").as_ref()).copied()
}

/// `value` with each letter written this way put back.
pub(super) fn restored(value: &str) -> std::borrow::Cow<'_, str> {
    static WRAPPED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\ensuremath\{(\\[A-Za-z]+\{(?:[A-Za-z0-9]|\\[A-Za-z]+)\})\}").unwrap()
    });
    WRAPPED.replace_all(value, |found: &regex::Captures<'_>| {
        typed(&found[1]).map_or_else(|| found[0].to_string(), String::from)
    })
}
