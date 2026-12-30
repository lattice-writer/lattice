//! The formulas as a paper's author wrote them, from its saved full text,
//! placed on a page by the words around them.
//!
//! The full text may be of another version of the paper than the PDF, so a
//! place is only a candidate: what is written there is held to the page's own
//! letters and signs before it is taken (`checked`).

mod align;
mod source;

use std::{
    collections::{BTreeMap, HashSet},
    ops::Range,
};

use super::super::text::{PageText, TextChar};
use super::tex::{Token, tex_letters, tokens};
use super::{Claim, Formula, Sound, blank, checked};
use source::{Item, folded, items, same_word};

/// A paper's saved full text, ready to be placed on its pages.
pub struct AuthorText {
    items: Vec<Item>,
}

impl AuthorText {
    /// `None` for a text that is not an arXiv paper's, by its front matter:
    /// a captured page's dollars are not an author's formulas.
    pub fn new(markdown: &str) -> Option<Self> {
        let (front, _) = markdown.strip_prefix("---\n")?.split_once("\n---\n")?;
        let arxiv = front
            .lines()
            .any(|line| line.starts_with("url: \"https://arxiv.org/abs/"));
        arxiv.then(|| Self {
            items: items(markdown),
        })
    }
}

/// A word of the page: its folded letters or digits, and the characters it
/// covers.
struct Word {
    text: String,
    chars: Range<usize>,
}

/// The page's words. One hyphenated across a line end is one.
fn words(page: &PageText) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    // The last character shown, and whether something has stood since.
    let mut last: Option<usize> = None;
    let mut apart = true;
    for (at, ch) in page.chars.iter().enumerate() {
        if blank(ch) {
            apart = true;
            continue;
        }
        if !ch.ch.is_alphanumeric() {
            let hyphen = matches!(ch.ch, '-' | '\u{2010}' | '\u{ad}' | '\u{2}');
            let next = page.chars[at + 1..].iter().find(|next| !blank(next));
            let cut = hyphen
                && !apart
                && ch.has_box()
                && next.is_some_and(|next| next.base > ch.base + 0.5 * ch.size);
            if !cut {
                apart = true;
                last = Some(at);
            }
            continue;
        }
        let new_line = last.is_some_and(|last| {
            let held = &page.chars[last];
            ch.has_box() && (ch.base - held.base).abs() > 0.5 * ch.size
        });
        let hyphenated = new_line
            && last.is_some_and(|last| page.chars[last].ch.is_alphabetic())
            && page.chars[last.map_or(0, |last| last + 1)..at]
                .iter()
                .any(|held| matches!(held.ch, '-' | '\u{2010}' | '\u{ad}' | '\u{2}'));
        for folded in folded(ch.ch).filter(|ch| ch.is_alphanumeric()) {
            match out.last_mut() {
                Some(word)
                    if (hyphenated || !apart && !new_line)
                        && word
                            .text
                            .chars()
                            .next_back()
                            .is_some_and(|held| same_word(held, folded)) =>
                {
                    word.text.push(folded);
                    word.chars.end = at + 1;
                }
                _ => out.push(Word {
                    text: folded.to_string(),
                    chars: at..at + 1,
                }),
            }
            apart = false;
        }
        last = Some(at);
    }
    out
}

/// The signs that change what a formula says, as they are read off a page and
/// as TeX writes them.
fn page_sign(ch: char) -> Option<char> {
    Some(match ch {
        '+' | '=' | '<' | '>' => ch,
        '-' | '−' => '-',
        '≤' | '⩽' => '≤',
        '≥' | '⩾' => '≥',
        '∈' | '×' | '±' => ch,
        '→' => '→',
        // Accents set as glyphs of their own.
        'ˆ' => 'ˆ',
        '˜' => '˜',
        '¯' => '¯',
        _ => return None,
    })
}

fn tex_signs(tex: &str) -> BTreeMap<char, usize> {
    let mut out = BTreeMap::new();
    for token in tokens(tex) {
        let sign = match token {
            Token::Char(ch) => page_sign(ch),
            Token::Command(name) => match name {
                "le" | "leq" | "leqslant" => Some('≤'),
                "ge" | "geq" | "geqslant" => Some('≥'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "in" => Some('∈'),
                "times" => Some('×'),
                "pm" => Some('±'),
                "to" | "rightarrow" => Some('→'),
                "hat" | "widehat" => Some('ˆ'),
                "tilde" | "widetilde" => Some('˜'),
                "bar" | "overline" => Some('¯'),
                _ => None,
            },
        };
        if let Some(sign) = sign {
            *out.entry(sign).or_insert(0) += 1;
        }
    }
    out
}

/// Whether the page shows no sign `tex` does not write, and every "+" and "="
/// it writes: another version of a paper may differ in a sign alone.
fn same_signs(tex: &str, page: &PageText, claim: &BTreeMap<usize, bool>) -> bool {
    let written = tex_signs(tex);
    let mut shown: BTreeMap<char, usize> = BTreeMap::new();
    for &at in claim.keys() {
        if let Some(sign) = page_sign(page.chars[at].ch) {
            *shown.entry(sign).or_insert(0) += 1;
        }
    }
    let unreadable = claim.keys().any(|&at| page.chars[at].ch.is_control());
    shown
        .iter()
        .all(|(sign, count)| written.get(sign).is_some_and(|most| most >= count))
        && (unreadable
            || ['+', '=']
                .iter()
                .all(|sign| written.get(sign) == shown.get(sign)))
}

/// Whether the page's `ch` is how the text's `mark` is set.
fn same_mark(mark: char, ch: char) -> bool {
    ch == mark
        || matches!(mark, '"' | '\'') && matches!(ch, '“' | '”' | '‘' | '’')
        || mark == '-' && matches!(ch, '‐' | '–' | '—')
}

/// A walk along the page's characters between two placed words.
struct Walk<'a> {
    page: &'a PageText,
    /// Those shown between the two words, without equation numbers.
    chars: Vec<usize>,
    /// Those a math font draws as signs, whatever PDFium reads them as.
    signs: &'a HashSet<usize>,
    at: usize,
}

