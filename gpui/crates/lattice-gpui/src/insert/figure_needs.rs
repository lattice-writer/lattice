//! What a changed entry file needs in its roots' preambles
//! (docs/editable-figures.md, "When the drawing changes"), as the classic
//! app's `figure-needs.ts` and `figure-needs-actions.ts` work it out. An
//! entry can come from anyone, so preamble lines go in only when all of the
//! lacking ones merely define (`figure_preamble.rs`).

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

use lattice_core::project as core_project;
use lattice_editor::write::{Permit, Refusal, disk};
use regex::Regex;

use super::{
    editable_figure::{
        BEGIN_DOCUMENT, Edit, blank_comments, figure_packages, known_graphics_path,
        missing_preamble_insertions, sets_graphics_path,
    },
    figure_preamble::{is_definitions_only, loaded_files, preamble_files, preamble_lines_to_add},
};

const HEADER: &str = "% editable-figure ";
/// The leading comment block is short: a longer one is not read past this.
const MAX_HEADER_LINES: usize = 200;
/// In UTF-16 units, as the classic app counts.
const MAX_HEADER_LINE: usize = 1024;
/// How deep `\input` chains are followed, and how many files are read.
const MAX_INCLUDE_DEPTH: usize = 4;
const MAX_FILES_READ: usize = 64;

macro_rules! pattern {
    ($name:ident, $pattern:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).expect("pattern"));
    };
}

pattern!(PACKAGE_NAME, r"^[A-Za-z0-9-]+$");
pattern!(INCLUDEGRAPHICS, r"\\includegraphics(?-u:\b)");
pattern!(TIKZPICTURE, r"\\begin\s*\{tikzpicture\}");
pattern!(CMPD, r"\\cmpd(?-u:\b)");
pattern!(
    INCLUDE,
    r"\\(?:(?:sub)?import\{([^{}]*)\}\{([^{}]*)\}|(?:input|include)\{([^{}]*)\})"
);

/// The packages and preamble lines an entry states, and the packages its code
/// plainly uses.
#[derive(Debug, PartialEq, Eq)]
pub struct FigureNeeds {
    pub packages: Vec<String>,
    pub preamble: Vec<String>,
}

/// `figureNeedsOf`: `None` for a file that is not an entry.
pub fn figure_needs_of(entry: &str) -> Option<FigureNeeds> {
    let lines = || {
        entry
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .take(MAX_HEADER_LINES)
    };
    if !lines().next()?.starts_with("% editable-figure source: ") {
        return None;
    }
    let mut packages: Vec<String> = Vec::new();
    let mut preamble = Vec::new();
    let mut add = |name: &str| {
        if !packages.iter().any(|package| package == name) {
            packages.push(name.to_string());
        }
    };
    for line in lines() {
        let Some(field) = line.strip_prefix(HEADER) else {
            break;
        };
        if line.encode_utf16().count() > MAX_HEADER_LINE {
            break;
        }
        if let Some(names) = field.strip_prefix("packages:") {
            names
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|name| PACKAGE_NAME.is_match(name))
                .for_each(&mut add);
        } else if let Some(line) = field.strip_prefix("preamble: ") {
            preamble.push(line.to_string());
        }
    }
    let code = blank_comments(entry);
    for (used, name) in [
        (&INCLUDEGRAPHICS, "graphicx"),
        (&TIKZPICTURE, "tikz"),
        (&CMPD, "chemnum"),
    ] {
        if used.is_match(&code) {
            add(name);
        }
    }
    Some(FigureNeeds { packages, preamble })
}

/// What a root document lacks for an entry's needs.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Completion {
    /// The root with what it lacks added; `None` when it may get nothing
    /// unasked.
    pub text: Option<String>,
    pub added: Vec<String>,
    /// The preamble lines it lacks, when any of them does more than define.
    pub withheld: Vec<String>,
    /// The entry's folder, when the `\graphicspath` a preamble file sets does
    /// not list it: a second one in the root would replace that one.
    pub unlisted: Option<String>,
    /// Why the root may not be written now (drafted or read-only); the lines
    /// it lacks are then all in `withheld`.
    pub refused: Option<String>,
}

/// `completePreamble`. `known` is the text of the files the preamble loads.
pub fn complete_preamble(
    root: &str,
    known: &str,
    entry_path: &str,
    needs: &FigureNeeds,
) -> Completion {
    let folder = &entry_path[..entry_path.rfind('/').map_or(0, |at| at + 1)];
    let insertions = missing_preamble_insertions(root, &needs.packages, folder, known);
    let unlisted = (!folder.is_empty()
        && !sets_graphics_path(root)
        && known_graphics_path(known, folder) == Some(false))
    .then(|| folder.to_string());
    // The packages are added above, so preamble lines that load them are not
    // repeated.
    let own = figure_packages(&needs.packages, folder);
    let block = preamble_lines_to_add(root, known, &needs.preamble, &own);
    let safe = !block.is_empty() && is_definitions_only(&block);
    // The block goes first: applied first at a shared offset, it ends up
    // after the `\usepackage` lines, which it may need.
    let mut edits: Vec<Edit> = Vec::new();
    if let Some(begin) = BEGIN_DOCUMENT.find(root).filter(|_| safe) {
        edits.push(Edit {
            from: begin.start(),
            to: begin.start(),
            insert: format!("{}\n", block.join("\n")),
        });
    }
    let block_edits = edits.len();
    edits.extend(insertions);
    let added = edits[block_edits..]
        .iter()
        .chain(&edits[..block_edits])
        .flat_map(|edit| edit.insert.split('\n'))
        .filter(|line| !line.trim().is_empty())
        .map(str::to_string)
        .collect();
    edits.sort_by_key(|edit| std::cmp::Reverse(edit.from));
    let text = (!edits.is_empty()).then(|| {
        let mut text = root.to_string();
        for edit in &edits {
            text.replace_range(edit.from..edit.to, &edit.insert);
        }
        text
    });
    Completion {
        text,
        added,
        withheld: if safe { Vec::new() } else { block },
        unlisted,
        refused: None,
    }
}

