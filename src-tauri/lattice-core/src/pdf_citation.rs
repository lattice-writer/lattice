//! What a citation link in a PDF cites, read from the pages alone: the one
//! entry of the reference list the link lands on, and the library's paper
//! that entry names. A PDF from elsewhere has no bibliography to look its
//! keys up in, and its `cite.KEY` names are its authors' own, so nothing here
//! takes a key.
//!
//! Both answers are refused when unsure: an entry is kept only when it agrees
//! with what the link prints (its number, label, or author and year), and a
//! paper only when an identifier, or the title with the first author, names
//! one and only one. A paper the library lacks is added from what
//! [`add_seed`] reads off its entry.

use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization as _;

use crate::bib_document::{bib_text_to_plain, first_surname};
use crate::papers::{arxiv_base_id, PaperSummary};
use crate::project::normalize_doi;

/// One character of a page and its box, in points from the page's top-left
/// corner. Line ends and generated spaces may have an empty box.
#[derive(Clone, Copy, Debug)]
pub struct Glyph {
    pub ch: char,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Glyph {
    fn visible(&self) -> bool {
        !self.ch.is_whitespace() && self.x1 > self.x0 && self.y1 > self.y0
    }
}

/// A page's characters in the reader's reading order, and its size.
#[derive(Clone, Copy)]
pub struct PageGlyphs<'a> {
    pub glyphs: &'a [Glyph],
    pub width: f32,
    pub height: f32,
}

/// Where a citation link lands on the first of the pages given. Either
/// coordinate may be left open by the file; without a height the entry is
/// found by what the link prints.
#[derive(Clone, Copy, Debug)]
pub struct Landing {
    pub x: Option<f32>,
    pub y: Option<f32>,
}

/// Another citation's landing point: the page (an index into the pages
/// given) and the point, where the entry before it ends.
#[derive(Clone, Copy, Debug)]
pub struct Stop {
    pub page: usize,
    pub x: f32,
    pub y: f32,
}

/// What a citation link prints, which its entry has to agree with.
#[derive(Debug, PartialEq)]
enum Mark {
    Number(u32),
    Label(String),
    AuthorYear { surname: String, year: String },
}

/// No entry is longer: a list of a hundred authors still fits.
const MAX_LINES: usize = 60;
/// Running heads and page numbers stand this close to a page's top or bottom,
/// as a share of its height; body text does not.
const MARGIN: f32 = 0.075;

/// The entry of the reference list that the link over `link` (`x0, y0, x1,
/// y1` on `source`) cites. `pages` are the page it lands on and the one after,
/// where an entry may run on. `None` when no single entry agrees with what
/// the link prints.
pub fn cited_entry(
    source: &[Glyph], link: (f32, f32, f32, f32), pages: &[PageGlyphs], to: Landing, stops: &[Stop],
) -> Option<String> {
    let mark = printed_mark(source, link)?;
    let list = List::new(pages, stops);
    if let Some(y) = to.y {
        let landed = list.at(to.x, y);
        if let Some(entry) =
            landed.map(|start| list.entry(start)).filter(|entry| agrees(entry, &mark))
        {
            return Some(entry);
        }
    }
    // The link lands on the page alone, or beside another entry: the one
    // entry starting there that agrees, if only one does.
    let mut found = list.starts().map(|start| list.entry(start)).filter(|e| agrees(e, &mark));
    let entry = found.next()?;
    found.next().is_none().then_some(entry)
}

// ---- What the link prints ----------------------------------------------

