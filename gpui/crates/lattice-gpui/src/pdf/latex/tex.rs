//! What a formula's TeX puts on the page, and whether it is only a formula.

use std::collections::BTreeMap;

use unicode_normalization::UnicodeNormalization as _;

use super::super::text::TextChar;

/// `tex` without its equation number, and the number: `\tag` is an error in
/// `$$ … $$`.
pub(super) fn without_tag(tex: &str) -> (String, Option<String>) {
    let Some(start) = tex.find("\\tag") else {
        return (tex.to_string(), None);
    };
    let rest = &tex[start + 4..];
    let rest = rest.strip_prefix('*').unwrap_or(rest);
    let Some(inner) = rest.strip_prefix('{') else {
        return (tex.to_string(), None);
    };
    let mut depth = 1;
    let end = inner.char_indices().find(|&(_, ch)| {
        depth += match ch {
            '{' => 1,
            '}' => -1,
            _ => 0,
        };
        depth == 0
    });
    let Some((end, _)) = end else {
        return (tex.to_string(), None);
    };
    let without = format!("{}{}", &tex[..start], &inner[end + 1..]);
    (without.trim().to_string(), Some(inner[..end].to_string()))
}

/// One piece of TeX.
pub(super) enum Token<'a> {
    Command(&'a str),
    Char(char),
}

pub(super) fn tokens(tex: &str) -> impl Iterator<Item = Token<'_>> {
    let mut rest = tex;
    std::iter::from_fn(move || {
        let mut chars = rest.chars();
        let ch = chars.next()?;
        if ch != '\\' {
            rest = chars.as_str();
            return Some(Token::Char(ch));
        }
        let after = chars.as_str();
        let mut end = after
            .find(|ch: char| !ch.is_ascii_alphabetic())
            .unwrap_or(after.len());
        // A command of one sign, as `\{` or `\\`.
        if end == 0 {
            end = after.chars().next().map_or(0, char::len_utf8);
        }
        rest = &after[end..];
        Some(Token::Command(&after[..end]))
    })
}

/// The letters a command puts on the page.
fn command_letters(name: &str) -> &str {
    match name {
        "arccos" | "arcsin" | "arctan" | "arg" | "cos" | "cosh" | "cot" | "coth" | "csc"
        | "deg" | "det" | "dim" | "exp" | "gcd" | "hom" | "inf" | "ker" | "lg" | "lim"
        | "liminf" | "limsup" | "ln" | "log" | "max" | "min" | "Pr" | "sec" | "sin" | "sinh"
        | "sup" | "tan" | "tanh" => name,
        "bmod" | "pmod" | "mod" => "mod",
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" | "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" | "vartheta" => "θ",
        "iota" => "ι",
        "kappa" | "varkappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" | "varpi" => "π",
        "rho" | "varrho" => "ρ",
        "sigma" => "σ",
        "varsigma" => "ς",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" | "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Upsilon" => "Υ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        "ell" => "l",
        "Re" => "R",
        "Im" => "I",
        _ => "",
    }
}

/// Whether `tex` puts on the page the letters and digits `shown` has, those
/// of each baseline in the order they stand. A glyph PDFium can only read as
/// a control code, from a font `engine/tex_fonts.rs` has no table for, is
/// taken for a Greek letter, and `tex` must have one for each.
pub(super) fn same_letters<'a>(tex: &str, shown: impl Iterator<Item = &'a TextChar>) -> bool {
    let shown: Vec<&TextChar> = shown.collect();
    // The checks below compare glyphs with each other, on the copy's own time,
    // where the helper's deadline does not reach, and a PDF may claim any
    // length for a formula. A longer one keeps the page's characters.
    if shown.len() > 512 || tex.len() > 8192 {
        return false;
    }
    let in_tex = letters_of_tex(tex);
    let mut written: BTreeMap<char, usize> = BTreeMap::new();
    for &(letter, _) in &in_tex {
        *written.entry(letter).or_insert(0) += 1;
    }
    for letter in letters_of(shown.iter().map(|ch| ch.ch)) {
        match written.get_mut(&letter) {
            Some(left) if *left > 0 => *left -= 1,
            _ => return false,
        }
    }
    written.retain(|_, left| *left > 0);
    let unreadable = shown.iter().filter(|ch| ch.ch.is_control()).count();
    written.keys().all(|letter| !letter.is_ascii())
        && written.values().sum::<usize>() == unreadable
        && in_order(&in_tex, &stacked_parts(tex), shown)
}