impl Walk<'_> {
    fn next(&self) -> Option<char> {
        self.chars.get(self.at).map(|&at| self.page.chars[at].ch)
    }

    /// Passes `word` if it is next.
    fn word(&mut self, word: &str) {
        let mut wanted = word.chars().peekable();
        let mut to = self.at;
        while wanted.peek().is_some() {
            let Some(&at) = self.chars.get(to) else {
                return;
            };
            for ch in folded(self.page.chars[at].ch).filter(|ch| ch.is_alphanumeric()) {
                if wanted.next() != Some(ch) {
                    return;
                }
            }
            to += 1;
        }
        self.at = to;
    }

    fn mark(&mut self, mark: char) {
        if self.next().is_some_and(|ch| same_mark(mark, ch)) {
            self.at += 1;
        }
    }

    /// Whether the page goes on as the text does after a formula, past any
    /// punctuation: one cut short of what stands on the page, as another
    /// version's may be, would leave the rest beside it. `None` is the placed
    /// word the walk ends at.
    fn followed(&self, after: Option<&Item>) -> bool {
        let mut rest = self.chars[self.at..]
            .iter()
            .map(|&at| self.page.chars[at].ch);
        let punctuation = |ch: &char| matches!(ch, '.' | ',' | ';' | ':');
        match after {
            None => rest.all(|ch| punctuation(&ch)),
            Some(Item::Word(word)) => rest
                .find(|ch| !punctuation(ch))
                .is_none_or(|ch| folded(ch).next() == word.chars().next()),
            Some(Item::Mark(mark)) => rest
                .find(|ch| ch == mark || !punctuation(ch))
                .is_none_or(|ch| same_mark(*mark, ch)),
            Some(Item::Formula { .. }) => true,
        }
    }

    /// The characters from here that have `tex`'s letters, and the signs
    /// around them, up to what the text goes on with.
    fn formula(&mut self, tex: &str, after: Option<&Item>) -> Option<BTreeMap<usize, bool>> {
        let mut wanted: BTreeMap<char, usize> = BTreeMap::new();
        for letter in tex_letters(tex) {
            *wanted.entry(letter).or_insert(0) += 1;
        }
        let letterless = wanted.is_empty();
        let ends = |mark: char| tex.trim_end().ends_with(mark);
        let mut claim = BTreeMap::new();
        while let Some(&at) = self.chars.get(self.at) {
            let ch = self.page.chars[at].ch;
            let sign = self.signs.contains(&at);
            let letters: Vec<char> = if sign {
                Vec::new()
            } else {
                tex_letters(&ch.to_string()).collect()
            };
            let complete = wanted.iter().all(|(letter, &left)| {
                // A Greek letter PDFium reads as a control code.
                left == 0 || !letter.is_ascii()
            });
            if complete && !claim.is_empty() {
                let going_on = match after {
                    Some(Item::Mark(mark)) => ch == *mark,
                    Some(Item::Word(word)) => folded(ch).next() == word.chars().next(),
                    _ => false,
                };
                // Punctuation the formula does not end with is the text's.
                if going_on && !(matches!(ch, '.' | ',' | ';' | ':') && ends(ch))
                    || matches!(ch, '.' | ',' | ';' | ':') && !ends(ch)
                    || !letters.is_empty()
                {
                    break;
                }
            }
            for letter in &letters {
                let left = wanted.get_mut(letter).filter(|left| **left > 0)?;
                *left -= 1;
            }
            claim.insert(at, sign);
            self.at += 1;
            if letterless && claim.len() >= 3 {
                break;
            }
        }
        let complete = wanted
            .iter()
            .all(|(letter, &left)| left == 0 || !letter.is_ascii());
        (complete && !claim.is_empty()).then_some(claim)
    }
}

