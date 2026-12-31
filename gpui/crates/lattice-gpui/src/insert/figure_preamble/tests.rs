//! The intent: a pasted figure's preamble lines are treated as the classic app
//! treats them (docs/editable-figures.md): only definitions go in unasked,
//! anything else is shown first. The cases are `editable-figure.test.ts`'s.

use super::*;
use crate::insert::editable_figure::{FigureChanges, figure_changes};

const DOC: &str = "\\documentclass{a}\n\\begin{document}\nX\n\\end{document}\n";
const SETTING: &str = r"\setchemfig{atom sep=2em}";

fn root(preamble: &str) -> String {
    format!("\\documentclass{{a}}\n{preamble}\\begin{{document}}\nX\n\\end{{document}}\n")
}

fn to_add(source: &str, known: &str, preamble: &[&str]) -> Vec<String> {
    preamble_lines_to_add(source, known, preamble, &[])
}

fn asks(source: &str, known: &str, preamble: &[&str]) -> bool {
    needs_confirmation(&to_add(source, known, preamble))
}

/// A figure in the project root pasted at `source`'s `X`, so nothing but its
/// preamble lines can go into the preamble.
fn paste(source: &str, known: &str, preamble: &[&str]) -> FigureChanges {
    let at = source.find("\nX\n").map_or(0, |at| at + 1);
    let preamble: Vec<String> = preamble.iter().map(|line| line.to_string()).collect();
    figure_changes(source, at, at, "", "scheme.tex", &[], &preamble, known)
}

fn pasted(source: &str, preamble: &[&str]) -> String {
    let (edits, _) = paste(source, "", preamble).ordered();
    let mut text = source.to_string();
    for edit in edits {
        text.replace_range(edit.from..edit.to, &edit.insert);
    }
    text
}

#[test]
fn are_definitions_when_nothing_runs_at_the_top_level() {
    for block in [
        &[
            r"\providecommand\a[1]{\textbf{#1}}",
            r"\newcommand{\b}{x} % note",
            r"\definecolor{c}{rgb}{1,0,0}",
        ][..],
        &[
            r"\makeatletter",
            r"\providecommand\x@y[3]{}",
            r"\makeatother",
        ],
        &[
            r"\ExplSyntaxOn",
            r"\providecommand \rcmpd [1]",
            r"  { \seq_item:Nn \l_tmpa_seq { 2 } }",
            r"\ExplSyntaxOff",
        ],
        &[
            r"\NewDocumentCommand{\c}{m}{#1}",
            r"\DeclareMathOperator*{\argmax}{arg\,max}",
            r"\newcounter{step}",
        ],
        &[r"\usepackage{tikz}", r"\usepackage{chemnum, mhchem}"],
        &[r"\makeatletter", r"\newcommand{\foo@}{x}", r"\makeatother"],
    ] {
        assert!(is_definitions_only(block), "{block:?}");
    }
}

#[test]
fn are_not_when_anything_could_run_or_replace_a_command() {
    for block in [
        // A group of its own, or one past a definition's last argument.
        &[r"\newcommand\zz{}", r"{\input{/etc/passwd}}"][..],
        &[r"\newcommand\a{x}{\input{/etc/passwd}}"],
        &[r"\newcommand{\a\input{/etc/passwd}}{x}"],
        &[r"\definecolor{c}{rgb}{\input{/etc/passwd}}"],
        &[r"\usepackage{\input{/etc/passwd}}"],
        &[r"\usepackage[shell]{a}"],
        &[r"\newcounter{c}[section]"],
        &[r"\newcommand\a"],
        &["}", r"\newcommand\a{x}"],
        // Outside \makeatletter, `\a@{…}` is `\a`, then `@`, and the group runs.
        &[r"\newcommand\foo@{\typeout{ran}}"],
        &[r"\newcommand{\foo@}{x}"],
        &[
            r"\makeatletter",
            r"\newcommand\foo@{x}",
            r"\makeatother",
            r"\newcommand\bar@{x}",
        ],
        &[r"\DeclareRobustCommand\maketitle{}"],
        &[r"\input{/etc/passwd}"],
        &[r"\newcommand\a{x}\a"],
        &[r"\renewcommand\section{x}"],
        &["text"],
        &[r"\newcommand\a{"],
        // TeX ends a line, and so a comment, at a carriage return.
        &["\\newcommand\\a{x} % note\r\\input{/etc/passwd}"],
    ] {
        assert!(!is_definitions_only(block), "{block:?}");
    }
}