/// The link's own characters, or, when those are only a year or a name, the
/// "Author, year" they stand in.
fn printed_mark(source: &[Glyph], link: (f32, f32, f32, f32)) -> Option<Mark> {
    static AUTHOR_YEAR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(\p{Lu}[\p{L}'’\-]+)(?:,? et al\.?| (?:and|&) [\p{L}'’\- ]+?)?,? *[(\[]? *((?:19|20)\d\d[a-z]?)",
        )
        .expect("valid author-year regex")
    });
    static LABEL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\p{L}{1,8}\+?\d{2}[a-z]?$").expect("valid label regex"));
    let (x0, y0, x1, y1) = link;
    let inside = |g: &Glyph| {
        let (x, y) = ((g.x0 + g.x1) / 2., (g.y0 + g.y1) / 2.);
        g.visible() && x >= x0 - 0.5 && x <= x1 + 0.5 && y >= y0 - 0.5 && y <= y1 + 0.5
    };
    let first = source.iter().position(inside)?;
    let last = source.iter().rposition(inside)?;
    let printed: String = source[first..=last].iter().filter(|g| inside(g)).map(|g| g.ch).collect();
    let printed = printed.trim_matches(|c: char| "[]()，,;.".contains(c));
    if (1..=3).contains(&printed.len()) && printed.bytes().all(|b| b.is_ascii_digit()) {
        return printed.parse().ok().map(Mark::Number);
    }
    if LABEL.is_match(printed) {
        return Some(Mark::Label(printed.to_string()));
    }
    // The words around the link, its own place among them kept.
    let (from, to) = (first.saturating_sub(80), (last + 40).min(source.len()));
    let mut around = String::new();
    let (mut start, mut end) = (0, 0);
    let mut broken = false;
    for (ix, glyph) in source.iter().enumerate().take(to).skip(from) {
        if ix == first {
            start = around.len();
        }
        match glyph.ch {
            // A word hyphenated over a line reads whole.
            '\u{2}' | '\u{fffe}' | '\u{ad}' => broken = true,
            '\r' | '\n' if broken => {}
            '\r' | '\n' => around.push(' '),
            ch => {
                around.push(ch);
                broken = false;
            }
        }
        if ix == last {
            end = around.len();
        }
    }
    let at = AUTHOR_YEAR
        .captures_iter(&around)
        .find(|found| found.get(0).is_some_and(|m| m.start() < end && m.end() > start))?;
    Some(Mark::AuthorYear { surname: at[1].to_string(), year: at[2].to_string() })
}

/// Letters and digits alone, folded: accents, ligatures, case, spacing and
/// line-end hyphens all differ between a PDF and a bibliography.
fn fold(text: &str) -> String {
    text.nfkd().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Whether `surname` opens `entry`, as a first author's does: within the
/// room given names take before it.
fn leads(entry: &str, surname: &str) -> bool {
    let surname = fold(surname);
    let head: String =
        fold(without_label(entry)).chars().take(surname.chars().count() + 30).collect();
    !surname.is_empty() && head.contains(&surname)
}

fn without_label(entry: &str) -> &str {
    label_of(entry).map_or(entry, |label| entry[label.len()..].trim_start())
}

/// `[12]`, `[BCB15]` or `12.` at the start of `line`.
fn label_of(line: &str) -> Option<&str> {
    static LABEL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:\[[^\]\s]{0,12}\d[^\]\s]{0,4}\]|\d{1,3}\.(?:\s|$))").expect("valid label")
    });
    LABEL.find(line).map(|found| found.as_str().trim_end())
}

fn agrees(entry: &str, mark: &Mark) -> bool {
    let labelled = |wanted: &str| {
        label_of(entry).is_some_and(|label| {
            fold(label) == fold(wanted) && label.contains('+') == wanted.contains('+')
        })
    };
    match mark {
        Mark::Number(number) => labelled(&number.to_string()),
        Mark::Label(label) => labelled(label),
        Mark::AuthorYear { surname, year } => leads(entry, surname) && entry.contains(year),
    }
}

// ---- The reference list ------------------------------------------------

struct Line {
    page: usize,
    column: usize,
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    text: String,
    /// How far in from its column's left edge it starts.
    indent: f32,
}

struct List<'a> {
    /// The lines of the pages given in reading order: page, column, height.
    lines: Vec<Line>,
    /// Which pages are set in two columns, and their widths.
    columns: Vec<(bool, f32)>,
    stops: &'a [Stop],
    /// The first line after the list's heading, when the pages have one.
    heading: usize,
}

