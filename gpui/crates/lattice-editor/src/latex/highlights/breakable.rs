//! Where `\\latticehl`, the toolbar's highlight, is defined: the preamble
//! lines a root document gets with its first one, and whether a document
//! (or the root that reads it) has them.

use crate::text_edit::Replace;

/// The preamble lines that define `\latticehl`, the toolbar's highlight: a
/// `\colorbox` is one box TeX never breaks, so a highlight longer than a
/// line ran past the margin (lattice#1476). ulem's `\ULon` sets its
/// argument word by word over a rule in the colour, so it wraps like prose
/// and takes `\ref`, `\cite`, math and font commands as they are (soul's
/// `\hl` fails on `\ref` and `\cite`; lua-ul needs LuaLaTeX). Under xeCJK,
/// xeCJKfntef lets ulem break between CJK characters too, which have no
/// spaces for it to break at. `normalem` keeps `\emph` italic; it is
/// passed rather than given, so ulem loaded already without it (by the
/// class, a style or an `\input` preamble) is no option clash. ulem's
/// commands are fragile and a `\colorbox` is not, so `\latticehl` is made
/// robust, to survive a `\section` or `\caption` written to the `.toc`.
const XCOLOR_LINE: &str = "\\usepackage{xcolor}";
const ULEM_LINE: &str = "\\PassOptionsToPackage{normalem}{ulem}\\usepackage{ulem}";
const CJK_LINE: &str = "\\ifdefined\\xeCJKsetup\\usepackage{xeCJKfntef}\\fi";
const DEFINITION_LINE: &str = "\\ifdefined\\latticehl\\else\\DeclareRobustCommand\\latticehl[2]{\\bgroup\\markoverwith{\\textcolor[HTML]{#1}{\\rule[-.6ex]{2pt}{2.6ex}}}\\ULon{#2}}\\fi";

/// Every line `\latticehl` needs, for the writer to add by hand.
pub fn breakable_lines() -> Vec<&'static str> {
    vec![XCOLOR_LINE, ULEM_LINE, CJK_LINE, DEFINITION_LINE]
}

/// Whether `\latticehl` can be written: the document defines it, the edit
/// adds the definition to its preamble, or neither is possible here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Breakable {
    /// The document, or the root document that reads it, defines it.
    Defined,
    /// This root document lacks it: the edit puts these lines in its
    /// preamble.
    Missing(Replace),
    /// A file with no preamble of its own whose root lacks it, or none was
    /// found: the writer is told to add [`breakable_lines`].
    Unplaced,
}

/// `text` with its comments blanked to spaces, so offsets stay put.
fn blank_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (ix, line) in text.split('\n').enumerate() {
        if ix > 0 {
            out.push('\n');
        }
        let bytes = line.as_bytes();
        let mut cut = line.len();
        let mut at = 0;
        while at < bytes.len() {
            match bytes[at] {
                b'\\' => at += 1,
                b'%' => {
                    cut = at;
                    break;
                }
                _ => {}
            }
            at += 1;
        }
        out.push_str(&line[..cut]);
        out.extend(std::iter::repeat_n(' ', line.len() - cut));
    }
    out
}

static DEFINES: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(
        r"\\(?:(?:re)?newcommand|providecommand|DeclareRobustCommand|(?:New|Renew|Provide|Declare)DocumentCommand)\*?\s*\{?\s*\\latticehl(?:[^A-Za-z@]|$)|\\[gex]?def\s*\\latticehl(?:[^A-Za-z@]|$)",
    )
    .unwrap()
});
static PACKAGE_LOAD: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"\\(?:usepackage|RequirePackage)\s*(?:\[[^\]]*\])?\s*\{([^}]*)\}").unwrap()
});
static BEGIN_DOCUMENT: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"\\begin\s*\{document\}").unwrap());
static DOCUMENTCLASS: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"\\documentclass(?:[^A-Za-z@]|$)").unwrap());

/// Whether `text` defines `\latticehl` outside a comment.
pub fn defines_breakable(text: &str) -> bool {
    DEFINES.is_match(&blank_comments(text))
}

