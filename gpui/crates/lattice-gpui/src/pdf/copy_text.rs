//! What ⌘C puts on the clipboard for a selection: paragraphs and headings
//! set apart by a blank line, each one line, with the words a line break cut
//! joined. Find, notes and annotations take the flat text (`text::copied`)
//! instead: their matching drops every line-end hyphen.
//!
//! The hyphen rules are textglide 0.2.0's (`keepsHyphen`, `COMPOUND_RE`,
//! `isSuspended` in its `text.ts`; MIT, see `THIRD_PARTY_NOTICES.md`). The
//! paragraph rules are ours, over PDFium's glyphs.

use std::{collections::HashMap, ops::Range, sync::Arc, sync::LazyLock};

use fancy_regex::Regex;

use super::copied::{Copied, DISPLAY, INLINE};
use super::latex::Replacements;
use super::text::{PageText, TextChar};

/// Characters of one visual line.
struct Row {
    page: usize,
    /// The page's own characters, which the layout is read from.
    text: String,
    /// What the copy takes of them: formulas written as LaTeX.
    out: String,
    left: f32,
    right: f32,
    base: f32,
    /// The font size most of its glyphs are set in.
    size: f32,
    /// The widest space between two of its glyphs, as between a table's cells.
    gap: f32,
}

impl Row {
    fn of(page: usize, chars: &[TextChar], out: String) -> Option<Self> {
        let glyphs: Vec<&TextChar> = chars
            .iter()
            .filter(|ch| {
                let glyph = !ch.ch.is_whitespace() || (ch.ch.is_control() && !ch.generated);
                ch.x1 > ch.x0 && ch.y1 > ch.y0 && glyph
            })
            .collect();
        let size = median(glyphs.iter().map(|ch| ch.size))?;
        // TeX sets its big operators and radicals hanging from their
        // baseline, so theirs is read off their ink instead.
        let baseline = |ch: &TextChar| {
            if ch.base < ch.y0 + 0.4 * (ch.y1 - ch.y0) {
                ch.y1 - 0.25 * ch.size
            } else {
                ch.base
            }
        };
        // Sub- and superscripts stand off the line's own baseline.
        let base = median(
            glyphs
                .iter()
                .filter(|ch| (ch.size - size).abs() < 0.5)
                .map(|ch| baseline(ch)),
        )?;
        let mut spans: Vec<(f32, f32)> = glyphs.iter().map(|ch| (ch.x0, ch.x1)).collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut reached = f32::MAX;
        let gap = spans.into_iter().fold(0., |gap: f32, (x0, x1)| {
            let gap = gap.max(x0 - reached);
            reached = if reached == f32::MAX {
                x1
            } else {
                reached.max(x1)
            };
            gap
        });
        Some(Self {
            page,
            gap,
            text: chars.iter().map(|ch| ch.ch).collect(),
            out,
            left: glyphs.iter().map(|ch| ch.x0).fold(f32::MAX, f32::min),
            right: glyphs.iter().map(|ch| ch.x1).fold(f32::MIN, f32::max),
            base,
            size,
        })
    }
}

fn median(values: impl Iterator<Item = f32>) -> Option<f32> {
    let mut values: Vec<f32> = values.collect();
    values.sort_by(f32::total_cmp);
    values.get(values.len() / 2).copied()
}

