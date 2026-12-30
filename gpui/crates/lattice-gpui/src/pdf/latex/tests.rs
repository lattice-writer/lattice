//! `formulas.pdf` is `formulas.tex` compiled, and `formulas.json` is what the
//! helper finds on it (`gpui/islands/pdf-latex/session.test.ts` holds it to
//! that). `pages.json` holds the lines around formulas of arXiv papers, as
//! PDFium read them, with what textglide made of them.
//! `stacked.pdf` is `stacked.tex` compiled: formulas of arXiv papers that the
//! order checks once refused, fractions of six parts in every pair, then
//! fractions whose parts differ only in their scripts or carry both of them,
//! and the pages a moved script is tried on.

use std::sync::Arc;

use super::super::copied::{DISPLAY, INLINE, escaped};
use super::super::copy_text::copy_text;
use super::super::text::{PageText, TextChar};
use super::*;
use crate::pdf::engine::tests::engine;

fn fixture() -> (Arc<PageText>, PageFormulas) {
    let bytes = include_bytes!("formulas.pdf").to_vec();
    let document = engine().new_document();
    let info = futures::executor::block_on(engine().open(document, bytes))
        .unwrap()
        .unwrap();
    let page = futures::executor::block_on(engine().text(document, info.generation, 0))
        .unwrap()
        .unwrap();
    let found = serde_json::from_str(include_str!("formulas.json")).unwrap();
    (page, found)
}

/// `(character, x0, y0, x1, y1, size, baseline, origin x, origin y, generated)`
type Row = (u32, f32, f32, f32, f32, f32, f32, f32, f32, u8);

#[derive(Deserialize)]
struct Excerpt {
    name: String,
    paper: String,
    chars: Vec<Row>,
    formula: Formula,
    /// The formulas after the first, where the excerpt has more.
    #[serde(default)]
    more: Vec<Formula>,
}

/// The excerpt `name`: its page, what was found on it, and what it is.
fn page_of(name: &str) -> (Arc<PageText>, PageFormulas, String) {
    let excerpts: Vec<Excerpt> = serde_json::from_str(include_str!("pages.json")).unwrap();
    let excerpt = excerpts.into_iter().find(|one| one.name == name).unwrap();
    let chars = excerpt
        .chars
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
    let what = excerpt.paper + ": " + &excerpt.formula.tex;
    let page = PageText {
        chars,
        links: Vec::new(),
    };
    let found = PageFormulas {
        formulas: std::iter::once(excerpt.formula)
            .chain(excerpt.more)
            .collect(),
        unsure: Vec::new(),
    };
    (Arc::new(page), found, what)
}

/// What the whole excerpt `name` copies as, and how it was taken.
fn excerpt(name: &str) -> (String, Replacements, String) {
    let (page, found, what) = page_of(name);
    let taken = replacements(&page, &(0..page.chars.len()), &found, None);
    (taken.written(0, &page.chars), taken, what)
}

/// What ⌘C writes for the whole of `page`.
fn copied(page: &Arc<PageText>, found: &PageFormulas) -> (String, Replacements) {
    let range = 0..page.chars.len();
    let taken = replacements(page, &range, found, None);
    let text = copy_text(
        &[(page.clone(), range.clone())],
        std::slice::from_ref(page),
        &[taken],
    )
    .text;
    (text, replacements(page, &range, found, None))
}

// The ask: where textglide is known to read a page wrongly, the page's own
// characters are copied. Each of these was read off arXiv papers. An eighth,
// a blackboard E written as a bold one, is not held: PDFium reads both faces
// as "E", so nothing here tells them apart.
#[test]
fn the_known_misreadings_keep_the_pages_characters() {
    let written: Vec<String> = [
        // "5.6 −.06", two numbers, as a subtraction.
        "sign",
        // A table's row of column heads, as one display formula.
        "row",
        // A footnote's number, as an exponent of the name before it.
        "footnote",
        // The rule between two rows of a table, as a fraction's bar.
        "rule",
        // An algorithm's comment mark, pointing the other way.
        "triangle",
        // Cells of a table, as a fraction of two rows.
        "table",
        // A formula whose large parentheses textglide left out.
        "delimiters",
    ]
    .into_iter()
    .map(page_of)
    .filter(|(page, found, _)| {
        let range = 0..page.chars.len();
        let taken = replacements(page, &range, found, None);
        let own: String = page.chars.iter().map(|ch| ch.ch).collect();
        (taken.count, taken.missed.len()) != (0, 1) || taken.written(0, &page.chars) != own
    })
    .map(|(_, _, what)| what)
    .collect();
    assert!(written.is_empty(), "{written:#?}");
}

