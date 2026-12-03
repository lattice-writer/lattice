//! Which files a build of the project reads, so a `.overleafignore` pattern
//! that would leave one off Overleaf is caught before it quietly breaks the
//! compile there: the root documents, the files they `\input`, `\include`
//! or `\subfile`, the figures they `\includegraphics` or `\includepdf`,
//! and their bibliographies.
//!
//! A reading of the sources, not of a build: names are resolved from the
//! project folder, where Overleaf compiles, and from each `\graphicspath`
//! folder for figures; a name built by a macro is not followed. A missed
//! file costs a missing warning, never a sync decision: nothing here changes
//! what syncs.

use super::overleafignore::OverleafIgnore;
use super::APP_FOLDERS;
use regex::Regex;
use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

/// `\input{…}` and its kin: the files TeX reads as source.
static SOURCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\(?:input|include|subfile|InputIfFileExists)\s*\{([^}]+)\}").unwrap()
});
/// `\includegraphics[…]{…}` and `\includepdf[…]{…}`.
static FIGURE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\(?:includegraphics|includepdf)\*?\s*(?:\[[^\]]*\])?\s*\{([^}]+)\}").unwrap()
});
/// `\bibliography{a,b}` and `\addbibresource{a.bib}`.
static BIBLIOGRAPHY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\(?:bibliography|addbibresource)\s*(?:\[[^\]]*\])?\s*\{([^}]+)\}").unwrap()
});
/// `\graphicspath{{figures/}{img/}}`.
static GRAPHICS_PATH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\graphicspath\s*\{((?:\s*\{[^}]*\})+)\s*\}").unwrap());

const FIGURE_EXTENSIONS: [&str; 6] = ["pdf", "png", "jpg", "jpeg", "eps", "svg"];

/// `text` without its comments: a `%` no backslash escapes, to the line's end.
fn without_comments(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    for line in text.lines() {
        let mut escaped = false;
        for ch in line.chars() {
            if ch == '%' && !escaped {
                break;
            }
            escaped = ch == '\\' && !escaped;
            kept.push(ch);
        }
        kept.push('\n');
    }
    kept
}

/// A name as the sources write it, as a project path: forward slashes, no
/// leading `./`.
fn clean(name: &str) -> String {
    let name = name.trim().replace('\\', "/");
    let mut name = name.as_str();
    while let Some(rest) = name.strip_prefix("./") {
        name = rest;
    }
    name.to_string()
}

/// The project file `name` stands for, trying `extensions` when it names
/// none that exists: the first that does.
fn resolve(root: &Path, name: &str, extensions: &[&str]) -> Option<String> {
    let exists = |path: &str| root.join(path).is_file();
    if exists(name) {
        return Some(name.to_string());
    }
    extensions.iter().map(|extension| format!("{name}.{extension}")).find(|path| exists(path))
}

/// The root documents: those the manifest lists, and every `.tex` that
/// starts a document of its own.
fn roots(root: &Path) -> Vec<String> {
    let mut roots: Vec<String> = crate::project::read_manifest(root)
        .map(|manifest| {
            (manifest.root_documents.iter()).map(|doc| doc.path.replace('\\', "/")).collect()
        })
        .unwrap_or_default();
    let walker = walkdir::WalkDir::new(root).into_iter().filter_entry(|entry| {
        entry.depth() == 0
            || !(entry.file_type().is_dir()
                && APP_FOLDERS.contains(&entry.file_name().to_string_lossy().as_ref()))
    });
    for entry in walker.filter_map(Result::ok).filter(|entry| entry.file_type().is_file()) {
        let Ok(rel) = entry.path().strip_prefix(root) else { continue };
        let rel = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>();
        let rel = rel.join("/");
        if rel.to_ascii_lowercase().ends_with(".tex")
            && fs::read_to_string(entry.path())
                .is_ok_and(|text| without_comments(&text).contains("\\documentclass"))
        {
            roots.push(rel);
        }
    }
    roots
}

/// Every project file a build reads, from each root document down.
pub fn build_files(root: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut queue: VecDeque<String> = roots(root).into();
    while let Some(source) = queue.pop_front() {
        if !found.insert(source.clone()) {
            continue;
        }
        let Ok(text) = fs::read_to_string(root.join(&source)) else { continue };
        let text = without_comments(&text);
        for capture in SOURCE.captures_iter(&text) {
            if let Some(path) = resolve(root, &clean(&capture[1]), &["tex"]) {
                queue.push_back(path);
            }
        }
        let mut folders = vec![String::new()];
        for capture in GRAPHICS_PATH.captures_iter(&text) {
            for folder in capture[1].split('}').filter_map(|part| part.trim().strip_prefix('{')) {
                let folder = clean(folder);
                let folder = folder.trim_end_matches('/');
                folders.push(if folder.is_empty() { String::new() } else { format!("{folder}/") });
            }
        }
        for capture in FIGURE.captures_iter(&text) {
            let name = clean(&capture[1]);
            let figure = folders
                .iter()
                .find_map(|folder| resolve(root, &format!("{folder}{name}"), &FIGURE_EXTENSIONS));
            found.extend(figure);
        }
        for capture in BIBLIOGRAPHY.captures_iter(&text) {
            for name in capture[1].split(',') {
                found.extend(resolve(root, &clean(name), &["bib"]));
            }
        }
    }
    found
}

/// The files a build reads that `ignore` leaves out of sync, in path order:
/// each would be missing from Overleaf's compile.
pub fn build_files_left_out(root: &Path, ignore: &OverleafIgnore) -> Vec<String> {
    build_files(root).into_iter().filter(|path| ignore.is_ignored(path)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overleaf::files::overleafignore::IGNORE_FILE;

    #[test]
    fn the_build_reads_the_root_its_inputs_figures_and_bibliography() {
        let dir = crate::test_support::TempDir::new("build-files");
        dir.write(
            "main.tex",
            "\\documentclass{article}\n\\graphicspath{{figures/}}\n\\begin{document}\n\
             \\input{chapters/intro}\n% \\input{chapters/old}\n\\include{chapters/method.tex}\n\
             \\includegraphics[width=\\linewidth]{plot}\n\\bibliography{refs, extra}\n\\end{document}\n",
        );
        dir.write("chapters/intro.tex", "Intro \\includegraphics{figures/arch.png}\n");
        dir.write("chapters/method.tex", "Method \\input{chapters/missing}\n");
        dir.write("chapters/old.tex", "commented out");
        dir.write("figures/plot.pdf", "%PDF");
        dir.write("figures/arch.png", "png");
        dir.write("refs.bib", "@misc{a}");
        dir.write("notes/todo.md", "not read");
        let files: Vec<String> = build_files(&dir).into_iter().collect();
        assert_eq!(
            files,
            [
                "chapters/intro.tex",
                "chapters/method.tex",
                "figures/arch.png",
                "figures/plot.pdf",
                "main.tex",
                "refs.bib"
            ]
        );

        dir.write(IGNORE_FILE, "/notes/\n/figures/\n");
        let left_out = build_files_left_out(&dir, &OverleafIgnore::of(&dir));
        assert_eq!(left_out, ["figures/arch.png", "figures/plot.pdf"]);
    }
}
