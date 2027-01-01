use super::*;

const CONFERENCE_STYLE_FILES: [&str; 5] =
    ["neurips.sty", "neurips_2026.sty", "icml2026.sty", "iclr2026_conference.sty", "cvpr.sty"];

/// The diagnostic that mentions `needle`, which must exist.
fn message_about(log: &str, needle: &str) -> String {
    let diagnostics = parse_diagnostics(log);
    let found = diagnostics.iter().find(|item| item.message.contains(needle));
    found.unwrap_or_else(|| panic!("nothing about {needle} in {diagnostics:?}")).message.clone()
}

#[test]
fn says_when_located_diagnostics_pass_the_cap() {
    let log: String =
        (1..=45).map(|line| format!("./sec/a.tex:{line}: Undefined control sequence.\n")).collect();
    let diagnostics = parse_diagnostics(&log);
    assert_eq!(diagnostics.iter().filter(|item| item.level == "error").count(), 40);
    let capped = diagnostics.iter().find(|item| item.code == Some("diagnostics-capped")).unwrap();
    assert_eq!(capped.params.get("total").map(String::as_str), Some("45"));
    let under: String =
        (1..=40).map(|line| format!("./sec/a.tex:{line}: Undefined control sequence.\n")).collect();
    assert!(parse_diagnostics(&under).iter().all(|item| item.code.is_none()));
}

#[test]
fn the_windows_launcher_s_failure_is_not_an_error_in_the_document() {
    // As a Windows build with TeX Live ends when the launcher's path is long.
    let log = r"./intro.tex:1: Undefined control sequence.
...temp\setup-texlive-action\2026\bin\windows\runscript.tlu:933: command failed with exit code 12:
perl.exe d:\a\_temp\setup-texlive-action\2026\texmf-dist\scripts\latexmk\latexmk.pl -cd main.tex
";
    let diagnostics = parse_diagnostics(log);
    let found: Vec<_> = diagnostics.iter().map(|item| (item.file.as_deref(), item.line)).collect();
    assert_eq!(found, [(Some("intro.tex"), Some(1))], "{diagnostics:?}");
}

#[test]
fn explains_missing_tools_and_dependencies() {
    let diagnostics = parse_diagnostics("sh: pdflatex: command not found\n");
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].message.contains("pdflatex"));
    // The interface translates Lattice's advice from its code and params.
    assert_eq!(diagnostics[0].code, Some("latex-tool-missing"));
    assert_eq!(diagnostics[0].params.get("tool").map(String::as_str), Some("pdflatex"));
    let dependency = parse_diagnostics("! LaTeX Error: File `cvpr.sty' not found.\n");
    assert_eq!(dependency[0].code, Some("conference-style-missing"));
    assert_eq!(dependency[0].params.get("venue").map(String::as_str), Some("CVPR"));

    // Packages, classes and bibliography styles are offered an install,
    // named without the log's quotes.
    for (log, missing) in [
        ("! LaTeX Error: File `algorithm.sty' not found.\n", "algorithm.sty"),
        ("./main.tex:3: LaTeX Error: File `acmart.cls' not found.\n", "acmart.cls"),
        ("./main.tex:3: LaTeX Error: File `plainnat.bst' not found.\n", "plainnat.bst"),
        ("./main.tex:3: LaTeX Error: File `authoryear.bbx' not found.\n", "authoryear.bbx"),
        ("./main.tex:3: LaTeX Error: File `numeric.cbx' not found.\n", "numeric.cbx"),
    ] {
        let hint = message_about(log, "Missing LaTeX dependency");
        assert!(hint.starts_with(&format!("Missing LaTeX dependency `{missing}`.")), "{hint}");
        assert!(hint.contains("Install missing package"), "{hint}");
    }

    // Conference author-kit styles are not on CTAN; `tlmgr install neurips`
    // fails and strands the user (they "installed everything" already).
    for sty in CONFERENCE_STYLE_FILES {
        let hint = message_about(&format!("! LaTeX Error: File `{sty}' not found.\n"), sty);
        assert!(!hint.contains("Install missing package"), "no tlmgr for {sty}: {hint}");
        assert!(hint.contains("next to main.tex"), "{sty} belongs in the project: {hint}");
    }
}

