use super::*;
use crate::test_support::TempDir;

fn request(code: &str) -> FigurePreviewRequest {
    FigurePreviewRequest {
        code: code.to_string(),
        preamble: None,
        document: None,
        line_width: None,
    }
}

const PAPER: &str = "\\documentclass[11pt]{article}\n% \\begin{document} in a comment\n\\usepackage{tikz}\n\\newcommand{\\loss}{\\mathcal{L}}\n\\definecolor{accent}{RGB}{200,40,40}\n\\begin{document}\nBody.\n\\end{document}\n";

fn project(main: &str) -> TempDir {
    let root = TempDir::new("figure-preview");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    root.write("main.tex", main);
    root
}

#[test]
fn only_a_figure_body_is_accepted_as_code() {
    assert!(
        validate(&request("\\begin{tikzpicture}\\draw (0,0) -- (1,1);\\end{tikzpicture}")).is_ok()
    );
    // A commented-out environment is not one.
    assert!(validate(&request("% \\begin{figure}\n\\draw (0,0) circle (1);")).is_ok());
    for (code, says) in [
        ("  ", "empty"),
        ("\\documentclass{article}", "not a whole document"),
        ("\\end{document}", "not a whole document"),
        ("\\usetikzlibrary{arrows.meta}", "move them from code to preamble"),
        ("\\begin{figure}[t]\\centering x\\end{figure}", "inside the figure environment"),
        ("\\begin{figure*}x\\end{figure*}", "inside the figure* environment"),
    ] {
        let error = validate(&request(code)).unwrap_err();
        assert!(error.contains(says), "{code}: {error}");
    }
    let long = request(&"x".repeat(MAX_CODE_BYTES + 1));
    assert!(validate(&long).unwrap_err().contains("KiB"));
}

#[test]
fn the_width_is_a_length_or_a_multiple_of_the_paper_s_widths() {
    assert_eq!(line_width(None).unwrap(), "\\columnwidth");
    assert_eq!(line_width(Some(" ")).unwrap(), "\\columnwidth");
    for width in ["3.25in", "345pt", "8.5 cm", "\\textwidth", "0.48\\linewidth", ".5\\columnwidth"]
    {
        assert_eq!(line_width(Some(width)).unwrap(), width);
    }
    for width in ["wide", "3.25", "\\textwidth}\\input{x", "-1in", "\\hsize"] {
        assert!(line_width(Some(width)).is_err(), "{width}");
    }
}

#[test]
fn the_preamble_ends_where_the_document_begins_and_keeps_its_lines() {
    let head = preamble(PAPER).unwrap();
    assert!(head.starts_with("\\documentclass[11pt]{article}\n"));
    assert!(head.ends_with("\\definecolor{accent}{RGB}{200,40,40}\n"), "{head}");
    // A file with no class, such as a chapter, has no preamble to use.
    assert_eq!(preamble("\\section{Intro}\n\\begin{document}\n"), None);
    assert_eq!(preamble("\\documentclass{article}\n"), None);
}

#[test]
fn preamble_lines_the_paper_lacks_are_listed_for_it() {
    let extra = "\\usetikzlibrary{arrows.meta}\n\n\\usepackage{tikz} % again\n\\definecolor{accent}{RGB}{200,40,40}";
    assert_eq!(missing_lines(extra, preamble(PAPER).unwrap()), ["\\usetikzlibrary{arrows.meta}"]);
    assert_eq!(missing_lines("  \\usepackage{pgfplots}  ", ""), ["\\usepackage{pgfplots}"]);
}

#[test]
fn a_line_of_the_generated_document_is_named_by_the_part_it_came_from() {
    let head = preamble(PAPER).unwrap();
    let source =
        Source::new(head, Some("main.tex"), "\\usetikzlibrary{calc}", "a\nb\nc\n", "\\columnwidth");
    let lines: Vec<&str> = source.text.lines().collect();
    assert_eq!(lines[source.extra_line as usize - 1], "\\usetikzlibrary{calc}");
    assert_eq!(
        &lines[source.code_line as usize - 1..source.code_line as usize + 2],
        ["a", "b", "c"]
    );
    assert_eq!(source.place(3), "main.tex:3");
    assert_eq!(source.place(source.extra_line), "preamble line 1");
    assert_eq!(source.place(source.code_line + 2), "code line 3");
    assert_eq!(source.place(source.code_line + 3), "the figure's wrapper");
    let plain = Source::new(PLAIN_PREAMBLE, None, "", "a", "3in");
    assert_eq!(plain.place(1), "the figure's wrapper");
    assert!(plain.text.contains("\\begin{minipage}{3in}"));
}

