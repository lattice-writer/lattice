//! Which of a selection's characters a copy writes as LaTeX.
//!
//! textglide finds a page's formulas and writes them (`helper.rs`, a process
//! of its own); here each of its glyphs is matched to PDFium's character
//! drawn from the same point, and only those characters are replaced. Where
//! anything does not add up, the page's characters stand.
//!
//! A saved arXiv paper also has its author's formulas in its full text
//! (`author.rs`). Where one is placed it stands in for textglide's reading of
//! the same characters.

mod author;
mod helper;
mod tex;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ops::Range,
};

use serde::Deserialize;

pub use author::AuthorText;
pub(super) use helper::{Document, PAGE_TIMEOUT, Reading, recognize};

use super::copied::marked;
use super::text::{PageText, TextChar};
use tex::{Token, is_safe, same_letters, tokens, without_tag};

/// A glyph as textglide reports it: where it is drawn from, and whether it
/// is a math font's sign, which PDFium may read as a letter.
#[derive(Clone, Copy, Debug, Deserialize)]
pub(super) struct Glyph(pub f32, pub f32, pub u8);

#[derive(Clone, Debug, Deserialize)]
pub(super) struct Formula {
    pub tex: String,
    pub display: bool,
    /// The formula may go on on the next line, or goes on from the last one.
    pub opens: bool,
    pub continues: bool,
    pub glyphs: Vec<Glyph>,
}

/// What could not be read as a formula.
#[derive(Clone, Debug, Deserialize)]
pub(super) struct Unsure {
    pub glyphs: Vec<Glyph>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct PageFormulas {
    pub formulas: Vec<Formula>,
    pub unsure: Vec<Unsure>,
}

/// What a copy of one page's selection writes in place of its characters.
#[derive(Debug, Default)]
pub(super) struct Replacements {
    /// A formula's LaTeX, at the first of its characters selected.
    at: HashMap<usize, String>,
    /// Every other character a formula stands for.
    drop: HashSet<usize>,
    /// How many formulas are written as LaTeX.
    pub count: usize,
    /// The characters of each formula selected that stays as it is.
    pub missed: Vec<Range<usize>>,
}

impl Replacements {
    /// Whether the character at `index` is one a formula's LaTeX stands for.
    pub fn takes(&self, index: usize) -> bool {
        self.at.contains_key(&index) || self.drop.contains(&index)
    }

    /// `chars`, which start at `from` on the page, as the copy takes them.
    pub fn written(&self, from: usize, chars: &[TextChar]) -> String {
        let mut out = String::new();
        for (index, ch) in (from..).zip(chars) {
            if let Some(tex) = self.at.get(&index) {
                out.push_str(tex);
            } else if !self.drop.contains(&index) {
                out.push(ch.ch);
            }
        }
        out
    }
}

/// How far, in points, a glyph's origin may be from PDFium's.
const NEAR: f32 = 1.0;

/// Whether `ch` stands for no glyph. A font without a Unicode map, and none
/// of the math fonts `engine/tex_fonts.rs` knows, can put a glyph on a control
/// code, which counts as one.
fn blank(ch: &TextChar) -> bool {
    ch.generated || (ch.ch.is_whitespace() && !ch.ch.is_control())
}

/// The page's characters by where they are drawn from.
struct Origins {
    /// `(x, y, index)`, in order of `x`.
    by_x: Vec<(f32, f32, usize)>,
}

impl Origins {
    fn of(page: &PageText) -> Self {
        let mut by_x: Vec<_> = page
            .chars
            .iter()
            .enumerate()
            .filter(|(_, ch)| !blank(ch))
            .map(|(index, ch)| (ch.origin.0, ch.origin.1, index))
            .collect();
        by_x.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self { by_x }
    }

