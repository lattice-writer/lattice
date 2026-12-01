//! The floats the manuscript labels: every figure and table, in the order the
//! document reads them (the root document through each `\input` and
//! `\include`), with its caption and the section it sits in.
//!
//! Nothing here parses LaTeX twice. The labels, their kinds and their
//! captions come from the project's reference index (`ProjectIndex`, read by
//! `lattice-core`'s `project::references`), the same entries the `\ref{}`
//! completer and the hover card read; the reading order comes from the
//! outline's own `\input`/`\include` walk (`crate::outline::resolve`), and the
//! section from the outline's headings.
//!
//! A float is a `\label` the scanner found inside a `figure`, `figure*`,
//! `table` or `table*` environment: one without a label is not a float
//! anything can reference, and a `\label` outside one is an equation's, a
//! section's or another kind the panel does not list.

use std::path::Path;

use lattice_editor::index::Reference;

pub mod card;
pub(crate) mod drag;
pub(crate) mod panel;

pub use panel::{FloatsEvent, FloatsPanel};

use crate::outline::{self, Heading};

/// Which float a row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatKind {
    Figure,
    Table,
}

impl FloatKind {
    /// The float a reference's kind names, or none for a label that is not a
    /// float.
    pub fn of(kind: &str) -> Option<Self> {
        match kind {
            "figure" => Some(Self::Figure),
            "table" => Some(Self::Table),
            _ => None,
        }
    }
}

/// One float of the manuscript.
#[derive(Clone, Debug, PartialEq)]
pub struct Float {
    pub label: String,
    pub kind: FloatKind,
    /// Its caption, whitespace collapsed; empty for a float written without
    /// one.
    pub caption: String,
    /// The heading it sits under, when the outline has one in its file above
    /// it.
    pub section: Option<String>,
    /// Project-relative.
    pub path: String,
    /// 1-based.
    pub line: u32,
    /// A figure's graphic, project-relative, when it names a project file.
    pub image_path: Option<String>,
}

impl Float {
    /// What the filter matches: the label and the caption.
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty()
            || self.label.to_lowercase().contains(&query)
            || self.caption.to_lowercase().contains(&query)
    }
}

/// The manuscript's floats, in reading order: `document` (project-relative)
/// through its includes, then any `.tex` the walk did not reach, in the
/// index's order.
pub fn floats(
    root: &Path,
    document: Option<&str>,
    references: &[Reference],
    headings: &[Heading],
) -> Vec<Float> {
    let spans = reading_order(root, document);
    let placed = |path: &str, line: u32| {
        spans
            .iter()
            .position(|span| span.path == path && (span.from_line..=span.to_line).contains(&line))
    };
    let mut floats: Vec<Float> = references
        .iter()
        .filter_map(|reference| {
            let kind = FloatKind::of(&reference.kind)?;
            Some(Float {
                label: reference.label.clone(),
                kind,
                caption: reference.title.trim().to_string(),
                section: section_at(headings, &reference.path, reference.line),
                path: reference.path.clone(),
                line: reference.line,
                image_path: reference.image_path.clone(),
            })
        })
        .collect();
    floats.sort_by(|left, right| {
        let (left_at, right_at) = (
            placed(&left.path, left.line),
            placed(&right.path, right.line),
        );
        left_at
            .is_none()
            .cmp(&right_at.is_none())
            .then_with(|| left_at.cmp(&right_at))
            .then_with(|| left.path.cmp(&right.path))
            .then_with(|| left.line.cmp(&right.line))
            .then_with(|| left.label.cmp(&right.label))
    });
    floats
}

/// The heading `path`'s line `line` sits under: the last one before it in the
/// same file, or the one after it when the file opens with a float.
pub fn section_at(headings: &[Heading], path: &str, line: u32) -> Option<String> {
    let own = || headings.iter().filter(move |heading| heading.path == path);
    own()
        .clone()
        .rfind(|heading| heading.line <= line)
        .or_else(|| own().next())
        .map(|heading| heading.title.clone())
}

/// A run of one file's lines as the manuscript reads them: the root document
/// around each of its includes, and each included file in place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    /// Project-relative.
    pub path: String,
    /// 1-based, inclusive.
    pub from_line: u32,
    pub to_line: u32,
}

/// The project files `document` reads, in the order TeX reads them: the
/// document, then each `\input` or `\include` where it stands, the rest of
/// the including file after it. Empty without a document.
pub fn reading_order(root: &Path, document: Option<&str>) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut visiting = Vec::new();
    if let Some(document) = document.filter(|document| !document.is_empty()) {
        walk_files(root, document, document, 0, &mut visiting, &mut spans);
    }
    spans
}

fn walk_files(
    root: &Path,
    document: &str,
    path: &str,
    depth: usize,
    visiting: &mut Vec<String>,
    spans: &mut Vec<Span>,
) {
    if depth > 8 || visiting.iter().any(|open| open == path) {
        return;
    }
    let Some(source) = std::fs::read_to_string(root.join(path)).ok() else {
        return;
    };
    visiting.push(path.to_string());
    let line_count = source.matches('\n').count() as u32 + 1;
    let mut from_line = 1;
    for (offset, raw) in outline::includes_at(&source) {
        let at = line_at(&source, offset);
        let Some(included) = outline::resolve(root, document, &raw) else {
            continue;
        };
        if at > from_line {
            spans.push(Span {
                path: path.to_string(),
                from_line,
                to_line: at - 1,
            });
        }
        walk_files(root, document, &included, depth + 1, visiting, spans);
        from_line = at;
    }
    if from_line <= line_count {
        spans.push(Span {
            path: path.to_string(),
            from_line,
            to_line: line_count,
        });
    }
    visiting.pop();
}

