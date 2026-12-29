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

use super::text::{PageText, TextChar};

/// Characters of one visual line.
struct Row {
    page: usize,
    text: String,
    left: f32,
    right: f32,
    base: f32,
    /// The font size most of its glyphs are set in.
    size: f32,
}

impl Row {
    fn of(page: usize, chars: &[TextChar]) -> Option<Self> {
        let glyphs: Vec<&TextChar> = chars
            .iter()
            .filter(|ch| ch.x1 > ch.x0 && ch.y1 > ch.y0 && !ch.ch.is_whitespace())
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
        Some(Self {
            page,
            text: chars.iter().map(|ch| ch.ch).collect(),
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
fn rows(page: usize, text: &PageText, range: Range<usize>) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for line in text.lines() {
        let line = line.start.max(range.start)..line.end.min(range.end);
        if line.is_empty() {
            continue;
        }
        for chars in text.chars[line].split(|ch| matches!(ch.ch, '\r' | '\n')) {
            match Row::of(page, chars) {
                Some(row) => rows.push(row),
                // Spaces alone belong to the row before.
                None => {
                    if let Some(last) = rows.last_mut() {
                        last.text.extend(chars.iter().map(|ch| ch.ch));
                    }
                }
            }
        }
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
    text.trim_end()
        .ends_with(['.', '!', '?', ':', '"', '\'', ')', ']', '”', '’'])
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

/// A page's running head, foot and footnotes: what stands off the text at
/// its top and bottom. A paragraph that runs on to another page goes on past
/// them, and they follow it.
fn furniture(setting: &Setting, rows: &[Row]) -> (Range<usize>, Range<usize>) {
    let apart = |above: &Row, below: &Row| {
        let drop = below.base - above.base;
        drop > 1.6 * setting.leading || (setting.small(below) && drop > 1.4 * setting.leading)
    };
    let head = (1..rows.len().min(3))
        .find(|&at| apart(&rows[at - 1], &rows[at]))
        .filter(|&at| {
            rows[..at].iter().all(|row| row.size <= 1.06 * setting.body) && brief(&rows[..at])
        })
        .unwrap_or(0);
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

/// The paragraphs of the selected ranges, in reading order. `document` is the
/// pages whose words say how a line-end hyphen is read.
pub fn copy_text(parts: &[(Arc<PageText>, Range<usize>)], document: &[Arc<PageText>]) -> String {
    let pages: Vec<Vec<Row>> = parts
        .iter()
        .enumerate()
        .map(|(page, (text, range))| rows(page, text, range.clone()))
        .collect();
    let setting = Setting::of(&pages);
    // Margins come from whole pages, however little is selected.
    let whole: Vec<Vec<Row>> = parts
        .iter()
        .enumerate()
        .map(|(page, (text, _))| rows(page, text, 0..text.chars.len()))
        .collect();
    let words = Words::of(
        &document
            .iter()
            .map(|text| rows(0, text, 0..text.chars.len()))
            .collect::<Vec<_>>(),
    );

    let mut paragraphs: Vec<String> = Vec::new();
    let mut paragraph = String::new();
    // Furniture waiting for the running paragraph to end.
    let mut aside: Vec<String> = Vec::new();
    let mut last: Option<&Row> = None;
    let mut floor = 0.;
    for (number, rows) in pages.iter().enumerate() {
        let (head, foot) = if pages.len() > 1 {
            furniture(&setting, rows)
        } else {
            (0..0, rows.len()..rows.len())
        };
        let head = if number > 0 { head } else { 0..0 };
        let foot = if number + 1 < pages.len() {
            foot
        } else {
            rows.len()..rows.len()
        };
        aside.extend(line_of(&rows[head.clone()]));
        for row in &rows[head.end..foot.start] {
            match last {
                Some(last) if !breaks(&setting, &whole[row.page], last, row, floor) => {
                    join(&mut paragraph, &row.text, &words);
                    if last.page != row.page || row.base < last.base - 1.5 * setting.leading {
                        floor = row.base;
                    } else if !setting.small(row) {
                        floor = floor.max(row.base);
                    }
                }
                _ => {
                    paragraphs.push(std::mem::take(&mut paragraph));
                    paragraphs.append(&mut aside);
                    paragraph.push_str(&row.text);
                    floor = row.base;
                }
            }
            last = Some(row);
        }
        aside.extend(line_of(&rows[foot]));
    }
    paragraphs.push(paragraph);
    paragraphs.append(&mut aside);
    paragraphs
        .iter()
        .map(|paragraph| {
            paragraph
                .replace('\u{2}', "-")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|paragraph| !paragraph.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The rows as one line; `None` for no rows.
fn line_of(rows: &[Row]) -> Option<String> {
    let texts: Vec<&str> = rows.iter().map(|row| row.text.as_str()).collect();
    (!texts.is_empty()).then(|| texts.join(" "))
}

/// A hyphen as it ends a line: PDFium reads one there as U+0002.
fn is_hyphen(ch: char) -> bool {
    matches!(ch, '-' | '\u{2}' | '\u{2010}')
}

/// Puts the line `next` on the paragraph.
fn join(paragraph: &mut String, next: &str, words: &Words) {
    let next = next.trim_start();
    let end = paragraph.trim_end().len();
    paragraph.truncate(end);
    let mut tail = paragraph.chars().rev();
    let (cut, before) = (tail.next(), tail.next());
    let starts = next.chars().next();
    if cut == Some('\u{ad}') && starts.is_some_and(char::is_alphanumeric) {
        paragraph.pop();
    } else if cut.is_some_and(is_hyphen)
        && before.is_some_and(char::is_alphanumeric)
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
mod tests {
    use super::super::text::tests::page;
    use super::*;

    /// A stretch of a page as PDFium reads it (`copy_text/*.tsv`).
    fn read(tsv: &str) -> Arc<PageText> {
        let chars = tsv
            .lines()
            .filter(|line| !line.starts_with('#'))
            .map(|line| {
                let mut fields = line.split('\t');
                let mut next = || fields.next().expect("a field");
                let code = u32::from_str_radix(next(), 16).expect("a code point");
                let [x0, y0, x1, y1, size, base] =
                    std::array::from_fn(|_| next().parse().expect("a number"));
                TextChar {
                    ch: char::from_u32(code).expect("a character"),
                    x0,
                    y0,
                    x1,
                    y1,
                    size,
                    base,
                    generated: next() == "1",
                }
            })
            .collect();
        Arc::new(PageText {
            chars,
            links: Vec::new(),
        })
    }

    fn whole(pages: &[&Arc<PageText>], document: &[&Arc<PageText>]) -> Vec<String> {
        let parts: Vec<_> = pages
            .iter()
            .map(|&page| (page.clone(), 0..page.chars.len()))
            .collect();
        let document: Vec<_> = pages
            .iter()
            .chain(document)
            .map(|&page| page.clone())
            .collect();
        copy_text(&parts, &document)
            .split("\n\n")
            .map(str::to_string)
            .collect()
    }

    // The ask: headings stand alone, paragraphs are apart, "time-varying"
    // keeps the hyphen its line ended on (the paper writes it so on page 2),
    // γ and ρ are there, and a word the line break cut is whole.
    #[test]
    fn an_abstract_copies_as_its_heading_and_paragraphs() {
        let abstract_page = read(include_str!("copy_text/disturbance_abstract.tsv"));
        let words = read(include_str!("copy_text/disturbance_words.tsv"));
        let copied = whole(&[&abstract_page], &[&words]);
        assert_eq!(copied.len(), 4, "{copied:#?}");
        assert_eq!(copied[0], "ABSTRACT");
        assert!(
            copied[1].starts_with("Binary model reference adaptive control (B-MRAC) combines"),
            "{}",
            copied[1]
        );
        assert!(copied[1].contains("the adaptation gain 𝛾 attenuates"));
        assert!(copied[1].contains("arbitrary relative degree 𝜌, using"));
        assert!(copied[1].contains("treated as a time-varying parameter"));
        assert!(
            copied[1].ends_with("to cancel the initial error."),
            "{}",
            copied[1]
        );
        assert_eq!(copied[2], "1 Introduction");
        assert!(copied[3].contains("Two of its limi"), "{}", copied[3]);
    }

    // The ask: on a page with formulas, a paragraph's last words stay with
    // it, a display formula is not strewn over several, and the section
    // heading stands alone.
    #[test]
    fn a_page_with_formulas_keeps_each_paragraph_whole() {
        let background = read(include_str!("copy_text/diffusion_background.tsv"));
        let copied = whole(&[&background], &[]);
        let starts: Vec<String> = copied
            .iter()
            .map(|paragraph| paragraph.chars().take(24).collect())
            .collect();
        assert_eq!(
            starts,
            [
                "Diffusion models are str",
                "Despite their sample qua",
                "2 Background",
                "Diffusion models [53] ar",
                "pθ(x0:T ) := p(xT ) Y T ",
                "What distinguishes diffu",
                "q(x1:T |x0) := Y T t=1 q",
                "Training is performed",
            ],
            "{copied:#?}"
        );
        assert!(
            copied[3].ends_with("transitions starting at p(xT ) = N (xT ; 0, I):"),
            "{}",
            copied[3]
        );
    }

    // The ask: a paragraph that runs on to the next page is one, and the
    // page number between follows it.
    #[test]
    fn a_paragraph_runs_on_past_the_page_number() {
        let foot = read(include_str!("copy_text/diffusion_foot.tsv"));
        let turn = read(include_str!("copy_text/diffusion_turn.tsv"));
        let copied = whole(&[&foot, &turn], &[]);
        let joined = copied
            .iter()
            .position(|paragraph| {
                paragraph.contains("The receiver, at any time t, has the partial information")
            })
            .unwrap_or_else(|| panic!("{copied:#?}"));
        assert_eq!(
            copied.get(joined + 1).map(String::as_str),
            Some("6"),
            "{copied:#?}"
        );
    }

    // textglide's `isSuspended`, `keepsHyphen` and `COMPOUND_RE`.
    #[test]
    fn a_line_end_hyphen_is_read_as_textglide_reads_it() {
        for (lines, copied) in [
            // A half that waits for its other half.
            (
                ["both pre-", "and post-training"],
                "both pre- and post-training",
            ),
            // A compound by its first half.
            (["a well-", "known result"], "a well-known result"),
            // Few programs leave one letter behind.
            (["the p-", "value"], "the p-value"),
            // Numbers keep theirs.
            (["in 1990-", "1995"], "in 1990-1995"),
            // A word the line cut.
            (["an ex-", "ponential"], "an exponential"),
        ] {
            let text = Arc::new(page(&lines));
            let len = text.chars.len();
            assert_eq!(
                copy_text(&[(text.clone(), 0..len)], &[text]),
                copied,
                "{lines:?}"
            );
        }
    }

    // The ask: a copy brings every letter. Whatever stretch of whatever pages
    // is selected, each character comes out as often as it went in; only a
    // hyphen may go, and at most one for each line break.
    #[test]
    fn any_selection_copies_every_character_it_holds() {
        let pages = [
            include_str!("copy_text/disturbance_abstract.tsv"),
            include_str!("copy_text/disturbance_words.tsv"),
            include_str!("copy_text/diffusion_background.tsv"),
            include_str!("copy_text/diffusion_foot.tsv"),
            include_str!("copy_text/diffusion_turn.tsv"),
        ]
        .map(read);
        let hyphen = |ch: char| matches!(ch, '-' | '\u{2}' | '\u{2010}' | '\u{ad}');
        let count = |chars: &mut dyn Iterator<Item = char>| {
            let mut letters = std::collections::BTreeMap::new();
            let mut hyphens = 0;
            for ch in chars.filter(|ch| !ch.is_whitespace()) {
                if hyphen(ch) {
                    hyphens += 1;
                } else {
                    *letters.entry(ch).or_insert(0) += 1;
                }
            }
            (letters, hyphens)
        };
        // xorshift64, so that a failing case comes back on every run.
        let mut state = 0x1087_u64;
        let mut below = |bound: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % bound as u64) as usize
        };
        for case in 0..600 {
            let mut parts: Vec<(Arc<PageText>, Range<usize>)> = (0..1 + below(3))
                .map(|_| {
                    let page = pages[below(pages.len())].clone();
                    let all = 0..page.chars.len();
                    (page, all)
                })
                .collect();
            let start = below(parts[0].1.end);
            parts[0].1.start = start;
            let last = parts.len() - 1;
            let from = parts[last].1.start;
            parts[last].1.end = from + 1 + below(parts[last].1.end - from);
            let selected = || {
                parts
                    .iter()
                    .flat_map(|(page, range)| &page.chars[range.clone()])
                    .map(|c| c.ch)
            };
            let (letters, hyphens) = count(&mut selected());
            let breaks = selected().filter(|&ch| ch == '\n').count() + parts.len();
            let document: Vec<_> = parts.iter().map(|(page, _)| page.clone()).collect();
            let copied = copy_text(&parts, &document);
            let (out, kept) = count(&mut copied.chars());
            let ranges: Vec<_> = parts.iter().map(|(_, range)| range).collect();
            assert_eq!(out, letters, "case {case}: {ranges:?}");
            assert!(
                kept <= hyphens && hyphens - kept <= breaks,
                "case {case}: {ranges:?}: {hyphens} hyphens, {kept} copied"
            );
        }
    }
}
