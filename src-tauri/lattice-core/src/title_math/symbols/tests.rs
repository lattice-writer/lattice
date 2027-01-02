use super::*;

// `src/papers/title-symbols.test.ts` generates the same titles and pins the same
// hash, which is what holds the two conversions to one result.
const PIECES: [&str; 21] = [
    "$",
    "\\",
    "{",
    "}",
    " ",
    "a",
    "5",
    ".",
    "-",
    "_",
    "^",
    "π",
    "\\$",
    "\\pi",
    "\\(",
    "\\)",
    "\\textbackslash{}",
    "\\frac",
    "\\mathbb",
    "\\ensuremath{",
    "𝜂",
];

fn titles() -> impl Iterator<Item = String> {
    let short = (0..=4u32).flat_map(|length| {
        (0..PIECES.len().pow(length)).map(move |mut number| {
            (0..length)
                .map(|_| {
                    let piece = PIECES[number % PIECES.len()];
                    number /= PIECES.len();
                    piece
                })
                .collect::<String>()
        })
    });
    // Longer titles, from a fixed linear congruential sequence.
    let mut seed = 1312u32;
    let mut next = move |below: usize| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as usize % below
    };
    let long = (0..40_000)
        .map(move |_| (0..5 + next(12)).map(|_| PIECES[next(PIECES.len())]).collect::<String>());
    short.chain(long)
}

#[test]
fn spells_real_titles_and_leaves_prices_alone() {
    for (written, shown) in [
        (r"$\pi_{0.5}$: a VLA", "π0.5: a VLA"),
        ("$π_0.5$", "π0.5"),
        (r"$\pi_0$", "π₀"),
        ("$J^P=0^-$", "Jᴾ=0⁻"),
        ("$0^{-+}$ and $x_-$", "0⁻⁺ and x₋"),
        (r"{$\eta_0$}-RL", "{η₀}-RL"),
        (r"\$\textbackslash{}eta\_0\$-RL", "η₀-RL"),
        (r"L\$\textasciicircum{}2\$WAM", "L²WAM"),
        (r"$S^2$-JEPA and $\tau$-bench", "S²-JEPA and τ-bench"),
        (r"$O(\epsilon^{-7/4})$", "O(ε^(−7/4))"),
        (r"Learning on {$\providecommand\mathbb{\mathbf}\mathbb{R}^n$}", "Learning on {ℝⁿ}"),
        ("Matching for $5.82", "Matching for $5.82"),
        (r"\$100-\$200 Robots", r"\$100-\$200 Robots"),
    ] {
        assert_eq!(title_symbols(written), shown, "{written}");
    }
    for query in ["pi0", "π0", "π₀"] {
        assert!(title_search_key("π₀: a model").contains(&title_search_key(query)), "{query}");
    }
}

#[test]
fn a_one_character_script_reads_the_same_with_or_without_braces() {
    // Every printable ASCII character that can be a script by itself.
    for c in ('!'..='~').filter(|c| !"{}\\$^_".contains(*c)) {
        for mark in ['^', '_'] {
            for (before, after) in [("$x", "$"), (r"$\text{x", "}$")] {
                let bare = format!("{before}{mark}{c}{after}");
                let braced = format!("{before}{mark}{{{c}}}{after}");
                assert_eq!(title_symbols(&bare), title_symbols(&braced), "{bare}");
            }
        }
    }
}

#[test]
fn a_typed_symbol_written_for_pdflatex_shows_as_typed() {
    for symbol in '\u{80}'..='\u{2fff}' {
        let title = format!("A {symbol}b");
        let shown = title_symbols(&super::super::bib_title(&title)).replace(['{', '}'], "");
        assert_eq!(shown, title);
    }
}

#[test]
fn converts_once_touches_only_formulas_and_matches_typescript() {
    let (mut hash, mut checked) = (0x811c_9dc5u32, 0);
    for title in titles() {
        let shown = title_symbols(&title);
        assert_eq!(title_symbols(&shown), shown, "twice differs: {title:?}");
        if !title.contains('$') && !title.contains("\\(") && !title.contains("\\ensuremath") {
            assert_eq!(shown, title, "no formula, yet changed");
        }
        for byte in shown.bytes().chain([0]) {
            hash = (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193);
        }
        checked += 1;
    }
    assert_eq!((checked, hash), (244_205, 1_589_082_268));
}

#[test]
fn the_math_letter_table_matches_typescript() {
    let (mut hash, mut checked) = (0x811c_9dc5u32, 0);
    for symbol in ('\u{2100}'..='\u{214f}').chain('\u{1d400}'..='\u{1d7ff}') {
        let Some(written) = super::super::letters::spelling(symbol) else { continue };
        for byte in format!("{symbol}{written}\0").bytes() {
            hash = (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193);
        }
        checked += 1;
    }
    assert_eq!((checked, hash), (1021, 3_060_654_017));
}

#[test]
fn a_heading_gets_the_braced_title_and_a_match_its_own_bytes() {
    let entry = crate::project::parse_bibliography(
        "@misc{a, title = {{$\\pi_{0.5}$}: a {VLA}}}\n@misc{b, title = {A {VLA}}}",
    );
    assert_eq!(entry[0].title, "π0.5: a VLA");
    assert_eq!(entry[0].title_source.as_deref(), Some("{$\\pi_{0.5}$}: a {VLA}"));
    assert_eq!(entry[1].title_source, None);
    let read = title_search_chars("π₀ e\u{301}");
    assert_eq!(read, [(0..2, 'p'), (0..2, 'i'), (2..5, '0'), (5..6, ' '), (6..9, 'é')]);
}

// `src/papers/title-symbols.test.ts` runs the same cases.
#[test]
fn every_price_keeps_its_dollar_before_every_formula() {
    let prices = ["$5", "$5.82", "$.50", "$100-$200", "$100-$.99", "\\$5", "\\$100-\\$200"];
    let joins = [
        (" ", ""),
        (" (", ")"),
        (" [", "]"),
        (" {", "}"),
        (" ({", "})"),
        ("-", ""),
        ("--{", "}"),
        ("/", ""),
        ("~", ""),
        (" ``", "''"),
        (" \"", "\""),
    ];
    let formulas = [
        ("$\\pi$", "π"),
        ("$x$", "x"),
        ("$S^2$", "S²"),
        ("$5$", "5"),
        ("\\$\\textbackslash{}pi\\$", "π"),
    ];
    for price in prices {
        for (open, close) in joins {
            for (formula, symbol) in formulas {
                let written = format!("{price}{open}{formula}{close}");
                assert_eq!(
                    title_symbols(&written),
                    format!("{price}{open}{symbol}{close}"),
                    "{written}"
                );
            }
        }
    }
    for title in ["$100/$.50", "\\$5/\\$.50"] {
        assert_eq!(title_symbols(title), title);
    }
    for (written, shown) in [("$0^-$) and $2_-$.", "0⁻) and 2₋."), ("$2\\{x$}", "2{x}")] {
        assert_eq!(title_symbols(written), shown, "{written}");
    }
}
