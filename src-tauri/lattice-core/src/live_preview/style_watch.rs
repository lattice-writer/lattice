//! Watches the style and macro files the document reads while rtex runs. rtex
//! loads them when an engine starts and keys a cached picture on none of them,
//! so a session draws the old style until it is replaced. Which files they are
//! comes from the last build's recorder (`.fls`), which names them wherever
//! they are, inside the project or outside it. A bibliography above the project
//! that was not there to link at the start asks for a new session too.

use super::bibliography_links;
use crate::latex::{aux_files, recorded};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, SystemTime};

const POLL: Duration = Duration::from_secs(1);

const EXTENSIONS: [&str; 13] =
    ["sty", "cls", "clo", "cfg", "def", "fd", "ldf", "lbx", "bbx", "cbx", "tikz", "pgf", "lua"];

/// The distribution's own trees: hundreds of files that change only with a TeX
/// update, and caches TeX rewrites by itself.
const DISTRIBUTION: [&str; 3] = ["texmf-dist", "texmf-var", "texmf-config"];

/// Each file's digest, `None` when it cannot be read.
type Digests = BTreeMap<PathBuf, Option<String>>;

pub(super) struct StyleFiles {
    root: PathBuf,
    main: String,
    since: SystemTime,
    /// The recorder as last read: its path, time and length.
    recorder: Option<(PathBuf, SystemTime, u64)>,
    /// What rtex loaded.
    loaded: Digests,
    /// What the last poll found.
    seen: Digests,
    /// The bibliographies above the project the session was started with.
    bibliographies: BTreeSet<PathBuf>,
}

impl StyleFiles {
    /// The files as they are now. Call before rtex starts, so that no change
    /// falls between its read and this one.
    pub(super) fn new(root: &Path, main: &Path) -> Self {
        let mut files = Self {
            root: fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf()),
            main: main.to_string_lossy().into_owned(),
            since: SystemTime::now(),
            recorder: None,
            loaded: Digests::new(),
            seen: Digests::new(),
            bibliographies: bibliography_links::present(root, main),
        };
        files.discover();
        files
    }

    /// Add the files a newer build names.
    fn discover(&mut self) {
        let path = aux_files::file(&self.root, &self.main, "fls");
        let Ok(metadata) = fs::metadata(&path) else { return };
        let Ok(modified) = metadata.modified() else { return };
        let recorder = Some((path.clone(), modified, metadata.len()));
        if recorder == self.recorder {
            return;
        }
        let Ok(text) = fs::read_to_string(&path) else { return };
        self.recorder = recorder;
        let run = recorded(&text);
        for input in &run.inputs {
            // Resolved, so that `../` cannot pass for a file of the project.
            let file = fs::canonicalize(input).unwrap_or_else(|_| input.clone());
            if run.outputs.contains(input)
                || self.loaded.contains_key(&file)
                || !is_style(&file, &self.root)
            {
                continue;
            }
            let now = digest(&file);
            // A file first named by a later build and written since the start
            // may not be what rtex read.
            let newer = fs::metadata(&file)
                .and_then(|metadata| metadata.modified())
                .is_ok_and(|modified| modified > self.since);
            self.loaded.insert(file.clone(), if newer { None } else { now.clone() });
            self.seen.insert(file, now);
        }
    }

    /// Whether a file differs from what rtex loaded and has stayed that way
    /// since the last poll: a save that removes a file before writing it, or
    /// is still writing, is not reported halfway.
    fn changed(&mut self) -> bool {
        self.discover();
        let now: Digests = self.loaded.keys().map(|file| (file.clone(), digest(file))).collect();
        let settled = now == self.seen;
        self.seen = now;
        let named = bibliography_links::present(&self.root, Path::new(&self.main));
        !named.is_subset(&self.bibliographies) || (settled && self.seen != self.loaded)
    }

    /// Call `report` once when a file changes. Dropping the returned sender
    /// ends the watch.
    pub(super) fn watch(mut self, report: impl FnOnce() + Send + 'static) -> mpsc::Sender<()> {
        let (watching, stop) = mpsc::channel();
        std::thread::spawn(move || {
            while stop.recv_timeout(POLL) == Err(RecvTimeoutError::Timeout) {
                if self.changed() {
                    report();
                    return;
                }
            }
        });
        watching
    }
}