/// The rows of `range` on a page: a row ends where its line does, by the
/// glyphs' bands or by PDFium's own line end.
fn rows(page: usize, text: &PageText, range: Range<usize>, formulas: &Replacements) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    // Words before the first row: a formula whose only character here is one
    // PDFium gives no box.
    let (mut lead, mut lead_out) = (String::new(), String::new());
    for line in text.lines() {
        let line = line.start.max(range.start)..line.end.min(range.end);
        if line.is_empty() {
            continue;
        }
        // A math font without a Unicode map puts a letter on the code of a
        // line end; where a formula takes it, it ends no row.
        let ends = line
            .clone()
            .filter(|&at| matches!(text.chars[at].ch, '\r' | '\n') && !formulas.takes(at));
        let mut at = line.start;
        for end in ends.chain([line.end]) {
            let chars = &text.chars[at..end];
            let out = formulas.written(at, chars);
            at = end + 1;
            match Row::of(page, chars, out.clone()) {
                Some(mut row) => {
                    row.text.insert_str(0, &std::mem::take(&mut lead));
                    row.out.insert_str(0, &std::mem::take(&mut lead_out));
                    rows.push(row);
                }
                // Spaces alone belong to the row before.
                None => {
                    let text = chars.iter().map(|ch| ch.ch);
                    match rows.last_mut() {
                        Some(last) => {
                            last.text.extend(text);
                            last.out.push_str(&out);
                        }
                        None => {
                            lead.extend(text);
                            lead_out.push_str(&out);
                        }
                    }
                }
            }
        }
    }
    // The selection has nothing else on this page.
    if !lead_out.trim().is_empty()
        && let Some(first) = text.chars.get(range.start)
    {
        rows.push(Row {
            page,
            text: lead,
            out: lead_out,
            left: 0.,
            right: 0.,
            base: first.base,
            size: first.size,
            gap: 0.,
        });
    }
    rows
}

/// How the selected pages are set.
struct Setting {
    /// The size of the running text.
    body: f32,
    /// From one baseline of the running text to the next.
    leading: f32,
}

impl Setting {
    fn of(pages: &[Vec<Row>]) -> Self {
        // The size the most characters are set in, to the half point.
        let mut sizes: HashMap<i32, usize> = HashMap::new();
        for row in pages.iter().flatten() {
            *sizes.entry((row.size * 2.).round() as i32).or_default() += row.text.len();
        }
        let body = sizes
            .into_iter()
            .max_by_key(|&(size, count)| (count, size))
            .map_or(10., |(size, _)| size as f32 / 2.);
        let steps = pages.iter().flat_map(|rows| {
            rows.windows(2).filter_map(move |pair| {
                let step = pair[1].base - pair[0].base;
                let running = |row: &Row| (row.size - body).abs() < 0.5;
                (running(&pair[0]) && running(&pair[1]) && step > 0.8 * body && step < 2. * body)
                    .then_some(step)
            })
        });
        Self {
            body,
            leading: median(steps).unwrap_or(1.2 * body),
        }
    }

    /// Set smaller than the running text: a footnote, or a formula's limits
    /// and indices.
    fn small(&self, row: &Row) -> bool {
        row.size < 0.85 * self.body
    }

    /// The left and right margins of the column `row` is set in, from every
    /// row of its page that starts near where it does.
    fn margins(&self, page: &[Row], row: &Row) -> (f32, f32) {
        page.iter()
            .filter(|other| (other.left - row.left).abs() < 3. * self.body)
            .fold((row.left, row.right), |(left, right), other| {
                (left.min(other.left), right.max(other.right))
            })
    }
}

fn ends_sentence(text: &str) -> bool {
    let text = text.trim_end();
    // A footnote's mark after the stop: "improvement.1", but not "Section 3.1".
    let unmarked = text.trim_end_matches(|ch: char| ch.is_ascii_digit());
    let marked = unmarked
        .strip_suffix(['.', '!', '?'])
        .is_some_and(|before| before.ends_with(char::is_alphabetic));
    marked || text.ends_with(['.', '!', '?', ':', '"', '\'', ')', ']', '”', '’'])
}

/// Ends as a paragraph does. A formula ends with a bracket, so one counts
/// only after the stop it closes.
fn ends_paragraph(text: &str) -> bool {
    text.trim_end()
        .trim_end_matches(['"', '\'', ')', ']', '”', '’'])
        .ends_with(['.', '!', '?'])
}

