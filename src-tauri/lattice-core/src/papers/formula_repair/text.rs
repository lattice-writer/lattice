//! Finding the formulas an earlier arxiv2md wrote twice, as the letters a page
//! shows followed by their LaTeX (`π 0 \pi_{0}`), and leaving `$\pi_{0}$`.
//!
//! Only section titles, Contents entries, the abstract and the title line are
//! read, and only the spans found doubled are replaced: every other byte stays.
//! A pair that cannot be told for sure is left as it is.

use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// One replacement, at byte offsets of the text it was found in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Edit {
    pub range: Range<usize>,
    pub text: String,
}

/// The longest run of words read as one formula's letters, and as its LaTeX.
const MOST_SHOWN: usize = 40;
const MOST_TEX: usize = 30;

/// Commands that only style what they hold, which the shown letters lack.
const STYLES: &str = "left right big Big bigl bigr Bigl Bigr bigg Bigg rm bf it sf tt cal \
    mathrm mathbf mathbb mathcal mathsf mathit mathfrak mathscr boldsymbol bm bold text textbf \
    textit textrm textsf texttt textsc operatorname mathop limits nolimits displaystyle textstyle \
    scriptstyle emph mathbin mathrel mathord mathopen mathclose smash hbox mbox pmb ensuremath \
    scriptscriptstyle normalfont dfrac tfrac frac nicefrac sfrac sqrt hat tilde bar widehat \
    widetilde overline vec dot underline ddot check overrightarrow boldmath unboldmath \
    footnotesize small large Large normalsize quad qquad";

/// Commands that show as one symbol or word.
const SYMBOLS: &str = "alpha α beta β gamma γ delta δ epsilon ϵ varepsilon ε zeta ζ eta η theta θ \
    vartheta ϑ iota ι kappa κ lambda λ mu μ nu ν xi ξ pi π rho ρ sigma σ tau τ upsilon υ phi ϕ \
    varphi φ chi χ psi ψ omega ω Gamma Γ Delta Δ Theta Θ Lambda Λ Xi Ξ Pi Π Sigma Σ Upsilon Υ \
    Phi Φ Psi Ψ Omega Ω ell ℓ infty ∞ times × pm ± leq ≤ le ≤ geq ≥ ge ≥ neq ≠ to → \
    rightarrow → leftarrow ← Rightarrow ⇒ Leftrightarrow ⇔ leftrightarrow ↔ cdot ⋅ circ ∘ \
    star ⋆ ast ∗ in ∈ subset ⊂ cup ∪ cap ∩ nabla ∇ partial ∂ approx ≈ sim ∼ simeq ≃ equiv ≡ \
    propto ∝ ll ≪ gg ≫ mid ∣ dots … ldots … cdots ⋯ prime ′ dagger † otimes ⊗ oplus ⊕ \
    langle ⟨ rangle ⟩ lVert ∥ rVert ∥ sum ∑ prod ∏ int ∫ forall ∀ exists ∃ emptyset ∅ perp ⟂ \
    wedge ∧ vee ∨ Vert ∥ max max min min log log exp exp sup sup inf inf lim lim arg arg Pr Pr \
    det det dim dim ln ln sin sin cos cos tan tan gcd gcd deg deg succeq ⪰ preceq ⪯ lesssim ≲ \
    gtrsim ≳ checkmark ✓ models ⊧ setminus ∖ triangle △ Re ℜ Im ℑ hbar ℏ mapsto ↦ odot ⊙ \
    square □ blacksquare ■ downarrow ↓ uparrow ↑ longrightarrow ⟶ aleph ℵ succ ≻ prec ≺ \
    notin ∉ lor ∨ land ∧ neg ¬ bullet ∙ div ÷ sharp ♯ lceil ⌈ rceil ⌉ lfloor ⌊ rfloor ⌋ \
    top ⊤ bot ⊥ vert | supset ⊃ supseteq ⊇ subseteq ⊆ cong ≅ varnothing ∅ degree ° epsilonup ε";

/// Words after which a lone capital is a label and then a sentence's own
/// first letter ("Appendix A A General Bound"), not a formula twice.
const LABELS: [&str; 12] = [
    "Appendix", "Annex", "Part", "Section", "Case", "Step", "Phase", "Type", "Model", "Problem",
    "Setting", "Plan",
];

struct Commands {
    styles: HashSet<&'static str>,
    symbols: BTreeMap<&'static str, &'static str>,
}