// The ask: only a formula selected and read whole is replaced, one that a
// line break cut too.
#[test]
fn a_formula_cut_by_a_line_break_is_written_only_whole() {
    let (page, found, what) = page_of("broken");
    let (written, taken) = copied(&page, &found);
    assert!(
        written.contains(r"$t \sim \mathcal{U}[0, 1]$"),
        "{what}: {written}"
    );
    assert_eq!((taken.count, taken.missed.len()), (1, 0), "{what}");
    for broken in 0..2 {
        let mut found = found.clone();
        found.formulas[broken].tex.push('9');
        let taken = replacements(&page, &(0..page.chars.len()), &found, None);
        assert_eq!(
            (taken.count, taken.missed.len()),
            (0, 1),
            "{what}: {broken}"
        );
    }
    // Where the first half ends.
    let cut = (0..page.chars.len())
        .find(|&at| page.chars[at].base > page.chars[0].base + 5.)
        .unwrap();
    for range in [0..cut, cut..page.chars.len()] {
        let taken = replacements(&page, &range, &found, None);
        assert_eq!(taken.count, 0, "{what}: {range:?}");
    }
}

// The ask: a display formula is written without its number, and only its own:
// a list's label in the next column, or another equation's number, stays.
#[test]
fn a_number_in_the_next_column_stays_in_the_copy() {
    let (page, found, what) = page_of("columns");
    let (written, taken) = copied(&page, &found);
    assert!(written.contains("$$a + b = c$$"), "{what}: {written}");
    assert!(written.contains("$$u + v = w$$"), "{what}: {written}");
    assert!(
        written.contains("(2) The second item."),
        "{what}: {written}"
    );
    assert!(written.contains("(7)"), "{what}: {written}");
    assert_eq!(taken.missed.len(), 0, "{what}");

    // The same list with its label hung further out than a word's space.
    let (mut page, found, _) = page_of("columns");
    let line = *page.chars.iter().find(|ch| ch.ch == 'T').unwrap();
    for ch in &mut Arc::make_mut(&mut page).chars {
        if ch.base == line.base && ch.x0 >= line.x0 {
            ch.x0 += 10.;
            ch.x1 += 10.;
            ch.origin.0 += 10.;
        }
    }
    let (written, _) = copied(&page, &found);
    assert!(written.contains("(2)"), "{what}: {written}");

    // Nor does a heading over both columns that ends where the label does
    // make it the formula's, even one centred on the formula.
    let end = page
        .chars
        .iter()
        .filter(|ch| ch.base == line.base && ch.ch == ')');
    let end = end.map(|ch| ch.x1).fold(f32::MIN, f32::max);
    let own = |name| {
        let mut row = page.chars.iter().filter(|ch| ch.base == line.base);
        row.find(|ch| ch.ch == name).unwrap()
    };
    let head = own('a').x0 + own('c').x1 - end;
    let step = (end - head) / 37.;
    let heading = (0..37).map(|at| {
        let mut ch = line;
        (ch.x0, ch.x1) = (head + at as f32 * step, head + (at + 1) as f32 * step);
        (ch.y0, ch.y1, ch.base) = (92., 102., 100.);
        ch.origin = (ch.x0, 100.);
        ch
    });
    Arc::make_mut(&mut page).chars.extend(heading);
    let (written, _) = copied(&page, &found);
    assert!(written.contains("(2)"), "{what}: {written}");

    // Nor a line across both columns that starts on the left one's margin.
    // Where the page's first line starts, the heading above left out.
    let margin = page.chars[0].x0;
    let step = (end - margin) / 60.;
    let caption = (0..60).map(|at| {
        let mut ch = line;
        (ch.x0, ch.x1) = (margin + at as f32 * step, margin + (at + 1) as f32 * step);
        (ch.y0, ch.y1, ch.base) = (72., 82., 80.);
        ch.origin = (ch.x0, 80.);
        ch
    });
    Arc::make_mut(&mut page).chars.extend(caption);
    let (written, _) = copied(&page, &found);
    assert!(written.contains("(2)"), "{what}: {written}");
}