/// TeX writes a line from left to right, so what stands on one baseline
/// comes in `tex` in that order: "x = 21" is not "x = 12". A script set after
/// its letter is read with that letter's line, or "x_2 + g_1" would pass for
/// "x_1 + g_2"; the two scripts of a letter share one place, so each kind is
/// read by itself. A full-size glyph is never a script's, nor a small one a
/// letter only full size can set, or "x_1 = 21" would borrow its index's "1"
/// for the "x = 12" on the line. A script's glyph stands lowered or raised as
/// `tex` writes it, or "x_2^1" would pass for "x_1^2".
///
/// A small fraction's parts after an "a" pass for scripts of the "a", which
/// puts the two scripts of an "x" in one of them in one reading. Where that
/// refuses a formula with something stacked, they are read apart as well, and
/// then every pair must be found on the page the right way up, each script on
/// its letter: read apart, the lines no longer tell "x" over "x_1^2" from
/// "x_1" over "x^2".
fn in_order(in_tex: &[(char, Setting)], stacked: &[(Part, Part)], shown: Vec<&TextChar>) -> bool {
    let full = 0.85 * shown.iter().map(|ch| ch.size).fold(0., f32::max);
    let has = |script| in_tex.iter().any(|&(_, setting)| setting == script);
    // Where only one kind is written, none can pass for the other.
    let both = has(Setting::Sub) && has(Setting::Sup);
    // What a glyph is a script of, the nearest letter set larger, and how.
    let placed = |ch: &TextChar| {
        let away = |other: &&&TextChar| (ch.x0 - other.x1).abs() + (ch.base - other.base).abs();
        let of = *shown
            .iter()
            .filter(|other| {
                0.85 * other.size > ch.size && (other.ch.is_alphanumeric() || other.ch.is_control())
            })
            .min_by(|a, b| away(a).total_cmp(&away(b)))?;
        let lowered = (ch.base - of.base) / of.size;
        let script = if lowered > 0. {
            Setting::Sub
        } else {
            Setting::Sup
        };
        (lowered.abs() > 0.08).then_some((of, script))
    };
    // A script stands close to its letter's baseline; what is set farther off
    // is a limit under or over an operator, which follows no letter's line and
    // may be written `_` or `^` however it looks.
    let near = |low: &TextChar, high: &TextChar| (low.base - high.base).abs() <= 0.45 * high.size;
    // The letters a glyph set after its own letter hangs from, the one on the
    // line last. A limit under an operator and a fraction's parts hang from
    // none.
    let chain = |ch: &TextChar| {
        let first = placed(ch).filter(|&(of, _)| near(ch, of) && ch.x0 > (of.x0 + of.x1) / 2.);
        std::iter::successors(first, |&(of, _)| {
            placed(of).filter(|&(next, _)| near(of, next))
        })
        .collect::<Vec<_>>()
    };
    let chains: Vec<_> = shown.iter().map(|&ch| (ch, chain(ch))).collect();
    // What a glyph hangs from on the line and on which side, and, if it hangs
    // by way of another glyph, that glyph's side and its own on it.
    let glyphs: Vec<_> = chains
        .iter()
        .map(|(ch, chain)| {
            let hung = chain.last().map(|&(of, script)| {
                let inner = chain.iter().rev().nth(1).map(|&(_, inner)| inner);
                (of.base, script, inner)
            });
            (*ch, hung)
        })
        .collect();
    let in_turn = |mut line: Vec<&TextChar>| {
        line.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        let mut rest = in_tex.iter();
        line.iter().all(|ch| {
            let small = ch.size <= full;
            let stands = placed(ch).map(|(_, script)| script);
            letters_of(std::iter::once(ch.ch)).all(|letter| {
                rest.any(|&(written, setting)| {
                    written == letter
                        && match setting {
                            Setting::Full => !small,
                            Setting::Either => true,
                            script => small && stands.map_or(!both, |stands| stands == script),
                        }
                })
            })
        })
    };
    let mut apart: Vec<&TextChar> = glyphs
        .iter()
        .filter(|(_, hung)| hung.is_none())
        .map(|&(ch, _)| ch)
        .collect();
    apart.sort_by(|a, b| a.base.total_cmp(&b.base));
    // Each reading takes the inner scripts of one side, or `None` for both.
    let lines = |readings: &[Option<Setting>]| {
        apart.chunk_by(|a, b| b.base - a.base < 0.5).all(|line| {
            [Setting::Sub, Setting::Sup].into_iter().all(|kind| {
                readings.iter().all(|&reading| {
                    let hung = glyphs.iter().filter(|(_, hung)| {
                        hung.is_some_and(|(base, script, inner)| {
                            script == kind
                                && reading.zip(inner).is_none_or(|(one, inner)| one == inner)
                                && line.iter().any(|ch| (ch.base - base).abs() < 0.5)
                        })
                    });
                    in_turn(
                        line.iter()
                            .copied()
                            .chain(hung.map(|&(ch, _)| ch))
                            .collect(),
                    )
                })
            })
        })
    };
    // What is written with a line: its glyphs and the scripts of its letters,
    // as the runs set close together.
    let runs = |line: &[&TextChar]| {
        let on = |base: f32| line.iter().any(|ch| (ch.base - base).abs() < 0.5);
        let mut all: Vec<&TextChar> = chains
            .iter()
            .filter(|(ch, chain)| on(ch.base) || chain.iter().any(|(of, _)| on(of.base)))
            .map(|&(ch, _)| ch)
            .collect();
        all.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        let gap = 0.6 * line.iter().map(|ch| ch.size).fold(0., f32::max);
        let mut runs: Vec<(f32, f32, String)> = Vec::new();
        for ch in all {
            let letters = letters_of(std::iter::once(ch.ch));
            match runs.last_mut() {
                Some((_, right, read)) if ch.x0 - *right < gap => {
                    *right = right.max(ch.x1);
                    read.extend(letters);
                }
                _ => runs.push((ch.x0, ch.x1, letters.collect())),
            }
        }
        runs
    };
    // `part`, glyphs of one baseline, with the scripts hung from them.
    let scripted = |part: &[&TextChar]| {
        let in_part = |ch: &TextChar| part.iter().any(|&one| std::ptr::eq(one, ch));
        let mut read: Scripted = chains
            .iter()
            .filter_map(|(ch, chain)| {
                let script = if in_part(ch) {
                    None
                } else {
                    let &(on, _) = chain.iter().find(|&&(of, _)| in_part(of))?;
                    let on = letters_of(std::iter::once(on.ch)).next().unwrap_or(' ');
                    chain.first().map(|&(_, script)| (script, on))
                };
                Some(letters_of(std::iter::once(ch.ch)).map(move |letter| (letter, script)))
            })
            .flatten()
            .collect();
        read.sort_unstable();
        read
    };
    let script = |ch: &TextChar| both && ch.size <= full;
    let together = lines(&[None]);
    let apart_only =
        !together && !stacked.is_empty() && lines(&[Some(Setting::Sub), Some(Setting::Sup)]);
    (together || apart_only)
        && stacks_in_order(in_tex, stacked, &shown, runs, scripted, script, apart_only)
}

