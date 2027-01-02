use super::*;
use crate::citation_audit::entry_fields;
use crate::project::parse_bibliography;
use crate::web_metadata::bib_text;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

static LETTERED: LazyLock<Regex> = LazyLock::new(|| Regex::new("η([A-Za-z])").unwrap());
static ESCAPE_ANY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\([\\$%&#_{}])").unwrap());
static CLOSING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(^|[^\\])((?:\\\\)*)\$\}").unwrap());
/// What a value `bib_title` wrote says: the inverse of its escapes.
fn read_back(value: &str) -> String {
    let mut text = without_stand_ins(value).into_owned();
    for (written, meant) in [
        ("\\textbackslash{}", "\u{1}"),
        ("\\textbraceleft{}", "\u{2}"),
        ("\\textbraceright{}", "\u{3}"),
        ("\\textasciicircum{}", "^"),
        ("\\textasciitilde{}", "~"),
        ("{$", "$"),
        ("\u{1}", "\\"),
        ("\u{2}", "{"),
        ("\u{3}", "}"),
    ] {
        text = text.replace(written, meant);
    }
    // A formula's closing brace follows a dollar that is not an escaped one.
    CLOSING.replace_all(&text, "${1}${2}$$").into_owned()
}

/// One spelling for what a title may write several ways.
fn same_spelling(title: &str) -> String {
    // `η` is `\eta`, with the space a letter after it needs.
    let lettered = LETTERED.replace_all(title, r"{\eta}$1");
    let text = lettered.replace('η', r"\eta").replace(r"\lbrace ", "{").replace(r"\rbrace ", "}");
    ESCAPE_ANY
        .replace_all(&text, |found: &regex::Captures<'_>| match &found[1] {
            "\\" => found[0].to_string(),
            symbol => symbol.to_string(),
        })
        .into_owned()
}

/// A title has no room for display math: `$$x$$` is written as `$x$`.
fn inline(title: &str) -> String {
    let mut out = String::new();
    for part in parts(title) {
        match part {
            Part::Text(text) => out.push_str(text),
            Part::Math(math, written) => match formula(math) {
                Some(_) => out.push_str(&format!("${math}$")),
                None => out.push_str(written),
            },
        }
    }
    out
}

fn unescaped(value: &str, wanted: char) -> usize {
    let mut chars = value.chars();
    let mut count = 0;
    while let Some(c) = chars.next() {
        match c {
            '\\' => _ = chars.next(),
            _ => count += usize::from(c == wanted),
        }
    }
    count
}

/// Every title of up to six of these pieces: written to `.bib` and read back it
/// is the same title, and the field's braces and dollars pair up.
#[test]
fn every_short_title_reads_back_and_keeps_braces_and_dollars_paired() {
    const PIECES: [&str; 12] = ["$", "\\", "{", "}", " ", "a", "5", "%", "_", "^", "η", "\\mathbb"];
    let mut digits = [0usize; 6];
    for length in 0..=digits.len() {
        for mut number in 0..PIECES.len().pow(length as u32) {
            for digit in digits.iter_mut().take(length) {
                *digit = number % PIECES.len();
                number /= PIECES.len();
            }
            let title: String = digits[..length].iter().map(|&at| PIECES[at]).collect();
            let written = bib_title(&title);
            let depth = written.chars().try_fold(0i32, |depth, c| {
                let depth = depth + i32::from(c == '{') - i32::from(c == '}');
                (depth >= 0).then_some(depth)
            });
            assert_eq!(depth, Some(0), "braces of {title:?}: {written:?}");
            assert_eq!(unescaped(&written, '$') % 2, 0, "dollars of {title:?}: {written:?}");
            assert_eq!(portable_title(&written), written, "rewritten: {title:?}");
            let entry = format!("@misc{{k,\n  title = {{{written}}},\n  year = {{2027}}\n}}\n");
            assert_eq!(parse_bibliography(&entry).len(), 1, "{title:?}: {written:?}");
            let read = entry_fields(&entry).remove("title").unwrap_or_default();
            assert_eq!(read.trim(), written.trim(), "parsed: {title:?}");
            assert_eq!(
                same_spelling(read_back(&read).trim()),
                same_spelling(&inline(title.trim())),
                "{title:?} was written {written:?}"
            );
        }
    }
}