#[test]
fn errors_and_overfull_lines_are_placed_in_the_figure_s_code() {
    let source = Source::new(
        PLAIN_PREAMBLE,
        None,
        "",
        "\\begin{tikzpicture}\n\\draw (0,0) -- (1,\\x);\n\\end{tikzpicture}",
        "\\columnwidth",
    );
    let line = source.code_line + 1;
    let log = format!(
        "Overfull \\hbox (12.5pt too wide) in paragraph at lines {line}--{line}\n\
         ./lattice-figure.tex:{line}: Undefined control sequence.\n\
         <recently read> \\x \n\
         \n\
         l.{line} \\draw (0,0) -- (1,\\x\n\
         ./lattice-figure.tex:{line}: Emergency stop.\n\
         /Users/me/paper/macros.tex:4: LaTeX Error: Missing \\begin{{document}}.\n"
    );
    assert_eq!(
        located_errors(&log, &source),
        [
            "code line 2: Undefined control sequence. (at `\\draw (0,0) -- (1,\\x`)",
            "/Users/me/paper/macros.tex:4: LaTeX Error: Missing \\begin{document}.",
        ]
    );
    assert_eq!(
        overfull_lines(&log, &source),
        ["code line 2: 12.5pt wider than the line width, so it runs into the margin."]
    );
}

#[test]
fn a_figure_outside_a_project_is_refused_before_tex_runs() {
    let root = project(PAPER);
    let mut asked = request("x");
    asked.document = Some("../elsewhere.tex".to_string());
    assert!(preview_figure(&root, &asked).is_err());
    asked.document = Some("notes.md".to_string());
    assert!(preview_figure(&root, &asked).unwrap_err().contains("not a LaTeX document"));
}

const TIKZ: &str = "\\centering\n\\begin{tikzpicture}\n\\draw[accent, thick] (0,0) -- (2,1) node[right] {$\\loss$};\n\\end{tikzpicture}";

/// The one page's width and height, in points.
fn page_size(pdf: &[u8]) -> (f32, f32) {
    let document = lopdf::Document::load_mem(pdf).unwrap();
    let pages = document.get_pages();
    assert_eq!(pages.len(), 1);
    let page = document.get_dictionary(pages[&1]).unwrap();
    let media = page.get(b"MediaBox").unwrap().as_array().unwrap();
    let number = |index: usize| media[index].as_float().unwrap();
    (number(2) - number(0), number(3) - number(1))
}

#[test]
#[ignore = "requires pdfLaTeX with TikZ"]
fn a_figure_is_typeset_with_the_paper_s_preamble_and_leaves_the_project_alone() {
    let root = project(PAPER);
    let before: Vec<_> =
        fs::read_dir(&*root).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    let mut asked = request(TIKZ);
    asked.preamble = Some("\\usetikzlibrary{arrows.meta}".to_string());
    let preview = preview_figure(&root, &asked).unwrap();
    assert!(preview.errors.is_empty(), "{:?}", preview.errors);
    assert_eq!(preview.preamble_from.as_deref(), Some("main.tex"));
    assert_eq!(preview.preamble_fallback, None);
    assert_eq!(preview.preamble_to_add, ["\\usetikzlibrary{arrows.meta}"]);
    assert_eq!(preview.engine, "pdflatex");
    let pdf = STANDARD.decode(preview.pdf.unwrap()).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    // One column of an 11pt article (360pt), plus the margins; one page.
    let (width, height) = page_size(&pdf);
    assert!((width - 364.0).abs() < 1.5, "{width}");
    assert!(height > 20.0 && height < 120.0, "{height}");
    let after: Vec<_> =
        fs::read_dir(&*root).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    assert_eq!(before, after);

    asked.line_width = Some("2in".to_string());
    let narrow = STANDARD.decode(preview_figure(&root, &asked).unwrap().pdf.unwrap()).unwrap();
    assert!((page_size(&narrow).0 - 148.54).abs() < 1.5);
}

