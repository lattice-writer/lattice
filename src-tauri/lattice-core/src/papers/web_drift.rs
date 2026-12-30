//! Whether a new reading of a page is the article that was stored.
//!
//! The stored Markdown glues formula drawings into its sentences and the new
//! one writes TeX, so paragraphs are compared by runs of their letters with
//! the markup and the formulas taken out.

use regex::Regex;
use std::sync::LazyLock;

/// Letters compared at a time.
const RUN: usize = 10;
/// A shorter paragraph says too little to be recognised.
const SHORTEST: usize = 60;
/// This much stored text gone in one stretch is a section, or a language,
/// that the page no longer has.
const LARGEST_LOSS: usize = 1500;

static MARKUP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)\$\$.*?\$\$|\$[^$\n]*\$|\]\([^)]*\)|\[\^\d+\]|<[^>]*>|https?://\S+").unwrap()
});

fn letters(text: &str) -> Vec<char> {
    MARKUP
        .replace_all(text, "")
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn body(markdown: &str) -> &str {
    let rest = markdown.strip_prefix("---\n").and_then(|rest| rest.split_once("\n---\n"));
    rest.map_or(markdown, |(_, body)| body)
}

/// Whether at least `percent` of the runs of `paragraph` are in `text`.
fn found(paragraph: &[char], text: &str, percent: usize) -> bool {
    let runs: Vec<String> =
        paragraph.as_chunks::<RUN>().0.iter().map(|run| run.iter().collect()).collect();
    let present = runs.iter().filter(|run| text.contains(run.as_str())).count();
    present * 100 >= runs.len() * percent
}

pub(super) fn same_article(old: &str, new: &str) -> bool {
    let (old, new) = (body(old), body(new));
    let stored: String = letters(old).into_iter().collect();
    let fresh: String = letters(new).into_iter().collect();
    let article = new.split("\n## References\n").next().unwrap_or(new);
    let prose: Vec<Vec<char>> = article
        .split("\n\n")
        .filter(|p| !p.starts_with(['#', '!', '|', '<', '$', '[', '`', '>']))
        .map(letters)
        .filter(|letters| letters.len() >= SHORTEST)
        .collect();
    let kept = prose.iter().filter(|p| found(p, &stored, 60)).count();
    if prose.is_empty() || kept * 100 < prose.len() * 95 {
        return false;
    }
    let mut lost = 0;
    for paragraph in old.split("\n\n").map(letters).filter(|p| p.len() >= SHORTEST) {
        lost = if found(&paragraph, &fresh, 40) { 0 } else { lost + paragraph.len() };
        if lost >= LARGEST_LOSS {
            return false;
        }
    }
    true
}
