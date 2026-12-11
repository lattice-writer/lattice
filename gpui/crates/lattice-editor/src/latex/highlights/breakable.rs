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
///
/// ulem sets each word, a braced group or a piece of math in its own box,
/// which TeX can neither hyphenate nor break inside, so a line that ends on
/// a long one has only its spaces left to stretch. With TeX's own spaces a
/// dense highlight (bold, a formula and a `\cite` on three lines) ran 16pt
/// into the margin where the same words unhighlighted broke cleanly. Its
/// spaces stretch to 1.5 spaces more instead: a highlighted line that needs
/// it is set loose rather than overfull, and one that does not is set as
/// before, since TeX stretches a line no further than it must.
/// `\emergencystretch` would only be read at the paragraph's end, outside
/// the highlight, and still left a 4036-badness line.
const XCOLOR_LINE: &str = "\\usepackage{xcolor}";
const ULEM_LINE: &str = "\\PassOptionsToPackage{normalem}{ulem}\\usepackage{ulem}";
const CJK_LINE: &str = "\\ifdefined\\xeCJKsetup\\usepackage{xeCJKfntef}\\fi";
const DEFINITION_LINE: &str = "\\ifdefined\\latticehl\\else\\DeclareRobustCommand\\latticehl[2]{\\bgroup\\spaceskip=\\fontdimen2\\font plus1.5\\fontdimen2\\font minus\\fontdimen4\\font\\relax\\markoverwith{\\textcolor[HTML]{#1}{\\rule[-.6ex]{2pt}{2.6ex}}}\\ULon{#2}}\\fi";