    /// The characters `found`'s glyphs draw as a math font's signs.
    fn signs(&self, found: &PageFormulas) -> HashSet<usize> {
        let formulas = found.formulas.iter().flat_map(|formula| &formula.glyphs);
        let unsure = found.unsure.iter().flat_map(|unsure| &unsure.glyphs);
        let none = HashSet::new();
        formulas
            .chain(unsure)
            .filter(|glyph| glyph.2 != 0)
            .flat_map(|&glyph| self.under(glyph, &none))
            .collect()
    }

    /// The characters not yet `taken` that `glyph` draws: the nearest, and
    /// any drawn from that very point, as a ligature's letters are.
    fn under(&self, glyph: Glyph, taken: &HashSet<usize>) -> Vec<usize> {
        let start = self.by_x.partition_point(|&(x, ..)| x < glyph.0 - NEAR);
        let near: Vec<_> = self.by_x[start..]
            .iter()
            .take_while(|&&(x, ..)| x <= glyph.0 + NEAR)
            .filter(|&&(_, y, index)| (y - glyph.1).abs() <= NEAR && !taken.contains(&index))
            .collect();
        let away = |&&(x, y, _): &&(f32, f32, usize)| (x - glyph.0).hypot(y - glyph.1);
        let Some(&&(x, y, _)) = near.iter().min_by(|a, b| away(a).total_cmp(&away(b))) else {
            return Vec::new();
        };
        near.iter()
            .filter(|&&&(other_x, other_y, _)| {
                (other_x - x).abs() < 0.05 && (other_y - y).abs() < 0.05
            })
            .map(|&&(.., index)| index)
            .collect()
    }
}

/// Accents as PDFium reads the ones TeX sets apart from their letter.
const ACCENTS: &[char] = &[
    '^', 'ˆ', '~', '˜', '¯', '˙', '¨', '´', '`', 'ˇ', '˘', '→', '⃗',
];

/// A formula's characters on the page.
#[derive(Default)]
struct Claim {
    /// Ascending, each with whether it is a sign.
    chars: BTreeMap<usize, bool>,
    /// Glyphs no character was found for, and how many of them are signs.
    lost: usize,
    lost_letters: usize,
    glyphs: usize,
}

impl Claim {
    fn of(glyphs: &[Glyph], origins: &Origins, taken: &mut HashSet<usize>) -> Self {
        let mut claim = Self {
            chars: BTreeMap::new(),
            lost: 0,
            lost_letters: 0,
            glyphs: glyphs.len(),
        };
        for &glyph in glyphs {
            let found = origins.under(glyph, taken);
            // A sign built of two glyphs on one point, as `\ne` is, has both
            // characters claimed by the first.
            let held = || {
                let all = origins.under(glyph, &HashSet::new());
                all.iter().any(|index| claim.chars.contains_key(index))
            };
            if found.is_empty() && !held() {
                claim.lost += 1;
                claim.lost_letters += usize::from(glyph.2 == 0);
            }
            for index in found {
                taken.insert(index);
                claim.chars.insert(index, glyph.2 != 0);
            }
        }
        claim
    }

    fn span(&self) -> Option<Range<usize>> {
        let first = *self.chars.keys().next()?;
        let last = *self.chars.keys().next_back()?;
        Some(first..last + 1)
    }