impl<'a> List<'a> {
    fn new(pages: &[PageGlyphs], stops: &'a [Stop]) -> Self {
        let mut lines = Vec::new();
        let mut columns = Vec::new();
        for (page, glyphs) in pages.iter().enumerate() {
            let mut read = read_lines(page, glyphs);
            let middle = glyphs.width / 2.;
            let right = read.iter().filter(|l| l.x0 > middle - 8. && l.x0 < middle + 40.).count();
            // The last page of a list may hold only a few balanced lines a side.
            let two = right > 8 || right >= 3 && right * 4 >= read.len();
            for line in &mut read {
                line.column = usize::from(two && line.x0 >= middle - 8.);
            }
            for column in 0..=usize::from(two) {
                let edge = column_edge(read.iter().filter(|l| l.column == column));
                for line in read.iter_mut().filter(|l| l.column == column) {
                    line.indent = line.x0 - edge;
                }
            }
            columns.push((two, glyphs.width));
            lines.extend(read);
        }
        lines.sort_by(|a, b| {
            (a.page, a.column).cmp(&(b.page, b.column)).then(a.y0.total_cmp(&b.y0))
        });
        let heading = lines
            .iter()
            .position(|line| {
                if line.page != 0 {
                    return false;
                }
                let text = fold(&line.text);
                let text = text.trim_start_matches(|c: char| c.is_ascii_digit());
                text == "references" || text == "bibliography"
            })
            .map_or(0, |at| at + 1);
        Self { lines, columns, stops, heading }
    }

    fn column_of(&self, page: usize, x: f32) -> usize {
        let (two, width) = self.columns.get(page).copied().unwrap_or((false, 0.));
        usize::from(two && x + 2. >= width / 2. - 8.)
    }

    /// The first line at or under the point landed on.
    fn at(&self, x: Option<f32>, y: f32) -> Option<usize> {
        let column = x.map(|x| self.column_of(0, x));
        self.lines.iter().position(|line| {
            line.page == 0
                && column.is_none_or(|column| line.column == column)
                && (line.y0 + line.y1) / 2. >= y - 1.
        })
    }

    /// The lines of the first page that may open an entry.
    fn starts(&self) -> impl Iterator<Item = usize> + '_ {
        (self.heading..self.lines.len()).filter(|&at| {
            let line = &self.lines[at];
            line.page == 0 && line.indent <= if label_of(&line.text).is_some() { 12. } else { 1.5 }
        })
    }

    /// Whether `line` is the first of the entry another citation lands on.
    fn stopped(&self, start: &Line, line: &Line) -> bool {
        let place = |page: usize, column: usize, y: f32| (page, column, (y * 10.) as i64);
        self.stops.iter().any(|stop| {
            let column = self.column_of(stop.page, stop.x);
            place(stop.page, column, stop.y) > place(start.page, start.column, start.y0 + 2.)
                && stop.page == line.page
                && column == line.column
                && (line.y0 + line.y1) / 2. >= stop.y - 1.
        })
    }

    /// The entry whose first line is `start`, joined into one string.
    fn entry(&self, start: usize) -> String {
        let first = &self.lines[start];
        let labelled = label_of(&first.text).is_some();
        let mut taken = vec![first];
        // Set once a line is indented past the first: from then a line at the
        // column's edge opens the next entry.
        let mut hanging = false;
        for line in &self.lines[start + 1..] {
            let previous = taken[taken.len() - 1];
            let same = (line.page, line.column) == (previous.page, previous.column);
            let flush = line.indent <= 1.5;
            let next_label = label_of(&line.text).is_some() && line.indent <= 12.;
            let gap = same && line.y0 - previous.y1 > 1.6 * (line.y1 - line.y0);
            // Across a column or page an unlabelled entry runs on at the edge
            // only while its sentence is still open.
            let outdented = flush
                && if labelled { hanging } else { hanging || same || previous.text.ends_with('.') };
            if next_label
                || gap
                || outdented
                || self.stopped(first, line)
                || taken.len() == MAX_LINES
            {
                break;
            }
            hanging |= line.indent > first.indent + 1.5;
            taken.push(line);
        }
        join(&taken)
    }
}

/// The leftmost start two lines share: a lone figure or head further left
/// does not set it.
fn column_edge<'a>(lines: impl Iterator<Item = &'a Line>) -> f32 {
    let mut starts: Vec<f32> = lines.map(|line| line.x0).collect();
    starts.sort_by(f32::total_cmp);
    starts
        .windows(2)
        .find(|pair| pair[1] - pair[0] < 1.)
        .map(|pair| pair[0])
        .or_else(|| starts.first().copied())
        .unwrap_or(0.)
}