/// The 1-based line of byte `offset`.
fn line_at(source: &str, offset: usize) -> u32 {
    source[..offset.min(source.len())].matches('\n').count() as u32 + 1
}
#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A project on disk: `main.tex` reading `chapters/results.tex`.
    fn project() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        std::fs::create_dir_all(root.join("chapters")).unwrap();
        std::fs::write(
            root.join("main.tex"),
            r#"\documentclass{article}
\begin{document}
\section{Introduction}
\begin{figure}
  \includegraphics[width=2in]{figures/first}
  \caption{A first plot with   a long
    caption.}
  \label{fig:first}
\end{figure}
An uncaptioned, unlabelled figure:
\begin{figure}
  \includegraphics{figures/none}
\end{figure}
\input{chapters/results}
\begin{table}
  \begin{tabular}{cc}
    1 & 2
  \end{tabular}
  \caption{The main table.}
  \label{tab:main}
\end{table}
\label{sec:nowhere}
See \ref{fig:first}.
\end{document}
"#,
        )
        .unwrap();
        std::fs::write(
            root.join("chapters/results.tex"),
            r#"\section{Results}
\begin{figure}
  \includegraphics{figures/second}
  \caption{The second plot.}
  \label{fig:second}
\end{figure}
\begin{table}
  \caption{An outer table.}
  \label{tab:outer}
  \begin{figure}
    \includegraphics{figures/nested}
    \caption{A figure inside the table.}
    \label{fig:nested}
  \end{figure}
\end{table}
\begin{equation}
  x = 1
  \label{eq:one}
\end{equation}
"#,
        )
        .unwrap();
        (dir, root)
    }

    fn read(root: &Path) -> Vec<Float> {
        let index = lattice_core::project::references(root).unwrap();
        let references: Vec<Reference> = index
            .references
            .into_iter()
            .map(|reference| Reference {
                label: reference.label,
                kind: reference.kind,
                title: reference.title,
                snippet: reference.snippet,
                path: reference.path,
                line: reference.line,
                image_path: reference.image_path,
            })
            .collect();
        let headings = crate::outline::read_outline(root, "main.tex");
        floats(root, Some("main.tex"), &references, &headings)
    }

    fn labels(floats: &[Float]) -> Vec<&str> {
        floats.iter().map(|float| float.label.as_str()).collect()
    }

    #[test]
    fn floats_are_the_labelled_figures_and_tables_in_reading_order() {
        let (_dir, root) = project();
        let floats = read(&root);
        assert_eq!(
            labels(&floats),
            [
                "fig:first",
                "fig:second",
                "tab:outer",
                "fig:nested",
                "tab:main"
            ]
        );
        assert!(
            floats.iter().all(|float| {
                (float.kind == FloatKind::Figure) == float.label.starts_with("fig:")
            })
        );
    }

    #[test]
    fn a_float_without_a_label_and_a_label_outside_a_float_are_not_listed() {
        let (_dir, root) = project();
        let labels = labels(&read(&root)).join(" ");
        assert!(!labels.contains("sec:nowhere"), "{labels}");
        assert!(!labels.contains("eq:one"), "{labels}");
        assert!(!labels.contains("figures/none"), "{labels}");
    }

    #[test]
    fn a_float_row_carries_its_caption_section_and_place() {
        let (_dir, root) = project();
        let floats = read(&root);
        let first = &floats[0];
        assert_eq!(first.caption, "A first plot with a long caption.");
        assert_eq!(first.section.as_deref(), Some("Introduction"));
        assert_eq!(first.path, "main.tex");
        assert_eq!((first.line, first.kind), (8, FloatKind::Figure));
        assert_eq!(first.image_path.as_deref(), None);
        let second = &floats[1];
        assert_eq!(second.section.as_deref(), Some("Results"));
        assert_eq!(second.path, "chapters/results.tex");
        assert_eq!(second.caption, "The second plot.");
        // A table after the include still sits under the main file's heading.
        let main_table = floats.last().unwrap();
        assert_eq!(main_table.section.as_deref(), Some("Introduction"));
    }

    #[test]
    fn a_figure_inside_a_table_is_a_figure_with_its_own_caption() {
        let (_dir, root) = project();
        let floats = read(&root);
        let nested = floats
            .iter()
            .find(|float| float.label == "fig:nested")
            .unwrap();
        assert_eq!(nested.kind, FloatKind::Figure);
        assert_eq!(nested.caption, "A figure inside the table.");
        let outer = floats
            .iter()
            .find(|float| float.label == "tab:outer")
            .unwrap();
        assert_eq!(outer.kind, FloatKind::Table);
        assert_eq!(outer.caption, "An outer table.");
    }

    #[test]
    fn floats_come_from_the_documents_files_even_without_a_main_document() {
        let (_dir, root) = project();
        let index = lattice_core::project::references(&root).unwrap();
        let references: Vec<Reference> = index
            .references
            .into_iter()
            .map(|reference| Reference {
                label: reference.label,
                kind: reference.kind,
                title: reference.title,
                snippet: reference.snippet,
                path: reference.path,
                line: reference.line,
                image_path: reference.image_path,
            })
            .collect();
        let floats = floats(&root, None, &references, &[]);
        assert_eq!(floats.len(), 5);
        assert!(floats.iter().all(|float| float.section.is_none()));
    }

    #[test]
    fn the_filter_matches_the_label_and_the_caption() {
        let float = Float {
            label: "fig:loss".into(),
            kind: FloatKind::Figure,
            caption: "Training loss by epoch.".into(),
            section: None,
            path: "main.tex".into(),
            line: 1,
            image_path: None,
        };
        assert!(float.matches(""));
        assert!(float.matches("LOSS"));
        assert!(float.matches("epoch"));
        assert!(float.matches(" fig:lo "));
        assert!(!float.matches("table"));
    }
}