    /// Takes in the accents textglide did not list, those within the
    /// formula's own box.
    fn absorb(&mut self, page: &PageText, taken: &mut HashSet<usize>) {
        let Some(span) = self.span() else {
            return;
        };
        let held = self.chars.keys().map(|&index| &page.chars[index]);
        let (x0, y0, x1, y1) = held.filter(|ch| ch.has_box()).fold(
            (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
            |(x0, y0, x1, y1), ch| (x0.min(ch.x0), y0.min(ch.y0), x1.max(ch.x1), y1.max(ch.y1)),
        );
        for index in span {
            let ch = &page.chars[index];
            let (x, y) = ((ch.x0 + ch.x1) / 2., (ch.y0 + ch.y1) / 2.);
            if !taken.contains(&index)
                && !ch.generated
                && ACCENTS.contains(&ch.ch)
                && x > x0 - 1.
                && x < x1 + 1.
                && y > y0 - 1.
                && y < y1 + 1.
            {
                taken.insert(index);
                self.chars.insert(index, true);
            }
        }
    }

    /// Whether nothing that is not the formula's stands between its
    /// characters.
    fn whole(&self, page: &PageText, numbers: &HashSet<usize>) -> bool {
        self.span().is_some_and(|mut span| {
            span.all(|index| {
                let ch = &page.chars[index];
                self.chars.contains_key(&index) || numbers.contains(&index) || blank(ch)
            })
        })
    }

    /// The equation numbers textglide did not take for part of a display
    /// formula: "(4)" set apart at the right of one of its lines, ending
    /// where the text of the formula's own column does: a line over or under
    /// it, as large as the number and starting on a margin other lines
    /// share, which a heading or another display does not, with the formula
    /// centred between that margin and the number. Any other is
    /// another's, a list's label in the next column say, or cannot be told
    /// from one, and stays; so does a candidate with something between it
    /// and the formula or close behind it, or two that do not end flush.
    fn numbers_beside(&self, page: &PageText, claimed: &HashSet<usize>) -> HashSet<usize> {
        let held = || {
            let chars = self.chars.keys().map(|&index| &page.chars[index]);
            chars.filter(|ch| ch.has_box())
        };
        let left = held().map(|ch| ch.x0).fold(f32::MAX, f32::min);
        let right = held().map(|ch| ch.x1).fold(f32::MIN, f32::max);
        let top = held().map(|ch| ch.base).fold(f32::MAX, f32::min);
        let bottom = held().map(|ch| ch.base).fold(f32::MIN, f32::max);
        let shown = || page.chars.iter().enumerate().filter(|(_, ch)| !blank(ch));
        let mut beside: Vec<(usize, &TextChar)> = shown()
            .filter(|&(index, ch)| {
                !claimed.contains(&index)
                    && ch.x0 > right
                    && ch.base > top - 0.5 * ch.size
                    && ch.base < bottom + 0.5 * ch.size
            })
            .collect();
        beside.sort_by(|(_, a), (_, b)| a.base.total_cmp(&b.base).then(a.x0.total_cmp(&b.x0)));
        let mut set: Vec<&TextChar> = shown().map(|(_, ch)| ch).collect();
        set.sort_by(|a, b| a.base.total_cmp(&b.base).then(a.x0.total_cmp(&b.x0)));
        let runs = |gap: f32| {
            set.chunk_by(move |a, b| (b.base - a.base).abs() < 0.5 && b.x0 - a.x1 < gap * a.size)
        };
        // A space stretched or left by an inline fraction does not end a
        // line. A column gap may be no wider: the centring below is what
        // tells a line over two columns from the formula's own.
        let lines: Vec<&[&TextChar]> = runs(2.).collect();
        let starts: Vec<&TextChar> = lines.iter().map(|line| line[0]).collect();
        let on_a_margin = |base: f32, x: f32| {
            let start = starts
                .iter()
                .rfind(|ch| (ch.base - base).abs() < 0.5 && ch.x0 <= x + 0.1);
            start.is_some_and(|start| {
                starts.iter().any(|other| {
                    (other.base - base).abs() > 0.5 && (other.x0 - start.x0).abs() < 1.
                })
            })
        };
        let centre = (left + right) / 2.;
        let flush = |last: &TextChar| {
            lines.iter().any(|line| {
                let (head, end) = (line[0], line[line.len() - 1]);
                head.x0 < right
                    && end.x1 > left
                    && (head.base - last.base).abs() > 0.5
                    && (end.x1 - last.x1).abs() < 2.
                    && (head.size - last.size).abs() < 0.05 * last.size
                    && on_a_margin(head.base, head.x0)
                    // LaTeX centres a numbered display in the column its
                    // number ends; a line over two columns is wider.
                    && (centre - (head.x0 + last.x1) / 2.).abs() < 0.8 * last.size
            })
        };
        // Words set close together are read as one.
        let numbers: Vec<_> = beside
            .chunk_by(|(_, a), (_, b)| (b.base - a.base).abs() < 0.5 && b.x0 - a.x1 < a.size)
            .filter(|word| is_equation_number(word.iter().map(|(_, ch)| ch.ch)))
            .filter(|word| {
                let (first, last) = (word[0].1, word[word.len() - 1].1);
                flush(last)
                    && !shown().any(|(index, ch)| {
                        let level = (ch.base - first.base).abs() < 0.5;
                        let between = ch.x0 >= right && ch.x1 <= first.x0 + 0.1;
                        let behind = ch.x0 >= last.x1 - 0.1 && ch.x0 - last.x1 < last.size;
                        level && (between || behind) && !word.iter().any(|&(own, _)| own == index)
                    })
            })
            .collect();
        let edge = |word: &&[(usize, &TextChar)]| word[word.len() - 1].1.x1;
        if numbers
            .iter()
            .any(|word| (edge(word) - edge(&numbers[0])).abs() > 1.)
        {
            return HashSet::new();
        }
        numbers
            .iter()
            .flat_map(|word| word.iter().map(|&(index, _)| index))
            .collect()
    }

    /// The characters that write the equation number `tag`.
    fn number(&self, page: &PageText, tag: &str) -> HashSet<usize> {
        let wanted: Vec<char> = format!("({tag})")
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        let held: Vec<(usize, char)> = self
            .chars
            .keys()
            .map(|&index| (index, page.chars[index].ch))
            .collect();
        held.windows(wanted.len())
            .rev()
            .find(|window| window.iter().map(|&(_, ch)| ch).eq(wanted.iter().copied()))
            .map(|window| window.iter().map(|&(index, _)| index).collect())
            .unwrap_or_default()
    }
}

/// A formula ready to be written: its LaTeX without a number, the characters
/// it stands for and the ones of its number.
struct Sound {
    tex: String,
    claim: Claim,
    number: HashSet<usize>,
}

/// `claim`'s characters as `formula` writes them, or `None` where the two do
/// not agree.
fn checked(
    formula: &Formula,
    mut claim: Claim,
    page: &PageText,
    claimed: &HashSet<usize>,
) -> Result<Sound, Claim> {
    let (tex, tag) = without_tag(&formula.tex);
    let beside = if formula.display && tag.is_none() {
        claim.numbers_beside(page, claimed)
    } else {
        HashSet::new()
    };
    let mut number = tag.map(|tag| claim.number(page, &tag)).unwrap_or_default();
    number.extend(&beside);
    let shown = claim
        .chars
        .iter()
        .filter(|&(index, &sign)| !sign && !number.contains(index))
        .map(|(&index, _)| &page.chars[index]);
    let sound = claim.lost_letters == 0
        && claim.lost * 10 <= claim.glyphs
        && claim.whole(page, &beside)
        && !misread(&tex, formula.display, &claim, page, claimed)
        && is_safe(&tex)
        && same_letters(&tex, shown);
    if !sound {
        claim.chars.retain(|index, _| !number.contains(index));
        return Err(claim);
    }
    Ok(Sound { tex, claim, number })
}

/// The ways textglide is known to read what is no formula, or another one,
/// with every letter in place. Each is measured on arXiv papers, so each is
/// narrow.
fn misread(
    tex: &str,
    display: bool,
    claim: &Claim,
    page: &PageText,
    claimed: &HashSet<usize>,
) -> bool {
    let chars: Vec<(usize, &TextChar)> = claim
        .chars
        .keys()
        .map(|&index| (index, &page.chars[index]))
        // A math font's letter may be read as a line end, which has no box
        // to measure a gap from.
        .filter(|(_, ch)| ch.has_box())
        .collect();
    // An algorithm's comment mark, which it writes pointing the other way.
    if matches!(
        tex.trim(),
        "\\triangleleft" | "\\vartriangleleft" | "\\triangleright" | "\\vartriangleright"
    ) {
        return true;
    }
    footnote_mark(tex, &chars, page)
        || sign_as_subtraction(&chars)
        || (tex.starts_with("\\frac") && table_rule(&chars, page, claimed))
        || ((!display || tex.starts_with("\\frac")) && columns(&chars))
        || (display && cells(tex))
}

/// A table's row read as a display formula: many gaps, and none of the
/// punctuation that separates equations set side by side.
fn cells(tex: &str) -> bool {
    let gaps = tokens(tex)
        .filter(|token| matches!(token, Token::Command("quad" | "qquad")))
        .count();
    gaps >= 3 && !tex.contains(',') && !tex.contains("\\begin{")
}

/// A footnote's number read as an exponent: hyperref links it, and without
/// that it is a number raised on a number that a word runs into, "Grok-1³".
fn footnote_mark(tex: &str, chars: &[(usize, &TextChar)], page: &PageText) -> bool {
    let linked = chars.iter().any(|(_, ch)| {
        let (x, y) = ((ch.x0 + ch.x1) / 2., (ch.y0 + ch.y1) / 2.);
        page.links.iter().any(|link| {
            link.contains(x, y)
                && link
                    .name
                    .as_deref()
                    .is_some_and(|name| name.contains("footnote"))
        })
    });
    let digits = |text: &str| !text.is_empty() && text.chars().all(|ch| ch.is_ascii_digit());
    let raised = tex.split_once('^').is_some_and(|(base, mark)| {
        digits(base) && digits(mark.trim_start_matches('{').trim_end_matches('}'))
    });
    let glued = chars.first().is_some_and(|&(index, first)| {
        index > 0 && {
            let before = &page.chars[index - 1];
            (before.ch.is_alphabetic() || before.ch == '-')
                && first.x0 - before.x1 < 0.1 * first.size
        }
    });
    linked || (raised && glued)
}

/// "5.6 −.06", two numbers, read as one taken from the other: TeX spaces a
/// subtraction alike on both sides, and a sign touches its number.
fn sign_as_subtraction(chars: &[(usize, &TextChar)]) -> bool {
    let number = |ch: char| ch.is_ascii_digit() || ch == '.';
    chars.windows(3).any(|window| {
        let [(_, before), (_, sign), (_, after)] = [window[0], window[1], window[2]];
        matches!(sign.ch, '−' | '-')
            && number(before.ch)
            && number(after.ch)
            && (sign.x0 - before.x1) - (after.x0 - sign.x1) > 0.18 * sign.size
    })
}

/// A rule between two rows of a table read as a fraction's bar: text that is
/// no formula's stands beside the upper row and beside the lower one.
fn table_rule(chars: &[(usize, &TextChar)], page: &PageText, claimed: &HashSet<usize>) -> bool {
    let Some(&(_, first)) = chars.first() else {
        return false;
    };
    let size = first.size;
    let left = chars.iter().map(|(_, ch)| ch.x0).fold(f32::MAX, f32::min);
    let right = chars.iter().map(|(_, ch)| ch.x1).fold(f32::MIN, f32::max);
    let top = chars.iter().map(|(_, ch)| ch.base).fold(f32::MAX, f32::min);
    let bottom = chars.iter().map(|(_, ch)| ch.base).fold(f32::MIN, f32::max);
    if bottom - top < 0.8 * size {
        return false;
    }
    let beside = |base: f32| {
        page.chars.iter().enumerate().any(|(index, ch)| {
            !claimed.contains(&index)
                && !blank(ch)
                && (ch.base - base).abs() < 0.5
                && (ch.x1 < left && left - ch.x1 < 4. * size
                    || ch.x0 > right && ch.x0 - right < 4. * size)
        })
    };
    beside(top) && beside(bottom)
}

/// Cells of a table's row read as one formula: wider apart than TeX sets
/// anything within a line.
fn columns(chars: &[(usize, &TextChar)]) -> bool {
    chars.windows(2).any(|pair| {
        let (a, b) = (pair[0].1, pair[1].1);
        (a.base - b.base).abs() < 0.5 && b.x0 - a.x1 > 2. * a.size.max(b.size)
    })
}

/// One formula textglide found on a line, written or not.
struct Piece {
    read: Result<Sound, Claim>,
    display: bool,
    opens: bool,
    continues: bool,
}

impl Piece {
    fn claim(&self) -> &Claim {
        match &self.read {
            Ok(sound) => &sound.claim,
            Err(claim) => claim,
        }
    }