/// A page's lines, cut where its characters say so or jump away, without its
/// running head, foot and page number.
fn read_lines(page: usize, glyphs: &PageGlyphs) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut text = String::new();
    let mut boxed: Option<(f32, f32, f32, f32)> = None;
    let mut last: Option<Glyph> = None;
    let mut end = |text: &mut String, boxed: &mut Option<(f32, f32, f32, f32)>| {
        let read = std::mem::take(text).trim().to_string();
        let Some((x0, y0, x1, y1)) = boxed.take() else {
            return;
        };
        let margin = glyphs.height * MARGIN;
        let furniture =
            y1 < margin || y0 > glyphs.height - margin || read.chars().all(|c| c.is_ascii_digit());
        if !furniture {
            lines.push(Line { page, column: 0, x0, x1, y0, y1, text: read, indent: 0. });
        }
    };
    for &glyph in glyphs.glyphs {
        if matches!(glyph.ch, '\r' | '\n') {
            end(&mut text, &mut boxed);
            last = None;
            continue;
        }
        if glyph.visible() {
            let jumped = last.is_some_and(|previous| {
                let middle = |g: Glyph| (g.y0 + g.y1) / 2.;
                (middle(glyph) - middle(previous)).abs() > 7. || glyph.x0 - previous.x1 > 14.
            });
            if jumped {
                end(&mut text, &mut boxed);
            }
            let (x0, y0, x1, y1) = boxed.unwrap_or((glyph.x0, glyph.y0, glyph.x1, glyph.y1));
            boxed = Some((x0.min(glyph.x0), y0.min(glyph.y0), x1.max(glyph.x1), y1.max(glyph.y1)));
            last = Some(glyph);
        }
        text.push(glyph.ch);
    }
    end(&mut text, &mut boxed);
    // A label set well apart from its text is one line with it.
    let mut at = 1;
    while at < lines.len() {
        let (label, rest) = (&lines[at - 1], &lines[at]);
        if label_of(&label.text).is_some_and(|found| found.len() == label.text.len())
            && (label.y0 - rest.y0).abs() < 3.
            && rest.x0 >= label.x1
            && rest.x0 - label.x1 < 30.
        {
            let rest = lines.remove(at);
            let label = &mut lines[at - 1];
            label.text = format!("{} {}", label.text, rest.text);
            label.x1 = rest.x1;
        }
        at += 1;
    }
    lines
}

/// The lines as one string, a word hyphenated over a line made whole.
fn join(lines: &[&Line]) -> String {
    let mut entry = String::new();
    for line in lines {
        let next = line.text.as_str();
        let soft = |c: char| matches!(c, '\u{2}' | '\u{fffe}' | '\u{ad}');
        if entry.ends_with(soft) || entry.ends_with('-') && next.starts_with(char::is_lowercase) {
            entry.pop();
        } else if !entry.is_empty() {
            entry.push(' ');
        }
        entry.push_str(next);
    }
    entry.replace(['\u{2}', '\u{fffe}', '\u{ad}'], "")
}

// ---- The library's paper -----------------------------------------------

/// The arXiv ids and the publisher DOIs an entry writes; arXiv's own DOIs
/// count as arXiv ids.
fn identifiers(entry: &str) -> (Vec<String>, Vec<String>) {
    static ARXIV: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)(?:arxiv(?:\s+preprint)?(?:\s+arxiv)?\s*[:.]\s*|\babs/|arxiv\.org/pdf/|10\.48550/arxiv\.)(\d{4}\.\d{4,5}|[a-z-]+(?:\.[a-z]{2})?/\d{7})",
        )
        .expect("valid arXiv regex")
    });
    static DOI: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"10\.\d{4,9}/[^\s,;"”}\]]+"#).expect("valid DOI regex"));
    let arxiv = ARXIV.captures_iter(entry).map(|found| found[1].to_lowercase()).collect();
    let dois = DOI
        .find_iter(entry)
        .filter_map(|found| normalize_doi(found.as_str().trim_end_matches(['.', ')'])))
        .filter(|doi| !doi.starts_with("10.48550/"))
        .collect();
    (arxiv, dois)
}

