//! Finding the formulas an earlier arxiv2md wrote twice, as the letters a page
//! shows followed by their LaTeX (`π 0 \pi_{0}`), and leaving `$\pi_{0}$`.
//!
//! Only section titles, Contents entries, the abstract and the title line are
//! read. The spans found doubled are replaced, and links to a heading renamed
//! by that follow it: every other byte stays. A pair that cannot be told for
//! sure is left as it is, as is anything that may be inside maths or code.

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

/// The ranges of `line` inside code spans, `open` carrying the backticks of one
/// not yet closed: only a run of the same length closes it.
fn code_spans(line: &str, open: &mut Option<usize>) -> Vec<Range<usize>> {
    let bytes = line.as_bytes();
    let (mut spans, mut from, mut at) = (Vec::new(), 0, 0);
    while at < bytes.len() {
        if open.is_none() && bytes[at] == b'\\' {
            at += 2;
            continue;
        }
        let run = bytes[at..].iter().take_while(|byte| **byte == b'`').count();
        match *open {
            None if run > 0 => (*open, from) = (Some(run), at),
            Some(length) if length == run => {
                spans.push(from..at + run);
                *open = None;
            }
            _ => {}
        }
        at += run.max(1);
    }
    if open.is_some() {
        spans.push(from..line.len());
    }
    spans
}