// The ask: a copy loses no character. A math font without a Unicode map puts
// a letter on its slot's code, and γ's is a line end's: the "greek" excerpt
// with its ε, read as code 15, made the γ of code 13.
#[test]
fn a_formula_that_begins_on_a_line_ends_code_is_copied() {
    let (mut page, mut found, what) = page_of("greek");
    let Glyph(x, y, _) = found.formulas[0].glyphs[0];
    let lead = page
        .chars
        .iter()
        .position(|ch| (ch.origin.0 - x).abs() < 0.5 && (ch.origin.1 - y).abs() < 0.5)
        .expect("the formula's ε");
    // PDFium's line ends have no box.
    let ch = &mut Arc::make_mut(&mut page).chars[lead];
    (ch.ch, ch.x0, ch.y0, ch.x1, ch.y1) = ('\r', 0., 0., 0., 0.);
    found.formulas[0].tex = found.formulas[0].tex.replace("epsilon", "gamma");
    let formula = r"$\boldsymbol{\gamma} \sim \mathcal{N}(\mathbf{0}, \mathbf{I})$";
    let (written, _) = copied(&page, &found);
    assert!(written.contains(formula), "{what}: {written:?}");
    // And where the selection starts on it with nothing else on its line, the
    // words before it a line up.
    for ch in &mut Arc::make_mut(&mut page).chars[..lead] {
        if ch.has_box() {
            ch.y0 -= 20.;
            ch.y1 -= 20.;
            ch.base -= 20.;
        }
    }
    let range = lead..page.chars.len();
    let taken = replacements(&page, &range, &found, None);
    let text = copy_text(&[(page.clone(), range)], &[page], &[taken]).text;
    assert!(text.starts_with(formula), "{what}: {text:?}");
}

// The ask: an older paper's math fonts give PDFium control codes for Greek
// letters, and a sign built of two glyphs stands on one point. Both are
// formulas all the same.
#[test]
fn a_formula_pdfium_reads_poorly_is_still_written() {
    for (name, tex) in [
        (
            "greek",
            r"$\boldsymbol{\epsilon} \sim \mathcal{N}(\mathbf{0}, \mathbf{I})$",
        ),
        ("composed", r"$j \ne i$"),
    ] {
        let (written, taken, what) = excerpt(name);
        assert_eq!((taken.count, taken.missed.len()), (1, 0), "{what}");
        assert!(written.contains(tex), "{what}: {written}");
    }
}

// The ask: formulas become LaTeX and the prose stays as it is, an inline one in
// `$…$`, a display one as a paragraph of its own in `$$…$$` without its
// number; pasted into LaTeX source, the prose's `%`, `&`, `_` and `#` are
// escaped.
#[test]
fn a_page_copies_with_its_formulas_as_latex() {
    let (page, found) = fixture();
    let range = 0..page.chars.len();
    let taken = replacements(&page, &range, &found, None);
    let copied = copy_text(&[(page.clone(), range)], &[page], &[taken]);
    let display = r"$$q(x_t\; \mid\, x_0) = \mathcal{N}(x_t; \sqrt{\bar{\alpha}_t}\, x_0, (1 - \bar{\alpha}_t)I),$$";
    let expected = |percent: &str, and: &str, under: &str, hash: &str| {
        format!(
            "A step keeps 50{percent} of the noise when $\\beta_t = \\frac{{1}}{{2}}$ holds1 in the R{and}D runs. \
             We write $\\alpha_t = 1 - \\beta_t$ and draw $x_t$ from\n\n\
             {display}\n\n\
             for every step $t \\in \\{{1, \\dots, T\\}}$, as in item{under}3, {hash}4.\n\n\
             1The note is here."
        )
    };
    assert_eq!(copied.text, expected("%", "&", "_", "#"));
    assert_eq!(
        escaped(&copied.text, &copied.escapes),
        Some(expected("\\%", "\\&", "\\_", "\\#"))
    );
}