#[test]
fn conference_font_expectations_only_apply_to_conference_documents() {
    // A grant proposal that asks for Latin Modern on purpose.
    let plain = "(./lambda_gpu_proposal.tex (/usr/local/texlive/2026basic/texmf-dist/tex/latex/lm/lmodern.sty\n\
             (/usr/local/texlive/2026basic/texmf-dist/tex/latex/microtype/microtype.sty";
    assert_eq!(log_conference_template(plain), None);
    for style in CONFERENCE_STYLE_FILES {
        let log = format!("(./main.tex (./{style}\nPackage: whatever\n");
        assert!(log_conference_template(&log).is_some(), "{style} is a conference template");
    }
}

#[test]
fn normalizes_file_paths_and_classifies_warnings() {
    let diagnostics = parse_diagnostics(
        "./chapters/intro.tex:12: Undefined control sequence.\n\
             /Users/me/paper/./main.tex:40: Package natbib Warning: Citation undefined.\n\
             LaTeX Warning: Reference `fig:x' on page 1 undefined.\n",
    );
    assert_eq!(diagnostics[0].file.as_deref(), Some("chapters/intro.tex"));
    assert_eq!(diagnostics[0].level, "error");
    assert_eq!(diagnostics[1].file.as_deref(), Some("main.tex"));
    assert_eq!(diagnostics[1].level, "warning");
    assert!(diagnostics.iter().any(|item| item.file.is_none() && item.level == "warning"));
}

#[test]
fn a_warning_keeps_the_lines_tex_continued_it_on() {
    // The tutorial's own warning, cut at "neurips'," in the Build card.
    let log = pass(
        "LaTeX Warning: You have requested package `neurips',\n\
             \x20              but the package provides `neurips_2026'.\n\
             \n\
             Package hyperref Warning: Token not allowed in a PDF string (Unicode):\n\
             (hyperref)                removing `math shift' on input line 12.\n\
             (./main.aux)\n\
             ./main.tex:40: Package natbib Warning: Citation `x' on page 1 undefined\n\
             (natbib)                on input line 40.\n\
             LaTeX Warning: Label `a' multiply defined.\n\
             \x20[1]\n",
    );
    let messages: Vec<_> = parse_diagnostics(&log).into_iter().map(|item| item.message).collect();
    assert_eq!(
        messages,
        [
            "Citation `x' on page 1 undefined on input line 40.",
            "You have requested package `neurips', but the package provides `neurips_2026'.",
            "Token not allowed in a PDF string (Unicode): removing `math shift' on input line 12.",
            // A line that only starts with a space is TeX's own output.
            "Label `a' multiply defined.",
        ]
    );
}

fn located(diagnostics: &[Diagnostic]) -> Vec<(&str, Option<&str>, Option<u32>, &str)> {
    diagnostics
        .iter()
        .map(|item| (item.level.as_str(), item.file.as_deref(), item.line, item.message.as_str()))
        .collect()
}

/// pdfLaTeX's terminal (TeX Live 2026, the build's own flags) for
/// `\input{nosuchfile}` on line 4 of main.tex.
const MISSING_INPUT: &str = "(./main.tex
LaTeX2e <2025-11-01>
(/usr/local/texlive/2026basic/texmf-dist/tex/latex/base/size10.clo)) (./main.aux)
! LaTeX Error: File `nosuchfile.tex' not found.

Type X to quit or <RETURN> to proceed,
or enter new name. (Default extension: tex)

Enter file name: 
./main.tex:4: Emergency stop.
<read *> 
         
l.4 \\input{nosuchfile}
                      ^^M
./main.tex:4:  ==> Fatal error occurred, no output PDF file produced!
Transcript written on main.log.
Latexmk: Missing input file 'nosuchfile.tex' message in .log file:
  ! LaTeX Error: File `nosuchfile.tex' not found.
";