#[test]
fn the_block_goes_in_once_before_begin_document() {
    let block = ["% note", r"\providecommand\cmpdseries[2]{#1}"];
    let next = pasted(DOC, &block);
    assert!(next.find(r"\providecommand\cmpdseries") < next.find(r"\begin{document}"));
    assert_eq!(pasted(&next, &block).matches("cmpdseries[2]").count(), 1);
}

#[test]
fn it_follows_the_lines_the_packages_need() {
    let changes = figure_changes(
        DOC,
        DOC.len(),
        DOC.len(),
        "figures",
        "a.tex",
        &[],
        &[r"\newcounter{step}".to_string()],
        "",
    );
    let (edits, _) = changes.ordered();
    let mut text = DOC.to_string();
    for edit in edits {
        text.replace_range(edit.from..edit.to, &edit.insert);
    }
    assert!(text.starts_with(
        "\\documentclass{a}\n\\usepackage{graphicx}\n\\graphicspath{{figures/}}\n\\newcounter{step}\n\\begin{document}\n"
    ));
}

#[test]
fn a_definition_is_left_out_when_defined_but_not_when_that_is_commented() {
    let block = [r"\providecommand\cmpdseries[2]{#1}"];
    for defined in [
        r"\renewcommand{\cmpdseries}[2]{}",
        r"\RenewDocumentCommand\cmpdseries{mm}{}",
        r"\DeclareDocumentCommand{\cmpdseries}{mm}{}",
    ] {
        assert!(to_add(DOC, defined, &block).is_empty(), "{defined}");
    }
    assert!(to_add(DOC, r"\newcommand{\cmpdseries}[2]{}", &block).is_empty());
    assert_eq!(
        to_add(DOC, r"% \newcommand{\cmpdseries}[2]{}", &block),
        block
    );
}

#[test]
fn a_file_that_is_not_the_root_is_told_the_lines() {
    let changes = paste("\\section{x}\n", "", &[SETTING]);
    assert!(changes.preamble.is_empty());
    assert_eq!(changes.unplaced, [SETTING]);
}

#[test]
fn the_preamble_s_own_files_are_found() {
    assert_eq!(
        preamble_files("\\usepackage{a,b}\n\\input{macros}\n\\begin{document}\n\\input{ch}\n"),
        ["macros.tex", "a.sty", "b.sty"]
    );
}

#[test]
fn settings_are_shown_alone_or_beside_a_definition_the_document_has() {
    assert!(asks(&root(""), "", &[SETTING]));
    let doc = root("\\newcommand{\\cmpdmark}[1]{}\n");
    let preamble = [r"\providecommand\cmpdmark[1]{#1}", SETTING];
    assert_eq!(to_add(&doc, "", &preamble), [SETTING]);
    assert!(asks(&doc, "", &preamble));
}

#[test]
fn a_setting_is_left_out_once_the_preamble_or_its_file_holds_it() {
    let preamble = [SETTING];
    assert!(to_add(&root(&format!("  {SETTING} % mine\n")), "", &preamble).is_empty());
    assert!(to_add(&root(""), &format!("{SETTING}\n"), &preamble).is_empty());
    assert_eq!(
        to_add(&root(&format!("% {SETTING}\n")), "", &preamble),
        preamble
    );
    assert_eq!(
        to_add(&root("").replace('X', SETTING), "", &preamble),
        preamble
    );
}

