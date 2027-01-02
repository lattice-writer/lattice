//! A title's formulas as the symbols a list, a tab or a card can show:
//! `$\pi_{0.5}$` reads "π0.5". Nothing outside a formula changes.
//! `src/papers/title-symbols.ts` is the same conversion for the web views, and
//! the two tests hold them to one hash over the same generated titles.

use super::{letters, parts, price_dollar, Part};
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// `title` with every formula (`$…$`, `\(…\)`, `\ensuremath{…}`, and the
/// `\$\textbackslash{}…\$` an older version wrote) spelled in Unicode.
pub fn title_symbols(title: &str) -> String {
    let mut title = title.to_string();
    // A pass removes delimiters, which can leave two dollars that now pair.
    loop {
        let next = pass(&title);
        if next == title {
            return title;
        }
        title = next;
    }
}

/// A title as a filter reads it, so "pi0", "π0" and "π₀" are one spelling.
pub fn title_search_key(text: &str) -> String {
    let mut out = String::new();
    for c in text.nfkc().flat_map(char::to_lowercase) {
        match c {
            '−' => out.push('-'),
            'ϵ' => out.push_str("epsilon"),
            _ => match super::GREEK.iter().find(|(letter, _)| *letter == c) {
                Some((_, name)) => out.push_str(name.strip_prefix("var").unwrap_or(name)),
                None => out.push(c),
            },
        }
    }
    out
}

/// `title_search_key`'s characters, each with the bytes of `text` it was read
/// from, so a row can mark what a query matched: "pi" marks "π".
pub fn title_search_chars(text: &str) -> Vec<(std::ops::Range<usize>, char)> {
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((from, first)) = chars.next() {
        let mut to = from + first.len_utf8();
        // A letter and its combining marks compose, so they are read together.
        while let Some((at, mark)) = chars.next_if(|(_, c)| is_combining_mark(*c)) {
            to = at + mark.len_utf8();
        }
        out.extend(title_search_key(&text[from..to]).chars().map(|c| (from..to, c)));
    }
    out
}

fn pass(title: &str) -> String {
    let title = unescaped_formulas(title);
    let mut out = String::new();
    for part in parts(&title) {
        match part {
            Part::Text(text) => out.push_str(&bracketed_formulas(text)),
            Part::Math(math, _) => out.push_str(&render(math)),
        }
    }
    out
}

/// Arxiv titles once went into `.bib` escaped as text. Each such formula is
/// put back between dollars.
fn unescaped_formulas(title: &str) -> String {
    let mut out = String::new();
    let mut rest = title;
    while let Some(open) = rest.find("\\$") {
        let inside = &rest[open + 2..];
        let Some(close) = inside.find("\\$") else { break };
        let math = &inside[..close];
        let after = &inside[close + 2..];
        // `\\$` is a line break before a real dollar, not an escaped one.
        if math.is_empty()
            || math.starts_with(char::is_whitespace)
            || math.ends_with(char::is_whitespace)
            || math.contains('$')
            || rest[..open].ends_with('\\')
        {
            out.push_str(&rest[..open + 2]);
            rest = inside;
            continue;
        }
        let mut math = math.to_string();
        for (written, meant) in [
            ("\\textbackslash{}", "\\"),
            ("\\textbraceleft{}", "{"),
            ("\\textbraceright{}", "}"),
            ("\\textasciicircum{}", "^"),
            ("\\textasciitilde{}", "~"),
            ("\\{", "{"),
            ("\\}", "}"),
            ("\\_", "_"),
        ] {
            math = math.replace(written, meant);
        }
        if price_dollar(&math, after) {
            out.push_str(&rest[..open + 2]);
            rest = inside;
            continue;
        }
        out.push_str(&rest[..open]);
        out.push('$');
        out.push_str(&math);
        out.push('$');
        rest = after;
    }
    out.push_str(rest);
    out
}

