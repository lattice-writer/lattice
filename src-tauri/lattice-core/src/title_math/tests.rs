use super::*;
use crate::citation_audit::entry_fields;
use crate::project::parse_bibliography;
use std::sync::LazyLock;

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
    let lettered = LETTERED.replace_all(title, r"\eta $1");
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