/// The characters each formula's glyphs are drawn from.
fn glyph_characters(page: &PageText, found: &PageFormulas) -> Vec<Vec<usize>> {
    found
        .formulas
        .iter()
        .map(|formula| {
            (0..page.chars.len())
                .filter(|&index| {
                    let ch = &page.chars[index];
                    !ch.generated
                        && ch.ch != ' '
                        && formula.glyphs.iter().any(|glyph| {
                            (ch.origin.0 - glyph.0).abs() < 0.5
                                && (ch.origin.1 - glyph.1).abs() < 0.5
                        })
                })
                .collect()
        })
        .collect()
}

/// The fixture's formulas as a copy writes them.
const WRITTEN: [&str; 5] = [
    r"$\beta_t = \frac{1}{2}$",
    r"$\alpha_t = 1 - \beta_t$",
    "$x_t$",
    r"$$q(x_t\; \mid\, x_0) = \mathcal{N}(x_t; \sqrt{\bar{\alpha}_t}\, x_0, (1 - \bar{\alpha}_t)I),$$",
    r"$t \in \{1, \dots, T\}$",
];

// The asks, over every selection of a page: a formula is written as LaTeX
// when, and only when, all of it is selected (its number may be left out), and
// every character that is no written formula's is copied as it stands.
#[test]
fn a_selection_takes_only_the_formulas_it_holds_whole() {
    let (page, found) = fixture();
    let own = glyph_characters(&page, &found);
    assert_eq!(own.len(), WRITTEN.len());
    assert!(own.iter().all(|chars| !chars.is_empty()));
    // The display's number, which textglide does not list.
    let number = (0..page.chars.len() - 2)
        .find(|&at| {
            (at..at + 3)
                .map(|index| page.chars[index].ch)
                .eq("(1)".chars())
        })
        .unwrap();
    let display = 3;
    let length = page.chars.len();
    for range in (0..=length).flat_map(|from| (from..=length).map(move |to| from..to)) {
        let taken = replacements(&page, &range, &found, None);
        let whole: Vec<usize> = (0..own.len())
            .filter(|&at| own[at].iter().all(|index| range.contains(index)))
            .collect();
        assert_eq!(taken.count, whole.len(), "{range:?}");

        // Each whole formula where its first character stood, in place of
        // its characters and, a display's, of its number.
        let expected: String = range
            .clone()
            .map(
                |index| match whole.iter().find(|&&at| own[at].contains(&index)) {
                    Some(&at) if own[at][0] == index => WRITTEN[at].to_string(),
                    Some(_) => String::new(),
                    None if whole.contains(&display) && (number..number + 3).contains(&index) => {
                        String::new()
                    }
                    None => page.chars[index].ch.to_string(),
                },
            )
            .collect();
        let written = taken
            .written(range.start, &page.chars[range.clone()])
            .replace([INLINE, DISPLAY], "");
        // The blanks inside a formula leave with it.
        let visible = |text: &str| text.split_whitespace().collect::<String>();
        assert_eq!(visible(&written), visible(&expected), "{range:?}");
    }
}

// The ask: the LaTeX's letters and digits are the page's. A formula with any
// one of its Latin letters or digits dropped, or with "k", "z", "7" or "9"
// put in its place or before it, is not written.
#[test]
fn latex_whose_letters_are_not_the_pages_is_not_written() {
    let (page, found) = fixture();
    let all = 0..page.chars.len();
    let formulas = found.formulas.len();
    for at in 0..formulas {
        let (tex, _) = without_tag(&found.formulas[at].tex);
        // Letters and digits that stand for themselves, not a command's name.
        let mut command = false;
        let places: Vec<usize> = tex
            .char_indices()
            .filter(|&(_, ch)| {
                command = ch == '\\' || (command && ch.is_ascii_alphabetic());
                !command && ch.is_ascii_alphanumeric()
            })
            .map(|(at, _)| at)
            .collect();
        for place in places {
            let old = &tex[place..=place];
            let changed = ["k", "z", "7", "9"]
                .into_iter()
                .filter(|&new| new != old)
                .flat_map(|new| {
                    let mut replaced = tex.clone();
                    replaced.replace_range(place..=place, new);
                    let mut added = tex.clone();
                    added.insert_str(place, new);
                    [replaced, added]
                })
                .chain([format!("{}{}", &tex[..place], &tex[place + 1..])]);
            for changed in changed {
                let mut found = found.clone();
                found.formulas[at].tex = changed.clone();
                let taken = replacements(&page, &all, &found, None);
                assert_eq!(
                    (taken.count, taken.missed.len()),
                    (formulas - 1, 1),
                    "{changed}"
                );
            }
        }
    }
}

