//! What a ⌘-click or F12 on a path in a Typst source opens: the file an
//! `#include` or an `#import` names, and the project file an `#image`
//! names. The app asks ([`crate::typst`] is only the lookup); the LaTeX
//! editor's counterpart is `crate::latex::definition`.
//!
//! Typst reads a path from the folder of the file that writes it, and from
//! the project's folder when it starts with `/`. It adds no extension and
//! searches no path, so a path is looked up as written — but case is
//! ignored, as the disk on macOS ignores it and the build on Linux does not.
//! All offsets are bytes.

use std::sync::OnceLock;

use regex::Regex;

use crate::latex::definition::{fold_case, normalize_project_path};

/// The commands whose string names a file: `#include` and `#import` take
/// their path bare (`#include "chapters/one.typ"`) or in a call
/// (`#include("chapters/one.typ")`), and `image` is a call — written with a
/// `#` in markup, and bare inside a code block such as `#figure(image("…"))`.
fn path_pattern() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(r#"(?:#(?:include|import)|#?image)\s*\(?\s*"([^"]+)""#)
            .expect("a valid pattern")
    })
}

/// The project file the path under `position` names, read from the folder
/// of `document_path` (a project-relative path); `None` when `position` is
/// on no path, or the path leaves the project.
pub fn target_at(
    text: &str,
    position: usize,
    document_path: &str,
    project_paths: &[String],
) -> Option<String> {
    let written = path_pattern().captures_iter(text).find_map(|found| {
        let content = found.get(1)?;
        (content.start()..=content.end())
            .contains(&position)
            .then(|| content.as_str().to_string())
    })?;
    resolve(&written, document_path, project_paths)
}

/// `path` as a project path, spelled as the project's own file is spelled:
/// from the writer's folder, or from the project's when it starts with `/`.
fn resolve(path: &str, document_path: &str, project_paths: &[String]) -> Option<String> {
    let path = path.trim();
    // A URL names no file in the project, and neither does a package
    // (`@local/satz:0.2.1`): Typst reads that from its own package folder,
    // which is not the project's.
    if path.is_empty() || path.starts_with('@') || path.contains("://") {
        return None;
    }
    let joined = match path.strip_prefix('/') {
        Some(from_project) => from_project.to_string(),
        None => match document_path.rsplit_once('/') {
            Some((folder, _)) => format!("{folder}/{path}"),
            None => path.to_string(),
        },
    };
    let wanted = normalize_project_path(&joined)?;
    if let Some(known) = project_paths.iter().find(|known| **known == wanted) {
        return Some(known.clone());
    }
    let folded = fold_case(&wanted);
    // A file the project does not list is still what the writer named: the
    // open goes on and says it is missing, as the LaTeX lookup does.
    project_paths
        .iter()
        .find(|known| fold_case(known) == folded)
        .cloned()
        .or(Some(wanted))
}

/// The Typst name under `position` — letters, digits, `_` and `-`, starting
/// with a letter or `_` — if any.
pub fn identifier_at(text: &str, position: usize) -> Option<String> {
    let bytes = text.as_bytes();
    let is_name = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-';
    if position >= bytes.len() || !is_name(bytes[position]) {
        return None;
    }
    let mut start = position;
    while start > 0 && is_name(bytes[start - 1]) {
        start -= 1;
    }
    let mut end = position;
    while end + 1 < bytes.len() && is_name(bytes[end + 1]) {
        end += 1;
    }
    let name = &text[start..=end];
    name.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
        .then(|| name.to_string())
}