#[test]
fn a_missing_input_file_is_an_error_where_it_was_input() {
    // The build failed with nothing in the problem list.
    assert_eq!(
        located(&parse_diagnostics(&pass(MISSING_INPUT))),
        [("error", Some("main.tex"), Some(4), "LaTeX Error: File `nosuchfile.tex' not found.")]
    );
    // TeX on Windows ends its lines with CRLF.
    assert_eq!(
        located(&parse_diagnostics(&pass(MISSING_INPUT).replace('\n', "\r\n"))),
        [("error", Some("main.tex"), Some(4), "LaTeX Error: File `nosuchfile.tex' not found.")]
    );
    // A missing package keeps its install advice, and is not reported twice.
    let package = MISSING_INPUT.replace("nosuchfile.tex", "algorithm.sty");
    let diagnostics = parse_diagnostics(&pass(&package));
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0].code, Some("tex-dependency-missing"));
}

#[test]
fn an_error_in_any_file_tex_reads_is_reported_where_it_is() {
    // `title={Cats & Dogs}` in the .bib reaches TeX through the .bbl, and
    // was reported only as "Citation undefined".
    let log = pass(
        "LaTeX Warning: Citation `cats' on page 1 undefined on input line 3.\n\
             (./main.bbl\n\
             ./main.bbl:5: Misplaced alignment tab character &.\n\
             l.5 \\newblock Cats &\n\
             ./main.bbl:5:  ==> Fatal error occurred, no output PDF file produced!\n\
             ./figures/plot.tikz:12: Package pgf Error: No shape named `a' is known.\n",
    );
    let diagnostics = parse_diagnostics(&log);
    let errors: Vec<_> =
        located(&diagnostics).into_iter().filter(|item| item.0 == "error").collect();
    assert_eq!(
        errors,
        [
            ("error", Some("main.bbl"), Some(5), "Misplaced alignment tab character &."),
            (
                "error",
                Some("figures/plot.tikz"),
                Some(12),
                "Package pgf Error: No shape named `a' is known."
            ),
        ]
    );
}

/// A latexmk pdfLaTeX pass that printed `body`.
fn pass(body: &str) -> String {
    format!("------------\nRunning 'pdflatex  -interaction=nonstopmode \"main.tex\"'\n------------\n{body}")
}

/// How a pass that typeset the PDF ends.
const TYPESET: &str =
    "Output written on main.pdf (1 page, 54890 bytes).\nLatexmk: All targets (main.pdf) are up-to-date\n";

/// latexmk's startup banner, before its first pass.
const BANNER: &str =
    "Rc files read:\n  NONE\nLatexmk: This is Latexmk, John Collins, 31 Jan. 2024. Version 4.83.\n";

/// latexmk 4.76 prints its `Running '…'` headers to stderr, after all of
/// TeX's output in the combined log; the error in the last pass is still
/// found, and the first pass's noise still left out.
#[test]
fn finds_the_last_pass_when_latexmk_headers_come_after_it() {
    let tex = "This is pdfTeX, Version 3.141592653-2.6-1.40.22 (TeX Live 2022/dev/Debian)\n";
    let log = format!(
        "{tex}LaTeX Warning: Label(s) may have changed. Rerun to get cross-references right.\n\
             {tex}(./chapters/intro.tex\n./chapters/intro.tex:7: Undefined control sequence.\nl.7 \\emhp\n)\n\
             Latexmk: Errors, in force_mode: so I tried finishing targets\n\
             ------------\nRunning 'pdflatex  -interaction=nonstopmode \"main.tex\"'\n------------\n\
             ------------\nRunning 'pdflatex  -interaction=nonstopmode \"main.tex\"'\n------------\n"
    );
    let diagnostics = parse_diagnostics(&log);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0].message, "Undefined control sequence.");
    assert_eq!(diagnostics[0].line, Some(7));
    // latexmk 4.8x's header comes first: a banner a nested run printed
    // later in the pass does not cut off what the pass reported before it.
    let nested = format!(
        "------------\nRunning 'pdflatex  \"main.tex\"'\n------------\n{tex}./main.tex:3: Undefined control sequence.\nl.3 \\emhp\n{tex}"
    );
    assert_eq!(parse_diagnostics(&nested).len(), 1);
    for banner in
        ["This is e-upTeX, Version 3.141592653-p4.1.1-u2.02", "This is LuaHBTeX, Version 1.24.0"]
    {
        assert_eq!(last_typeset_pass(&format!("noise\n{banner}\nrest")), format!("{banner}\nrest"));
    }
}