// The ask: nor are they in another order, "21" for "12".
#[test]
fn latex_with_the_pages_letters_in_another_order_is_not_written() {
    for (name, tex) in [
        ("composed", r"i \ne j"),
        (
            "greek",
            r"\boldsymbol{\epsilon} \sim \mathcal{N}(\mathbf{I}, \mathbf{0})",
        ),
    ] {
        let (page, mut found, what) = page_of(name);
        found.formulas[0].tex = tex.into();
        let taken = replacements(&page, &(0..page.chars.len()), &found, None);
        assert_eq!((taken.count, taken.missed.len()), (0, 1), "{what}: {tex}");
    }
}

// The ask: an index is no digit of the number beside it. "x_1 = 12" is not
// "x_1 = 21", though "1" then "2" can be picked out of "x121", nor is
// "x_{12} = 21" the "x_{21} = 21" its line's "21" can be borrowed from.
#[test]
fn a_scripts_digits_stand_for_no_digit_on_the_line() {
    let line = |text: &str, index: &str| {
        let set = |ch: char, x0: f32, size: f32, base: f32| TextChar {
            ch,
            x0,
            x1: x0 + size / 2.,
            y0: base - size,
            y1: base,
            size,
            base,
            origin: (x0, base),
            generated: false,
        };
        // The index follows the line's first letter, as TeX sets it, and the
        // rest of the line follows the index.
        let after = 6. + 3.5 * index.len() as f32;
        let main = text.chars().enumerate().map(|(at, ch)| {
            let x0 = if at == 0 {
                0.
            } else {
                after + 6. * (at - 1) as f32
            };
            set(ch, x0, 10., 100.)
        });
        let small = index.chars().enumerate();
        let small = small.map(|(at, ch)| set(ch, 5. + 3.5 * at as f32, 7., 102.));
        main.chain(small).collect::<Vec<_>>()
    };
    let same = |tex: &str, chars: &[TextChar]| same_letters(tex, chars.iter());
    let one = line("x=12", "1");
    assert!(same("x_1 = 12", &one));
    assert!(!same("x_1 = 21", &one));
    let two = line("x=21", "12");
    assert!(same("x_{12} = 21", &two));
    assert!(!same("x_{21} = 21", &two));
    // Nor is an index an exponent.
    let mut powered = line("x", "1");
    powered.extend(line("", "2").into_iter().map(|mut ch| {
        ch.base = 96.;
        ch
    }));
    assert!(same("x_1^2", &powered));
    assert!(!same("x_2^1", &powered));
    // Nor does a font's name before an index make it a letter of the line.
    assert!(same(r"x_{\mathrm{m}} + 1", &line("x+1", "m")));
}

// The ask: a digit stays with its letter. "x_1 + g_2" is not "x_2 + g_1",
// whatever baselines the two indices stand on, nor is "x_1 + y" "x + y_1".
#[test]
fn a_script_stays_with_its_letter() {
    let set = |(ch, x0, size, base): (char, f32, f32, f32)| TextChar {
        ch,
        x0,
        x1: x0 + size / 2.,
        y0: base - size,
        y1: base,
        size,
        base,
        origin: (x0, base),
        generated: false,
    };
    let same = |tex: &str, chars: &[TextChar]| same_letters(tex, chars.iter());
    let two = [
        ('x', 0., 10., 100.),
        ('1', 5., 7., 101.5),
        ('+', 12., 10., 100.),
        ('g', 20., 10., 100.),
        ('2', 25., 7., 102.5),
    ]
    .map(set);
    assert!(same("x_1 + g_2", &two));
    assert!(!same("x_2 + g_1", &two));
    let one = [
        ('x', 0., 10., 100.),
        ('1', 5., 7., 102.),
        ('+', 12., 10., 100.),
        ('y', 20., 10., 100.),
    ]
    .map(set);
    assert!(same("x_1 + y", &one));
    assert!(!same("x + y_1", &one));
}

