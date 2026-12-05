//! Which files a build of the project reads, so a `.overleafignore` pattern
//! that would leave one off Overleaf is caught before it quietly breaks the
//! compile there: the main document Overleaf compiles, the files it
//! `\input`s, `\include`s or `\subfile`s, the figures it
//! `\includegraphics` or `\includepdf`s, and its bibliographies.
//!
//! A reading of the sources, not of a build: names are resolved from the
//! project folder, where Overleaf compiles, and from each `\graphicspath`
//! folder for figures; a name built by a macro is not followed. A missed
//! file costs a missing warning, never a sync decision: nothing here changes
//! what syncs.

use super::super::link::STATE_DIR;
use super::overleafignore::OverleafIgnore;
use super::APP_FOLDERS;
use crate::project_fs::ProjectDir;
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

/// The document Overleaf compiles, whose build this reads from: Overleaf's
/// main document as the live channel last reported it; else the writer's
/// default root document, which builds here compile and a linked project
/// starts from Overleaf's; only without either, each `.tex` that starts a
/// document of its own.
///
/// Overleaf compiles one main document, not every file that could be one.
/// A copy of the paper the writer keeps out of sync (an arXiv upload folder,
/// a build's output, an old draft) starts a document too, and counting it as
/// a root warned that the rules left out the very file they were meant to
/// (LATA-187: `arxiv/build/upload/main.tex`). So the search for documents
/// skips what the rules leave out, unless they leave out every one: then
/// the paper itself is among them, and that is worth the warning.
fn roots(root: &Path, ignore: &OverleafIgnore) -> Vec<String> {
    let is_file = |path: &String| root.join(path).is_file();
    let reported = crate::overleaf::reported_root_document(root).flatten();
    if let Some(main) = reported.filter(is_file) {
        return vec![main];
    }
    let default = crate::project::read_manifest(root).ok().and_then(|manifest| {
        let documents = manifest.root_documents;
        let default = documents.iter().position(|document| document.is_default).unwrap_or(0);
        documents.into_iter().nth(default).map(|document| document.path.replace('\\', "/"))
    });
    if let Some(default) = default.filter(is_file) {
        return vec![default];
    }
    let walker = walkdir::WalkDir::new(root).into_iter().filter_entry(|entry| {
        entry.depth() == 0
            || !(entry.file_type().is_dir()
                && APP_FOLDERS.contains(&entry.file_name().to_string_lossy().as_ref()))
    });
    let mut documents = Vec::new();
    for entry in walker.filter_map(Result::ok).filter(|entry| entry.file_type().is_file()) {
        let Ok(rel) = entry.path().strip_prefix(root) else { continue };
        let rel = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>();
        let rel = rel.join("/");
        if rel.to_ascii_lowercase().ends_with(".tex")
            && fs::read_to_string(entry.path())
                .is_ok_and(|text| without_comments(&text).contains("\\documentclass"))
        {
            documents.push(rel);
        }
    }
    let synced: Vec<String> =
        documents.iter().filter(|path| !ignore.is_ignored(path)).cloned().collect();
    if synced.is_empty() {
        documents
    } else {
        synced
    }
}

/// Every project file Overleaf's build reads, from its root document down.
fn build_files(root: &Path, ignore: &OverleafIgnore) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut queue: VecDeque<String> = roots(root, ignore).into();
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
    build_files(root, ignore).into_iter().filter(|path| ignore.is_ignored(path)).collect()
}

/// Where the files last warned about are kept, beside the link's state, so
/// a warning is said once for each set of such files, not again on every
/// open while nothing changed.
const WARNED_FILE: &str = "overleaf-build-files-warned.json";