/// [`Breakable`] for a root document, one with `\documentclass` and
/// `\begin{document}`; `None` for any other file, whose preamble is its
/// root's (never written here). The lines go just before
/// `\begin{document}`, outside any conditional a package load may sit in,
/// each only when missing: ulem is not loaded again in any form
/// (xeCJKfntef loads it too).
pub fn breakable_in(doc: &str) -> Option<Breakable> {
    let code = blank_comments(doc);
    let begin = BEGIN_DOCUMENT.find(&code)?.start();
    let preamble = &code[..begin];
    if !DOCUMENTCLASS.is_match(preamble) {
        return None;
    }
    if DEFINES.is_match(preamble) {
        return Some(Breakable::Defined);
    }
    let loaded: Vec<&str> = PACKAGE_LOAD
        .captures_iter(preamble)
        .filter_map(|load| load.get(1))
        .flat_map(|names| names.as_str().split(',').map(str::trim))
        .collect();
    let has = |name: &str| loaded.contains(&name);
    let mut lines = Vec::new();
    if !has("xcolor") {
        lines.push(XCOLOR_LINE);
    }
    if !has("ulem") && !has("xeCJKfntef") {
        lines.push(ULEM_LINE);
    }
    if !has("xeCJKfntef") {
        lines.push(CJK_LINE);
    }
    lines.push(DEFINITION_LINE);
    let text = lines.join("\n");
    let line_start = doc[..begin].rfind('\n').map_or(0, |at| at + 1);
    Some(Breakable::Missing(
        if code[line_start..begin].trim().is_empty() {
            Replace::new(line_start..line_start, format!("{text}\n"))
        } else {
            Replace::new(begin..begin, format!("\n{text}\n"))
        },
    ))
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::*;
    use crate::latex::highlights::{highlight_edit, highlight_opening};

    fn at(text: &str, quote: &str) -> Range<usize> {
        let start = text.find(quote).unwrap();
        start..start + quote.len()
    }

    const ROOT: &str = "\\documentclass{article}\n\\usepackage{amsmath}\n% \\usepackage{ulem}\n\\begin{document}\nSome long passage here.\n\\end{document}\n";

    #[test]
    fn a_root_gets_the_definition_once_with_the_first_highlight() {
        let support = breakable_in(ROOT).unwrap();
        let range = at(ROOT, "long passage");
        let edit = highlight_edit(ROOT, range, Some("#FFD6E4"), &support).unwrap();
        let after = edit.apply(ROOT);
        assert_eq!(&after[edit.anchor..edit.head], "long passage");
        assert!(after.contains("Some \\latticehl{FFD6E4}{long passage} here."));
        let lines = breakable_lines().join("\n");
        assert!(
            after.starts_with(&format!(
                "\\documentclass{{article}}\n\\usepackage{{amsmath}}\n% \\usepackage{{ulem}}\n{lines}\n\\begin{{document}}"
            )),
            "{after}"
        );
        // Once defined, another highlight adds nothing.
        assert_eq!(breakable_in(&after), Some(Breakable::Defined));
        let again = highlight_edit(
            &after,
            at(&after, "Some"),
            Some("#FFF1A6"),
            &Breakable::Defined,
        )
        .unwrap();
        assert_eq!(again.changes.len(), 1);
        // A recoloured box in a root upgrades with the definition in the same edit.
        let boxed = ROOT.replace("long passage", r"\colorbox[HTML]{FFF1A6}{long passage}");
        let recolor = highlight_edit(
            &boxed,
            at(&boxed, "long passage"),
            Some("#CFEFC6"),
            &breakable_in(&boxed).unwrap(),
        )
        .unwrap()
        .apply(&boxed);
        assert!(
            recolor.contains(r"\latticehl{CFEFC6}{long passage}") && defines_breakable(&recolor)
        );
    }

    #[test]
    fn the_preamble_keeps_what_the_writer_loaded_and_defined() {
        let loaded = |preamble: &str| {
            let doc = format!(
                "\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\nx\n\\end{{document}}"
            );
            match breakable_in(&doc) {
                Some(Breakable::Missing(lines)) => lines.insert,
                other => format!("{other:?}"),
            }
        };
        let ulem = loaded(r"\usepackage[normalem,UWforbf]{ulem}\usepackage[dvipsnames]{xcolor}");
        assert!(
            !ulem.contains("{ulem}") && !ulem.contains("{xcolor}"),
            "{ulem}"
        );
        assert!(ulem.contains(r"\DeclareRobustCommand\latticehl"));
        let fntef = loaded(r"\usepackage{xeCJKfntef}");
        assert!(
            !fntef.contains("ulem") && !fntef.contains("xeCJKfntef"),
            "{fntef}"
        );
        assert_eq!(loaded(r"\newcommand{\latticehl}[2]{#2}"), "Some(Defined)");
        assert!(loaded(r"% \providecommand\latticehl[2]{#2}").contains(r"\DeclareRobustCommand"));
        // No package line: the lines go just before \begin{document}.
        let bare = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}";
        let Some(Breakable::Missing(lines)) = breakable_in(bare) else {
            panic!("missing")
        };
        assert_eq!(lines.range.start, bare.find("\\begin").unwrap());
        // \begin{document} on the \documentclass line: after the class.
        let one_line = "\\documentclass{article}\\begin{document}x\\end{document}";
        let Some(Breakable::Missing(lines)) = breakable_in(one_line) else {
            panic!("missing")
        };
        assert_eq!(lines.range.start, one_line.find("\\begin").unwrap());
        assert!(lines.insert.starts_with('\n') && lines.insert.ends_with('\n'));
        // Never inside a conditional around the last package load.
        let branch = "\\documentclass{article}\n\\ifdefined\\x\n\\usepackage{amsmath}\n\\fi\n\\begin{document}\nx\n\\end{document}";
        let Some(Breakable::Missing(lines)) = breakable_in(branch) else {
            panic!("missing")
        };
        assert_eq!(lines.range.start, branch.find("\\begin").unwrap());
        // A chapter has no preamble to write to.
        assert_eq!(breakable_in("\\section{A}\nText."), None);
        assert_eq!(breakable_in("\\begin{document}\nx\n\\end{document}"), None);
    }

    /// `doc` compiled with `engine` in a scratch folder: whether it
    /// succeeded and its log; `None` when the engine is not installed.
    fn compiled(engine: &str, doc: &str) -> Option<(bool, String)> {
        std::process::Command::new(engine)
            .arg("-version")
            .output()
            .ok()?;
        let scratch = tempfile::tempdir().unwrap();
        std::fs::write(scratch.path().join("main.tex"), doc).unwrap();
        let mut ok = false;
        for _ in 0..2 {
            ok = std::process::Command::new(engine)
                .args(["-interaction=nonstopmode", "-halt-on-error", "main.tex"])
                .current_dir(scratch.path())
                .output()
                .unwrap()
                .status
                .success();
        }
        Some((
            ok,
            std::fs::read_to_string(scratch.path().join("main.log")).unwrap(),
        ))
    }

    /// The toolbar's highlight over a passage longer than a line, with bold,
    /// math, a \ref and a \cite in it, in `doc` (lattice#1476).
    fn highlighted(doc: &str, breakable: Option<&Breakable>) -> String {
        let range = at(doc, "This highlighted passage");
        let range = range.start..doc.find(" After.").unwrap();
        match breakable {
            Some(breakable) => highlight_edit(doc, range, Some("#FFD6E4"), breakable)
                .unwrap()
                .apply(doc),
            None => crate::latex::format_toggle::wrap_range(
                doc,
                range,
                &highlight_opening("#FFD6E4", false),
                "}",
            )
            .apply(doc),
        }
    }

    const PASSAGE: &str = "\\documentclass[11pt]{article}\n\\usepackage{xcolor}\n\\begin{document}\n\\section{Start}\\label{s}\nBefore it some prose. This highlighted passage runs over \\textbf{more than one} line of the page, with \\emph{nested} commands, math $x^2+y$, a reference to Section~\\ref{s} and a citation~\\cite{k}, so that TeX has to break it across lines. After.\n\\begin{thebibliography}{9}\\bibitem{k} K.\\end{thebibliography}\n\\end{document}\n";

    #[test]
    fn a_highlight_longer_than_a_line_wraps_inside_the_margin() {
        let boxed = highlighted(PASSAGE, None);
        let Some((_, log)) = compiled("pdflatex", &boxed) else {
            eprintln!("pdflatex is not installed; skipped");
            return;
        };
        assert!(
            log.contains("Overfull \\hbox"),
            "a \\colorbox overflows: {log}"
        );
        let fixed = highlighted(PASSAGE, Some(&breakable_in(PASSAGE).unwrap()));
        assert!(fixed.contains(r"\latticehl{FFD6E4}{This highlighted"));
        for engine in ["pdflatex", "xelatex", "lualatex"] {
            let Some((ok, log)) = compiled(engine, &fixed) else {
                continue;
            };
            assert!(ok, "{engine}: {log}");
            assert!(!log.contains("Overfull \\hbox"), "{engine}: {log}");
        }
    }

    /// ulem loaded already without `normalem` where the scan cannot see it
    /// is no option clash, and a highlight in a heading survives its trip
    /// through the `.toc`.
    #[test]
    fn the_definition_survives_a_hidden_ulem_and_a_heading() {
        let doc = PASSAGE.replace(
            "\\usepackage{xcolor}\n",
            "\\usepackage{xcolor}\n\\csname usepackage\\endcsname{ulem}\n",
        );
        let fixed = highlighted(&doc, Some(&breakable_in(&doc).unwrap())).replace(
            "\\section{Start}",
            "\\tableofcontents\n\\section{Start \\latticehl{FFD6E4}{here}}",
        );
        let Some((ok, log)) = compiled("pdflatex", &fixed) else {
            eprintln!("pdflatex is not installed; skipped");
            return;
        };
        assert!(ok, "{log}");
        assert!(!log.contains("Option clash"), "{log}");
    }

    /// A long all-Chinese highlight under ctex wraps too, through xeCJKfntef.
    /// Ignored by default: XeLaTeX's first CJK font lookup on a machine can
    /// take minutes. Run with `--ignored` where ctex and Songti SC are.
    #[test]
    #[ignore = "needs xelatex, ctex and the Songti SC font"]
    fn a_long_chinese_highlight_wraps_under_ctex() {
        let line = "这是一段很长的中文高亮文字，用来测试在中文排版中高亮是否能够正常换行而不会超出页面的边距。";
        let doc = format!(
            "\\documentclass[UTF8,fontset=none]{{ctexart}}\n\\setCJKmainfont{{Songti SC}}\n\\begin{{document}}\n\\section{{开始}}\\label{{s}}\n前文。This highlighted passage {line}见第~\\ref{{s}}~节，公式 $x^2$ 与\\textbf{{加粗}}。{line}{line} After.\n\\end{{document}}\n"
        );
        let fixed = highlighted(&doc, Some(&breakable_in(&doc).unwrap()));
        let (ok, log) = compiled("xelatex", &fixed).expect("xelatex");
        assert!(ok, "{log}");
        assert!(!log.contains("Overfull \\hbox"), "{log}");
    }
}