/// `\(…\)` and `\ensuremath{…}`.
fn bracketed_formulas(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some(inside) = rest.strip_prefix("\\(") {
            if let Some(close) = inside.find("\\)") {
                out.push_str(&render(&inside[..close]));
                rest = &inside[close + 2..];
                continue;
            }
        }
        if let Some(inside) = rest.strip_prefix("\\ensuremath{") {
            if let Some(close) = closing_brace(inside) {
                // `bib_title` writes a typed ϵ, ϕ or 𝐀 this way, and it reads
                // back as typed, not as the ε, φ or A a formula shows.
                match &inside[..close] {
                    "\\epsilon" => out.push('ϵ'),
                    "\\phi" => out.push('ϕ'),
                    math => match letters::typed(math) {
                        Some(letter) => out.push(letter),
                        None => out.push_str(&render(math)),
                    },
                }
                rest = &inside[close + 1..];
                continue;
            }
        }
        // The backslash and what it escapes stay together.
        let width = 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
        out.push_str(&rest[..width]);
        rest = &rest[width..];
    }
    out.push_str(rest);
    out
}

fn closing_brace(inside: &str) -> Option<usize> {
    let mut depth = 0;
    for (at, c) in inside.char_indices() {
        match c {
            '{' => depth += 1,
            '}' if depth == 0 => return Some(at),
            '}' => depth -= 1,
            _ => {}
        }
    }
    None
}

fn render(math: &str) -> String {
    let mut reader = Reader { chars: math.chars().collect(), at: 0, depth: 0 };
    let read = reader.sequence(None, false);
    read.split_whitespace().collect::<Vec<_>>().join(" ")
}

const SYMBOLS: &str = "alpha α beta β gamma γ delta δ epsilon ε varepsilon ε zeta ζ eta η theta θ \
    vartheta ϑ iota ι kappa κ lambda λ mu μ nu ν xi ξ pi π varpi ϖ rho ρ varrho ϱ sigma σ \
    varsigma ς tau τ upsilon υ phi φ varphi φ chi χ psi ψ omega ω Gamma Γ Delta Δ Theta Θ \
    Lambda Λ Xi Ξ Pi Π Sigma Σ Upsilon Υ Phi Φ Psi Ψ Omega Ω ell ℓ infty ∞ times × pm ± mp ∓ \
    le ≤ leq ≤ leqslant ⩽ ge ≥ geq ≥ geqslant ⩾ ne ≠ neq ≠ to → rightarrow → longrightarrow ⟶ \
    gets ← leftarrow ← Rightarrow ⇒ Leftrightarrow ⇔ leftrightarrow ↔ mapsto ↦ uparrow ↑ \
    downarrow ↓ cdot ⋅ circ ∘ star ⋆ ast ∗ bullet ∙ div ÷ in ∈ notin ∉ subset ⊂ subseteq ⊆ \
    supset ⊃ supseteq ⊇ cup ∪ cap ∩ setminus ∖ emptyset ∅ varnothing ∅ nabla ∇ partial ∂ \
    approx ≈ sim ∼ simeq ≃ cong ≅ equiv ≡ propto ∝ ll ≪ gg ≫ lesssim ≲ gtrsim ≳ preceq ⪯ \
    succeq ⪰ prec ≺ succ ≻ mid ∣ perp ⟂ parallel ∥ models ⊧ dots … ldots … cdots ⋯ prime ′ \
    dagger † ddagger ‡ otimes ⊗ oplus ⊕ odot ⊙ langle ⟨ rangle ⟩ lVert ∥ rVert ∥ Vert ∥ vert | \
    lbrace { rbrace } lceil ⌈ rceil ⌉ lfloor ⌊ rfloor ⌋ sum ∑ prod ∏ int ∫ forall ∀ exists ∃ \
    wedge ∧ land ∧ vee ∨ lor ∨ neg ¬ lnot ¬ top ⊤ bot ⊥ hbar ℏ aleph ℵ Re ℜ Im ℑ triangle △ \
    square □ blacksquare ■ checkmark ✓ sharp ♯ flat ♭ surd √ degree ° bigstar ★ triangleq ≜ ominus ⊖ sqcap ⊓ sqcup ⊔ diamond ⋄ vdots ⋮ Leftarrow ⇐ longleftarrow ⟵ \
    longleftrightarrow ⟷ Longrightarrow ⟹ angle ∠ wp ℘";

/// Commands that only choose how their argument looks.
const STYLES: &str = "rm bf it sf tt cal mathcal mathfrak mathscr mathbf mathit mathsf mathtt \
    mathnormal boldsymbol bm bold pmb emph ensuremath left right middle big Big bigg Bigg bigl \
    bigr Bigl Bigr displaystyle textstyle scriptstyle scriptscriptstyle limits nolimits relax";