fn starts_upper(text: &str) -> bool {
    text.trim_start()
        .chars()
        .next()
        .is_some_and(char::is_uppercase)
}

/// Whether `row` begins a paragraph of its own after `last`. `floor` is the
/// lowest baseline the paragraph has reached in its column.
fn breaks(setting: &Setting, page: &[Row], last: &Row, row: &Row, floor: f32) -> bool {
    let Setting { body, leading } = *setting;
    let (margin, _) = setting.margins(page, row);
    let indented = row.left - margin > 0.9 * row.size;
    let small = setting.small(row) || setting.small(last);
    // A heading or a title is set larger than the text around it.
    let resized = !small
        && last.size.max(row.size) > 1.06 * body
        && (last.size - row.size).abs() > 0.06 * body;
    // On to the next column or page: the paragraph goes on unless the text
    // says it ended.
    let turned = last.page != row.page || row.base < last.base - 1.5 * leading;
    if turned {
        return resized || indented || ends_sentence(&last.text);
    }
    if resized {
        return true;
    }
    let drop = row.base - floor;
    if setting.small(row) {
        // Limits and indices hang close; a footnote or a page's foot stands
        // well off.
        return drop > 3. * leading
            || (drop > 1.5 * leading && row.right - row.left > 10. * row.size);
    }
    if drop > 1.25 * leading.max(1.15 * row.size) {
        return true;
    }
    if setting.small(last) || drop <= 0. || !ends_paragraph(&last.text) || !starts_upper(&row.text)
    {
        return false;
    }
    let (from, to) = setting.margins(page, last);
    let short = to - last.right > (3. * last.size).max(0.15 * (to - from));
    (indented && last.left < row.left - 0.5 * row.size) || short
}

/// Reads as a running head or a page number: little text, and no sentence
/// that ends there, as the last line of a paragraph would.
fn brief(rows: &[Row]) -> bool {
    rows.len() <= 3
        && rows
            .iter()
            .map(|row| row.text.chars().count())
            .sum::<usize>()
            < 80
        && !rows.iter().any(|row| ends_paragraph(&row.text))
}

/// What a row says and where, but for its numbers: a running head is the
/// same on page after page.
fn head_key(row: &Row) -> (String, i32) {
    let letters = row.text.chars().filter(|ch| ch.is_alphabetic()).collect();
    (letters, row.base.round() as i32)
}

/// The first rows that open three pages or more of the document.
fn running_heads(pages: &[Vec<Row>]) -> Vec<(String, i32)> {
    let mut seen: HashMap<(String, i32), usize> = HashMap::new();
    for row in pages.iter().filter_map(|rows| rows.first()) {
        *seen.entry(head_key(row)).or_default() += 1;
    }
    seen.into_iter()
        .filter(|((letters, _), pages)| *pages >= 3 && letters.chars().count() >= 8)
        .map(|(key, _)| key)
        .collect()
}

/// A page's running head, foot and footnotes: what stands off the text at
/// its top and bottom. A paragraph that runs on to another page goes on past
/// them, and they follow it.
fn furniture(
    setting: &Setting,
    heads: &[(String, i32)],
    rows: &[Row],
) -> (Range<usize>, Range<usize>) {
    let apart = |above: &Row, below: &Row| {
        let drop = below.base - above.base;
        drop > 1.6 * setting.leading || (setting.small(below) && drop > 1.35 * setting.leading)
    };
    // A head larger than the text is told by its repeating.
    let repeated =
        rows.len() > 1 && apart(&rows[0], &rows[1]) && heads.contains(&head_key(&rows[0]));
    let head = (1..rows.len().min(3))
        .find(|&at| apart(&rows[at - 1], &rows[at]))
        .filter(|&at| {
            rows[..at].iter().all(|row| row.size <= 1.06 * setting.body) && brief(&rows[..at])
        })
        .unwrap_or(usize::from(repeated));
    let mut foot = rows.len();
    // A margin stamp, read a letter or two a row.
    while foot > head && rows[foot - 1].text.trim().chars().count() <= 2 {
        foot -= 1;
    }
    if let Some(at) = (head + 1..foot)
        .rev()
        .take(12)
        .find(|&at| apart(&rows[at - 1], &rows[at]))
    {
        let below = &rows[at..foot];
        if below.iter().all(|row| setting.small(row)) || brief(below) {
            foot = at;
        }
    }
    (0..head, foot..rows.len())
}