impl Commands {
    fn new() -> Self {
        let mut words = SYMBOLS.split_whitespace();
        let mut symbols = BTreeMap::new();
        while let (Some(name), Some(symbol)) = (words.next(), words.next()) {
            symbols.insert(name, symbol);
        }
        Self { styles: STYLES.split_whitespace().collect(), symbols }
    }

    /// The letters `tex` shows, or `None` when it holds a command not known.
    fn shown(&self, tex: &str) -> Option<String> {
        let mut shown = String::new();
        let mut rest = tex;
        while let Some(at) = rest.find('\\') {
            shown.push_str(&rest[..at]);
            rest = &rest[at + 1..];
            let name = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
            if name > 0 {
                let (command, after) = rest.split_at(name);
                rest = after;
                if self.styles.contains(command) {
                    // `\left.` and its like draw nothing.
                    if command.starts_with("left")
                        || command.starts_with("right")
                        || command.to_ascii_lowercase().starts_with("big")
                    {
                        rest = rest.strip_prefix('.').unwrap_or(rest);
                    } else if command == "operatorname" {
                        rest = rest.strip_prefix('*').unwrap_or(rest);
                    }
                } else {
                    shown.push_str(self.symbols.get(command)?);
                }
            } else {
                // A spacing command draws nothing; an escaped mark draws itself.
                rest = rest.strip_prefix([',', ';', ':', '!', ' ']).unwrap_or(rest);
            }
        }
        shown.push_str(rest);
        Some(shown)
    }
}

/// `text` reduced to what both spellings of a formula share.
fn key(text: &str) -> String {
    let invisible = |c: &char| {
        matches!(
            c,
            '\u{2061}'..='\u{2064}'
                | '\u{200b}'..='\u{200d}'
                | '\u{2009}'
                | '\u{200a}'
                | '\u{202f}'
                | '\u{00a0}'
                | '\u{2005}'
                | '\u{2003}'
                | '\u{feff}'
        )
    };
    let visible: String = text.chars().filter(|c| !invisible(c)).collect();
    visible
        .nfkc()
        .filter(|c| !invisible(c))
        .map(|c| match c {
            'ϵ' => 'ε',
            'φ' => 'ϕ',
            '−' | '–' => '-',
            '⋅' => '·',
            '∗' | '⋆' => '*',
            '∣' => '|',
            '∥' => '‖',
            '′' => '\'',
            '∼' => '~',
            '\u{02c9}' => '¯',
            '⟂' => '⊥',
            '∘' => '°',
            '∙' => '•',
            other => other,
        })
        .filter(|&c| {
            !c.is_whitespace()
                && !is_combining_mark(c)
                && !matches!(c, '_' | '^' | '{' | '}' | '¯' | '~' | '|' | '‖' | '&')
        })
        .collect()
}

/// Whether `tex` is LaTeX on sight, not text that reads the same shown: the
/// converter's LaTeX braces what it raises or lowers, so a name such as
/// `file_name` is not.
fn is_plainly_tex(tex: &str) -> bool {
    tex.contains(['{', '}'])
        || tex.as_bytes().windows(2).any(|pair| pair[0] == b'\\' && pair[1].is_ascii_alphabetic())
}

fn dollars(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut escaped = false;
    let mut found = Vec::new();
    for (at, byte) in bytes.iter().enumerate() {
        if *byte == b'$' && !escaped {
            found.push(at);
        }
        escaped = *byte == b'\\' && !escaped;
    }
    found
}

struct Word<'a> {
    range: Range<usize>,
    text: &'a str,
    /// Inside maths or code already, which nothing is read from.
    fixed: bool,
}

/// The words of `line`, split at single spaces; `None` where its maths or code
/// marks do not pair up, so what is inside them cannot be told.
fn words(line: &str) -> Option<Vec<Word<'_>>> {
    let marks = dollars(line);
    let ticks: Vec<usize> = line.match_indices('`').map(|(at, _)| at).collect();
    if !marks.len().is_multiple_of(2) || !ticks.len().is_multiple_of(2) {
        return None;
    }
    let spans: Vec<(usize, usize)> =
        marks.chunks(2).chain(ticks.chunks(2)).map(|pair| (pair[0], pair[1])).collect();
    let mut start = 0;
    Some(
        line.split(' ')
            .map(|text| {
                let range = start..start + text.len();
                start = range.end + 1;
                let fixed = text.contains(['$', '`'])
                    || spans.iter().any(|&(from, to)| range.start <= to && from < range.end);
                Word { range, text, fixed }
            })
            .collect(),
    )
}

