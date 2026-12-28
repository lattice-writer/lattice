//! The authors and date a PDF's first page sets out under its title.
//!
//! A wrong name in a bibliography is worse than a missing one, and so is a
//! partial author list, so authors are read only when every line between the
//! title and the body is understood; anything else leaves them blank. The text
//! is read by position, not from the converted markdown, which reorders a
//! title block around figures and splits names off it.

use pdf_inspector::extractor::extract_text_with_positions_mem_pages;
use pdf_inspector::types::ItemType;
use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Byline {
    /// Every author, in page order, as plain text; empty when unsure.
    pub(super) authors: Vec<String>,
    pub(super) year: Option<String>,
}

/// One run of text on the page, `y` growing upwards.
#[derive(Debug, Clone)]
struct Run {
    x: f32,
    y: f32,
    width: f32,
    size: f32,
    bold: bool,
    text: String,
}

/// The byline of the PDF whose title is one of `titles`.
pub(super) fn first_page_byline(bytes: &[u8], titles: &[&str]) -> Byline {
    let first = [1].into_iter().collect();
    let Ok(items) = extract_text_with_positions_mem_pages(bytes, Some(&first)) else {
        return Byline::default();
    };
    let runs: Vec<Run> = items
        .into_iter()
        .filter(|item| item.page == 1 && matches!(item.item_type, ItemType::Text))
        .map(|item| Run {
            x: item.x,
            y: item.y,
            width: item.width,
            size: item.font_size,
            bold: item.is_bold,
            text: item.text,
        })
        .collect();
    byline(runs, titles)
}

/// Runs on one baseline that no wide gap separates.
struct Segment {
    text: String,
    bold: bool,
    /// A footnote or affiliation mark followed it.
    marked: bool,
}

struct Line {
    size: f32,
    segments: Vec<Segment>,
}

impl Line {
    fn text(&self) -> String {
        let parts: Vec<&str> = self.segments.iter().map(|segment| segment.text.as_str()).collect();
        parts.join(" ").trim().to_string()
    }

    /// Authors are set in one style; an affiliation of the same words is not.
    fn style(&self) -> (i32, bool) {
        (self.size.round() as i32, self.segments.first().is_some_and(|segment| segment.bold))
    }
}

fn lines(mut runs: Vec<Run>) -> Vec<Line> {
    // The arXiv stamp runs up the margin, across whatever lines it passes.
    runs.retain(|run| {
        !run.text.trim().is_empty() && run.size > 0.0 && !run.text.starts_with("arXiv:")
    });
    // Large runs first, so a raised mark joins the line it annotates.
    runs.sort_by(|a, b| b.size.total_cmp(&a.size));
    let mut grouped: Vec<(f32, f32, Vec<Run>)> = Vec::new();
    for run in runs {
        match grouped.iter_mut().find(|(y, size, _)| (*y - run.y).abs() < 0.6 * *size) {
            Some((_, _, line)) => line.push(run),
            None => grouped.push((run.y, run.size, vec![run])),
        }
    }
    grouped.sort_by(|a, b| b.0.total_cmp(&a.0));
    grouped
        .into_iter()
        .filter_map(|(_, size, mut runs)| {
            runs.sort_by(|a, b| a.x.total_cmp(&b.x));
            let mut segments: Vec<Segment> = Vec::new();
            let mut end: Option<f32> = None;
            for run in runs {
                if run.size < 0.85 * size {
                    if let Some(segment) = segments.last_mut() {
                        segment.marked = true;
                        end = None;
                    }
                    continue;
                }
                let gap = end.map(|end| run.x - end);
                match segments.last_mut().zip(gap).filter(|(_, gap)| *gap <= 0.8 * size) {
                    Some((segment, gap)) => {
                        if gap > 0.15 * size {
                            segment.text.push(' ');
                        }
                        segment.text.push_str(&run.text);
                    }
                    None => segments.push(Segment {
                        text: run.text.clone(),
                        bold: run.bold,
                        marked: false,
                    }),
                }
                end = Some(run.x + run.width);
            }
            (!segments.is_empty()).then_some(Line { size, segments })
        })
        .collect()
}