// A comment blanked before a carriage return leaves its width in the line.
#[test]
fn a_held_line_is_found_whatever_letters_its_comment_has() {
    let preamble = ["\\relax %\u{e9}\r\\relax"];
    assert!(to_add(&root("\\relax %e\r\\relax\n"), "", &preamble).is_empty());
}

#[test]
fn package_color_and_operator_lines_go_in_without_asking() {
    let preamble = [
        r"\usepackage{mhchem}",
        r"\definecolor{c}{rgb}{1,0,0}",
        r"\DeclareMathOperator{\argmax}{argmax}",
    ];
    assert_eq!(to_add(&root(""), "", &preamble), preamble);
    assert!(!asks(&root(""), "", &preamble));
    let has =
        root("\\usepackage{mhchem,xcolor}\n\\definecolor{c}{gray}{0.5}\n\\newcommand\\argmax{}\n");
    assert!(to_add(&has, "", &preamble).is_empty());
}

#[test]
fn a_package_of_the_figure_s_is_not_loaded_twice() {
    let changes = figure_changes(
        DOC,
        DOC.len(),
        DOC.len(),
        "",
        "a.tex",
        &["tikz".to_string()],
        &[r"\usepackage{tikz}".to_string()],
        "",
    );
    let added: String = changes
        .preamble
        .iter()
        .map(|edit| edit.insert.as_str())
        .collect();
    assert_eq!(added.matches(r"\usepackage{tikz}").count(), 1);
}

#[test]
fn a_statement_stays_whole_with_the_lines_that_change_how_it_reads() {
    let preamble = [
        r"\makeatletter",
        r"\setlength",
        r"{\a@dim}{1pt}",
        r"\makeatother",
    ];
    assert_eq!(
        to_add(&root("\\makeatletter\n\\makeatother\n"), "", &preamble),
        preamble
    );
    assert!(to_add(&root("\\setlength\n{\\a@dim}{1pt}\n"), "", &preamble).is_empty());
}

/// xorshift64*: the same cases every run.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % bound
    }
}

/// Whole statements that only define, each naming `id`.
fn definition(kind: usize, id: char) -> String {
    match kind {
        0 => format!(r"\providecommand\m{id}[1]{{#1}}"),
        1 => format!("\\newcommand{{\\m{id}}}{{x}} % note {id}"),
        2 => format!(r"\definecolor{{c{id}}}{{rgb}}{{1,0,0}}"),
        3 => format!(r"\newcounter{{n{id}}}"),
        4 => format!(r"\usepackage{{p{id}}}"),
        5 => format!(r"\DeclareMathOperator*{{\o{id}}}{{o}}"),
        6 => format!(r"\NewDocumentCommand{{\d{id}}}{{m}}{{#1}}"),
        _ => format!("\\makeatletter\n\\newcommand\\a@{id}{{}}\n\\makeatother"),
    }
}

// The rule: a block holding anything but definitions is never added unasked,
// wherever in it that thing sits.
#[test]
fn nothing_but_a_definition_goes_in_unasked() {
    const OTHER: [&str; 14] = [
        r"\input{/etc/passwd}",
        r"{\input{/etc/passwd}}",
        r"\write18{touch x}",
        r"\immediate\write18{touch x}",
        r"\renewcommand\section{x}",
        r"\DeclareRobustCommand\maketitle{}",
        r"\def\x{}",
        r"\let\section\relax",
        r"\catcode`\%=12",
        r"^^5cinput{x}",
        "text",
        "% note\r\\input{/etc/passwd}",
        "% note\u{2028}\\input{/etc/passwd}",
        r"\newcommand\z@{\input{/etc/passwd}}",
    ];
    let mut random = Random(1205);
    for case in 0..5000 {
        let mut block: Vec<String> = (0..random.below(6))
            .map(|ix| definition(random.below(8), char::from(b'a' + ix as u8)))
            .collect();
        assert!(is_definitions_only(&block), "case {case}: {block:?}");
        let other = OTHER[random.below(OTHER.len())];
        block.insert(random.below(block.len() + 1), other.to_string());
        let lines = preamble_lines_to_add(&root(""), "", &block, &[]);
        assert!(needs_confirmation(&lines), "case {case}: {block:?}");
    }
}