static CAPTION: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"^\s*(?:Figure|Fig\.|Table|Algorithm|Box|Listing)\s*S?\d+\s*[:.|]")
        .expect("a valid pattern")
});

/// Where the text goes on below the figures and tables that open the page of
/// `rows`, when `last` was cut off in mid-sentence; 0 when that is not
/// certain. It takes a caption above, and a line of running text in lower
/// case that stands off what is over it. A page with a caption and nothing in
/// the text's size holds floats alone: all its rows are passed over.
fn past_floats(setting: &Setting, last_page: &[Row], last: &Row, rows: &[Row]) -> usize {
    let (from, to) = setting.margins(last_page, last);
    // A line of running text: set as `last` is, filling its column, with no
    // space as wide as a table's between its cells.
    let running = |row: &Row| {
        (row.size - last.size).abs() < 0.5
            && row.right - row.left > 0.85 * (to - from)
            && row.gap < 2. * row.size
    };
    if setting.small(last) || ends_sentence(&last.text) || !running(last) {
        return 0;
    }
    let captioned = |rows: &[Row]| rows.iter().any(|row| CAPTION.is_match(&row.text));
    if rows.iter().all(|row| (row.size - last.size).abs() >= 0.5) && captioned(rows) {
        return rows.len();
    }
    let stands_off = |at: usize| (rows[at].base - rows[at - 1].base).abs() > 1.35 * setting.leading;
    (1..rows.len())
        .find(|&at| running(&rows[at]) && stands_off(at) && !CAPTION.is_match(&rows[at].text))
        .filter(|&at| {
            rows[at].text.trim_start().starts_with(char::is_lowercase) && captioned(&rows[..at])
        })
        .unwrap_or(0)
}