/// The doubled formulas of one line, at offsets of `line`. `maths` holds what
/// the rest of the document writes as maths, which alone vouches for a pair
/// that looks like plain text ("k k").
fn doubled(line: &str, maths: &HashSet<String>, commands: &Commands) -> Vec<Edit> {
    let Some(words) = words(line) else {
        return Vec::new();
    };
    let shown: Vec<String> = words.iter().map(|word| key(word.text)).collect();
    let source: Vec<Option<String>> = words
        .iter()
        .map(|word| (!word.fixed).then(|| commands.shown(word.text).map(|t| key(&t))).flatten())
        .collect();
    let mut edits = Vec::new();
    let mut at = 0;
    while at < words.len() {
        let mut best: Option<(usize, usize)> = None;
        let mut letters = String::new();
        for split in at + 1..words.len().min(at + MOST_SHOWN + 1) {
            let last = &words[split - 1];
            // Shown letters never hold LaTeX's own marks; a hat drawn over a
            // letter reads as a lone `^`.
            if last.fixed
                || last.text.contains(['\\', '_'])
                || (last.text != "^" && last.text.contains('^'))
            {
                break;
            }
            letters.push_str(&shown[split - 1]);
            // LaTeX starts with a command or a letter it draws, never with a
            // mark left over from the shown letters.
            if letters.is_empty()
                || (shown[split].is_empty() && !words[split].text.starts_with(['\\', '{']))
            {
                continue;
            }
            let mut tex = String::new();
            for end in split + 1..=words.len().min(split + MOST_TEX) {
                let Some(next) = &source[end - 1] else { break };
                tex.push_str(next);
                if tex.len() > letters.len() {
                    break;
                }
                if tex != letters {
                    continue;
                }
                let sure = words[split..end].iter().any(|word| is_plainly_tex(word.text)) || {
                    let spelled: String = words[split..end]
                        .iter()
                        .flat_map(|word| word.text.chars())
                        .filter(|c| !c.is_whitespace())
                        .collect();
                    let label = at > 0
                        && LABELS.contains(&words[at - 1].text)
                        && spelled.len() == 1
                        && spelled.chars().all(|c| c.is_ascii_uppercase());
                    !label && maths.contains(&spelled)
                };
                if !sure {
                    continue;
                }
                if best.is_none_or(|(_, longest)| end >= longest) {
                    best = Some((split, end));
                }
                break;
            }
        }
        match best {
            Some((split, end)) => {
                let range = words[at].range.start..words[end - 1].range.end;
                let tex = &line[words[split].range.start..range.end];
                edits.push(Edit { range, text: format!("${}$", tex.trim()) });
                at = end;
            }
            None => at += 1,
        }
    }
    edits
}

/// A line the repair reads, and where in it.
struct Zone {
    /// The line's offset in the document.
    line: usize,
    part: Range<usize>,
    kind: Kind,
}

#[derive(PartialEq)]
enum Kind {
    Title,
    Heading,
    Prose,
}

fn heading_text(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let level = trimmed.chars().take_while(|c| *c == '#').count();
    ((1..=6).contains(&level) && trimmed[level..].starts_with(' '))
        .then(|| trimmed[level + 1..].trim())
}

/// The words of a Contents entry: a link's text, or the entry itself.
fn entry_text(line: &str) -> Option<Range<usize>> {
    let rest = line.trim_start().strip_prefix("- ")?;
    let start = line.len() - rest.len();
    match rest.strip_prefix('[').and_then(|linked| linked.rfind("](#")) {
        Some(end) => Some(start + 1..start + 1 + end),
        None => Some(start..line.len()),
    }
}