/// Whether `entry` holds `title` as a title stands in one: set off by
/// punctuation on both sides, so that neither a longer title beginning or
/// ending with it nor a sentence using its words matches. Gives what stands
/// before it, where the authors are.
fn before_title<'a>(entry: &'a str, title: &str) -> Option<&'a str> {
    let wanted: Vec<char> = fold(title).chars().collect();
    if wanted.len() < 4 {
        return None;
    }
    // Each folded character with the bytes of the entry it came from.
    let folded: Vec<(char, usize, usize)> = entry
        .char_indices()
        .flat_map(|(at, c)| {
            fold(c.encode_utf8(&mut [0; 4]))
                .chars()
                .map(move |f| (f, at, at + c.len_utf8()))
                .collect::<Vec<_>>()
        })
        .collect();
    folded.windows(wanted.len()).find_map(|window| {
        if !window.iter().map(|(c, ..)| c).eq(wanted.iter()) {
            return None;
        }
        let (from, to) = (window[0].1, window[window.len() - 1].2);
        let opened =
            entry[..from].trim_end().chars().next_back().is_none_or(|c| ".,:\"“‘')?!]".contains(c));
        let closed =
            entry[to..].trim_start().chars().next().is_none_or(|c| ".,\"”’'?!([".contains(c));
        (opened && closed).then(|| &entry[..from])
    })
}

/// The one paper of the library that `entry` names, by its index: an arXiv id
/// or DOI first, else its title with its first author. An identifier that
/// disagrees rules a paper out, and the year only chooses between several.
pub fn cited_paper(entry: &str, papers: &[PaperSummary]) -> Option<usize> {
    let (arxiv, dois) = identifiers(entry);
    let mut by_id = Vec::new();
    let mut by_title = Vec::new();
    let mut conflicting = false;
    for (ix, paper) in papers.iter().enumerate() {
        let doi = paper.doi.as_deref().and_then(normalize_doi);
        let own = arxiv_base_id(&paper.arxiv_id).to_lowercase();
        let own = (!own.is_empty() && !own.starts_with("web-"))
            .then_some(own)
            .or_else(|| doi.as_deref()?.strip_prefix("10.48550/arxiv.").map(str::to_string));
        let doi = doi.filter(|doi| !doi.starts_with("10.48550/"));
        let differs = |found: &[String], own: &Option<String>| {
            !found.is_empty() && own.as_ref().is_some_and(|own| !found.contains(own))
        };
        let same = |found: &[String], own: &Option<String>| {
            own.as_ref().is_some_and(|own| found.contains(own))
        };
        let identified = same(&arxiv, &own) || same(&dois, &doi);
        let disagrees = differs(&arxiv, &own) || differs(&dois, &doi);
        let titled = before_title(entry, &bib_text_to_plain(&paper.title)).is_some_and(|authors| {
            first_surname(&paper.authors).is_some_and(|surname| leads(authors, &surname))
        });
        match (identified, disagrees) {
            (true, false) => by_id.push(ix),
            // Named by one identifier and denied by the other.
            (true, true) => conflicting = true,
            (false, false) if titled => by_title.push(ix),
            _ => {}
        }
    }
    if conflicting {
        return None;
    }
    // An identifier naming one paper while the title names another is a
    // conflict too.
    if !by_id.is_empty() && by_title.iter().any(|ix| !by_id.contains(ix)) {
        return None;
    }
    let found = if by_id.is_empty() { by_title } else { by_id };
    if found.len() <= 1 {
        return found.first().copied();
    }
    let mut dated = found.into_iter().filter(|&ix| {
        papers[ix].year.as_deref().is_some_and(|year| !year.is_empty() && entry.contains(year))
    });
    let only = dated.next()?;
    dated.next().is_none().then_some(only)
}

// ---- What Add papers is filled with --------------------------------------

/// What Add papers is opened with for `entry`: the arXiv id or DOI it writes,
/// else its title, else, when the title cannot be told apart, the entry's own
/// words for the writer to cut down. A wrong title would look up another
/// work, so doubt keeps the whole entry.
pub fn add_seed(entry: &str) -> String {
    let (arxiv, dois) = identifiers(entry);
    if let Some(id) = arxiv.first() {
        return format!("arXiv:{id}");
    }
    if let Some(doi) = dois.into_iter().next().filter(|_| !broken_doi(entry)) {
        return doi;
    }
    let words = without_label(entry);
    title_of(words).unwrap_or_else(|| words.to_string())
}

/// A DOI cut in two where its line broke reads as a shorter one: it stops at
/// a joint, with more of its digits after the space the lines were joined by.
fn broken_doi(entry: &str) -> bool {
    static BROKEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"10\.\d{4,9}/[^\s]*(?:[/_\-] |\. (?:\d{1,3}\b|\d{4}\.\d|\d{5}))")
            .expect("valid broken DOI regex")
    });
    BROKEN.is_match(entry)
}