#[test]
#[ignore = "requires pdfLaTeX with TikZ"]
fn errors_name_the_code_line_and_a_broken_preamble_falls_back_to_a_plain_article() {
    let root = project(PAPER);
    let broken = request("\\begin{tikzpicture}\n\\draw (0,0) -- \\nowhere;\n\\end{tikzpicture}");
    let preview = preview_figure(&root, &broken).unwrap();
    assert!(preview.pdf.is_none());
    assert!(
        preview.errors[0].starts_with("code line 2: Undefined control sequence"),
        "{:?}",
        preview.errors
    );

    let root =
        project(&PAPER.replace(
            "\\usepackage{tikz}",
            "\\usepackage{tikz}\n\\usepackage{no-such-package-here}",
        ));
    let mut asked = request("\\begin{tikzpicture}\\draw (0,0) circle (1);\\end{tikzpicture}");
    asked.preamble = Some("\\usepackage{tikz}".to_string());
    let preview = preview_figure(&root, &asked).unwrap();
    assert!(preview.pdf.is_some(), "{:?}", preview.errors);
    assert_eq!(preview.preamble_from, None);
    assert!(preview.preamble_fallback.unwrap().contains("no-such-package-here"));

    // The paper's macros are missing from a plain article, and the
    // preview says why it had to use one.
    let preview = preview_figure(&root, &request(TIKZ)).unwrap();
    assert!(preview.pdf.is_none());
    assert!(preview.errors[0].contains("did not typeset on its own"), "{:?}", preview.errors);
}

#[test]
#[ignore = "requires pdfLaTeX"]
fn a_document_in_a_subfolder_reads_inputs_beside_it_and_from_the_project_folder() {
    let root = project(PAPER);
    root.write("shared.tex", "\\newcommand{\\shared}{from the top}\n");
    root.write("paper/macros.tex", "\\newcommand{\\beside}{from beside}\n");
    root.write(
        "paper/main.tex",
        "\\documentclass{article}\n\\input{macros}\n\\input{shared}\n\\begin{document}\n\\end{document}\n",
    );
    let mut asked = request("\\beside, \\shared");
    asked.document = Some("paper/main.tex".to_string());
    let preview = preview_figure(&root, &asked).unwrap();
    assert!(preview.errors.is_empty(), "{:?}", preview.errors);
    assert_eq!(preview.preamble_from.as_deref(), Some("paper/main.tex"));
    assert!(preview.pdf.is_some());
}

/// `\pdfshellescape` is 2 under restricted shell escape.
#[test]
#[ignore = "requires pdfLaTeX with TikZ"]
fn an_eps_figure_is_previewed_under_restricted_shell_escape_even_when_trusted() {
    let root = project(PAPER);
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    project::allow_shell_escape(&root);
    root.write(
        "figs/figure.eps",
        "%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 100 100\n\
         10 10 80 80 rectfill\nshowpage\n%%EOF\n",
    );
    let asked = request(
        "\\includegraphics{figs/figure.eps}\n\
         \\ifnum\\pdfshellescape=2 \\else\\errmessage{not restricted}\\fi",
    );
    let preview = preview_figure(&root, &asked).unwrap();
    assert!(preview.errors.is_empty(), "{:?}", preview.errors);
    assert!(preview.pdf.is_some());
    assert!(!root.join("figs/figure-eps-converted-to.pdf").exists());
}

#[test]
#[ignore = "requires pdfLaTeX"]
fn a_runaway_figure_is_stopped_at_the_timeout() {
    let root = TempDir::new("figure-timeout");
    let source = Source::new(PLAIN_PREAMBLE, None, "", "\\def\\x{\\x}\\x", "\\columnwidth");
    let attempt =
        typeset("pdflatex", &[root.to_path_buf()], &source, Duration::from_secs(2)).unwrap();
    assert!(attempt.timed_out && attempt.pdf.is_none());
    assert!(attempt.errors[0].contains("still typesetting after 2 seconds"));
}
