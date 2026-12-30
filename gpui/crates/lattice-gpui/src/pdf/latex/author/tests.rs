//! `page.json` is page 4 of arXiv 1706.03762v7 as PDFium reads it, cut to
//! equation 1 and the footnote with their sentences, in the rows of
//! `latex/pages.json`; `paper.md` is those paragraphs of the full text the
//! library saves for that paper.

use super::super::super::text::{PageText, TextChar};
use super::super::{Formula, Glyph, PageFormulas, Replacements, replacements};
use super::source::{Item, items};
use super::*;

const MARKDOWN: &str = include_str!("paper.md");
/// The footnote's sum, as its author wrote it.
const SUM: &str = r"q\cdot k=\sum_{i=1}^{d_{k}}q_{i}k_{i}";

type Row = (u32, f32, f32, f32, f32, f32, f32, f32, f32, u8);

fn page() -> PageText {
    let rows: Vec<Row> = serde_json::from_str(include_str!("page.json")).unwrap();
    let chars = rows
        .into_iter()
        .map(
            |(ch, x0, y0, x1, y1, size, base, x, y, generated)| TextChar {
                ch: char::from_u32(ch).unwrap(),
                x0,
                y0,
                x1,
                y1,
                size,
                base,
                origin: (x, y),
                generated: generated != 0,
            },
        )
        .collect();
    PageText {
        chars,
        links: Vec::new(),
    }
}

/// The characters the footnote's sum is read as: from the "q" after "their
/// dot product," to the last before ", has mean".
fn sum_on(page: &PageText) -> Range<usize> {
    let shown: String = page.chars.iter().map(|ch| ch.ch).collect();
    let at = |needle: &str| shown[..shown.find(needle).unwrap()].chars().count();
    let start = at("q · k");
    let end = at(", has mean 0");
    start..end
}

fn taken(
    page: &PageText,
    range: &Range<usize>,
    found: &PageFormulas,
    markdown: &str,
) -> (String, Replacements) {
    let text = AuthorText::new(markdown).unwrap();
    let taken = replacements(page, range, found, Some(&text));
    (
        taken.written(range.start, &page.chars[range.clone()]),
        taken,
    )
}

fn whole(markdown: &str, found: &PageFormulas) -> String {
    let page = page();
    taken(&page, &(0..page.chars.len()), found, markdown).0
}

// The ask: a formula of a saved paper copies as its author wrote it, with no
// help from the formula finder (so without a network or when it is late), the
// plan's check on the footnote of 1706.03762v7 and without equation numbers.
#[test]
fn a_saved_papers_formulas_copy_as_their_author_wrote_them() {
    let written = whole(MARKDOWN, &PageFormulas::default());
    assert!(written.contains(&format!("${SUM}$")), "{written}");
    let attention = r"$$\mathrm{Attention}(Q,K,V)=\mathrm{softmax}(\frac{QK^{T}}{\sqrt{d_{k}}})V$$";
    assert!(written.contains(attention), "{written}");
    assert!(!written.contains("(1)"), "{written}");
}

/// The formula finder's reading of the sum, spelled its own way.
const FOUND: &str = r"q \cdot k = \sum_{i = 1}^{d_k} q_i k_i";

fn found(page: &PageText) -> PageFormulas {
    let glyphs = page.chars[sum_on(page)]
        .iter()
        .filter(|ch| !blank(ch))
        .map(|ch| Glyph(ch.origin.0, ch.origin.1, u8::from(ch.ch == 'P')))
        .collect();
    PageFormulas {
        formulas: vec![Formula {
            tex: FOUND.to_string(),
            display: false,
            opens: false,
            continues: false,
            glyphs,
        }],
        unsure: Vec::new(),
    }
}

// The ask: the author's LaTeX comes first; an author's own command that would
// not compile elsewhere gives way to the formula finder's reading, and a
// common one is written in its standard spelling.
#[test]
fn the_authors_spelling_comes_first_unless_it_compiles_only_at_home() {
    let found = found(&page());
    let written = whole(MARKDOWN, &found);
    assert!(
        written.contains(SUM) && !written.contains(FOUND),
        "{written}"
    );

    let own = MARKDOWN.replace(SUM, &SUM.replace("q\\cdot", "\\myvec{q}\\cdot"));
    let written = whole(&own, &found);
    assert!(written.contains(FOUND), "{written}");
    assert!(!written.contains("myvec"), "{written}");

    let common = MARKDOWN.replace(SUM, &SUM.replace("q\\cdot", "\\bm{q}\\cdot"));
    let written = whole(&common, &found);
    assert!(written.contains(r"$\boldsymbol{q}\cdot k="), "{written}");
}