/// The files [`build_files_left_out`] last warned about in `root`: none
/// when it never did, or the record can't be read.
pub fn warned_build_files(root: &Path) -> Vec<String> {
    fs::read_to_string(root.join(STATE_DIR).join(WARNED_FILE))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Record `files` as the set last warned about; an empty set clears it, so
/// the same files left out again later are warned about again.
pub fn record_warned_build_files(root: &Path, files: &[String]) -> Result<(), String> {
    let path = root.join(STATE_DIR).join(WARNED_FILE);
    if files.is_empty() {
        return match fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
            _ => Ok(()),
        };
    }
    let body = serde_json::to_string(files).map_err(|error| error.to_string())?;
    fs::create_dir_all(root.join(STATE_DIR)).map_err(|error| error.to_string())?;
    ProjectDir::open(root)?
        .atomic_write(&format!("{STATE_DIR}/{WARNED_FILE}"), (body + "\n").as_bytes())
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
        let files: Vec<String> =
            build_files(&dir, &OverleafIgnore::default()).into_iter().collect();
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

    const PAPER: &str = "\\documentclass{article}\n\\begin{document}\n\\input{sections/intro}\n\
                         \\includegraphics{figures/teaser}\n\\end{document}\n";

    /// LATA-187, Leo's project: the paper in cvpr/, and an arXiv upload copy
    /// under cvpr/arxiv/build/upload/ that starts a document of its own.
    fn cvpr_with_an_arxiv_copy() -> crate::test_support::TempDir {
        let dir = crate::test_support::TempDir::new("build-files-arxiv");
        dir.write(
            "cvpr/main.tex",
            PAPER.replace("sections/", "cvpr/sections/").replace("figures/", "cvpr/figures/"),
        );
        dir.write("cvpr/sections/intro.tex", "Intro");
        dir.write("cvpr/figures/teaser.pdf", "%PDF");
        dir.write("cvpr/arxiv/build/upload/main.tex", PAPER);
        dir.write("cvpr/arxiv/build/upload/sections/intro.tex", "Intro");
        dir.write("cvpr/arxiv/build/upload/figures/teaser.pdf", "%PDF");
        dir
    }

    fn left_out(dir: &Path, rules: &str) -> Vec<String> {
        std::fs::write(dir.join(IGNORE_FILE), rules).unwrap();
        build_files_left_out(dir, &OverleafIgnore::of(dir))
    }

    #[test]
    fn a_copy_of_the_paper_the_rules_leave_out_is_not_a_root() {
        let dir = cvpr_with_an_arxiv_copy();
        for rules in ["build/\n", "arxiv/\n", "/cvpr/arxiv/build/upload/\n", "upload/main.tex\n"] {
            assert_eq!(left_out(&dir, rules), Vec::<String>::new(), "{rules}");
        }
        // A file the paper itself reads is still warned about.
        assert_eq!(left_out(&dir, "build/\nsections/\n"), ["cvpr/sections/intro.tex"]);
        // Leaving out every document, the paper's own among them, still is.
        assert_eq!(
            left_out(&dir, "*.tex\n"),
            ["cvpr/arxiv/build/upload/main.tex", "cvpr/main.tex", "cvpr/sections/intro.tex"]
        );
    }

    #[test]
    fn the_default_root_document_is_what_overleaf_compiles() {
        let dir = cvpr_with_an_arxiv_copy();
        crate::project::open(&dir).unwrap();
        crate::project::choose_root_document(&dir, "cvpr/main.tex").unwrap();
        assert_eq!(left_out(&dir, "arxiv/\n"), Vec::<String>::new());
        // Only the main document's own graph counts: the copy's figure is not
        // what the paper's build reads, even with the copy synced.
        assert_eq!(left_out(&dir, "/cvpr/arxiv/build/upload/figures/\n"), Vec::<String>::new());
        assert_eq!(left_out(&dir, "/cvpr/figures/\n"), ["cvpr/figures/teaser.pdf"]);
    }

    #[test]
    fn overleafs_reported_main_document_comes_first() {
        let root = crate::overleaf::test_support::linked_root(&[], &[]);
        root.write("main.tex", "\\documentclass{article}\n\\input{old}\n");
        root.write("old.tex", "old");
        root.write("paper.tex", "\\documentclass{article}\n\\input{new}\n");
        root.write("new.tex", "new");
        crate::project::open(&root).unwrap();
        crate::project::choose_root_document(&root, "main.tex").unwrap();
        assert_eq!(left_out(&root, "new.tex\n"), Vec::<String>::new());
        crate::overleaf::record_root_document(&root, Some("paper.tex")).unwrap();
        assert_eq!(left_out(&root, "new.tex\n"), ["new.tex"]);
        assert_eq!(left_out(&root, "old.tex\n"), Vec::<String>::new());
    }

    #[test]
    fn the_files_warned_about_are_remembered_until_the_set_clears() {
        let dir = crate::test_support::TempDir::new("build-files-warned");
        assert_eq!(warned_build_files(&dir), Vec::<String>::new());
        let files = vec!["figures/a.png".to_string(), "refs.bib".to_string()];
        record_warned_build_files(&dir, &files).unwrap();
        assert_eq!(warned_build_files(&dir), files);
        record_warned_build_files(&dir, &[]).unwrap();
        assert_eq!(warned_build_files(&dir), Vec::<String>::new());
        record_warned_build_files(&dir, &[]).unwrap();
    }
}