/// Commands whose argument is text, where a hyphen is a hyphen.
const TEXT: &str = "text textbf textit textrm textsf texttt textsc textup textnormal mbox hbox \
    mathrm operatorname mathop";

const ACCENTS: &[(&str, char)] = &[
    ("hat", '\u{302}'),
    ("widehat", '\u{302}'),
    ("tilde", '\u{303}'),
    ("widetilde", '\u{303}'),
    ("bar", '\u{304}'),
    ("overline", '\u{304}'),
    ("vec", '\u{20d7}'),
    ("dot", '\u{307}'),
    ("ddot", '\u{308}'),
    ("check", '\u{30c}'),
];

const SUPERSCRIPTS: &str = "0⁰1¹2²3³4⁴5⁵6⁶7⁷8⁸9⁹+⁺−⁻=⁼(⁽)⁾aᵃbᵇcᶜdᵈeᵉfᶠgᵍhʰiⁱjʲkᵏlˡmᵐnⁿoᵒpᵖrʳsˢtᵗ\
    uᵘvᵛwʷxˣyʸzᶻAᴬBᴮDᴰEᴱGᴳHᴴIᴵJᴶKᴷLᴸMᴹNᴺOᴼPᴾRᴿTᵀUᵁVⱽWᵂ⊤ᵀβᵝγᵞδᵟθᶿφᵠχᵡ";

const SUBSCRIPTS: &str =
    "0₀1₁2₂3₃4₄5₅6₆7₇8₈9₉+₊−₋=₌(₍)₎aₐeₑhₕiᵢjⱼkₖlₗmₘnₙoₒpₚrᵣsₛtₜuᵤvᵥxₓβᵦγᵧρᵨφᵩχᵪ";

/// `text` in the raised or lowered characters of `table`, if it has them all.
fn shifted(text: &str, table: &str) -> Option<String> {
    let table: Vec<char> = table.chars().collect();
    text.chars()
        .map(|c| table.as_chunks::<2>().0.iter().find(|pair| pair[0] == c).map(|pair| pair[1]))
        .collect()
}

fn superscript(text: &str) -> String {
    if text == "∘" || text == "°" {
        return "°".into();
    }
    if text.chars().all(|c| "*∗⋆′†‡".contains(c)) {
        return text.into();
    }
    match shifted(text, SUPERSCRIPTS) {
        Some(raised) => raised,
        None if text.chars().count() == 1 => format!("^{text}"),
        None => format!("^({text})"),
    }
}

fn subscript(text: &str) -> String {
    if let Some(lowered) = shifted(text, SUBSCRIPTS) {
        return lowered;
    }
    // A lowered point floats away from its digits in most fonts: π0.5.
    let number = text.chars().all(|c| c.is_ascii_digit() || c == '.');
    if number || text.chars().count() == 1 {
        text.into()
    } else if text.chars().all(char::is_alphanumeric) {
        format!("_{text}")
    } else {
        format!("_({text})")
    }
}

/// What a character typed in a formula, or in its `\text`, reads as.
fn character(c: char, text: bool) -> char {
    match c {
        '~' => ' ',
        '-' if !text => '−',
        '\'' if !text => '′',
        _ => c,
    }
}

struct Reader {
    chars: Vec<char>,
    at: usize,
    depth: usize,
}

