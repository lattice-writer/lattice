//! What `tex` sets one over the other, and whether the page has each pair that
//! way up.

use super::{Setting, Token, letters_of, letters_of_tex, tokens};
use crate::pdf::text::TextChar;

/// The letters of one part of what `tex` stacks, as `tex` writes them.
pub(super) type Part = Vec<(char, Setting)>;

/// Letters in no order, each script with its side and the letter it is on.
pub(super) type Scripted = Vec<(char, Option<(Setting, char)>)>;

/// Whether `part`'s letters come in `whole` in that order.
fn follows(part: &str, mut whole: impl Iterator<Item = char>) -> bool {
    part.chars()
        .all(|letter| whole.any(|other| other == letter))
}

/// What `tex` sets one over the other, the letters of each part.
pub(super) fn stacked_parts(tex: &str) -> Vec<(Part, Part)> {
    let tokens: Vec<Token> = tokens(tex).collect();
    let mut parts = Vec::new();
    for (at, token) in tokens.iter().enumerate() {
        if let Token::Command(
            "frac" | "dfrac" | "tfrac" | "cfrac" | "binom" | "dbinom" | "tbinom" | "overset"
            | "stackrel",
        ) = token
        {
            let mut rest = tokens[at + 1..].iter();
            let mut argument = || {
                let mut source = String::new();
                let mut depth = 0_i32;
                for token in rest.by_ref() {
                    match token {
                        Token::Command(name) => {
                            source.push('\\');
                            source.push_str(name);
                        }
                        Token::Char(ch) => {
                            depth += i32::from(*ch == '{') - i32::from(*ch == '}');
                            source.push(*ch);
                        }
                    }
                    if depth <= 0 && !source.trim().is_empty() {
                        break;
                    }
                }
                letters_of_tex(&source)
            };
            let over = argument();
            parts.push((over, argument()));
        }
    }
    parts
}

/// The glyphs of `line` that reach between `left` and `right`, as they stand.
fn within<'a>(line: &[&'a TextChar], left: f32, right: f32) -> Vec<&'a TextChar> {
    let mut part: Vec<&TextChar> = line
        .iter()
        .copied()
        .filter(|ch| ch.x0 < right && ch.x1 > left)
        .collect();
    part.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    part
}

