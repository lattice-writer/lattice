//! Which of a page's words are which of the full text's.

use std::collections::HashMap;

/// Words in a row that must be found once in each to be taken as the same
/// place.
const SEED: usize = 4;
/// Words between two placed ones that are still compared one by one.
const BETWEEN: usize = 200;
/// How far past a placed word the next few are looked for, and how many, where
/// the places found do not bound them: a footnote's words between formulas.
const BESIDE: (usize, usize) = (60, 12);

/// Where each run of `SEED` words stands, `None` for one found again.
fn runs<'a>(words: &'a [&'a str]) -> HashMap<&'a [&'a str], Option<usize>> {
    let mut runs = HashMap::new();
    for (at, run) in words.windows(SEED).enumerate() {
        runs.entry(run)
            .and_modify(|held| *held = None)
            .or_insert(Some(at));
    }
    runs
}

/// For each word of the text, the page's word it is, if the page has it.
///
/// A page's order is not the text's where a footnote or a float stands, so
/// each place found is kept by itself; only the words between two places that
/// agree on the order are compared one by one.
pub(super) fn aligned(text: &[&str], page: &[&str]) -> Vec<Option<usize>> {
    let mut found = vec![None; text.len()];
    let mut held = vec![false; page.len()];
    let in_page = runs(page);
    let in_text = runs(text);
    let mut seeds: Vec<(usize, usize)> = in_page
        .iter()
        .filter_map(|(run, at)| Some(((*in_text.get(run)?)?, (*at)?)))
        .collect();
    seeds.sort_unstable();
    for (mut from, mut to) in seeds {
        if found[from].is_some() || held[to] {
            continue;
        }
        while from > 0 && to > 0 && found[from - 1].is_none() && !held[to - 1] {
            if text[from - 1] != page[to - 1] {
                break;
            }
            (from, to) = (from - 1, to - 1);
        }
        while from < text.len() && to < page.len() && found[from].is_none() && !held[to] {
            if text[from] != page[to] {
                break;
            }
            found[from] = Some(to);
            held[to] = true;
            (from, to) = (from + 1, to + 1);
        }
    }
    let placed: Vec<(usize, usize)> = found
        .iter()
        .enumerate()
        .filter_map(|(from, to)| Some((from, (*to)?)))
        .collect();
    for pair in placed.windows(2) {
        let [(a, x), (b, y)] = [pair[0], pair[1]];
        if x < y && b - a - 1 <= BETWEEN && y - x - 1 <= BETWEEN {
            let free: Vec<usize> = (x + 1..y).filter(|&at| !held[at]).collect();
            let from: Vec<usize> = (a + 1..b).collect();
            place(&mut found, &mut held, text, &from, &free, page);
        }
    }
    for (a, x) in placed.clone() {
        // Onwards from this word, then back from it.
        let onwards: Vec<usize> = (a + 1..text.len())
            .take(BESIDE.1)
            .take_while(|&from| found[from].is_none())
            .collect();
        let free: Vec<usize> = (x + 1..page.len())
            .take(BESIDE.0)
            .filter(|&at| !held[at])
            .collect();
        place(&mut found, &mut held, text, &onwards, &free, page);
        let mut back: Vec<usize> = (0..a)
            .rev()
            .take(BESIDE.1)
            .take_while(|&from| found[from].is_none())
            .collect();
        back.reverse();
        let free: Vec<usize> = (x.saturating_sub(BESIDE.0)..x)
            .filter(|&at| !held[at])
            .collect();
        place(&mut found, &mut held, text, &back, &free, page);
    }
    found
}

/// Places the text's words `from` among the page's `free` ones.
fn place(
    found: &mut [Option<usize>],
    held: &mut [bool],
    text: &[&str],
    from: &[usize],
    free: &[usize],
    page: &[&str],
) {
    let words: Vec<&str> = from.iter().map(|&at| text[at]).collect();
    for (word, to) in common(&words, free, page) {
        found[from[word]] = Some(to);
        held[to] = true;
    }
}

/// A longest common run of words, in order, of `text` and the `free` words of
/// `page`.
fn common(text: &[&str], free: &[usize], page: &[&str]) -> Vec<(usize, usize)> {
    let width = free.len() + 1;
    let mut length = vec![0_u16; (text.len() + 1) * width];
    for i in (0..text.len()).rev() {
        for j in (0..free.len()).rev() {
            length[i * width + j] = if text[i] == page[free[j]] {
                length[(i + 1) * width + j + 1] + 1
            } else {
                length[(i + 1) * width + j].max(length[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < text.len() && j < free.len() {
        if text[i] == page[free[j]] {
            out.push((i, free[j]));
            (i, j) = (i + 1, j + 1);
        } else if length[(i + 1) * width + j] >= length[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}