impl Reader {
    fn peek(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at + ahead).copied()
    }

    fn skip_spaces(&mut self) {
        while self.peek(0).is_some_and(char::is_whitespace) {
            self.at += 1;
        }
    }

    /// What one argument reads as: a group, a command or a character.
    fn argument(&mut self, text: bool) -> String {
        self.skip_spaces();
        // A title is from the network: nesting past any real formula is read
        // flat, not recursed into.
        if self.depth >= 32 {
            return String::new();
        }
        self.depth += 1;
        let read = match self.peek(0) {
            None | Some('}') => String::new(),
            Some('{') => {
                self.at += 1;
                self.sequence(Some('}'), text)
            }
            Some('\\') => self.command(text),
            Some(c) => {
                self.at += 1;
                character(c, text).to_string()
            }
        };
        self.depth -= 1;
        read
    }

    fn sequence(&mut self, end: Option<char>, text: bool) -> String {
        let mut out = String::new();
        while let Some(c) = self.peek(0) {
            if Some(c) == end {
                self.at += 1;
                break;
            }
            match c {
                '{' if self.depth < 32 => out.push_str(&self.argument(text)),
                '\\' => out.push_str(&self.command(text)),
                '_' | '^' => {
                    self.at += 1;
                    out.truncate(out.trim_end().len());
                    out.push_str(&self.script(c, text));
                }
                _ => {
                    self.at += 1;
                    if !matches!(c, '{' | '}' | '$') {
                        out.push(character(c, text));
                    }
                }
            }
        }
        out
    }

    fn script(&mut self, mark: char, text: bool) -> String {
        self.skip_spaces();
        let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
        // `\pi_0.5` is meant as one number, though TeX lowers the 0 alone.
        let decimal =
            mark == '_' && digit(self.peek(0)) && self.peek(1) == Some('.') && digit(self.peek(2));
        let read = if decimal {
            let from = self.at;
            self.at += 2;
            while digit(self.peek(0)) {
                self.at += 1;
            }
            self.chars[from..self.at].iter().collect()
        } else {
            self.argument(text)
        };
        let read = read.trim();
        match mark {
            _ if read.is_empty() => String::new(),
            '^' => superscript(read),
            _ => subscript(read),
        }
    }

    fn command(&mut self, text: bool) -> String {
        self.at += 1;
        let from = self.at;
        while self.peek(0).is_some_and(|c| c.is_ascii_alphabetic()) {
            self.at += 1;
        }
        if self.at == from {
            let Some(symbol) = self.peek(0) else { return String::new() };
            self.at += 1;
            return match symbol {
                ',' | ';' | ':' | '\\' => " ".into(),
                '!' => String::new(),
                _ if symbol.is_whitespace() => " ".into(),
                _ => symbol.to_string(),
            };
        }
        let name: String = self.chars[from..self.at].iter().collect();
        if self.peek(0) == Some('*') && name == "operatorname" {
            self.at += 1;
        }
        let mut symbols = SYMBOLS.split_whitespace();
        while let (Some(command), Some(symbol)) = (symbols.next(), symbols.next()) {
            if command == name {
                return symbol.into();
            }
        }
        // The same spelling inside a formula.
        if name == "ensuremath" && self.peek(0) == Some('{') {
            let inside: String = self.chars[self.at + 1..].iter().collect();
            if let Some(close) = closing_brace(&inside) {
                if let Some(letter) = letters::typed(&inside[..close]) {
                    self.at += inside[..close].chars().count() + 2;
                    return letter.into();
                }
            }
        }
        let is = |list: &str| list.split_whitespace().any(|known| known == name);
        if let Some((_, mark)) = ACCENTS.iter().find(|(accent, _)| *accent == name) {
            let mut base = self.argument(text);
            if base.chars().count() == 1 {
                base.push(*mark);
            }
            return base.nfc().collect();
        }
        match name.as_str() {
            // A stand-in `bib_title` wrote for a package's command.
            "providecommand" => {
                self.skip_spaces();
                // The name being defined is not run: it would take the
                // stand-in as its own argument.
                if self.peek(0) == Some('\\') {
                    self.at += 1;
                    while self.peek(0).is_some_and(|c| c.is_ascii_alphabetic()) {
                        self.at += 1;
                    }
                }
                self.argument(text);
                String::new()
            }
            "mathbb" | "mathds" | "mathbbm" => self
                .argument(text)
                .chars()
                .map(|c| match c {
                    'C' => 'ℂ',
                    'H' => 'ℍ',
                    'N' => 'ℕ',
                    'P' => 'ℙ',
                    'Q' => 'ℚ',
                    'R' => 'ℝ',
                    'Z' => 'ℤ',
                    _ => c,
                })
                .collect(),
            "sqrt" => {
                let of = self.argument(text);
                if of.chars().count() == 1 {
                    format!("√{of}")
                } else {
                    format!("√({of})")
                }
            }
            "frac" | "dfrac" | "tfrac" | "nicefrac" | "sfrac" => {
                let grouped = |part: String| {
                    if part.chars().all(char::is_alphanumeric) {
                        part
                    } else {
                        format!("({part})")
                    }
                };
                let over = grouped(self.argument(text));
                format!("{over}/{}", grouped(self.argument(text)))
            }
            "quad" | "qquad" => " ".into(),
            _ if is(TEXT) => self.argument(true),
            _ if is(STYLES) => String::new(),
            // A function ("log") or the author's own macro ("\SE"): its name.
            _ => name,
        }
    }
}

#[cfg(test)]
mod tests;