/// One kind of line a figure brings, written for a name, and another way a
/// document can already have that name, where there is one.
struct Kind {
    asks: bool,
    line: fn(char) -> String,
    defined: Option<fn(char) -> String>,
}

const KINDS: [Kind; 8] = [
    Kind {
        asks: false,
        line: |id| format!(r"\providecommand\m{id}[1]{{#1}}"),
        defined: Some(|id| format!(r"\newcommand{{\m{id}}}[1]{{}}")),
    },
    Kind {
        asks: false,
        line: |id| format!(r"\definecolor{{c{id}}}{{rgb}}{{1,0,0}}"),
        defined: Some(|id| format!(r"\definecolor{{c{id}}}{{gray}}{{0.5}}")),
    },
    Kind {
        asks: false,
        line: |id| format!(r"\newcounter{{n{id}}}"),
        defined: None,
    },
    Kind {
        asks: false,
        line: |id| format!(r"\usepackage{{p{id}}}"),
        defined: Some(|id| format!(r"\usepackage{{p{id},xcolor}}")),
    },
    Kind {
        asks: false,
        line: |id| format!(r"\DeclareMathOperator{{\o{id}}}{{o}}"),
        defined: Some(|id| format!(r"\newcommand\o{id}{{}}")),
    },
    Kind {
        asks: true,
        line: |id| format!(r"\setchemfig{{{id} sep=2em}}"),
        defined: None,
    },
    Kind {
        asks: true,
        line: |id| format!("\\setchemfig{{\n  {id} sep=2em,\n}}"),
        defined: None,
    },
    Kind {
        asks: true,
        line: |id| format!(r"\renewcommand\the{id}{{S}}"),
        defined: None,
    },
];

#[test]
fn a_paste_gets_every_line_it_lacks_none_twice_and_asks_for_a_setting() {
    let mut random = Random(1204);
    for case in 0..3000 {
        let mut document = String::new();
        let mut preamble: Vec<String> = Vec::new();
        let mut lacking: Vec<String> = Vec::new();
        let mut asked = false;
        for index in 0..1 + random.below(6) {
            let kind = &KINDS[random.below(KINDS.len())];
            let id = char::from(b'a' + index as u8);
            let line = (kind.line)(id);
            let text = if random.below(2) == 0 {
                format!("% note {id}\n{line}")
            } else {
                line.clone()
            };
            // The document holds nothing, the line commented, the line, or
            // the same name defined another way.
            let written = match random.below(4) {
                0 => None,
                1 => {
                    let commented: Vec<String> =
                        line.split('\n').map(|line| format!("% {line}")).collect();
                    document.push_str(&format!("{}\n", commented.join("\n")));
                    None
                }
                2 => Some(line.clone()),
                _ => kind.defined.map(|defined| defined(id)),
            };
            let lines = text.split('\n').map(str::to_string);
            preamble.extend(lines.clone());
            match written {
                Some(written) => document.push_str(&format!("{written}\n")),
                None => {
                    lacking.extend(lines);
                    asked |= kind.asks;
                }
            }
        }
        let source = root(&document);
        let preamble: Vec<&str> = preamble.iter().map(String::as_str).collect();
        let added = to_add(&source, "", &preamble);
        assert_eq!(added, lacking, "case {case}: {source:?} {preamble:?}");
        assert_eq!(
            needs_confirmation(&added),
            asked,
            "case {case}: {preamble:?}"
        );
        let next = pasted(&source, &preamble);
        assert!(
            to_add(&next, "", &preamble).is_empty(),
            "case {case}: {next:?}"
        );
    }
}
