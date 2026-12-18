//! The sections the Annotations panel groups a file's notes under
//! (`sectionsOf` in `editor-comments-panel.tsx`): read from the file's own
//! headings, so the groups follow the text as it is now.

use std::{collections::HashMap, path::Path, sync::LazyLock};

use regex::Regex;

static LATEX_HEADING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\(chapter|section)(\*?)\{([^{}]*)\}").unwrap());

/// The top-level headings of `source`, as the panel groups notes under them
/// (`sectionsOf`): chapters when it has them, else sections, numbered as
/// LaTeX numbers them (a starred one has none); Markdown's top headings for
/// Markdown. Each is its byte offset and its label.
pub fn sections_of(source: &str, path: &str) -> Vec<(usize, String)> {
    static MARKDOWN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^(#{1,2})\s+(.+)$").unwrap());
    let lower = path.to_lowercase();
    if lower.ends_with(".md") || lower.ends_with(".markdown") {
        let headings: Vec<_> = MARKDOWN.captures_iter(source).collect();
        let Some(top) = headings.iter().map(|found| found[1].len()).min() else {
            return Vec::new();
        };
        return headings
            .iter()
            .filter(|found| found[1].len() == top)
            .map(|found| (found.get(0).unwrap().start(), found[2].trim().to_string()))
            .collect();
    }
    let commands: Vec<_> = LATEX_HEADING.captures_iter(source).collect();
    let level = if commands.iter().any(|found| &found[1] == "chapter") {
        "chapter"
    } else {
        "section"
    };
    let mut number = 0;
    commands
        .iter()
        .filter(|found| &found[1] == level)
        .map(|found| {
            let title = found[3].split_whitespace().collect::<Vec<_>>().join(" ");
            let offset = found.get(0).unwrap().start();
            if !found[2].is_empty() {
                return (offset, title);
            }
            number += 1;
            (offset, format!("§{number} {title}"))
        })
        .collect()
}

/// A LaTeX heading as found: whether it is a chapter, whether it is
/// numbered (no star), and its title.
type Heading = (bool, bool, String);

/// One stretch of a file between its `\input`s, in TeX's reading order.
struct Part {
    path: String,
    /// Which reading of the file this is: a file read twice numbers twice but
    /// keeps its first reading's labels.
    visit: usize,
    headings: Vec<(usize, Heading)>,
}

/// The section labels of every file the manuscript reads, numbered through
/// `\input` and `\include` as the Outline numbers them: one running count
/// across the project, not one per file. `read` gives a file's text (the open
/// buffer where it differs from disk).
pub fn project_sections(
    root: &Path,
    document: &str,
    read: &dyn Fn(&str) -> Option<String>,
) -> HashMap<String, Vec<(usize, String)>> {
    fn gather(
        root: &Path,
        document: &str,
        path: &str,
        visiting: &mut Vec<String>,
        visits: &mut usize,
        read: &dyn Fn(&str) -> Option<String>,
        parts: &mut Vec<Part>,
    ) {
        if visiting.len() > 8 || visiting.iter().any(|open| open == path) {
            return;
        }
        let Some(source) = read(path) else {
            return;
        };
        let visit = *visits;
        *visits += 1;
        visiting.push(path.to_string());
        let mut events: Vec<(usize, Result<Heading, String>)> = LATEX_HEADING
            .captures_iter(&source)
            .map(|found| {
                let title = found[3].split_whitespace().collect::<Vec<_>>().join(" ");
                let heading = (&found[1] == "chapter", found[2].is_empty(), title);
                (found.get(0).unwrap().start(), Ok(heading))
            })
            .collect();
        events.extend(
            crate::outline::includes_at(&source)
                .into_iter()
                .map(|(offset, raw)| (offset, Err(raw))),
        );
        events.sort_by_key(|(offset, _)| *offset);
        let new_part = || Part {
            path: path.to_string(),
            visit,
            headings: Vec::new(),
        };
        let mut current = new_part();
        for (offset, event) in events {
            match event {
                Ok(heading) => current.headings.push((offset, heading)),
                Err(raw) => {
                    let Some(included) = crate::outline::resolve(root, document, &raw) else {
                        continue;
                    };
                    parts.push(std::mem::replace(&mut current, new_part()));
                    gather(root, document, &included, visiting, visits, read, parts);
                }
            }
        }
        parts.push(current);
        visiting.pop();
    }
    let mut parts = Vec::new();
    gather(
        root,
        document,
        document,
        &mut Vec::new(),
        &mut 0,
        read,
        &mut parts,
    );
    let chapters = parts
        .iter()
        .flat_map(|part| &part.headings)
        .any(|(_, (chapter, _, _))| *chapter);
    let mut number = 0;
    let mut labels: HashMap<String, Vec<(usize, String)>> = HashMap::new();
    let mut first_visit: HashMap<String, usize> = HashMap::new();
    for part in parts {
        let keep = *first_visit.entry(part.path.clone()).or_insert(part.visit) == part.visit;
        for (offset, (chapter, numbered, title)) in part.headings {
            if chapter != chapters {
                continue;
            }
            let label = if numbered {
                number += 1;
                format!("§{number} {title}")
            } else {
                title
            };
            if keep {
                labels
                    .entry(part.path.clone())
                    .or_default()
                    .push((offset, label));
            }
        }
    }
    labels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_number_on_across_input_files() {
        let dir = std::env::temp_dir().join(format!("lattice-sections-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("chapters")).unwrap();
        let files = [
            (
                "main.tex",
                "\\section{Intro}\n\\input{chapters/a}\n\\section{Last}\n",
            ),
            (
                "chapters/a.tex",
                "\\section{Alpha}\n\\section*{Aside}\n\\include{chapters/b}\n",
            ),
            ("chapters/b.tex", "\\section{Beta}\n"),
        ];
        for (name, text) in files {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let read = |path: &str| std::fs::read_to_string(dir.join(path)).ok();
        let labels = project_sections(&dir, "main.tex", &read);
        let of = |path: &str| -> Vec<String> {
            labels[path]
                .iter()
                .map(|(_, label)| label.clone())
                .collect()
        };
        assert_eq!(of("main.tex"), ["§1 Intro", "§4 Last"]);
        assert_eq!(of("chapters/a.tex"), ["§2 Alpha", "Aside"]);
        assert_eq!(of("chapters/b.tex"), ["§3 Beta"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn sections_number_as_latex_numbers_them() {
        let source = "\\section{Intro}\ntext\n\\section*{Aside}\n\\section{Method}\n";
        let sections = sections_of(source, "main.tex");
        let labels: Vec<_> = sections.iter().map(|(_, label)| label.as_str()).collect();
        assert_eq!(labels, ["§1 Intro", "Aside", "§2 Method"]);
        let chapters = sections_of("\\chapter{One}\\section{A}\\chapter{Two}", "book.tex");
        assert_eq!(chapters.len(), 2);
        let markdown = sections_of("# Title\n## Sub\n# Next\n", "notes.md");
        assert_eq!(
            markdown
                .iter()
                .map(|(_, label)| label.as_str())
                .collect::<Vec<_>>(),
            ["Title", "Next"]
        );
    }
}