fn letters(value: &str) -> String {
    value.chars().filter(|ch| ch.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The first and last line of the title, near the top of the page.
fn title_lines(lines: &[Line], titles: &[&str]) -> Option<(usize, usize)> {
    titles.iter().map(|title| letters(title)).filter(|title| !title.is_empty()).find_map(|title| {
        (0..lines.len().min(12)).find_map(|start| {
            let mut read = String::new();
            for (end, line) in lines.iter().enumerate().skip(start).take(4) {
                read.push_str(&letters(&line.text()));
                if read == title {
                    return Some((start, end));
                }
                if !title.starts_with(&read) {
                    break;
                }
            }
            None
        })
    })
}

/// The year of a line that is a date and nothing else: a "Received" or
/// "Revised" date, or one inside a sentence, is not the publication date.
fn date_year(text: &str) -> Option<String> {
    static DATE: LazyLock<Regex> = LazyLock::new(|| {
        let month = r"(?:january|february|march|april|may|june|july|august|september|october|november|december|jan|feb|mar|apr|jun|jul|aug|sept|sep|oct|nov|dec)\.?";
        let day = r"\d{1,2}(?:st|nd|rd|th)?";
        Regex::new(&format!(
            r"(?i)^(?:(?:date|published)\s*:\s*)?(?:{month}\s*(?:{day}\s*,?\s*)?((?:19|20)\d\d)|{day}\s+{month},?\s*((?:19|20)\d\d)|((?:19|20)\d\d)-\d\d-\d\d)$"
        ))
        .unwrap()
    });
    let found = DATE.captures(text.trim())?;
    found.iter().skip(1).flatten().next().map(|year| year.as_str().to_string())
}

/// Words that name an institution rather than a person.
const ORGANISATION: &str = "university universite université universidad universität institute institut department dept school college faculty laboratory laboratories lab labs center centre research inc ltd llc corporation corp company academy hospital foundation group ai technologies technology science sciences engineering google microsoft meta openai deepmind anthropic nvidia apple amazon brain team";

/// Words of subtitles and running heads that read like a capitalised name.
const NOT_A_NAME: &str = "report technical preprint draft version paper white working abstract introduction contents proceedings conference journal workshop review survey article letter note notes guide overview system card model models learning language data network networks neural deep large towards scaling laws efficient open foundation published updated preliminary";

fn listed(list: &str, word: &str) -> bool {
    let word = word.to_lowercase();
    list.split_whitespace().any(|listed| listed == word)
}

fn names_an_organisation(text: &str) -> bool {
    text.split(|ch: char| !ch.is_alphabetic()).any(|word| listed(ORGANISATION, word))
}

fn is_person(name: &str) -> bool {
    const PARTICLES: &str = "de del der den van von da di dos la le las el al bin ibn";
    let words: Vec<&str> = name.split_whitespace().collect();
    (2..=5).contains(&words.len())
        && words.iter().all(|word| {
            listed(PARTICLES, word)
                || (word.starts_with(char::is_uppercase)
                    && word.chars().all(|ch| ch.is_alphabetic() || ".-'’".contains(ch))
                    // An acronym, not a name.
                    && !(word.chars().count() > 2 && word.chars().all(char::is_uppercase))
                    && !listed(ORGANISATION, word.trim_matches('.'))
                    && !listed(NOT_A_NAME, word.trim_matches('.')))
        })
        && words
            .last()
            .is_some_and(|last| last.chars().filter(|ch| ch.is_alphabetic()).count() >= 2)
}

struct Names {
    names: Vec<String>,
    marked: bool,
    /// The line itself separates two or more names.
    list: bool,
    style: (i32, bool),
}

/// The names of a line that holds nothing but people's names.
fn names(line: &Line) -> Option<Names> {
    static SEPARATOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r",|;|&|·|•|\band\b").unwrap());
    let is_mark = |ch: char| ch.is_numeric() || "*∗†‡§¶★⋆♠♣♦♥✉".contains(ch);
    let mut found = Names { names: Vec::new(), marked: false, list: false, style: line.style() };
    for segment in &line.segments {
        let before = found.names.len();
        for part in SEPARATOR.split(&segment.text) {
            let part = part.trim();
            let name = part.trim_matches(|ch: char| is_mark(ch) || ch == ' ');
            found.marked |= part.ends_with(is_mark);
            if name.is_empty() {
                continue;
            }
            if !is_person(name) {
                return None;
            }
            found.names.push(name.to_string());
        }
        found.marked |= segment.marked;
        found.list |= found.names.len() - before >= 2;
    }
    (!found.names.is_empty()).then_some(found)
}