/// The paragraphs of the selected ranges, in reading order. `document` is the
/// pages whose words say how a line-end hyphen is read. `formulas` says, part
/// by part, what is written as LaTeX instead; empty, nothing is.
pub fn copy_text(
    parts: &[(Arc<PageText>, Range<usize>)],
    document: &[Arc<PageText>],
    formulas: &[Replacements],
) -> Copied {
    let none = Replacements::default();
    let pages: Vec<Vec<Row>> = parts
        .iter()
        .enumerate()
        .map(|(page, (text, range))| {
            let formulas = formulas.get(page).unwrap_or(&none);
            rows(page, text, range.clone(), formulas)
        })
        .collect();
    let setting = Setting::of(&pages);
    // Margins come from whole pages, however little is selected.
    let whole: Vec<Vec<Row>> = parts
        .iter()
        .enumerate()
        .map(|(page, (text, _))| rows(page, text, 0..text.chars.len(), &none))
        .collect();
    let document: Vec<Vec<Row>> = document
        .iter()
        .map(|text| rows(0, text, 0..text.chars.len(), &none))
        .collect();
    let words = Words::of(&document);
    let heads = running_heads(&document);

    let mut flow = Flow::default();
    for (number, rows) in pages.iter().enumerate() {
        let (head, foot) = if pages.len() > 1 {
            furniture(&setting, &heads, rows)
        } else {
            (0..0, rows.len()..rows.len())
        };
        let head = if number > 0 { head } else { 0..0 };
        let foot = if number + 1 < pages.len() {
            foot
        } else {
            rows.len()..rows.len()
        };
        flow.aside.extend(line_of(&rows[head.clone()]));
        let body = &rows[head.end..foot.start];
        let skip = match flow.last {
            Some(last) if last.page != number => {
                past_floats(&setting, &whole[last.page], last, body)
            }
            _ => 0,
        };
        // The floats are set out as paragraphs of their own, which wait for
        // the running paragraph to end, as the page's furniture does.
        let (floats, body) = body.split_at(skip);
        let mut floating = Flow::default();
        floating.take(floats, &setting, &whole[number], &words);
        flow.aside.extend(floating.finish());
        // Text found below floats carries on whatever `breaks` would make of
        // it: a figure's own words move the margins it reads.
        let body = match body.split_first() {
            Some((first, rest)) if skip > 0 => {
                flow.carry_on(first, &words);
                rest
            }
            _ => body,
        };
        flow.take(body, &setting, &whole[number], &words);
        flow.aside.extend(line_of(&rows[foot]));
    }
    let paragraphs = flow.finish();
    let paragraphs = paragraphs
        .iter()
        .flat_map(|paragraph| {
            let paragraph = paragraph.replace('\u{2}', "-");
            // A display formula stands as a paragraph of its own.
            paragraph
                .split(DISPLAY)
                .enumerate()
                .map(|(at, piece)| {
                    let piece = piece.split_whitespace().collect::<Vec<_>>().join(" ");
                    match at % 2 {
                        1 => format!("{DISPLAY}{piece}{DISPLAY}"),
                        _ => piece,
                    }
                })
                .collect::<Vec<_>>()
        })
        .filter(|paragraph| !paragraph.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    Copied::of(&paragraphs)
}

/// The paragraphs being put together, row by row.
#[derive(Default)]
struct Flow<'a> {
    paragraphs: Vec<String>,
    paragraph: String,
    /// Furniture and floats waiting for the running paragraph to end.
    aside: Vec<String>,
    last: Option<&'a Row>,
    floor: f32,
}

impl<'a> Flow<'a> {
    fn take(&mut self, rows: &'a [Row], setting: &Setting, page: &[Row], words: &Words) {
        for row in rows {
            match self.last {
                Some(last) if !breaks(setting, page, last, row, self.floor) => {
                    join(&mut self.paragraph, &row.out, words);
                    if last.page != row.page || row.base < last.base - 1.5 * setting.leading {
                        self.floor = row.base;
                    } else if !setting.small(row) {
                        self.floor = self.floor.max(row.base);
                    }
                }
                _ => {
                    self.paragraphs.push(std::mem::take(&mut self.paragraph));
                    self.paragraphs.append(&mut self.aside);
                    self.paragraph.push_str(&row.out);
                    self.floor = row.base;
                }
            }
            self.last = Some(row);
        }
    }

    /// Puts `row`, at the top of a new column or page, on the running
    /// paragraph.
    fn carry_on(&mut self, row: &'a Row, words: &Words) {
        join(&mut self.paragraph, &row.out, words);
        self.floor = row.base;
        self.last = Some(row);
    }

    fn finish(mut self) -> Vec<String> {
        self.paragraphs.push(self.paragraph);
        self.paragraphs.append(&mut self.aside);
        self.paragraphs
    }
}

/// The rows as one line; `None` for no rows.
fn line_of(rows: &[Row]) -> Option<String> {
    let texts: Vec<&str> = rows.iter().map(|row| row.out.as_str()).collect();
    (!texts.is_empty()).then(|| texts.join(" "))
}

/// A hyphen as it ends a line: PDFium reads one there as U+0002.
fn is_hyphen(ch: char) -> bool {
    matches!(ch, '-' | '\u{2}' | '\u{2010}')
}