// The ask: nor do a fraction's parts change places, full size in a display or
// small in a line.
#[test]
fn a_fraction_is_written_the_right_way_up() {
    let set = |(ch, x0, size, base): (char, f32, f32, f32)| TextChar {
        ch,
        x0,
        x1: x0 + size / 2.,
        y0: base - size,
        y1: base,
        size,
        base,
        origin: (x0, base),
        generated: false,
    };
    let same = |tex: &str, chars: &[TextChar]| same_letters(tex, chars.iter());
    let display = [('1', 0., 10., 93.), ('2', 0., 10., 107.)].map(set);
    assert!(same(r"\frac{1}{2}", &display));
    assert!(!same(r"\frac{2}{1}", &display));
    let inline = [
        ('a', 0., 10., 100.),
        ('1', 6., 7., 96.),
        ('2', 6., 7., 103.5),
    ]
    .map(set);
    assert!(same(r"a\frac{1}{2}", &inline));
    assert!(!same(r"a\frac{2}{1}", &inline));
    let long = [
        ('1', 0., 10., 93.),
        ('2', 5.5, 10., 93.),
        ('2', 0., 10., 107.),
        ('1', 5.5, 10., 107.),
    ]
    .map(set);
    assert!(same(r"\frac{12}{21}", &long));
    assert!(!same(r"\frac{21}{12}", &long));
    // Nor by way of a "1" that stands after the fraction.
    let followed = [
        ('2', 0., 10., 93.),
        ('1', 0., 10., 107.),
        ('+', 8., 10., 100.),
        ('1', 16., 10., 100.),
    ]
    .map(set);
    assert!(same(r"\frac{2}{1} + 1", &followed));
    assert!(!same(r"\frac{1}{2} + 1", &followed));
    // One too long to check is left as it is.
    let line = |count: usize| {
        (0..count)
            .map(|at| set(('x', at as f32 * 6., 10., 100.)))
            .collect::<Vec<_>>()
    };
    assert!(same(&"x".repeat(512), &line(512)));
    assert!(!same(&"x".repeat(513), &line(513)));
    let spaced = |length: usize| format!("x{}", " ".repeat(length - 1));
    assert!(same(&spaced(8192), &line(1)));
    assert!(!same(&spaced(8193), &line(1)));
}

// The ask: a paste adds backslashes to the text on the clipboard and nothing
// else, whatever some other program wrote beside it.
#[test]
fn a_paste_only_escapes_the_text_on_the_clipboard() {
    assert_eq!(escaped("a%b_", &[1, 3]), Some(r"a\%b\_".into()));
    for (text, escapes) in [
        ("abc", vec![1]),
        ("a%b", vec![3]),
        ("a%b", vec![9]),
        ("a%b_", vec![3, 1]),
        ("a%", vec![1, 1]),
        ("é%", vec![1]),
    ] {
        assert_eq!(escaped(text, &escapes), None, "{text} {escapes:?}");
    }
}

// The ask: text from a file nobody vouches for reaches the user's document only
// as a formula.
#[test]
fn latex_that_is_more_than_a_formula_is_not_safe() {
    for tex in [
        r"\input{secrets}",
        r"\write18{rm}",
        r"\def\x{y}",
        r"x$ \jobname $",
        r"x % y",
        r"x^^5c",
        r"a} b {c",
        r"\begin{filecontents}{a}x\end{filecontents}",
        "a\n\nb",
        // Commands of no list, among them ones that only LaTeX packages know.
        r"\jobname",
        r"x + \href{http://a}{b}",
        r"\ShellEscape{ls}",
        r"\lstinputlisting{a}",
        r"\begin {aligned} x \end {aligned}",
        r"\begin{aligned} x \end{matrix}",
        r"\end{matrix} x \begin{matrix}",
    ] {
        assert!(!is_safe(tex), "{tex}");
    }
    assert!(is_safe(
        r"\begin{aligned} \{x\} &= \left(\frac{1}{2}\right) \\ y &= \text{if} \end{aligned}"
    ));
    assert!(is_safe(
        r"\mathbb{E}_{x \sim p}\,\bigl[\log \hat{q}(x)\bigr] \leq \sum_{i=1}^{n} \lVert v_i \rVert \; \forall i"
    ));
}