/// What stands over something else comes before it in `tex`, as a numerator
/// before its denominator: each line by itself reads the same with the two
/// swapped. A letter's two scripts stand in either order. What would be one
/// of `stacked`'s pairs the other way up is taken for that, whatever else in
/// the formula has its letters. Parts with the same letters, as "x_2" and
/// "x^2", are told apart by the side their scripts stand on. Where `upright`
/// is asked, finding no pair upside down is not enough: each must be found the
/// right way up, with its scripts, and be a pair that shows which way that is.
pub(super) fn stacks_in_order(
    in_tex: &[(char, Setting)],
    stacked: &[(Part, Part)],
    shown: &[&TextChar],
    runs: impl Fn(&[&TextChar]) -> Vec<(f32, f32, String)>,
    scripted: impl Fn(&[&TextChar]) -> Scripted,
    script: impl Fn(&TextChar) -> bool,
    upright: bool,
) -> bool {
    let mut shown = shown.to_vec();
    shown.sort_by(|a, b| a.base.total_cmp(&b.base));
    let lines: Vec<&[&TextChar]> = shown.chunk_by(|a, b| b.base - a.base < 0.5).collect();
    let runs: Vec<_> = lines.iter().map(|line| runs(line)).collect();
    let letters = |part: &Part| part.iter().map(|&(letter, _)| letter).collect::<String>();
    // In any order: a letter's two scripts stand one over the other.
    let sorted = |text: &str| {
        let mut letters: Vec<char> = text.chars().collect();
        letters.sort_unstable();
        letters
    };
    let reaching = |line: usize, left: f32, right: f32| {
        runs[line]
            .iter()
            .filter(move |run| run.0 < right && run.1 > left)
    };
    // What the runs that reach between `left` and `right` read.
    let whole = |line: usize, left: f32, right: f32| {
        sorted(
            &reaching(line, left, right)
                .map(|run| run.2.as_str())
                .collect::<String>(),
        )
    };
    // The same runs, with the side each script stands on. Their whole width,
    // since a sign spaced apart can split a part into two spans.
    let whole_scripted = |line: usize, left: f32, right: f32| {
        let (left, right) = reaching(line, left, right)
            .fold((left, right), |(left, right), run| {
                (left.min(run.0), right.max(run.1))
            });
        scripted(&within(lines[line], left, right))
    };
    // The whole parts found one over the other, anywhere in the formula.
    let mut over_under: Vec<(Vec<char>, Vec<char>)> = Vec::new();
    let mut scripted_over_under: Vec<(Scripted, Scripted)> = Vec::new();
    // A fraction's parts are centred on each other, so a narrow part need not
    // stand over half of any one glyph of a wide one: "x" over "x_{12}". Such
    // pairs, whole part over whole part, only ever refuse, since two rows of an
    // alignment can be centred by chance and spell a part the page has not.
    let mut centred: Vec<(Vec<char>, Vec<char>)> = Vec::new();
    let mut scripted_centred: Vec<(Scripted, Scripted)> = Vec::new();
    // Which letter a script is on is left out where a pair is looked for upside
    // down: a page whose scripts hang otherwise than `tex` writes would hide it.
    let without_letters = |part: &Scripted| {
        part.iter()
            .map(|&(letter, script)| (letter, script.map(|(side, _)| side)))
            .collect::<Vec<_>>()
    };
    let each_pair = lines.iter().enumerate().all(|(at, upper)| {
        (at + 1..lines.len()).all(|below| {
            let lower = lines[below];
            // Where a glyph of one stands right over a glyph of the other,
            // with none between them.
            let mut spans: Vec<(f32, f32, f32)> = Vec::new();
            for over in upper.iter() {
                for under in lower.iter() {
                    let (left, right) = (over.x0.max(under.x0), over.x1.min(under.x1));
                    let width = (over.x1 - over.x0).min(under.x1 - under.x0);
                    let size = over.size.min(under.size);
                    if right - left > 0.5 * width
                        && under.base - over.base > 0.8 * size
                        && !shown.iter().any(|ch| {
                            ch.base > over.base + 0.5
                                && ch.base < under.base - 0.5
                                && ch.x0 < right
                                && ch.x1 > left
                        })
                    {
                        spans.push((over.x0.min(under.x0), over.x1.max(under.x1), size));
                    }
                }
            }
            // Glyphs set close together are one part, so that "12" over "21"
            // is read as "1221".
            spans.sort_by(|a, b| a.0.total_cmp(&b.0));
            spans.dedup_by(|next, last| {
                let close = next.0 - last.1 < 0.6 * last.2;
                if close {
                    last.1 = last.1.max(next.1);
                }
                close
            });
            over_under.extend(
                spans
                    .iter()
                    .map(|&(left, right, _)| (whole(at, left, right), whole(below, left, right))),
            );
            scripted_over_under.extend(spans.iter().map(|&(left, right, _)| {
                (
                    whole_scripted(at, left, right),
                    whole_scripted(below, left, right),
                )
            }));
            let size = |line: &[&TextChar]| line.iter().map(|ch| ch.size).fold(0., f32::max);
            let size = size(upper).min(size(lower));
            let apart = lower[0].base - upper[0].base;
            // Farther apart than a fraction's parts are two rows.
            if apart > 0.8 * size && apart < 2.5 * size {
                for over in &runs[at] {
                    for under in &runs[below] {
                        if (over.0 + over.1 - under.0 - under.1).abs() < 0.5 * size {
                            centred
                                .push((whole(at, over.0, over.1), whole(below, under.0, under.1)));
                            scripted_centred.push((
                                whole_scripted(at, over.0, over.1),
                                whole_scripted(below, under.0, under.1),
                            ));
                        }
                    }
                }
            }
            spans.iter().all(|&(left, right, _)| {
                let (upper, lower) = (within(upper, left, right), within(lower, left, right));
                let read = |part: &[&TextChar]| {
                    letters_of(part.iter().map(|ch| ch.ch)).collect::<String>()
                };
                let (top, bottom) = (read(&upper), read(&lower));
                let swapped = top != bottom
                    && !top.is_empty()
                    && !bottom.is_empty()
                    && stacked
                        .iter()
                        .any(|(over, under)| top == letters(under) && bottom == letters(over));
                let part = [upper, lower].concat();
                !swapped
                    && (part.iter().all(|ch| script(ch))
                        || follows(&(top + &bottom), in_tex.iter().map(|&(letter, _)| letter)))
            })
        })
    });
    // A line's letters alone leave their scripts out, so that "x_1" over "x_2"
    // reads "x" over "x" either way up: each of `stacked`'s pairs is looked for
    // with its scripts too. One also found the right way up is not the wrong
    // way round, since the rows of an alignment can spell it across two
    // formulas.
    let all_stacked = |over_under: &[(Vec<char>, Vec<char>)],
                       scripted_over_under: &[(Scripted, Scripted)]| {
        stacked.iter().all(|(over, under)| {
            let sides = |part: &Part| {
                let mut on = ' ';
                let mut read: Scripted = part
                    .iter()
                    .map(|&(letter, setting)| {
                        if matches!(setting, Setting::Sub | Setting::Sup) {
                            (letter, Some((setting, on)))
                        } else {
                            on = letter;
                            (letter, None)
                        }
                    })
                    .collect();
                read.sort_unstable();
                read
            };
            let (top_sides, bottom_sides) = (sides(over), sides(under));
            if over.is_empty() || under.is_empty() {
                return !upright;
            }
            if upright {
                return top_sides != bottom_sides
                    && scripted_over_under.contains(&(top_sides.clone(), bottom_sides.clone()))
                    && !scripted_over_under.contains(&(bottom_sides, top_sides));
            }
            let (top, bottom) = (sorted(&letters(over)), sorted(&letters(under)));
            if top != bottom {
                return !upside_down(over_under, &top, &bottom);
            }
            let (top_sides, bottom_sides) =
                (without_letters(&top_sides), without_letters(&bottom_sides));
            let found: Vec<_> = scripted_over_under
                .iter()
                .map(|(over, under)| (without_letters(over), without_letters(under)))
                .collect();
            top_sides == bottom_sides || !upside_down(&found, &top_sides, &bottom_sides)
        })
    };
    if !each_pair || !all_stacked(&over_under, &scripted_over_under) {
        return false;
    }
    over_under.extend(centred);
    scripted_over_under.extend(scripted_centred);
    all_stacked(&over_under, &scripted_over_under)
}

/// Whether `found`, parts one over the other on the page, has `under` over
/// `over` and nowhere the right way up.
fn upside_down<T: PartialEq>(found: &[(T, T)], over: &T, under: &T) -> bool {
    let has = |top: &T, bottom: &T| found.iter().any(|(a, b)| a == top && b == bottom);
    has(under, over) && !has(over, under)
}