/// Titles arXiv lists, as its abstract pages and its search API spell them.
#[test]
fn real_titles_keep_their_formulas_and_give_clean_keys() {
    for (title, written, key) in [
        (
            r"$\eta_0$-RL Towards General Embodied Intelligence",
            r"{$\eta_0$}-RL Towards General Embodied Intelligence",
            "eta0rl",
        ),
        (
            "$η_0$-RL Towards General Embodied Intelligence",
            r"{$\eta_0$}-RL Towards General Embodied Intelligence",
            "eta0rl",
        ),
        (
            r"L$^2$WAM: Looped Latent World Action Models",
            r"L{$^2$}WAM: Looped Latent World Action Models",
            "l2wam",
        ),
        (
            r"Learning on $\mathbb{R}^n$",
            r"Learning on {$\providecommand\mathbb{\mathbf}\mathbb{R}^n$}",
            "learning",
        ),
        (r"$\mathrm{SE}(3)$ Policies", r"{$\mathrm{SE}(3)$} Policies", "se3"),
        (r"$\SE(3)$ Policies", r"{$\providecommand\SE{\mathrm{SE}}\SE(3)$} Policies", "se3"),
        ("Matching Them for $5.82", r"Matching Them for \$5.82", "matching"),
        ("$100-$200 Robots", r"\$100-\$200 Robots", "100200"),
        (
            r"$\input{/etc/passwd}$ Models",
            r"\$\textbackslash{}input\textbraceleft{}/etc/passwd\textbraceright{}\$ Models",
            "inputetcpasswd",
        ),
    ] {
        assert_eq!(bib_title(title), written, "{title}");
        let value = key_title(written);
        let first: String = value
            .split_whitespace()
            .next()
            .unwrap()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .flat_map(char::to_lowercase)
            .collect();
        assert_eq!(first, key, "{title}");
        if written.contains("textbackslash") {
            continue;
        }
        // The title a list reads from the entry is the one that was asked for.
        let entry = parse_bibliography(&format!("@misc{{k, title={{{written}}}}}")).remove(0);
        let read = entry.written_title();
        let compared = |title: &str| comparable_title(title).replace('\\', "");
        assert_eq!(compared(read), compared(title), "{title}");
    }
    // A resolver's record keeps its own text; only its formulas change.
    assert_eq!(portable_title(r"{$η_0$}-RL \& more"), r"{$\eta_0$}-RL \& more");
}

/// Seen 2026-12: a Greek letter typed in a title's text (π0.5) reached the
/// `.bib` as itself, and pdfLaTeX stops at it.
#[test]
fn a_symbol_outside_a_formula_is_written_for_pdflatex_and_reads_back() {
    let title = "π0.5: Δ-Models → ℝ⁴ at 5×";
    let written = concat!(
        r"{{\ensuremath{\pi}}}0.5: {{\ensuremath{\Delta}}}-Models → ",
        r"{{\ensuremath{\providecommand\mathbb{\mathbf}\mathbb{R}}}}{{\ensuremath{^{4}}}} at 5×",
    );
    assert_eq!(bib_title(title), written);
    assert_eq!(portable_title(title), written);
    assert_eq!(portable_title(written), written);
    let entry = format!("@misc{{k, title={{{written}}}}}");
    assert_eq!(parse_bibliography(&entry).remove(0).title, title);
    // The words a citation key is made from are the ones typed.
    assert_eq!(key_title(written), title);
    assert_eq!(comparable_title(written), comparable_title(title));

    // Every symbol that is rewritten, capitals and accents of style included.
    for symbol in '\u{80}'..='\u{2fff}' {
        let title = format!("A {symbol}b");
        assert_eq!(without_stand_ins(&bib_title(&title)), title);
    }
}

#[test]
fn a_repair_names_how_the_title_fails() {
    for (value, expected) in [
        (r"\$\textbackslash{}eta\_0\$-RL", Some((TitleFault::Code, r"{$\eta_0$}-RL"))),
        (r"L\$\textasciicircum{}2\$WAM", Some((TitleFault::Code, r"L{$^2$}WAM"))),
        (r"\$η\_0\$-RL", Some((TitleFault::Error, r"{$\eta_0$}-RL"))),
        (r"{$η_0$}-RL \& more", Some((TitleFault::Error, r"{$\eta_0$}-RL \& more"))),
        (r"$π_{0.5}$", Some((TitleFault::Error, r"{$\pi_{0.5}$}"))),
        (r"π0.5: Flow", Some((TitleFault::Error, r"{{\ensuremath{\pi}}}0.5: Flow"))),
        (r"{{\ensuremath{\pi}}}0.5 at 5× → 10²", None),
        // These compile, and are as their writer left them.
        (r"$\eta_0$-RL", None),
        (r"$a − b$", Some((TitleFault::Error, r"{$a - b$}"))),
        (r"$3×$ faster, $a → b$", None),
        (r"Up ↑ and $↓$", None),
        (r"Matching Them for \$5.82", None),
        (r"From \$100-\$200", None),
        (r"\emph{Costs} \$a\$", None),
    ] {
        let found = repaired_title(value);
        let found = found.as_ref().map(|(fault, after)| (*fault, after.as_str()));
        assert_eq!(found, expected, "{value}");
    }
}