// The rule: the author's LaTeX is written only where the page agrees with its
// letters, digits, "+" and "=" and where they stand, so a full text of another
// version of the paper writes nothing over a changed formula. Bounded: every
// removal of one of those from the sum, every replacement by or insertion of
// k, z, 7, 9, + and = beside them, and five rearrangements.
#[test]
fn a_formula_that_differs_from_the_page_in_a_letter_or_sign_is_not_written() {
    // Letters that spell a command are not on the page.
    let mut command = false;
    let shown: Vec<usize> = SUM
        .char_indices()
        .filter(|&(_, ch)| {
            command = ch == '\\' || command && ch.is_ascii_alphabetic();
            !command && (ch.is_ascii_alphanumeric() || ch == '=')
        })
        .map(|(at, _)| at)
        .collect();
    let mut mutants = Vec::new();
    for &at in &shown {
        let (before, after) = (&SUM[..at], &SUM[at + 1..]);
        mutants.push(format!("{before}{after}"));
        for other in ["k", "z", "7", "9", "+", "="] {
            if SUM[at..at + 1] != *other {
                mutants.push(format!("{before}{other}{after}"));
            }
            mutants.push(format!("{before}{{{other}}}{}", &SUM[at..]));
        }
    }
    // The same letters elsewhere: two factors the other way round, an index
    // raised, a limit lowered.
    for (from, to) in [
        ("q_{i}k_{i}", "k_{i}q_{i}"),
        ("q\\cdot k", "k\\cdot q"),
        ("q_{i}k", "q^{i}k"),
        ("^{d_{k}}", "_{d_{k}}"),
        ("d_{k}", "k_{d}"),
    ] {
        assert!(SUM.contains(from), "{from}");
        mutants.push(SUM.replacen(from, to, 1));
    }
    let page = page();
    let all = 0..page.chars.len();
    let written: Vec<&String> = mutants
        .iter()
        .filter(|mutant| {
            let markdown = MARKDOWN.replace(SUM, mutant);
            let (written, _) = taken(&page, &all, &PageFormulas::default(), &markdown);
            written.contains(&format!("${mutant}$"))
        })
        .collect();
    assert!(written.is_empty(), "{written:#?}");
}

// The rule: only a formula selected whole is replaced. Bounded: every
// selection that starts and ends from 8 characters before the sum to 8 after.
#[test]
fn an_authors_formula_is_written_only_when_selected_whole() {
    let page = page();
    let sum = sum_on(&page);
    let around = sum.start - 8..sum.end + 8;
    for start in around.clone() {
        for end in start + 1..around.end {
            let (written, _) = taken(&page, &(start..end), &PageFormulas::default(), MARKDOWN);
            let holds = start <= sum.start
                && (end..sum.end.max(end)).all(|at| at >= sum.end || blank(&page.chars[at]));
            assert_eq!(written.contains(SUM), holds, "{start}..{end}: {written}");
        }
    }
}

// The ask: a PDF that is not a saved arXiv paper's copies as before.
#[test]
fn a_captured_pages_text_places_no_formulas() {
    let web = MARKDOWN.replace(
        "https://arxiv.org/abs/1706.03762v7",
        "https://example.org/a",
    );
    assert!(AuthorText::new(&web).is_none());
}

// The bug: arxiv2md escapes a table cell's bars for Markdown, and "\|" copied
// as written would be TeX's double bar. From the full text of arXiv
// 2402.03300v3.
#[test]
fn a_table_cells_bars_are_single_and_a_lines_double_bar_stays() {
    let row = r"| RFT | $q\sim P_{sft}(Q)$, $o\sim\pi_{sft}(O\|q)$ | Rule |";
    let line = r"the norm $\|x\|$";
    let formulas: Vec<String> = items(&format!("{row}\n\n{line}\n"))
        .into_iter()
        .filter_map(|item| match item {
            Item::Formula { tex, .. } => Some(tex),
            _ => None,
        })
        .collect();
    assert_eq!(
        formulas,
        [r"q\sim P_{sft}(Q)", r"o\sim\pi_{sft}(O|q)", r"\|x\|"]
    );
}