/// The letters of one part of what `tex` stacks, as `tex` writes them.
type Part = Vec<(char, Setting)>;

/// Letters in no order, each script with its side and the letter it is on.
type Scripted = Vec<(char, Option<(Setting, char)>)>;

/// Whether `part`'s letters come in `whole` in that order.
fn follows(part: &str, mut whole: impl Iterator<Item = char>) -> bool {
    part.chars()
        .all(|letter| whole.any(|other| other == letter))
}

/// What `tex` sets one over the other, the letters of each part.
fn stacked_parts(tex: &str) -> Vec<(Part, Part)> {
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
fn stacks_in_order(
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
    each_pair
        && stacked.iter().all(|(over, under)| {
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
                return !upside_down(&over_under, &top, &bottom);
            }
            let (top_sides, bottom_sides) =
                (without_letters(&top_sides), without_letters(&bottom_sides));
            let found: Vec<_> = scripted_over_under
                .iter()
                .map(|(over, under)| (without_letters(over), without_letters(under)))
                .collect();
            top_sides == bottom_sides || !upside_down(&found, &top_sides, &bottom_sides)
        })
}

/// Whether `found`, parts one over the other on the page, has `under` over
/// `over` and nowhere the right way up.
fn upside_down<T: PartialEq>(found: &[(T, T)], over: &T, under: &T) -> bool {
    let has = |top: &T, bottom: &T| found.iter().any(|(a, b)| a == top && b == bottom);
    has(under, over) && !has(over, under)
}