/// Every title of up to five pieces, as an earlier add escaped it, whole or
/// with a style's braces around its start: the repair writes what adding the
/// paper writes, which reads back as the title (the check above).
#[test]
fn every_short_escaped_title_is_repaired_to_what_adding_it_writes() {
    const PIECES: [&str; 12] = ["$", "\\", "{", "}", " ", "a", "5", "%", "_", "^", "η", "\\mathbb"];
    let mut digits = [0usize; 5];
    let mut repaired = 0;
    for length in 0..=digits.len() {
        for mut number in 0..PIECES.len().pow(length as u32) {
            for digit in digits.iter_mut().take(length) {
                *digit = number % PIECES.len();
                number /= PIECES.len();
            }
            let title: String = digits[..length].iter().map(|&at| PIECES[at]).collect();
            let old = bib_text(&title);
            let written = bib_title(&title);
            let has_formula = parts(&title)
                .iter()
                .any(|part| matches!(part, Part::Math(math, _) if formula(math).is_some()));
            let after = repaired_title(&old).map(|(_, after)| after);
            if has_formula {
                assert_eq!(after.as_deref(), Some(written.as_str()), "{title:?} was {old:?}");
                repaired += 1;
            } else {
                // A symbol typed in its text is all that is rewritten then, and
                // the value reads as it did.
                let same = |after: &String| {
                    *after == portable_title(&old) && read_back(after) == read_back(&old)
                };
                assert!(
                    after.as_ref().is_none_or(|after| *after == written || same(after)),
                    "{title:?} was {old:?}"
                );
            }
            // Without a formula, `written` can be the very bytes of an escaped
            // one (`$a\$` is written as `$a$` once was), so only a value that
            // holds a formula must be left alone.
            if written.contains("{$") {
                assert_eq!(repaired_title(&written), None, "repaired twice: {title:?}");
            }
            for (at, _) in title.char_indices().skip(1) {
                let (first, rest) = title.split_at(at);
                let kept = format!("{{{}}}{}", bib_text(first), bib_text(rest));
                if let Some((_, after)) = repaired_title(&kept) {
                    // Only symbols typed in the text were rewritten, as where a
                    // brace cuts the formula: the value reads as it did.
                    if after == portable_title(&kept) {
                        assert_eq!(read_back(&after), read_back(&kept), "{kept:?}");
                        continue;
                    }
                    let words = |value: &str| comparable_title(value).replace('\\', "");
                    assert_eq!(
                        words(&read_back(&after)),
                        words(&read_back(&bib_title(&title))),
                        "{kept:?} was repaired to {after:?}"
                    );
                }
            }
        }
    }
    assert!(repaired > 1_000, "{repaired}");
}

/// The letters of the math alphabets: the block Unicode gave them, whose empty
/// code points decompose to themselves, and those it had encoded before.
fn math_letters() -> impl Iterator<Item = char> {
    ('\u{1d400}'..='\u{1d7ff}')
        // U+1D6A6 is Unicode 18's; no browser folds it yet.
        .filter(|&c| c != '\u{1d6a6}' && c.nfkc().next() != Some(c))
        .chain("ℂℍℕℙℚℝℤℎℬℰℱℊℋℐℒℳℯℛℴℭℌℨℑℜℼℽℾℿ⅀ⅅⅆⅇⅈⅉ".chars())
}

/// A math alphabet's letter stops pdfLaTeX as typed, in text or in a formula.
#[test]
fn a_math_alphabet_letter_is_written_for_pdflatex_and_reads_back() {
    let mut checked = 0;
    for letter in math_letters() {
        for title in [format!("A {letter}b"), format!("${letter}_0$")] {
            let written = bib_title(&title);
            assert!(written.is_ascii(), "{title} was written {written}");
            assert_eq!(portable_title(&written), written, "{title}");
            let (fault, repaired) = repaired_title(&title).expect(&title);
            assert_eq!(fault, TitleFault::Error, "{title}");
            assert_eq!(repaired, portable_title(&title), "{title}");
            assert_eq!(repaired_title(&repaired), None, "{title}");
            let shown = title_symbols(&written).replace(['{', '}'], "");
            let expected = title_symbols(&title).replace(['{', '}'], "");
            assert_eq!(shown, expected, "{title} was written {written}");
            assert_eq!(comparable_title(&written), comparable_title(&title), "{title}");
        }
        checked += 1;
    }
    assert_eq!(checked, 1030);
    // A record or a lookup spelling the plain letter is the same title.
    assert_eq!(comparable_title(&bib_title("𝜋0.5 $𝐀$")), comparable_title("π0.5 $A$"));
    assert_eq!(key_title(&bib_title("𝜋0.5: Flow")), "𝜋0.5: Flow");
}