/// Puts the line `next` on the paragraph.
fn join(paragraph: &mut String, next: &str, words: &Words) {
    let next = next.trim_start();
    // A row wholly inside a formula written further up.
    if next.is_empty() {
        return;
    }
    let end = paragraph.trim_end().len();
    paragraph.truncate(end);
    let mut tail = paragraph.chars().rev();
    let (cut, before) = (tail.next(), tail.next());
    let starts = next.chars().next();
    if cut == Some('\u{ad}') && starts.is_some_and(char::is_alphanumeric) {
        paragraph.pop();
    } else if cut.is_some_and(is_hyphen)
        // "$K$-" ends a line as "K-" would.
        && before.is_some_and(|ch| ch.is_alphanumeric() || ch == INLINE)
        && starts.is_some_and(char::is_alphanumeric)
        && !is_suspended(paragraph, next)
    {
        // A hyphen that stays is the word's own, with no space after it.
        if before.is_some_and(char::is_alphabetic)
            && starts.is_some_and(char::is_lowercase)
            && !keeps_hyphen(paragraph, next, words)
        {
            paragraph.pop();
        }
    } else {
        paragraph.push(' ');
    }
    paragraph.push_str(next);
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

/// The word a line-end hyphen follows.
static FIRST_HALF: LazyLock<Regex> =
    LazyLock::new(|| regex(r"([\p{L}\p{M}]+|\p{N}+)[-\x{2}\x{2010}]$"));
static SECOND_HALF: LazyLock<Regex> = LazyLock::new(|| regex(r"^[\p{L}\p{M}]+"));

/// Compounds with a half that hardly ever stands in a solid word.
static COMPOUND: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"^(?:(?:non|self|well|ill|quasi|single|double|one|two|three|four|five|six|eight|nine|first|second)-(?!self|teen|fold|ness|ment|some|ties|tons|sens|plus|chal|less|ishn)\p{L}{4}|so-called$|\p{L}{3,}ly-(?![sz]ed$)\p{L}+ed$|(?!(?:\p{L}*cor|dis|inter|multi|over|under|uni)-)\p{L}{3,}-(?:based|order|dimensional|(?:in)?dependent|separated|sensitive|specific|specified|supplied|defined|driven|aware|related|valued|oriented|invariant|level|term|range|scale|free|friendly|grained|tuning|tuned)$|(?:fixed|equal|large|medium|small|full|batch|step|sample|window|grid|page)-sized?$)",
    )
});
static SUSPENDED_BEFORE: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"^(?:and|und|oder|bis)(?!\S)|^(?:or|to)\s+[\p{L}\p{N}]+[-\x{2}\x{2010}]\p{L}")
});
static LINK: LazyLock<Regex> = LazyLock::new(|| regex(r"^(or|to)(?!\S)"));
/// What stands before "or" while its other half is still to come ("over- or
/// underestimation"), and before "to" for a range ("mid- to late").
static BEFORE_OR: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?i)^(?:pre|post|pro|over|under|up|down|in|out|on|off|left|right|north|south|east|west|fore|back|uni|bi|di|tri|tetra|mono|poly|multi|single|double|one|two|three|four|five|six|seven|eight|nine|first|second|third|half|full|inter|intra|extra|hyper|hypo|sub|super|supra|infra|ultra|macro|micro|meso|nano|homo|hetero|endo|exo|para|ferro|dia|anti|non|semi|quasi|iso|electro|photo|hydro|thermo|auto|allo|cis|trans|de|re|short|long|low|high|mid)$",
    )
});
static BEFORE_TO: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?i)^(?:one|two|three|four|five|six|seven|eight|nine|first|second|third|single|double|short|long|low|high|mid|small|large|early|medium|mild|light|near|left|right|top)$",
    )
});

fn matches(pattern: &Regex, text: &str) -> bool {
    pattern.is_match(text).unwrap_or(false)
}

fn found<'a>(pattern: &Regex, text: &'a str, group: usize) -> Option<&'a str> {
    Some(pattern.captures(text).ok()??.get(group)?.as_str())
}