/// The dollars of `line` that open or close maths: one written as code does not.
fn maths_marks(line: &str, code: &[Range<usize>]) -> Vec<usize> {
    let mut marks = dollars(line);
    marks.retain(|at| !code.iter().any(|span| span.contains(at)));
    marks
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
    let mut open = None;
    let code = code_spans(line, &mut open);
    let marks = maths_marks(line, &code);
    if !marks.len().is_multiple_of(2) || open.is_some() {
        return None;
    }
    let spans: Vec<(usize, usize)> = marks
        .chunks(2)
        .map(|pair| (pair[0], pair[1]))
        .chain(code.iter().map(|span| (span.start, span.end - 1)))
        .collect();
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

/// Whether `tex` draws every mark of the shown `word` that `key` reads nothing
/// from: else the mark is the text's own ("Models &π 0 \pi_{0}").
fn is_drawn(word: &str, tex: &[Word<'_>]) -> bool {
    let has =
        |names: &[&str]| tex.iter().any(|word| names.iter().any(|name| word.text.contains(name)));
    word.chars().all(|c| match c {
        '{' => has(&["\\{", "\\lbrace"]),
        '}' => has(&["\\}", "\\rbrace"]),
        '|' | '‖' => has(&["|", "vert", "Vert", "\\mid"]),
        '&' => has(&["\\&"]),
        '_' => has(&["_"]),
        '^' => has(&["hat"]),
        '¯' => has(&["bar", "overline"]),
        '~' => has(&["tilde", "\\sim"]),
        // Accents and spacing the page draws on their own.
        _ => true,
    })
}

/// Whether a table's or an emphasis's mark at either edge of `tex` is also at
/// that edge of the `shown` words: else whose it is cannot be told.
fn edges_drawn(shown: &[Word<'_>], tex: &[Word<'_>]) -> bool {
    let mark = |c: Option<char>| match c {
        Some('‖') => Some('|'),
        c => c.filter(|c| matches!(c, '|' | '&' | '_' | '^' | '~')),
    };
    let first = |words: &[Word<'_>]| mark(words.first().and_then(|word| word.text.chars().next()));
    let last = |words: &[Word<'_>]| mark(words.last().and_then(|word| word.text.chars().last()));
    first(tex).is_none_or(|c| first(shown) == Some(c))
        && last(tex).is_none_or(|c| last(shown) == Some(c))
}

/// Whether the braces of `tex` close, so that no group is cut short.
fn balanced(tex: &[Word<'_>]) -> bool {
    let (mut depth, mut escaped) = (0_i32, false);
    for c in tex.iter().flat_map(|word| word.text.chars()) {
        match c {
            '{' if !escaped => depth += 1,
            '}' if !escaped => depth -= 1,
            _ => {}
        }
        escaped = c == '\\' && !escaped;
    }
    depth == 0
}

/// The doubled formulas of one line, at offsets of `line`. `maths` holds what
/// the rest of the document writes as maths, which alone vouches for a pair
/// that looks like plain text ("k k").
fn doubled(line: &str, maths: &HashSet<String>, commands: &Commands) -> Vec<Edit> {
    // Where display maths begins and ends on a line cannot be told by pairs.
    let Some(words) = words(line).filter(|_| !line.contains("$$")) else {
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
        // A space beside the formula stays: no match starts or ends on one.
        if words[at].text.is_empty() {
            at += 1;
            continue;
        }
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
                if words[end - 1].text.is_empty() || tex != letters || !balanced(&words[split..end])
                {
                    continue;
                }
                let own =
                    words[at..split].iter().any(|word| !is_drawn(word.text, &words[split..end]));
                if own || !edges_drawn(&words[at..split], &words[split..end]) {
                    break;
                }
                let sure = words[split..end].iter().any(|word| is_plainly_tex(word.text)) || {
                    let spelled: String = words[split..end]
                        .iter()
                        .flat_map(|word| word.text.chars())
                        .filter(|c| !c.is_whitespace())
                        .collect();
                    // A label repaired by the first pass still reads as one.
                    let follows_label = at > 0 && {
                        let before = commands.shown(words[at - 1].text.trim_matches('$'));
                        before.is_some_and(|before| LABELS.iter().any(|l| key(l) == key(&before)))
                    };
                    let label = follows_label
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

/// Whether the line is indented as a code block is, in a quote or out of one.
fn indented(mut line: &str) -> bool {
    loop {
        if line.starts_with("    ") || line.starts_with('\t') {
            return true;
        }
        let Some(quoted) = line.trim_start_matches(' ').strip_prefix('>') else {
            return false;
        };
        line = quoted.strip_prefix(' ').unwrap_or(quoted);
    }
}

/// The lines to read, and the others outside maths and code.
fn zones(markdown: &str) -> (Vec<Zone>, Vec<(usize, &str)>) {
    let (mut zones, mut others) = (Vec::new(), Vec::new());
    let mut offset = 0;
    let mut front = false;
    // Open over lines: a fenced block, display maths, and a code span until its
    // paragraph ends.
    let mut fence: Option<(u8, usize)> = None;
    let (mut maths, mut code) = (false, None);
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
        // A quote's markers aside, so a block fenced inside one reads as code.
        let trimmed = line.trim_start_matches([' ', '\t', '>']);
        let run = |mark: u8| trimmed.bytes().take_while(|byte| *byte == mark).count();
        if let Some((mark, length)) = fence {
            if run(mark) >= length && trimmed[run(mark)..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        fence = b"`~".iter().map(|&mark| (mark, run(mark))).find(|&(_, n)| n >= 3);
        if fence.is_some() {
            continue;
        }
        let displays = line.matches("$$").count();
        // No formula holds a heading: one met inside maths means a converter
        // left a `$$` unpaired above it.
        if maths && !(line.starts_with('#') && heading_text(line).is_some()) {
            maths = displays % 2 == 0;
            continue;
        }
        maths = false;
        let heading = heading_text(line).filter(|_| !indented(line));
        if heading.is_none() {
            let was_open = code.is_some();
            if was_open && trimmed.is_empty() {
                code = None;
                continue;
            }
            code_spans(line, &mut code);
            if was_open {
                continue;
            }
            if displays > 0 {
                maths = displays % 2 == 1;
                code = None;
                continue;
            }
            if code.is_some() {
                continue;
            }
        } else {
            code = None;
        }
        let zone = if let Some(text) = heading {
            section = text;
            let start = text.as_ptr() as usize - line.as_ptr() as usize;
            Some((start..start + text.len(), Kind::Heading))
        } else if section == "Contents" {
            entry_text(line).map(|part| (part, Kind::Prose))
        } else if section == "Abstract" && !indented(line) && !trimmed.starts_with('|') {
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

/// The text of a quoted front-matter value, and where in `quoted` each of its
/// bytes (and its end) is written.
fn unquoted(quoted: &str) -> Option<(String, Vec<usize>)> {
    let text: String = serde_json::from_str(quoted).ok()?;
    let (mut written, mut raw) = (Vec::with_capacity(text.len() + 1), 1);
    for ch in text.chars() {
        written.extend(std::iter::repeat_n(raw, ch.len_utf8()));
        let rest = &quoted[raw..];
        raw += match rest.strip_prefix('\\') {
            None => ch.len_utf8(),
            Some(escape) if escape.starts_with('u') => 6 * ch.len_utf16(),
            Some(_) => 2,
        };
    }
    written.push(raw);
    Some((text, written))
}

/// The links of `line` to a heading, as the ranges of their fragments, but for
/// those written as maths or code.
fn fragments(line: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    // An indented line is code, but for a list's nested entry.
    let example = indented(line) && !line.trim_start().starts_with("- ");
    let code = code_spans(line, &mut None);
    let quoted = move |at: usize| {
        code.iter().any(|span| span.contains(&at)) || maths_marks(&line[..at], &code).len() % 2 == 1
    };
    line.match_indices("](#").filter_map(move |(found, _)| {
        let linked = line[..found].contains('[') && !line[..found].ends_with('\\');
        let start = found + 3;
        let length = line[start..].find(')')?;
        (linked && !example && !quoted(found)).then_some(start..start + length)
    })
}

/// The replacements that leave each doubled formula once, in order, with the
/// links to a renamed heading following it. `slug` names a heading's anchor.
pub(super) fn repairs(markdown: &str, slug: impl Fn(&str) -> String) -> Vec<Edit> {
    let commands = Commands::new();
    let (zones, others) = zones(markdown);
    // Only lines the repair never rewrites, so a second pass sees the same. A
    // formula written as code is not one.
    let maths: HashSet<String> = others
        .iter()
        .filter(|(_, line)| !indented(line))
        .flat_map(|(_, line)| {
            maths_marks(line, &code_spans(line, &mut None))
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
            let Some((title, written)) = unquoted(part) else {
                continue;
            };
            // Only the formulas are written anew, so the title's other words stay.
            for edit in doubled(&title, &maths, &commands) {
                let Ok(quoted) = serde_json::to_string(&edit.text) else {
                    continue;
                };
                let range = at + written[edit.range.start]..at + written[edit.range.end];
                edits.push(Edit { range, text: quoted[1..quoted.len() - 1].to_string() });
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
            .filter(|zone| zone.kind != Kind::Title)
            .map(|zone| (zone.line, markdown[zone.line..].split('\n').next().unwrap_or_default()));
        for (at, line) in others.iter().copied().chain(read) {
            for found in fragments(line) {
                if let Some(new) = renamed.get(&line[found.clone()]) {
                    let range = at + found.start..at + found.end;
                    edits.push(Edit { range, text: new.clone() });
                }
            }
        }
        edits.sort_by_key(|edit| edit.range.start);
        let mut end = 0;
        edits.retain(|edit| {
            let apart = edit.range.start >= end;
            if apart {
                end = edit.range.end;
            }
            apart
        });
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