/// The sizes TeX may set a letter in, by what it is written inside.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Setting {
    Full,
    /// A fraction's part or an arrow's label: full size in a display, small
    /// in a line.
    Either,
    Sub,
    /// A superscript, or a root's index.
    Sup,
}

impl Setting {
    /// What holds for `inner` written inside `self`: the innermost script's
    /// side, and a fraction in a script is all script.
    fn around(self, inner: Self) -> Self {
        if inner > Self::Either {
            inner
        } else {
            self.max(inner)
        }
    }
}

/// How many of its arguments a command may set small.
fn small_arguments(name: &str) -> usize {
    match name {
        "frac" | "tfrac" | "dfrac" | "cfrac" | "binom" | "tbinom" | "dbinom" | "overset"
        | "underset" | "stackrel" => 2,
        "substack" | "xrightarrow" | "xleftarrow" => 1,
        _ => 0,
    }
}

/// The Latin and Greek letters and the digits among `chars`, however each
/// is drawn.
fn letters_of(chars: impl Iterator<Item = char>) -> impl Iterator<Item = char> {
    chars
        .flat_map(|ch| std::iter::once(ch).nfkd())
        .map(|ch| match ch {
            'ϵ' => 'ε',
            'ϕ' => 'φ',
            'ϑ' => 'θ',
            'ϰ' => 'κ',
            'ϖ' => 'π',
            'ϱ' => 'ρ',
            '∆' => 'Δ',
            ch => ch,
        })
        .filter(|&ch| ch.is_ascii_alphanumeric() || (('\u{391}'..='\u{3c9}').contains(&ch)))
}

/// The letters and digits `text` puts on the page, as `same_letters` counts
/// them.
pub(super) fn tex_letters(tex: &str) -> impl Iterator<Item = char> {
    letters_of_tex(tex).into_iter().map(|(letter, _)| letter)
}

