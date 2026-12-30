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
                origin: (x0, 842. - base),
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
    copy_text(&parts, &document, &[])
        .text
        .split("\n\n")
        .map(str::to_string)
        .collect()
}

/// Which paragraph holds `words`.
fn paragraph(copied: &[String], words: &str) -> usize {
    copied
        .iter()
        .position(|paragraph| paragraph.contains(words))
        .unwrap_or_else(|| panic!("{words:?} is in no paragraph of {copied:#?}"))
}

// The ask: headings stand alone, paragraphs are apart, "time-varying"
// keeps the hyphen its line ended on (the paper writes it so on page 2),
// γ and ρ are there, and a word the line break cut is whole.
#[test]
fn an_abstract_copies_as_its_heading_and_paragraphs() {
    let abstract_page = read(include_str!("disturbance_abstract.tsv"));
    let words = read(include_str!("disturbance_words.tsv"));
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
    let background = read(include_str!("diffusion_background.tsv"));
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
    let foot = read(include_str!("diffusion_foot.tsv"));
    let turn = read(include_str!("diffusion_turn.tsv"));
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

// The ask: a paragraph that a figure at the top of the next page cut in
// two is one, and the figure follows it.
#[test]
fn a_paragraph_runs_on_under_a_figure_that_opens_the_next_page() {
    let foot = read(include_str!("attention_float_foot.tsv"));
    let turn = read(include_str!("attention_float_turn.tsv"));
    let copied = whole(&[&foot, &turn], &[]);
    let joined = paragraph(&copied, "computed as a weighted sum of the values, where");
    let caption = paragraph(&copied, "Figure 2: (left) Scaled Dot-Product Attention.");
    assert!(joined < caption, "{copied:#?}");
}

// The ask, where the figure has the page to itself: the paragraph runs on
// on the page after it, and neither the footer nor the running head lands
// inside.
#[test]
fn a_paragraph_runs_on_past_a_page_that_is_all_figure() {
    let first = read(include_str!("robot_first.tsv"));
    let figure = read(include_str!("robot_figure.tsv"));
    let third = read(include_str!("robot_third.tsv"));
    let copied = whole(&[&first, &figure, &third], &[]);
    let joined = paragraph(
        &copied,
        "BeyondMimic was trained without uneven ground (34).",
    );
    let caption = paragraph(&copied, "Fig. 1. Whole-body loco-manipulation in the wild.");
    assert!(joined < caption, "{copied:#?}");
}

// The ask: a page's foot does not land in the middle of a paragraph,
// here one that stands little more than a line under the text.
#[test]
fn a_footer_close_under_the_text_stays_out_of_the_paragraph() {
    let foot = read(include_str!("disturbance_foot.tsv"));
    let turn = read(include_str!("disturbance_turn.tsv"));
    let copied = whole(&[&foot, &turn], &[]);
    paragraph(&copied, "with respect to a small residual set");
}

// The ask keeps what already copied right: a paragraph that ends on a
// footnote mark stays apart from the next page's.
#[test]
fn a_footnote_mark_after_the_stop_still_ends_a_paragraph() {
    let foot = read(include_str!("bandit_foot.tsv"));
    let turn = read(include_str!("bandit_turn.tsv"));
    let copied = whole(&[&foot, &turn], &[]);
    let ended = paragraph(&copied, "the source of our improvement.1");
    let next = paragraph(&copied, "To apply Proposition 6 in a bandit");
    assert!(ended < next, "{copied:#?}");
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
            copy_text(&[(text.clone(), 0..len)], &[text], &[]).text,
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
        include_str!("disturbance_abstract.tsv"),
        include_str!("disturbance_words.tsv"),
        include_str!("diffusion_background.tsv"),
        include_str!("diffusion_foot.tsv"),
        include_str!("diffusion_turn.tsv"),
        include_str!("attention_float_foot.tsv"),
        include_str!("attention_float_turn.tsv"),
        include_str!("robot_first.tsv"),
        include_str!("robot_figure.tsv"),
        include_str!("robot_third.tsv"),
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
        let copied = copy_text(&parts, &document, &[]).text;
        let (out, kept) = count(&mut copied.chars());
        let ranges: Vec<_> = parts.iter().map(|(_, range)| range).collect();
        assert_eq!(out, letters, "case {case}: {ranges:?}");
        assert!(
            kept <= hyphens && hyphens - kept <= breaks,
            "case {case}: {ranges:?}: {hyphens} hyphens, {kept} copied"
        );
    }
}