/// A file TeX takes settings, macros or drawing styles from. The project's own
/// `.tex` files reach rtex as edits, except the libraries `\usetikzlibrary`
/// loads (`*.code.tex`); one outside the project does not.
fn is_style(file: &Path, root: &Path) -> bool {
    if file.components().any(|part| DISTRIBUTION.iter().any(|tree| part.as_os_str() == *tree)) {
        return false;
    }
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    match file.extension().and_then(|extension| extension.to_str()) {
        Some("tex") => name.ends_with(".code.tex") || !file.starts_with(root),
        Some(extension) => EXTENSIONS.contains(&extension),
        None => false,
    }
}

fn digest(file: &Path) -> Option<String> {
    fs::read(file).ok().map(crate::util::sha256_hex)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    /// A project beside a shared folder, and the recorder lines of its build.
    fn project() -> TempDir {
        let folder = TempDir::new("live-preview-styles");
        folder.write("shared/look.sty", "\\tikzset{box/.style={fill=red}}");
        folder.write("paper/local.sty", "\\def\\who{one}");
        folder.write("paper/sections/intro.tex", "Hello.");
        folder.write("paper/main.out", "");
        folder.write("paper/main.cfg", "written by the build");
        let pwd = fs::canonicalize(folder.join("paper")).unwrap();
        folder.write(
            "paper/main.fls",
            format!(
                "PWD {}\nINPUT ../shared/look.sty\nINPUT ./local.sty\n\
                 INPUT sections/intro.tex\nOUTPUT main.cfg\nINPUT main.cfg\n",
                pwd.display()
            ),
        );
        folder
    }

    fn watched(folder: &TempDir) -> StyleFiles {
        StyleFiles::new(&folder.join("paper"), Path::new("main.tex"))
    }

    /// A style file the document reads, inside the project or outside it,
    /// changed while the preview runs, replaces the session.
    #[test]
    fn a_changed_style_file_is_reported_once_it_settles() {
        for style in ["shared/look.sty", "paper/local.sty"] {
            let folder = project();
            let mut files = watched(&folder);
            assert!(!files.changed());
            folder.write(style, "\\tikzset{box/.style={fill=blue}}");
            assert!(!files.changed(), "{style} may still be being written");
            assert!(files.changed(), "{style}");
        }
    }

    /// A `\bibliography{../refs}` written while the preview runs shows its
    /// citations: only a new session has the file linked.
    #[test]
    fn a_newly_named_bibliography_above_the_project_is_reported() {
        let folder = project();
        folder.write("refs.bib", "");
        folder.write("paper/main.tex", "No citations yet.");
        let mut files = watched(&folder);
        assert!(!files.changed());
        folder.write("paper/main.tex", "\\bibliography{../refs}");
        assert!(files.changed());
        assert!(!watched(&folder).changed());
    }

    /// Ordinary editing keeps the picture cache: neither the document's text,
    /// what the build writes, nor a style file saved unchanged counts.
    #[test]
    fn editing_the_document_and_rebuilding_report_nothing() {
        let folder = project();
        let mut files = watched(&folder);
        folder.write("paper/sections/intro.tex", "Hello again.");
        folder.write("paper/main.cfg", "written by the next build");
        folder.write("shared/look.sty", "\\tikzset{box/.style={fill=red}}");
        assert!(!files.changed());
        assert!(!files.changed());
    }

    #[test]
    fn only_settings_and_macro_files_are_watched() {
        let root = Path::new("/work/paper");
        for style in [
            "/work/paper/lab.cls",
            "/work/shared/macros.tex",
            "/work/paper/tikzlibrarylab.code.tex",
            "/Users/someone/Library/texmf/tex/latex/lab/lab.sty",
        ] {
            assert!(is_style(Path::new(style), root), "{style}");
        }
        for other in [
            "/work/paper/sections/intro.tex",
            "/work/paper/main.aux",
            "/work/shared/plot.pdf",
            "/usr/local/texlive/2026/texmf-dist/tex/latex/base/article.cls",
        ] {
            assert!(!is_style(Path::new(other), root), "{other}");
        }
    }
}