/// Whether the hyphen ending a line waits for a later word, as in "pre- and
/// post-training".
fn is_suspended(before: &str, line: &str) -> bool {
    let Some(word) = found(&FIRST_HALF, before, 1) else {
        return false;
    };
    if matches(&SUSPENDED_BEFORE, line) {
        return true;
    }
    let Some(link) = found(&LINK, line, 1) else {
        return false;
    };
    // Nobody breaks a word after one letter or a number.
    word.chars().count() == 1
        || word.chars().all(char::is_numeric)
        || matches(if link == "or" { &BEFORE_OR } else { &BEFORE_TO }, word)
}

/// Whether the hyphen ending a line belongs to the word, as in
/// "third-party". The text itself tells, if anything does.
fn keeps_hyphen(before: &str, line: &str, words: &Words) -> bool {
    let (Some(first), Some(second)) = (found(&FIRST_HALF, before, 1), found(&SECOND_HALF, line, 0))
    else {
        return true;
    };
    let (a, b) = (first.to_lowercase(), second.to_lowercase());
    let count = |key: String| words.count(&key);
    let solid = count(format!("{a}{b}"));
    let compound = count(format!("{a}-{b}"));
    let written = format!("={first}{second}");
    // Few programs leave a single letter behind, so "p-value" and
    // "DNA-based" keep their hyphen, unless the text has the word without it
    // more than once.
    if first.chars().count() < 2 || !first.chars().last().is_some_and(char::is_lowercase) {
        return compound > 0 || count(written) < 2;
    }
    if solid > 0 || compound > 0 {
        return compound > solid;
    }
    if matches(&COMPOUND, &format!("{a}-{b}")) {
        return true;
    }
    let (long_a, long_b) = (a.chars().count(), b.chars().count());
    if long_a < 3 || long_b < 4 || ["under", "over", "after", "with"].contains(&a.as_str()) {
        return false;
    }
    // Both halves are words of this text. Short ones are that by chance, as
    // in "path-name", unless one is known as a half.
    let is_half = count(format!("{a}-")) > 0 || count(format!("-{second}")) > 0;
    long_a + long_b >= if is_half { 9 } else { 13 }
        && count(format!("{a}-")) + count(a.clone()) > 0
        && count(format!("-{second}")) + count(format!("={second}")) > 0
}

/// How often each word stands in the text ("party", and "=party" where it is
/// in lower case), each two words with a hyphen between them
/// ("third-party"), and each half of those ("third-", "-party"). What a line
/// break cut in two is left out.
struct Words(HashMap<String, usize>);

static WORD: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"[\p{L}\p{M}]+(?:[-\x{2010}][\p{L}\p{M}]+)*").expect("a valid pattern")
});

impl Words {
    fn of(pages: &[Vec<Row>]) -> Self {
        let mut words = HashMap::new();
        let mut add = |key: String| *words.entry(key).or_insert(0) += 1;
        for rows in pages {
            let mut cut = false;
            for row in rows {
                let text = row.text.trim();
                let cuts = text.ends_with(|ch| is_hyphen(ch) || ch == '\u{ad}');
                let found: Vec<&str> = WORD.find_iter(text).map(|word| word.as_str()).collect();
                let whole = usize::from(cut).min(found.len())
                    ..found.len().saturating_sub(usize::from(cuts));
                for word in found.get(whole).unwrap_or_default() {
                    let halves: Vec<&str> = word.split(['-', '\u{2010}']).collect();
                    let lower: Vec<String> =
                        halves.iter().map(|half| half.to_lowercase()).collect();
                    if halves.len() == 1 {
                        add(lower[0].clone());
                        if *word == lower[0] {
                            add(format!("={word}"));
                        }
                    }
                    for at in 1..halves.len() {
                        add(format!("{}-{}", lower[at - 1], lower[at]));
                        add(format!("{}-", lower[at - 1]));
                        add(format!("-{}", halves[at]));
                    }
                }
                cut = cuts;
            }
        }
        Self(words)
    }

    fn count(&self, key: &str) -> usize {
        self.0.get(key).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests;
