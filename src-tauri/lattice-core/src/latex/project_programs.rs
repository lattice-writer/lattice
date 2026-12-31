//! Windows looks in a program's current folder before `PATH`, and TeX tools
//! run in the project's folders, so a program there named like a tool would
//! run in its place. `commands::with_child_path` turns that lookup off for
//! what cmd.exe starts, scripts among them, but latexmk's Perl, the TeX
//! wrappers and TeX itself start `.exe` files with `CreateProcess`, which has
//! no switch for it, and latexdiff starts its kpsewhich the same way: a build,
//! a PDF with changes marked or a journal export is refused instead.

use std::path::Path;

/// What latexmk, latexdiff, the engines and their wrapper scripts start by name.
#[rustfmt::skip]
const TOOLS: &[&str] = &[
    // Engines.
    "latex", "pdflatex", "xelatex", "lualatex", "dvilualatex", "hilualatex", "hitex", "pdftex",
    "xetex", "luatex", "luahbtex", "platex", "uplatex",
    // Bibliographies, indexes and glossaries.
    "bibtex", "bibtex8", "bibtexu", "pbibtex", "upbibtex", "biber", "makeindex", "mendex",
    "upmendex", "xindy", "texindy", "makeglossaries",
    // Output drivers and figure converters.
    "dvips", "dvipdf", "dvipdfm", "dvipdfmx", "xdvipdfmx", "dvisvgm", "ps2pdf", "epstopdf",
    "repstopdf", "extractbb", "mpost", "r-mpost", "gregorio", "gs", "gswin32c", "gswin64c",
    "rungs", "mgs",
    // What finds files and fonts, and what runs the scripts.
    "kpsewhich", "mktexpk", "mktextfm", "mktexmf", "latexmk", "perl", "cmd", "make",
];

/// Refuses to run TeX tools on `document` (relative to `run`) while a folder
/// they run in, `run` or the document's own (`-cd`), holds a stand-in for one.
pub(super) fn check(run: &Path, document: &str) -> Result<(), String> {
    if !cfg!(windows) {
        return Ok(());
    }
    let own = Path::new(document).parent().filter(|folder| !folder.as_os_str().is_empty());
    for folder in [Some(Path::new("")), own].into_iter().flatten() {
        for tool in TOOLS {
            let file = folder.join(format!("{tool}.exe"));
            if run.join(&file).is_file() {
                let file = file.to_string_lossy().replace('\\', "/");
                return Err(format!(
                    "Lattice did not run TeX: Windows would run {file} from the project instead of the installed program. Remove or rename it, then build again."
                ));
            }
        }
    }
    Ok(())
}

#[cfg(all(test, windows))]
mod tests;