/// The pages of `stacked.pdf`, one formula each: its TeX and what is on it.
fn stacked() -> Vec<(String, Vec<TextChar>)> {
    let document = engine().new_document();
    let bytes = include_bytes!("stacked.pdf").to_vec();
    let info = futures::executor::block_on(engine().open(document, bytes))
        .unwrap()
        .unwrap();
    include_str!("stacked.tex")
        .lines()
        .filter_map(|line| {
            let display = line
                .strip_prefix(r"\[ ")
                .and_then(|l| l.strip_suffix(r" \]"));
            display.or_else(|| line.strip_prefix("$ ")?.strip_suffix(" $"))
        })
        .enumerate()
        .map(|(at, tex)| {
            let page = futures::executor::block_on(engine().text(document, info.generation, at))
                .unwrap()
                .unwrap();
            let glyphs = page.chars.iter().filter(|ch| !ch.ch.is_whitespace());
            (tex.to_string(), glyphs.cloned().collect())
        })
        .collect()
}

// The ask: what textglide reads right is written. These fractions, scripts,
// limits under `\max` and `\min` and labels under braces were refused by the
// checks of the order.
#[test]
fn a_formula_read_right_passes_the_order_checks() {
    let refused: Vec<String> = stacked()
        .into_iter()
        // With nothing stacked, the two scripts of a letter that is itself a
        // script are read in one reading, which refuses some right formulas.
        .filter(|(tex, chars)| !tex.starts_with("a^") && !same_letters(tex, chars.iter()))
        .map(|(tex, _)| tex)
        .collect();
    assert!(refused.is_empty(), "{refused:#?}");
}

/// The group `tex` is inside of, up to its closing brace, and what follows it.
fn group(tex: &str) -> (&str, &str) {
    let mut depth = 0;
    let end = tex.find(|ch| {
        depth += i32::from(ch == '{') - i32::from(ch == '}');
        depth < 0
    });
    let end = end.unwrap();
    (&tex[..end], &tex[end + 1..])
}

// The ask: nor is a fraction written upside down where the two parts differ
// only in their scripts, where letters beside it could stand in for them, or
// where one part is so much narrower that it stands over no one letter of the
// other by half. Every ordered pair of six parts, alone and with something
// beside it, then narrow and wide pairs, set full size and small.
#[test]
fn a_fraction_whose_parts_carry_scripts_is_not_written_upside_down() {
    let (mut checked, mut written) = (0, Vec::new());
    // The pages before the pairs are the formulas of the test above.
    for (tex, chars) in stacked().into_iter().skip(9) {
        let Some((before, rest)) = tex.split_once(r"\frac{") else {
            continue;
        };
        let (over, rest) = group(rest);
        let (under, after) = group(rest.strip_prefix('{').unwrap());
        let swapped = format!(r"{before}\frac{{{under}}}{{{over}}}{after}");
        checked += 1;
        if same_letters(&swapped, chars.iter()) {
            written.push(swapped);
        }
    }
    assert_eq!(checked, 240);
    assert!(written.is_empty(), "{written:#?}");
}

// The ask: reading a small fraction's parts apart, so that a right one is
// written, lets no script change its part or its letter, and changes nothing
// where nothing is stacked.
#[test]
fn a_script_moved_to_another_letter_is_not_written() {
    let pages = stacked();
    for (read, moved) in [
        (r"a \frac{x}{x_1^2}", r"a \frac{x_1}{x^2}"),
        (r"a \frac{x_1^2}{x_1^2 y}", r"a \frac{x_1^2}{x^2 y_1}"),
        (r"a^{x_{i_1}^2} + b_{x_2^1}", r"a^{x_i^{2_1}} + b_{x_2^1}"),
    ] {
        let (_, chars) = pages.iter().find(|(tex, _)| tex == read).unwrap();
        assert!(!same_letters(moved, chars.iter()), "{moved}");
    }
}