/// Running text, where the title block has ended.
fn is_prose(line: &Line) -> bool {
    line.segments.iter().any(|segment| {
        let words: Vec<&str> = segment.text.split_whitespace().collect();
        // Some PDFs store a whole line of prose without its spaces.
        words.iter().any(|word| word.len() > 30 && word.chars().all(char::is_alphabetic))
            || (words.len() >= 6
                && words.iter().filter(|word| word.starts_with(char::is_lowercase)).count() >= 3)
    })
}

fn byline(runs: Vec<Run>, titles: &[&str]) -> Byline {
    static BODY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(abstract\b|1\.?\s*introduction\b|introduction$|contents$)").unwrap()
    });
    static FOOTNOTE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)equal(ly)? (technical )?(contribut|advis)|corresponding author").unwrap()
    });
    let lines = lines(runs);
    let Some((start, end)) = title_lines(&lines, titles) else {
        return Byline::default();
    };
    let mut year = lines[..start]
        .iter()
        .flat_map(|line| &line.segments)
        .find_map(|segment| date_year(&segment.text));
    let mut rows: Vec<Names> = Vec::new();
    let mut team = None;
    // An affiliation or address under the names says they are authors.
    let mut affiliated = false;
    let mut understood = true;
    let mut reached_body = false;
    for line in lines[end + 1..].iter().take(40) {
        let text = line.text();
        if let Some(found) = date_year(&text) {
            year = Some(found);
            continue;
        }
        if BODY.is_match(&text) {
            reached_body = true;
            break;
        }
        if text.contains('@') || text.contains("://") || text.starts_with("github.com") {
            affiliated |= !rows.is_empty();
            continue;
        }
        if FOOTNOTE.is_match(&text) {
            continue;
        }
        let words: Vec<&str> = text.split_whitespace().collect();
        if rows.is_empty()
            && words.len() <= 3
            && words.last() == Some(&"Team")
            && words.iter().all(|word| word.starts_with(char::is_uppercase))
        {
            team = Some(text);
            continue;
        }
        let organisation = names_an_organisation(&text);
        if let Some(row) = names(line).filter(|_| !organisation) {
            understood &= rows.first().is_none_or(|first| first.style == row.style);
            rows.push(row);
        } else if organisation && words.len() <= 20 {
            affiliated |= !rows.is_empty();
        } else if is_prose(line) {
            reached_body = true;
            break;
        } else {
            // Stray figure labels and marks are not words.
            let has_word = text
                .chars()
                .zip(text.chars().skip(1))
                .any(|(a, b)| a.is_alphabetic() && b.is_alphabetic());
            understood &= !has_word;
        }
    }
    let mut authors = Vec::new();
    if understood && reached_body {
        if let Some(team) = team.as_ref().filter(|_| rows.is_empty()) {
            authors.push(team.clone());
        } else if team.is_none() {
            // Several rows are one author list only when the page says so:
            // otherwise the second may be an affiliation that reads as a name.
            let one_list = rows.len() == 1
                || rows.iter().all(|row| row.marked)
                || rows.iter().all(|row| row.list);
            let count: usize = rows.iter().map(|row| row.names.len()).sum();
            let evidence =
                rows.iter().any(|row| row.marked) || affiliated || (year.is_some() && count >= 2);
            if one_list && evidence {
                authors = rows.into_iter().flat_map(|row| row.names).collect();
            }
        }
    }
    Byline { authors, year }
}

#[cfg(test)]
mod tests;