/// The letters and digits `tex` puts on the page, in the order it writes them.
fn letters_of_tex(tex: &str) -> Vec<(char, Setting)> {
    let mut shown = Vec::new();
    let mut tokens = tokens(tex).peekable();
    // What the open groups are set in, and the arguments not yet begun, each
    // with the depth it was called at: what a group inside one argument sets
    // must not be taken for the next argument.
    let mut groups = vec![Setting::Full];
    let mut arguments: Vec<(Setting, usize)> = Vec::new();
    let take = |arguments: &mut Vec<(Setting, usize)>, depth: usize| {
        let own = arguments.pop_if(|&mut (_, at)| at == depth);
        own.map(|(setting, _)| setting)
    };
    // Between `\sqrt` and its index, and how deep that index's group is.
    let mut root = false;
    let mut index = None;
    while let Some(token) = tokens.next() {
        let inside = groups.last().copied().unwrap_or(Setting::Full);
        let setting = match token {
            Token::Char(ch) if ch.is_whitespace() => continue,
            Token::Char(mark @ ('^' | '_')) => {
                let script = if mark == '^' {
                    Setting::Sup
                } else {
                    Setting::Sub
                };
                arguments.push((script, groups.len()));
                continue;
            }
            Token::Char('{') => {
                root = false;
                let argument = take(&mut arguments, groups.len()).unwrap_or(inside);
                groups.push(inside.around(argument));
                continue;
            }
            Token::Char('[') if root => {
                root = false;
                groups.push(Setting::Sup);
                index = Some(groups.len());
                continue;
            }
            Token::Char(']') if index == Some(groups.len()) => {
                index = None;
                groups.pop();
                continue;
            }
            Token::Char('}') if groups.len() > 1 => {
                groups.pop();
                continue;
            }
            _ => inside,
        };
        root = false;
        match token {
            Token::Char(ch) => {
                let argument = take(&mut arguments, groups.len());
                let setting = setting.around(argument.unwrap_or(setting));
                shown.extend(letters_of(std::iter::once(ch)).map(|letter| (letter, setting)));
            }
            // An environment's name, and the columns of an array, are not
            // on the page.
            Token::Command(name @ ("begin" | "end")) => {
                let mut environment = String::new();
                for token in tokens.by_ref() {
                    match token {
                        Token::Char('{') => {}
                        Token::Char('}') | Token::Command(_) => break,
                        Token::Char(ch) => environment.push(ch),
                    }
                }
                if name == "begin"
                    && matches!(environment.as_str(), "array" | "alignedat")
                    && matches!(tokens.peek(), Some(Token::Char('{')))
                {
                    for token in tokens.by_ref() {
                        if matches!(token, Token::Char('}')) {
                            break;
                        }
                    }
                }
            }
            Token::Command(name) => {
                root = name == "sqrt";
                let small = small_arguments(name);
                let letters = command_letters(name);
                // A sign with no letters, `x^\top` say, is a script's whole
                // argument; a font's name before its group is not.
                let takes = !letters.is_empty()
                    || small > 0
                    || !matches!(tokens.peek(), Some(Token::Char('{')));
                let depth = groups.len();
                let argument = takes.then(|| take(&mut arguments, depth)).flatten();
                let setting = setting.around(argument.unwrap_or(setting));
                let own = (setting.around(Setting::Either), depth);
                arguments.extend(std::iter::repeat_n(own, small));
                shown.extend(letters_of(letters.chars()).map(|letter| (letter, setting)));
            }
        }
    }
    shown
}

/// Whether `tex` is only a formula. It comes from a file nobody vouches for
/// (a tagged PDF carries its own) and goes into the user's document, so only
/// commands known to set mathematics pass: `commands.txt` has those textglide
/// writes and the ordinary ones an author adds, none of which defines, reads
/// or writes anything. Nor may it break out of its dollars.
pub(super) fn is_safe(tex: &str) -> bool {
    const COMMANDS: &str = include_str!("commands.txt");
    // The commands of one sign: spaces, row ends and escaped characters.
    const SIGNS: &[&str] = &[
        " ", "\n", "!", "#", "$", "%", "&", ",", ":", ";", "\\", "_", "{", "|", "}",
    ];
    const ENVIRONMENTS: &[&str] = &[
        "Bmatrix",
        "Vmatrix",
        "aligned",
        "alignedat",
        "array",
        "bmatrix",
        "cases",
        "gathered",
        "matrix",
        "pmatrix",
        "smallmatrix",
        "split",
        "substack",
        "vmatrix",
    ];
    if tex.trim().is_empty() || tex.contains("^^") || tex.contains("\n\n") {
        return false;
    }
    // The environments, each closed by its own name, the last one first.
    let mut open = Vec::new();
    let (mut named, mut paired) = (0, true);
    for after in tex.split('\\').skip(1) {
        let name = |rest: &str| rest.split('}').next().unwrap_or_default().to_string();
        if let Some(rest) = after.strip_prefix("begin{") {
            open.push(name(rest));
            paired &= ENVIRONMENTS.contains(&name(rest).as_str());
        } else if let Some(rest) = after.strip_prefix("end{") {
            paired &= open.pop() == Some(name(rest));
        } else {
            continue;
        }
        named += 1;
    }
    let mut depth = 0_i32;
    let mut opened = 0;
    for token in tokens(tex) {
        match token {
            Token::Command(name) => {
                if !SIGNS.contains(&name) && !COMMANDS.split_whitespace().any(|one| one == name) {
                    return false;
                }
                opened += usize::from(matches!(name, "begin" | "end"));
            }
            Token::Char('{') => depth += 1,
            Token::Char('}') => depth -= 1,
            Token::Char('$' | '%' | '#') => return false,
            _ => {}
        }
        if depth < 0 {
            return false;
        }
    }
    // Each `\begin` and `\end` names its environment at once.
    depth == 0 && opened == named && paired && open.is_empty()
}