/// The `#let` that defines `name`, in one of `sources` (project path, text)
/// and in the order given: its project path and 1-based line.
pub fn let_definition<'a>(
    name: &str,
    sources: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Option<(String, u32)> {
    let pattern = format!(r"(?m)^[ \t]*#let\s+{}\b", regex::escape(name));
    let definition = Regex::new(&pattern).ok()?;
    for (path, text) in sources {
        let Some(found) = definition.find(text) else {
            continue;
        };
        let line = text[..found.start()].matches('\n').count() as u32 + 1;
        return Some((path.to_string(), line));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<String> {
        list.iter().map(|path| path.to_string()).collect()
    }

    /// `target_at` with `position` on the first character of `needle`.
    fn target(source: &str, needle: &str, document: &str, project: &[&str]) -> Option<String> {
        let at = source.find(needle).expect("the needle is in the source");
        target_at(source, at, document, &paths(project))
    }

    #[test]
    fn an_include_opens_the_file_it_names() {
        let source = "#include \"entries/2026-12-07-one.typ\"\n";
        assert_eq!(
            target(
                source,
                "entries/2026-12-07-one.typ",
                "journal.typ",
                &["journal.typ", "entries/2026-12-07-one.typ"]
            ),
            Some("entries/2026-12-07-one.typ".into())
        );
    }

    #[test]
    fn a_path_is_read_from_the_folder_of_the_file_that_writes_it() {
        let source = "#include \"two.typ\"\n";
        assert_eq!(
            target(
                source,
                "two.typ",
                "entries/one.typ",
                &["entries/one.typ", "entries/two.typ"]
            ),
            Some("entries/two.typ".into())
        );
    }

    #[test]
    fn a_path_that_starts_with_a_slash_is_read_from_the_project() {
        let source = "#import \"/lib/template.typ\": *\n";
        assert_eq!(
            target(
                source,
                "/lib/template.typ",
                "entries/one.typ",
                &["lib/template.typ"]
            ),
            Some("lib/template.typ".into())
        );
    }

    #[test]
    fn a_called_import_and_an_image_are_paths_too() {
        let source = "#import(\"lib.typ\")\n#image(\"fig/model.png\")\n";
        assert_eq!(
            target(source, "lib.typ", "main.typ", &["lib.typ"]),
            Some("lib.typ".into())
        );
        assert_eq!(
            target(source, "fig/model.png", "main.typ", &["fig/model.png"]),
            Some("fig/model.png".into())
        );
    }

    #[test]
    fn an_image_written_bare_inside_a_figure_is_a_path_too() {
        let source = "#figure(\n  image(\"../assets/plot.png\", width: 95%),\n  caption: [A plot.],\n)\n";
        assert_eq!(
            target(
                source,
                "../assets/plot.png",
                "entries/one.typ",
                &["entries/one.typ", "assets/plot.png"]
            ),
            Some("assets/plot.png".into())
        );
    }

    #[test]
    fn a_click_away_from_the_path_opens_nothing() {
        let source = "#include \"one.typ\"\n";
        assert_eq!(target(source, "#include", "main.typ", &["one.typ"]), None);
        assert_eq!(
            target_at(source, source.len() - 1, "main.typ", &paths(&["one.typ"])),
            None
        );
    }

    #[test]
    fn a_path_that_climbs_out_of_the_project_opens_nothing() {
        let source = "#include \"../../etc/passwd\"\n";
        assert_eq!(target(source, "../../etc/passwd", "a/one.typ", &[]), None);
    }

    #[test]
    fn a_path_the_project_lists_under_another_case_opens_that_file() {
        let source = "#include \"Entries/One.typ\"\n";
        assert_eq!(
            target(source, "Entries/One.typ", "main.typ", &["entries/one.typ"]),
            Some("entries/one.typ".into())
        );
    }

    #[test]
    fn a_path_the_project_does_not_list_is_kept_as_written() {
        let source = "#include \"missing/one.typ\"\n";
        assert_eq!(
            target(source, "missing/one.typ", "main.typ", &["main.typ"]),
            Some("missing/one.typ".into())
        );
    }

    #[test]
    fn a_url_is_no_path_in_the_project() {
        let source = "#image(\"https://example.com/fig.png\")\n";
        assert_eq!(
            target(source, "https://example.com/fig.png", "main.typ", &[]),
            None
        );
    }

    #[test]
    fn a_package_import_is_no_path_in_the_project() {
        let source = "#import \"@local/satz:0.2.1\": *\n#import \"@preview/cetz:0.3.1\"\n";
        assert_eq!(
            target(source, "@local/satz:0.2.1", "main.typ", &["main.typ"]),
            None
        );
        assert_eq!(
            target(source, "@preview/cetz:0.3.1", "main.typ", &["main.typ"]),
            None
        );
    }

    #[test]
    fn an_identifier_under_the_pointer_is_found() {
        let source = "#show: journal-entry\n";
        let at = source.find("journal-entry").unwrap() + 4;
        assert_eq!(identifier_at(source, at), Some("journal-entry".into()));
        // A digit is no name's first character.
        let source = "#let one = 1\n";
        assert_eq!(identifier_at(source, source.find('1').unwrap()), None);
    }

    #[test]
    fn a_let_definition_opens_where_it_is_written() {
        let journal = "#show: journal-entry\n";
        let style = "// The style.\n#let journal-entry(body) = {\n  body\n}\n";
        assert_eq!(
            let_definition(
                "journal-entry",
                [("journal.typ", journal), ("journal-style.typ", style)]
            ),
            Some(("journal-style.typ".into(), 2))
        );
    }

    #[test]
    fn a_name_the_project_never_defines_opens_nothing() {
        assert_eq!(
            let_definition("journal-entry", [("journal.typ", "#show: journal-entry\n")]),
            None
        );
    }
}