/// Takes `number`'s characters, the last so spelled, out of `chars`.
fn take_number(page: &PageText, chars: &mut Vec<usize>, number: &str) -> Vec<usize> {
    let wanted: Vec<char> = number.chars().filter(|ch| !ch.is_whitespace()).collect();
    if wanted.is_empty() || wanted.len() > chars.len() {
        return Vec::new();
    }
    let found = (0..=chars.len() - wanted.len()).rev().find(|&from| {
        let run = chars[from..from + wanted.len()].iter();
        run.map(|&at| page.chars[at].ch).eq(wanted.iter().copied())
    });
    match found {
        Some(from) => chars.drain(from..from + wanted.len()).collect(),
        None => Vec::new(),
    }
}

/// The author's formulas found on `page`, each agreeing with it, and whether
/// it is a display. `signs` are the characters a math font draws as signs.
pub(super) fn place(
    page: &PageText,
    text: &AuthorText,
    signs: &HashSet<usize>,
) -> Vec<(Sound, bool)> {
    // TeX's big operators have no Unicode map in the math fonts of many
    // papers, so that PDFium reads "∑" as "P"; no letter hangs wholly under
    // its baseline as they do.
    let hangs = |ch: &TextChar| ch.has_box() && ch.y0 > ch.base - 0.2 * ch.size;
    let signs: HashSet<usize> = page
        .chars
        .iter()
        .enumerate()
        .filter(|(at, ch)| signs.contains(at) || ch.ch.is_alphabetic() && hangs(ch))
        .map(|(at, _)| at)
        .collect();
    let on_page = words(page);
    let in_text: Vec<(usize, &str)> = text
        .items
        .iter()
        .enumerate()
        .filter_map(|(at, item)| match item {
            Item::Word(word) => Some((at, word.as_str())),
            _ => None,
        })
        .collect();
    let text_words: Vec<&str> = in_text.iter().map(|&(_, word)| word).collect();
    let page_words: Vec<&str> = on_page.iter().map(|word| word.text.as_str()).collect();
    let found = align::aligned(&text_words, &page_words);
    let placed: Vec<(usize, &Word)> = found
        .iter()
        .enumerate()
        .filter_map(|(at, to)| Some((in_text[at].0, &on_page[(*to)?])))
        .collect();

    let mut taken: HashSet<usize> = HashSet::new();
    let mut claims: Vec<(Claim, Formula, HashSet<usize>)> = Vec::new();
    for pair in placed.windows(2) {
        let [(from, before), (to, after)] = [pair[0], pair[1]];
        let between = &text.items[from + 1..to];
        let length: usize = between
            .iter()
            .map(|item| match item {
                Item::Word(word) => word.len() + 1,
                Item::Mark(_) => 1,
                Item::Formula { tex, .. } => tex.len() + 8,
            })
            .sum();
        let formulas = between
            .iter()
            .any(|item| matches!(item, Item::Formula { .. }));
        let (start, end) = (before.chars.end, after.chars.start);
        if !formulas || start >= end || end - start > 2 * length + 80 {
            continue;
        }
        let mut walk = Walk {
            page,
            chars: (start..end)
                .filter(|&at| !blank(&page.chars[at]) && !taken.contains(&at))
                .collect(),
            signs: &signs,
            at: 0,
        };
        // Numbers first: PDFium may read one before its equation.
        let numbers: Vec<Vec<usize>> = between
            .iter()
            .filter_map(|item| match item {
                Item::Formula { numbers, .. } => Some(numbers),
                _ => None,
            })
            .map(|numbers| {
                numbers
                    .iter()
                    .flat_map(|number| take_number(page, &mut walk.chars, number))
                    .collect()
            })
            .collect();
        let mut numbers = numbers.into_iter();
        for (at, item) in between.iter().enumerate() {
            match item {
                Item::Word(word) => walk.word(word),
                Item::Mark(mark) => walk.mark(*mark),
                Item::Formula { tex, display, .. } => {
                    let number = numbers.next().unwrap_or_default();
                    let back = walk.at;
                    let next = text.items.get(from + 2 + at);
                    let Some(chars) = walk.formula(tex, next) else {
                        walk.at = back;
                        continue;
                    };
                    let ends = next.filter(|_| at + 1 < between.len());
                    if !walk.followed(ends) || !same_signs(tex, page, &chars) {
                        continue;
                    }
                    taken.extend(chars.keys().copied());
                    claims.push((
                        Claim {
                            glyphs: chars.len(),
                            chars,
                            lost: 0,
                            lost_letters: 0,
                        },
                        Formula {
                            tex: tex.clone(),
                            display: *display,
                            opens: false,
                            continues: false,
                            glyphs: Vec::new(),
                        },
                        number.into_iter().collect(),
                    ));
                }
            }
        }
    }
    claims
        .into_iter()
        .filter_map(|(mut claim, formula, number)| {
            claim.absorb(page, &mut taken);
            let mut sound = checked(&formula, claim, page, &taken).ok()?;
            sound.number.extend(number);
            Some((sound, formula.display))
        })
        .collect()
}

#[cfg(test)]
mod tests;