/// The project paths the includes on a line may name, from the project root
/// and from the including file's folder (`includedTexPaths`).
fn included_tex_paths(line: &str, from: &str) -> Vec<String> {
    let folder = &from[..from.rfind('/').map_or(0, |at| at + 1)];
    let clean = |path: &str| {
        path.split('/')
            .filter(|part| !part.is_empty() && *part != ".")
            .collect::<Vec<_>>()
            .join("/")
    };
    let mut paths: Vec<String> = Vec::new();
    for found in INCLUDE.captures_iter(&blank_comments(line)) {
        let name = match found.get(3) {
            Some(name) => name.as_str().to_string(),
            None => format!("{}/{}", &found[1], &found[2]),
        };
        let file = if name.to_ascii_lowercase().ends_with(".tex") {
            name
        } else {
            format!("{name}.tex")
        };
        for path in [clean(&file), clean(&format!("{folder}{file}"))] {
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    paths
}

/// Whether the document at `path` brings in `entry`, itself or through the
/// files it includes (`includesEntry`).
fn includes_entry(
    path: &str,
    text: &str,
    entry: &str,
    read: &dyn Fn(&str) -> Option<String>,
) -> bool {
    let mut seen = HashSet::from([path.to_string()]);
    let mut level = vec![(path.to_string(), text.to_string())];
    for _ in 0..=MAX_INCLUDE_DEPTH {
        let mut next = Vec::new();
        for (path, text) in &level {
            for line in text.split('\n').filter(|line| line.contains('\\')) {
                let named = included_tex_paths(line, path);
                if named.iter().any(|named| named == entry) {
                    return true;
                }
                for candidate in named {
                    if seen.len() < MAX_FILES_READ && seen.insert(candidate.clone()) {
                        next.push(candidate);
                    }
                }
            }
        }
        level = next
            .into_iter()
            .filter_map(|path| read(&path).map(|text| (path, text)))
            .collect();
    }
    false
}

/// The text of the files a root's preamble loads, and of the files they load
/// in turn; TeX reads each from the root's folder first, then the project's
/// (`knownText`).
fn known_text(path: &str, text: &str, read: &dyn Fn(&str) -> Option<String>) -> String {
    let folder = &path[..path.rfind('/').map_or(0, |at| at + 1)];
    let mut seen = HashSet::new();
    let mut texts: Vec<String> = Vec::new();
    let mut level = preamble_files(text);
    for _ in 0..MAX_INCLUDE_DEPTH {
        let found: Vec<String> = level
            .into_iter()
            .filter(|path| seen.len() < MAX_FILES_READ && seen.insert(path.clone()))
            .map(|path| {
                (!folder.is_empty())
                    .then(|| read(&format!("{folder}{path}")))
                    .flatten()
                    .or_else(|| read(&path))
                    .unwrap_or_default()
            })
            .collect();
        level = found.iter().flat_map(|text| loaded_files(text)).collect();
        texts.extend(found);
    }
    texts.join("\n")
}

/// Completes each of `roots` that brings in the entry at `entry_path`, on
/// disk under the leave given for it, and says what each lacked. An error ends the run; the roots before it
/// are still reported.
pub fn complete_figure_needs(
    project: &Path,
    entry_path: &str,
    roots: &[(String, Result<Permit, Refusal>)],
) -> (Vec<(String, Completion)>, Option<String>) {
    // One at a time: two that read a root alike would both write over it, and
    // the merge of their different additions leaves conflict markers.
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let read = |path: &str| core_project::read_file(project, path).ok();
    let mut done = Vec::new();
    let Some(needs) = read(entry_path).and_then(|entry| figure_needs_of(&entry)) else {
        return (done, None);
    };
    for (path, leave) in roots {
        let Some(root) = read(path) else { continue };
        if !includes_entry(path, &root, entry_path, &read) {
            continue;
        }
        let known = known_text(path, &root, &read);
        let mut completion = complete_preamble(&root, &known, entry_path, &needs);
        if let Some(text) = completion.text.clone() {
            match leave {
                // A merge, like an editor save, should the document change in
                // between.
                Ok(permit) => {
                    let written = disk::apply_editor_transaction(
                        permit,
                        project,
                        path.clone(),
                        text,
                        Some(root),
                        None,
                    );
                    if let Err(error) = written {
                        return (done, Some(error));
                    }
                }
                Err(refusal) => {
                    completion.text = None;
                    completion.refused = Some(refusal.message());
                    let mut lacking = std::mem::take(&mut completion.added);
                    lacking.append(&mut completion.withheld);
                    completion.withheld = lacking;
                }
            }
        }
        done.push((path.clone(), completion));
    }
    (done, None)
}

/// The lines last shown for each project, root and entry. A drawing is saved
/// many times, and a dismissed notice must not come back until what it shows
/// changes.
#[derive(Default)]
pub struct Shown(HashMap<(PathBuf, String, String), String>);

impl Shown {
    /// Whether `withheld` is to be shown now; none forgets what was.
    pub fn is_news(
        &mut self,
        project: &Path,
        root: &str,
        entry: &str,
        withheld: &[String],
    ) -> bool {
        let lines = withheld.join("\n");
        let place = (project.to_path_buf(), root.to_string(), entry.to_string());
        let news = !lines.is_empty() && self.0.get(&place) != Some(&lines);
        self.0.insert(place, lines);
        news
    }
}

#[cfg(test)]
mod tests;