/// lattice#2154: an EPS figure that was not converted is printed as its
/// file name, and this warning is what says why.
#[test]
fn reports_that_an_eps_figure_could_not_be_converted() {
    let log =
        pass(&format!("Package epstopdf Warning: Shell escape feature is not enabled.\n{TYPESET}"));
    let diagnostics = parse_diagnostics(&log);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(diagnostics[0].message.contains("Shell escape feature is not enabled"));
}

/// Logs whose every message is noise or terminal boilerplate.
#[test]
fn reports_nothing_for_noise_only_logs() {
    let cases = [
        (
            "LaTeX's terminal boilerplate after the real error",
            "./main.tex:8: Emergency stop.\n\
                 ./main.tex:8:  ==> Fatal error occurred, no output PDF file produced!\n"
                .to_string(),
        ),
        (
            "first-pass noise before a clean final run",
            pass(
                "Package natbib Warning: Citation `lei2025scalability' on page 1 undefined on input line 22.\n\
                     LaTeX Warning: Reference `fig:native-umm' on page 1 undefined on input line 24.\n\
                     LaTeX Warning: There were undefined references.\n\
                     Package rerunfilecheck Warning: File `main.out' has changed.\n\
                     (rerunfilecheck)                Rerun to get outlines right\n",
            ) + &pass(TYPESET),
        ),
        (
            "a fresh BasicTeX NeurIPS template",
            pass(&format!(
                "Package natbib Warning: Empty `thebibliography' environment on input line 8.\n{TYPESET}"
            )),
        ),
        (
            "an empty bibliography after latexmk's banner",
            BANNER.to_string() + &pass(&format!(
                "This is pdfTeX, Version 3.141592653-2.6-1.40.26\n\
                     Package natbib Warning: Empty `thebibliography' environment on input line 8.\n{TYPESET}"
            )),
        ),
        // hyperref reports this once per unlabelled heading, bare and
        // prefixed with `file:line:`; the prefixed shape is parsed by a
        // different pattern, which used to bypass the noise filter.
        (
            "hyperref empty anchors in both log shapes",
            pass(&format!(
                "Package hyperref Warning: Ignoring empty anchor on input line 42.\n\
                     ./main.tex:57: Package hyperref Warning: Ignoring empty anchor on input line 57.\n{TYPESET}"
            )),
        ),
    ];
    for (case, log) in cases {
        let diagnostics = parse_diagnostics(&log);
        assert!(diagnostics.is_empty(), "{case}: {diagnostics:?}");
    }

    // A real error that happens to mention a noise phrase still counts.
    let log =
        pass("./main.tex:12: Undefined control sequence while ignoring empty anchor handling.\n");
    let diagnostics = parse_diagnostics(&log);
    assert_eq!(diagnostics.len(), 1, "got: {diagnostics:?}");
    assert_eq!(diagnostics[0].level, "error");
}

#[test]
fn trims_latexmks_banner_and_keeps_the_tail_of_long_logs() {
    let log = BANNER.to_string() + &pass("This is pdfTeX, Version 3.141592653-2.6-1.40.26\n");
    assert!(trim_log(&log).starts_with("This is pdfTeX"));
    // The cut lands inside a two-byte character and must move past it.
    let long = trim_log(&format!("x{}z", "é".repeat(20_000)));
    assert!(long.starts_with("…\né") && long.len() == "…\n".len() + 29_999, "{}", long.len());
}

#[test]
fn classifies_latexmk_run_summaries() {
    // A PDF someone else built leaves latexmk with nothing to do; a run
    // that actually typeset must not be repeated for SyncTeX.
    let stale_log = "Latexmk: Nothing to do for 'main.tex'.\n\
                         pdflatex: gave an error in previous invocation of latexmk.\n";
    for (log, skipped, stale) in [
        ("Latexmk: Nothing to do for 'main.tex'.", true, false),
        ("Latexmk: All targets (main.pdf) are up-to-date\n", true, false),
        (
            "Latexmk: applying rule 'pdflatex'...\nLatexmk: All targets (main.pdf) are up-to-date\n",
            false,
            false,
        ),
        (stale_log, true, true),
    ] {
        let summary = (skipped_recompile(log), is_stale_previous_invocation_log(log));
        assert_eq!(summary, (skipped, stale), "{log}");
    }
}