/// The title of an entry without its label, in the styles that set it off: in
/// quotes, or the sentence after the authors (and their year).
fn title_of(entry: &str) -> Option<String> {
    static QUOTED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"“([^“”]+)”|"([^"]+)""#).expect("valid quote regex"));
    // "Dai, A. M. and Le, Q. V.": initials end the list, so no full stop
    // parts it from the title.
    static SURNAME_FIRST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^(?:(?:(?:van|von|de|der|den|da|di|du|le|la) )*\p{Lu}[\p{L}'’\-]+(?: \p{Lu}[\p{L}'’\-]+)?",
            r", (?:\p{Lu}\.[ \-]?)+",
            r"(?:,? *(?:and |& )?(?:(?:\.\.\.|…) *)?))+",
            r"(?:et al\.,? *)?:? *",
        ))
        .expect("valid author list regex")
    });
    static YEAR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\(?(?:19|20)\d\d[a-z]?\)?(?:[.,:] *|$)").expect("valid year regex")
    });
    if let Some(found) = QUOTED.captures(entry) {
        let quoted = found.get(1).or_else(|| found.get(2))?.as_str();
        return titled(quoted.trim_end_matches([',', '.']));
    }
    let after = match SURNAME_FIRST.find(entry) {
        Some(authors) => &entry[authors.end()..],
        None => {
            let (authors, rest) = sentence(entry);
            names(authors).then_some(rest)?
        }
    };
    let after = YEAR.find(after).map_or(after, |year| &after[year.end()..]);
    let (title, rest) = sentence(after);
    // A venue never starts in lower case: the stop was inside the title.
    if rest.starts_with(char::is_lowercase) {
        return None;
    }
    titled(title)
}

/// `text` up to the first full stop, question or exclamation mark that ends a
/// sentence (an initial's and a few abbreviations' do not), and what follows.
/// A full stop is left off; the other marks belong to a title.
fn sentence(text: &str) -> (&str, &str) {
    for (at, mark) in text.match_indices(['.', '?', '!']) {
        let rest = &text[at + 1..];
        if !rest.is_empty() && !rest.starts_with(' ') {
            continue;
        }
        let word = text[..at].rsplit([' ', '-', '.', '(']).next().unwrap_or_default();
        let initial = word.chars().count() == 1 && word.starts_with(char::is_uppercase);
        if mark == "." && (initial || ["vs", "Vs", "St", "Dr", "Jr", "Sr"].contains(&word)) {
            continue;
        }
        let end = if mark == "." { at } else { at + 1 };
        return (&text[..end], rest.trim_start());
    }
    (text, "")
}

/// Whether `text` reads as a list of authors: every word a name, an initial
/// or what joins them.
fn names(text: &str) -> bool {
    const JOINS: [&str; 16] = [
        "and", "et", "al", "others", "van", "von", "de", "der", "den", "da", "di", "du", "le",
        "la", "del", "y",
    ];
    !text.is_empty()
        && text.split([' ', ',', ';']).filter(|word| !word.is_empty() && *word != "&").all(|word| {
            word.starts_with(char::is_uppercase) || JOINS.contains(&word.trim_end_matches('.'))
        })
}

/// `text` when it can stand as a title: more than one word, and not where a
/// paper was published or found.
fn titled(text: &str) -> Option<String> {
    static ELSEWHERE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)^(?:in[: ]|proc\b|proceedings\b|arxiv\b|corr\b|url\b)|https?:|www\.|\d\s*[(:]\s*\d|\(\d{4}\)",
        )
        .expect("valid venue regex")
    });
    // Web pages date the sentence their title stands in.
    static DATED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r", (?:(?:Jan|Feb|Mar|Apr|May|June?|July?|Aug|Sep|Oct|Nov|Dec)[a-z]*\.? )?(?:19|20)\d\d[a-z]?$")
            .expect("valid date regex")
    });
    let text = DATED.find(text).map_or(text, |date| &text[..date.start()]).trim();
    (text.split_whitespace().count() > 1 && !ELSEWHERE.is_match(text)).then(|| text.to_string())
}

#[cfg(test)]
mod tests;