/// The lines to read, and the others outside code.
fn zones(markdown: &str) -> (Vec<Zone>, Vec<(usize, &str)>) {
    let (mut zones, mut others) = (Vec::new(), Vec::new());
    let mut offset = 0;
    let (mut front, mut fence) = (false, false);
    let mut section = "";
    for (number, line) in markdown.split('\n').enumerate() {
        let at = offset;
        offset += line.len() + 1;
        if number == 0 && line == "---" {
            front = true;
            continue;
        }
        if front {
            front = line != "---";
            if line.starts_with("title: \"") && line.ends_with('"') && line.len() > 8 {
                zones.push(Zone { line: at, part: 7..line.len(), kind: Kind::Title });
            }
            continue;
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        let zone = if let Some(text) = heading_text(line) {
            section = text;
            let start = text.as_ptr() as usize - line.as_ptr() as usize;
            Some((start..start + text.len(), Kind::Heading))
        } else if section == "Contents" {
            entry_text(line).map(|part| (part, Kind::Prose))
        } else if section == "Abstract" && !trimmed.starts_with("$$") && !trimmed.starts_with('|') {
            Some((0..line.len(), Kind::Prose))
        } else {
            None
        };
        match zone {
            Some((part, kind)) => zones.push(Zone { line: at, part, kind }),
            None => others.push((at, line)),
        }
    }
    (zones, others)
}

/// The replacements that leave each doubled formula once, in order, with the
/// links to a renamed heading following it. `slug` names a heading's anchor.
pub(super) fn repairs(markdown: &str, slug: impl Fn(&str) -> String) -> Vec<Edit> {
    let commands = Commands::new();
    let (zones, others) = zones(markdown);
    // Only lines the repair never rewrites, so a second pass sees the same.
    let maths: HashSet<String> = others
        .iter()
        .flat_map(|(_, line)| {
            dollars(line)
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| line[pair[0] + 1..pair[1]].split_whitespace().collect::<String>())
                .filter(|tex| !tex.is_empty() && tex.len() <= 300)
                .collect::<Vec<_>>()
        })
        .collect();
    let mut edits = Vec::new();
    // Each heading's text before and after.
    let mut headings: Vec<(String, String)> = Vec::new();
    for zone in &zones {
        let line = &markdown[zone.line..];
        let part = &line[zone.part.clone()];
        let at = zone.line + zone.part.start;
        if zone.kind == Kind::Title {
            let Ok(title) = serde_json::from_str::<String>(part) else {
                continue;
            };
            let found = doubled(&title, &maths, &commands);
            if found.is_empty() {
                continue;
            }
            if let Ok(text) = serde_json::to_string(&apply(&title, &found)) {
                edits.push(Edit { range: at..at + part.len(), text });
            }
            continue;
        }
        let found = doubled(part, &maths, &commands);
        if zone.kind == Kind::Heading {
            headings.push((part.to_string(), apply(part, &found)));
        }
        edits.extend(found.into_iter().map(|edit| Edit {
            range: at + edit.range.start..at + edit.range.end,
            text: edit.text,
        }));
    }
    let renamed = renamed_anchors(&headings, slug);
    if !renamed.is_empty() {
        let read = zones
            .iter()
            .map(|zone| (zone.line, markdown[zone.line..].split('\n').next().unwrap_or_default()));
        for (at, line) in others.iter().copied().chain(read) {
            for (found, _) in line.match_indices("](#") {
                let start = found + 3;
                let Some(length) = line[start..].find(')') else {
                    continue;
                };
                if let Some(new) = renamed.get(&line[start..start + length]) {
                    let range = at + start..at + start + length;
                    edits.push(Edit { range, text: new.clone() });
                }
            }
        }
        edits.sort_by_key(|edit| edit.range.start);
    }
    edits
}

/// Old anchor to new, numbering repeats in document order as the editor does.
fn renamed_anchors(
    headings: &[(String, String)], slug: impl Fn(&str) -> String,
) -> BTreeMap<String, String> {
    let (mut before, mut after) = (BTreeMap::new(), BTreeMap::new());
    let numbered = |seen: &mut BTreeMap<String, usize>, text: &str| {
        let base = slug(text);
        if base.is_empty() {
            return base;
        }
        let count = seen.entry(base.clone()).or_insert(0);
        let anchor = if *count == 0 { base } else { format!("{base}-{count}") };
        *count += 1;
        anchor
    };
    let mut renamed = BTreeMap::new();
    for (old, new) in headings {
        let (old, new) = (numbered(&mut before, old), numbered(&mut after, new));
        if old != new && !old.is_empty() && !new.is_empty() {
            renamed.insert(old, new);
        }
    }
    renamed
}

/// `text` with `edits` made, which are in order and do not overlap.
pub(super) fn apply(text: &str, edits: &[Edit]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for edit in edits {
        out.push_str(&text[copied..edit.range.start]);
        out.push_str(&edit.text);
        copied = edit.range.end;
    }
    out.push_str(&text[copied..]);
    out
}