/// Seen in 0.43.0: Fix title left a bare `x_i` in the title it wrote.
#[test]
fn a_repair_leaves_no_bare_character_pdflatex_stops_at() {
    for (title, written) in [
        (r"$π$ for x_i", r"{$\pi$} for x\_i"),
        ("x^2 R&D C# 50% of $1M", r"x\textasciicircum{}2 R\&D C\# 50\% of \$1M"),
        (r"snake_case \& \url{a_b} \(y_1\)", r"snake\_case \& \url{a_b} \(y_1\)"),
    ] {
        assert_eq!(
            repaired_title(title),
            Some((TitleFault::Error, written.to_string())),
            "{title}"
        );
        assert_eq!(repaired_title(written), None, "{written}");
        assert_eq!(portable_title(written), written);
    }
    // TeX pairs these dollars though the list of formulas does not.
    assert_eq!(repaired_title("$ x_i $ nets"), None);
    // What may be a formula without its dollars is listed and not guessed at.
    for title in ["x_{ij} nets", r"\alpha_i bounds", "$x_i and π", r"The \mathcal{X} space"] {
        assert_eq!(repaired_title(title), Some((TitleFault::Manual, title.to_string())), "{title}");
    }
    // The title a list reads is still the one written before the repair.
    let entry = format!("@misc{{k, title={{{}}}}}", portable_title("x^2 of x_i & C#"));
    assert_eq!(parse_bibliography(&entry).remove(0).title, "x^2 of x_i & C#");
}

/// Whether TeX would meet `_`, `^`, `&`, `#` or `%` as markup outside a
/// formula, and whether the value's dollars pair up.
fn bare_markup(value: &str) -> (bool, bool) {
    let (mut bare, mut math) = (false, false);
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => _ = chars.next(),
            '$' => {
                _ = chars.next_if_eq(&'$');
                math = !math;
            }
            '_' | '^' | '&' | '#' | '%' => bare |= !math,
            _ => {}
        }
    }
    (bare, !math)
}

/// Every title of up to four pieces whose braces pair: one with a bare
/// character is listed, and what Fix title writes has none, is not offered
/// again and reads in the Papers list as the title did.
#[test]
fn every_short_title_a_fix_writes_has_no_bare_markup_and_reads_as_it_did() {
    const PIECES: [&str; 15] =
        ["x", "1", " ", "_", "^", "&", "#", "%", "$", "{", "}", r"\_", r"\alpha", "π", "-"];
    let listed =
        |value: &str| parse_bibliography(&format!("@misc{{k, title={{{value}}}}}")).remove(0).title;
    let mut digits = [0usize; 4];
    let mut fixed = 0;
    for length in 0..=digits.len() {
        for mut number in 0..PIECES.len().pow(length as u32) {
            for digit in digits.iter_mut().take(length) {
                *digit = number % PIECES.len();
                number /= PIECES.len();
            }
            let title: String = digits[..length].iter().map(|&at| PIECES[at]).collect();
            let mut depth = 0i32;
            let paired = title.chars().all(|c| {
                depth += i32::from(c == '{') - i32::from(c == '}');
                depth >= 0
            });
            if !paired || depth != 0 {
                continue;
            }
            let found = repaired_title(&title);
            if bare_markup(&title) == (true, true) {
                assert!(found.is_some(), "not listed: {title:?}");
            }
            let Some((TitleFault::Error, after)) = found else { continue };
            assert_eq!(bare_markup(&after), (false, true), "{title:?} was written {after:?}");
            assert_eq!(repaired_title(&after), None, "offered again: {title:?} as {after:?}");
            assert_eq!(listed(&after), listed(&title), "{title:?} was written {after:?}");
            fixed += 1;
        }
    }
    assert!(fixed > 1_000, "{fixed}");
}

/// Every title of up to four pieces, written as plain text into a `.bib`, reads
/// back as typed, in the Papers list and in `bib_text_to_plain`.
#[test]
fn every_short_title_written_as_text_reads_back_as_typed() {
    const PIECES: [&str; 12] =
        ["x", " y", "~", "\\", "{", "}", "_", "^", "&", "%", "#", "textbackslash"];
    for length in 1..=4u32 {
        for mut number in 0..PIECES.len().pow(length) {
            let mut title = String::from("a");
            for _ in 0..length {
                title.push_str(PIECES[number % PIECES.len()]);
                number /= PIECES.len();
            }
            let written = crate::web_metadata::bib_text(&title);
            assert_eq!(crate::bib_document::bib_text_to_plain(&written), title, "{written}");
            let entry = format!("@misc{{k, title={{{written}}}}}");
            assert_eq!(parse_bibliography(&entry).remove(0).title, title, "{written}");
        }
    }
}