    /// Whether `next` is the rest of this formula, which a line break cut.
    fn goes_on(&self, next: &Self, page: &PageText) -> bool {
        if self.display || next.display || !(self.opens || next.continues) {
            return false;
        }
        let (Some(first), Some(second)) = (self.claim().span(), next.claim().span()) else {
            unreachable!("a piece holds characters");
        };
        let apart =
            first.end <= second.start && page.chars[first.end..second.start].iter().all(blank);
        apart && {
            let (last, next) = (&page.chars[first.end - 1], &page.chars[second.start]);
            next.base > last.base + 0.5 * last.size
        }
    }

    /// The two halves as one formula, written only if both could be.
    fn join(&mut self, next: Self) {
        self.opens = next.opens;
        let held = std::mem::replace(&mut self.read, Err(Claim::default()));
        self.read = match (held, next.read) {
            (Ok(mut a), Ok(b)) => {
                a.tex = format!("{} {}", a.tex, b.tex);
                a.claim.chars.extend(b.claim.chars);
                a.number.extend(b.number);
                Ok(a)
            }
            (a, b) => {
                let claim = |read: Result<Sound, Claim>| match read {
                    Ok(sound) => sound.claim,
                    Err(claim) => claim,
                };
                let mut joined = claim(a);
                joined.chars.extend(claim(b).chars);
                Err(joined)
            }
        };
    }
}

/// Puts the pieces in the page's order and makes one of each formula a line
/// break cut, before any is judged by what is selected.
fn joined(mut pieces: Vec<Piece>, page: &PageText) -> Vec<Piece> {
    pieces.sort_by_key(|piece| piece.claim().chars.keys().next().copied());
    let mut out: Vec<Piece> = Vec::new();
    for piece in pieces {
        match out.last_mut() {
            Some(held) if held.goes_on(&piece, page) => held.join(piece),
            _ => out.push(piece),
        }
    }
    out
}

/// The ink's box of a claim's characters.
fn bounds(claim: &Claim, page: &PageText) -> (f32, f32, f32, f32) {
    let held = claim.chars.keys().map(|&index| &page.chars[index]);
    held.filter(|ch| ch.has_box()).fold(
        (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
        |(x0, y0, x1, y1), ch| (x0.min(ch.x0), y0.min(ch.y0), x1.max(ch.x1), y1.max(ch.y1)),
    )
}

/// Makes one of the pieces left unread that stand inside one another, as a
/// sum's index does inside the sum.
fn nested(mut claims: Vec<Claim>, page: &PageText) -> Vec<Claim> {
    let holds = |outer: &Claim, inner: &Claim| {
        let (x0, y0, x1, y1) = bounds(outer, page);
        let (a, b, c, d) = bounds(inner, page);
        let (x, y) = ((a + c) / 2., (b + d) / 2.);
        x >= x0 && x <= x1 && y >= y0 && y <= y1
    };
    let mut at = 0;
    while at < claims.len() {
        let inside =
            (0..claims.len()).find(|&outer| outer != at && holds(&claims[outer], &claims[at]));
        match inside {
            Some(outer) => {
                let inner = claims.remove(at);
                let outer = outer - usize::from(outer > at);
                claims[outer].chars.extend(inner.chars);
                at = 0;
            }
            None => at += 1,
        }
    }
    claims
}

/// What a copy of `range` on a page writes, by the formulas found on it and,
/// before those, the ones its author's full text places on it.
pub(super) fn replacements(
    page: &PageText,
    range: &Range<usize>,
    found: &PageFormulas,
    author: Option<&AuthorText>,
) -> Replacements {
    let origins = Origins::of(page);
    let written = match author {
        Some(text) => author::place(page, text, &origins.signs(found)),
        None => Vec::new(),
    };
    let authored: HashSet<usize> = written
        .iter()
        .flat_map(|(sound, _)| sound.claim.chars.keys().copied())
        .collect();
    let mut taken = HashSet::new();
    // All are claimed before any is judged: what stands beside one may be
    // another formula's.
    let mut claims = Vec::new();
    for formula in &found.formulas {
        let mut claim = Claim::of(&formula.glyphs, &origins, &mut taken);
        claim.absorb(page, &mut taken);
        if !claim.chars.is_empty() {
            claims.push((formula, claim));
        }
    }
    let unsure: Vec<Claim> = found
        .unsure
        .iter()
        .map(|unsure| Claim::of(&unsure.glyphs, &origins, &mut taken))
        .filter(|claim| !claim.chars.is_empty())
        .collect();
    let mut pieces: Vec<Piece> = claims
        .into_iter()
        .map(|(formula, claim)| Piece {
            read: checked(formula, claim, page, &taken),
            display: formula.display,
            opens: formula.opens,
            continues: formula.continues,
        })
        .collect();
    pieces.extend(unsure.into_iter().map(|claim| Piece {
        read: Err(claim),
        display: false,
        opens: false,
        continues: false,
    }));
    let mut sound = Vec::new();
    let mut unsound = Vec::new();
    for piece in joined(pieces, page) {
        let display = piece.display;
        match piece.read {
            Ok(formula) => sound.push((formula, display)),
            Err(claim) => unsound.push(claim),
        }
    }
    // Where the author's formula is placed, what was read off the page there
    // gives way.
    let apart = |claim: &Claim| claim.chars.keys().all(|at| !authored.contains(at));
    sound.retain(|(sound, _)| apart(&sound.claim));
    unsound.retain(|claim| apart(claim));
    sound.extend(written);
    let unsound = nested(unsound, page);

    // Only a formula selected whole is replaced; its number may be left out.
    let whole = |claim: &Claim, number: &HashSet<usize>| {
        claim
            .chars
            .keys()
            .all(|index| range.contains(index) || number.contains(index))
    };
    let mut out = Replacements::default();
    for (Sound { tex, claim, number }, display) in sound {
        if !whole(&claim, &number) {
            continue;
        }
        let Some(span) = claim.span() else {
            continue;
        };
        let end = span.end.min(range.end);
        let Some(&first) = claim.chars.keys().find(|&&index| index >= range.start) else {
            continue;
        };
        out.drop.extend((first..end).filter(|index| {
            let ch = &page.chars[*index];
            claim.chars.contains_key(index) || blank(ch)
        }));
        // The number may stand outside the formula's characters.
        out.drop
            .extend(number.iter().copied().filter(|index| range.contains(index)));
        out.at.insert(first, marked(&tex, display));
        out.count += 1;
    }
    out.missed = unsound
        .iter()
        .filter(|claim| whole(claim, &HashSet::new()))
        .filter_map(Claim::span)
        .collect();
    out
}

/// "(4)", "(2.13)", "(7a)" or "(A.3)".
fn is_equation_number(word: impl Iterator<Item = char>) -> bool {
    let word: String = word.collect();
    let Some(label) = word
        .strip_prefix('(')
        .and_then(|word| word.strip_suffix(')'))
    else {
        return false;
    };
    let label = match label.split_once('.') {
        Some((letter, number)) if letter.len() == 1 && letter.starts_with(char::is_uppercase) => {
            number
        }
        _ => label,
    };
    let label = label
        .strip_suffix(|ch: char| ch.is_ascii_lowercase())
        .unwrap_or(label);
    label.split('.').count() <= 2
        && label
            .split('.')
            .all(|part| (1..=3).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests;