/// Definitions an earlier Lattice wrote, word for word, which a root
/// document gets the current one in place of (0.20.10's, whose spaces did
/// not stretch). One the writer has changed in any way is theirs, and kept.
const OUTDATED_DEFINITION_LINES: &[&str] = &[
    "\\ifdefined\\latticehl\\else\\DeclareRobustCommand\\latticehl[2]{\\bgroup\\markoverwith{\\textcolor[HTML]{#1}{\\rule[-.6ex]{2pt}{2.6ex}}}\\ULon{#2}}\\fi",
];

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
    /// This root document has a definition an earlier Lattice wrote: the
    /// edit puts the current one in its place.
    Outdated(Replace),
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
    if let Some((at, old)) = OUTDATED_DEFINITION_LINES
        .iter()
        .find_map(|old| preamble.find(old).map(|at| (at, old)))
    {
        return Some(Breakable::Outdated(Replace::new(
            at..at + old.len(),
            DEFINITION_LINE.to_string(),
        )));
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
    /// succeeded and its log. `None`, said on stderr, where this TeX cannot
    /// set it: the engine is not installed, or a file or font the document
    /// loads is missing (TeX Live's basic scheme has no xcolor, a BasicTeX
    /// may have ctex without zhnumber, Windows has no Songti SC). Where `CI`
    /// is set (GitHub Actions sets it) a missing file or font fails instead:
    /// that workflow installs TeX for these tests, so a gap is its to fix,
    /// not one to pass over unseen.
    fn compiled(engine: &str, doc: &str) -> Option<(bool, String)> {
        if std::process::Command::new(engine)
            .arg("-version")
            .output()
            .is_err()
        {
            eprintln!("{engine} is not installed; skipped");
            return None;
        }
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
        let log = std::fs::read_to_string(scratch.path().join("main.log")).unwrap();
        if !ok && let Some(missing) = missing_from_tex(&log) {
            assert!(
                std::env::var_os("CI").is_none(),
                "{engine}: this CI's TeX lacks {missing}: {log}"
            );
            eprintln!("{engine}: {missing} is not installed; skipped");
            return None;
        }
        Some((ok, log))
    }

    /// The file or font a failed run's `log` says TeX could not find.
    fn missing_from_tex(log: &str) -> Option<String> {
        static MISSING: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new(
                r#"! LaTeX Error: File `([^']+)' not found|The font "([^"]+)" cannot be found"#,
            )
            .unwrap()
        });
        let found = MISSING.captures(log)?;
        Some(match (found.get(1), found.get(2)) {
            (Some(file), _) => file.as_str().to_string(),
            (_, font) => format!("the {} font", font?.as_str()),
        })
    }

    /// The toolbar's highlight over a passage longer than a line, with bold,
    /// math, a \ref and a \cite in it, in `doc` (lattice#1476): from
    /// "This highlighted passage" or "Attention lets" to " After.".
    fn highlighted(doc: &str, breakable: Option<&Breakable>) -> String {
        let start = doc
            .find("This highlighted passage")
            .or_else(|| doc.find("Attention lets"))
            .unwrap();
        let range = start..doc.find(" After.").unwrap();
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

    /// Three dense lines of 10pt prose: bold, a formula and a \cite, whose
    /// first line ends on the formula, which 0.20.10's definition ran 15.9pt
    /// into the margin (7.6pt with the formula cut to `$s_{ij}$`), and which
    /// break cleanly unhighlighted (LATA-174).
    const DENSE: &str = "\\documentclass{article}\n\\usepackage{amsmath}\n\\usepackage{xcolor}\n\\begin{document}\n\\section{Introduction}\nAttention lets a \\textbf{sequence model} weigh every position, with scores $s_{ij} = q_i^\\top k_j / \\sqrt{d_k}$ normalised by a softmax,\nas described in Section~\\ref{sec:method} and first popularised by the Transformer \\cite{vaswani2017attention}, which replaced recurrence\nentirely and made long-range dependencies cheap to model across very long input sequences of tokens in practice. After.\n\\section{Method}\\label{sec:method}\n\\begin{thebibliography}{9}\\bibitem{vaswani2017attention} A. Vaswani.\\end{thebibliography}\n\\end{document}\n";

    #[test]
    fn a_highlight_longer_than_a_line_wraps_inside_the_margin() {
        let boxed = highlighted(PASSAGE, None);
        let Some((_, log)) = compiled("pdflatex", &boxed) else {
            return;
        };
        assert!(
            log.contains("Overfull \\hbox"),
            "a \\colorbox overflows: {log}"
        );
        let short = DENSE.replace(r"$s_{ij} = q_i^\top k_j / \sqrt{d_k}$", "$s_{ij}$");
        for doc in [PASSAGE, DENSE, short.as_str()] {
            let fixed = highlighted(doc, Some(&breakable_in(doc).unwrap()));
            assert!(fixed.contains(r"\latticehl{FFD6E4}{"));
            for engine in ["pdflatex", "xelatex", "lualatex"] {
                let Some((ok, log)) = compiled(engine, &fixed) else {
                    continue;
                };
                assert!(ok, "{engine}: {log}");
                assert!(!log.contains("Overfull \\hbox"), "{engine}: {log}");
            }
        }
        // The unhighlighted control breaks cleanly, and 0.20.10's definition,
        // whose spaces did not stretch, overflowed.
        let Some((_, plain)) = compiled("pdflatex", DENSE) else {
            return;
        };
        assert!(!plain.contains("Overfull \\hbox"), "{plain}");
        let outdated = highlighted(DENSE, Some(&breakable_in(DENSE).unwrap()))
            .replace(DEFINITION_LINE, OUTDATED_DEFINITION_LINES[0]);
        let Some((_, log)) = compiled("pdflatex", &outdated) else {
            return;
        };
        assert!(log.contains("Overfull \\hbox"), "{log}");
    }

    #[test]
    fn a_definition_lattice_wrote_is_upgraded_and_an_edited_one_kept() {
        let old = format!(
            "\\documentclass{{article}}\n\\usepackage{{xcolor}}\n{ULEM_LINE}\n{CJK_LINE}\n{}\n\\begin{{document}}\nSome long passage here.\n\\end{{document}}\n",
            OUTDATED_DEFINITION_LINES[0]
        );
        let support = breakable_in(&old).unwrap();
        assert!(matches!(support, Breakable::Outdated(_)), "{support:?}");
        let edit =
            highlight_edit(&old, at(&old, "long passage"), Some("#FFD6E4"), &support).unwrap();
        let after = edit.apply(&old);
        assert_eq!(&after[edit.anchor..edit.head], "long passage");
        assert_eq!(
            after,
            old.replace(OUTDATED_DEFINITION_LINES[0], DEFINITION_LINE)
                .replace("long passage", r"\latticehl{FFD6E4}{long passage}")
        );
        assert_eq!(breakable_in(&after), Some(Breakable::Defined));
        // A recolour upgrades it too, and keeps the text selected.
        let recolored = old.replace("long passage", r"\latticehl{FFF1A6}{long passage}");
        let edit = highlight_edit(
            &recolored,
            at(&recolored, "long passage"),
            Some("#D3E4FF"),
            &breakable_in(&recolored).unwrap(),
        )
        .unwrap();
        let after = edit.apply(&recolored);
        assert_eq!(&after[edit.anchor..edit.head], "long passage");
        assert!(after.contains(DEFINITION_LINE) && after.contains(r"\latticehl{D3E4FF}{long"));
        // One the writer changed, or commented out beside their own, is theirs.
        let edited = old.replace("2.6ex", "2.4ex");
        assert_eq!(breakable_in(&edited), Some(Breakable::Defined));
        let after = highlight_edit(
            &edited,
            at(&edited, "long passage"),
            Some("#FFD6E4"),
            &Breakable::Defined,
        )
        .unwrap()
        .apply(&edited);
        assert!(after.contains(r"{2pt}{2.4ex}}}\ULon{#2}}\fi"));
        let commented = old.replace(
            OUTDATED_DEFINITION_LINES[0],
            &format!(
                "% {}\n\\newcommand\\latticehl[2]{{#2}}",
                OUTDATED_DEFINITION_LINES[0]
            ),
        );
        assert_eq!(breakable_in(&commented), Some(Breakable::Defined));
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
            return;
        };
        assert!(ok, "{log}");
        assert!(!log.contains("Option clash"), "{log}");
    }

    /// A long all-Chinese highlight under ctex wraps too, through xeCJKfntef.
    /// Ignored by default: XeLaTeX's first CJK font lookup on a machine can
    /// take minutes. With `--ignored` it skips where xelatex, a package the
    /// document loads (ctex brings in zhnumber, xeCJKfntef brings in cjk and
    /// l3experimental) or the Songti SC font, which only macOS ships, is
    /// missing.
    #[test]
    #[ignore = "needs xelatex, ctex and the Songti SC font"]
    fn a_long_chinese_highlight_wraps_under_ctex() {
        let line = "这是一段很长的中文高亮文字，用来测试在中文排版中高亮是否能够正常换行而不会超出页面的边距。";
        let doc = format!(
            "\\documentclass[UTF8,fontset=none]{{ctexart}}\n\\setCJKmainfont{{Songti SC}}\n\\begin{{document}}\n\\section{{开始}}\\label{{s}}\n前文。This highlighted passage {line}见第~\\ref{{s}}~节，公式 $x^2$ 与\\textbf{{加粗}}。{line}{line} After.\n\\end{{document}}\n"
        );
        let fixed = highlighted(&doc, Some(&breakable_in(&doc).unwrap()));
        let Some((ok, log)) = compiled("xelatex", &fixed) else {
            return;
        };
        assert!(ok, "{log}");
        assert!(!log.contains("Overfull \\hbox"), "{log}");
    }
}
