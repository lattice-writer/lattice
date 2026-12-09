//! What a ⌘-click or F12 in a Typst source opens: the file an `#include` or
//! an `#import` names, the project file an `#image` names, and the `#let`
//! that defines a name in code (`code.rs` tells code from prose); and the
//! colour swatches before hex colour literals. The app asks
//! ([`crate::typst`] is only the lookup); the LaTeX editor's counterpart is
//! `crate::latex::definition`.
//!
//! Typst reads a path from the folder of the file that writes it, and from
//! the project's folder when it starts with `/`. It adds no extension and
//! searches no path, so a path is looked up as written — but case is
//! ignored, as the disk on macOS ignores it and the build on Linux does not.
//! All offsets are bytes.

use std::{ops::Range, sync::OnceLock};

use regex::Regex;

use crate::latex::definition::{fold_case, normalize_project_path};

mod code;

use code::Mode;

/// The commands whose string names a file: `#include` and `#import` take
/// their path bare (`#include "chapters/one.typ"`) or in a call
/// (`#include("chapters/one.typ")`), and `image` is a call — written with a
/// `#` in markup, and bare inside a code block such as `#figure(image("…"))`.
fn path_pattern() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(r#"(?:#(?:include|import)|#?image)\s*\(?\s*"([^"]+)""#).expect("a valid pattern")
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
    identifier_span(text, position).map(|span| text[span].to_string())
}

/// The bytes of the name under `position`: a word in code, or of two
/// letters or more in maths (where one letter is only a letter), never a
/// word of prose, a string or a comment.
pub fn identifier_span(text: &str, position: usize) -> Option<Range<usize>> {
    let span = word_span(text, position)?;
    match code::mode_at(text, span.start) {
        Mode::Code => Some(span),
        Mode::Math if span.len() > 1 => Some(span),
        _ => None,
    }
}

/// The bytes of the name-shaped word under `position`, wherever it stands.
fn word_span(text: &str, position: usize) -> Option<Range<usize>> {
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
    text[start..=end]
        .starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
        .then_some(start..end + 1)
}

/// The bytes a ⌘-hold underlines: only where a click would open something —
/// the path of an `#include`, `#import` or `image` that resolves, or a name
/// this file defines with `#let`.
pub fn clickable_span_at(
    text: &str,
    position: usize,
    document_path: &str,
    project_paths: &[String],
) -> Option<Range<usize>> {
    if let Some(path) = target_at(text, position, document_path, project_paths) {
        let folded = fold_case(&path);
        let known = project_paths
            .iter()
            .any(|entry| *entry == path || fold_case(entry) == folded);
        if known {
            return span_at(text, position);
        }
    }
    let name = identifier_at(text, position)?;
    let span = identifier_span(text, position)?;
    let defined_here = let_definition(&name, [(document_path, text)]).is_some();
    defined_here.then_some(span)
}

/// The bytes a ⌘-hold underlines: the path of an `#include`, `#import` or
/// `image`, or the name beside it.
pub fn span_at(text: &str, position: usize) -> Option<Range<usize>> {
    let path = path_pattern().captures_iter(text).find_map(|found| {
        let content = found.get(1)?;
        (content.start()..=content.end())
            .contains(&position)
            .then(|| content.range())
    });
    path.or_else(|| identifier_span(text, position))
}

/// The `#let` that defines `name`, in one of `sources` (project path, text)
/// and in the order given: its project path and 1-based line.
pub fn let_definition<'a>(
    name: &str,
    sources: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Option<(String, u32)> {
    // A Typst name may hold a `-`, which `\b` takes for its end: `journal`
    // must not find `#let journal-entry`.
    let pattern = format!(r"(?m)^[ \t]*#let\s+{}(?:[^\w-]|$)", regex::escape(name));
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

/// The colour literals in `text` written with a hex string
/// (`rgb("#FF8800")`, or without the `#`, which Typst reads the same), as
/// the byte offset of `rgb` and the colour: the swatch a source shows before
/// each one. Every edit of a Typst source asks again.
pub fn colour_swatches(text: &str) -> Vec<(usize, gpui::Hsla)> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN
        .get_or_init(|| {
            Regex::new(r##"rgb\s*\(\s*"#?([0-9a-fA-F]{3,8})""##).expect("a valid pattern")
        })
        .captures_iter(text)
        .filter_map(|found| {
            let hex = found.get(1)?;
            let color = hex_colour(hex.as_str())?;
            Some((found.get(0)?.start(), color))
        })
        .collect()
}

/// `#RRGGBB`, `#RGB`, and the same with an alpha byte, as a colour.
fn hex_colour(hex: &str) -> Option<gpui::Hsla> {
    let unit = |at: usize| {
        u8::from_str_radix(&hex[at..at + 1], 16)
            .ok()
            .map(|v| v * 17)
    };
    let byte = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    let (r, g, b, a) = match hex.len() {
        3 | 4 => (
            unit(0)?,
            unit(1)?,
            unit(2)?,
            if hex.len() == 4 { unit(3)? } else { 255 },
        ),
        6 | 8 => (
            byte(0)?,
            byte(2)?,
            byte(4)?,
            if hex.len() == 8 { byte(6)? } else { 255 },
        ),
        _ => return None,
    };
    let channel = |value: u8| f32::from(value) / 255.;
    Some(
        gpui::Rgba {
            r: channel(r),
            g: channel(g),
            b: channel(b),
            a: channel(a),
        }
        .into(),
    )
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
        let source =
            "#figure(\n  image(\"../assets/plot.png\", width: 95%),\n  caption: [A plot.],\n)\n";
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
    fn a_hex_colour_literal_gives_a_swatch() {
        let source = "bg-paper: rgb(\"#FFFFFF\"),\nbrand: rgb(\"#1d293d\"),\n";
        let swatches = colour_swatches(source);
        assert_eq!(swatches.len(), 2);
        assert_eq!(swatches[0].0, source.find("rgb").unwrap());
        assert_eq!(swatches[1].0, source.rfind("rgb").unwrap());
    }

    #[test]
    fn a_hex_colour_without_its_hash_gives_a_swatch() {
        // Typst's `rgb` takes the hex string "optionally with a leading hash".
        let source = "#let accent = rgb(\"d4572a\")\n";
        let swatches = colour_swatches(source);
        assert_eq!(swatches.len(), 1);
        assert_eq!(swatches[0].0, source.find("rgb").unwrap());
        let gpui::Rgba { r, g, b, a } = swatches[0].1.to_rgb();
        let channels = [r, g, b, a].map(|channel| (channel * 255.).round() as u8);
        assert_eq!(channels, [0xd4, 0x57, 0x2a, 0xff]);
    }

    #[test]
    fn a_colour_written_another_way_gives_no_swatch() {
        let source = "rgb(255, 0, 0)\n#text(fill: red)[x]\n";
        assert!(colour_swatches(source).is_empty());
    }

    #[test]
    fn only_a_path_or_name_that_opens_is_underlined() {
        let source = "#include \"entries/one.typ\"\nplain words\n#let here = 1\n";
        let paths = vec!["entries/one.typ".to_string()];
        let at_path = source.find("entries/one.typ").unwrap() + 2;
        assert!(clickable_span_at(source, at_path, "main.typ", &paths).is_some());
        let at_word = source.find("words").unwrap();
        assert_eq!(clickable_span_at(source, at_word, "main.typ", &paths), None);
        let at_name = source.find("here").unwrap();
        assert!(clickable_span_at(source, at_name, "main.typ", &paths).is_some());
    }

    #[test]
    fn a_word_of_prose_spelled_as_a_name_is_no_name() {
        // The PR's description: "Prose, a missing path and a package
        // import stay plain"; a ⌘-click on prose adds a cursor.
        let source = "#let entry = [x]\nThe entry the journal includes.\n#entry\n";
        let prose = source.find("The entry").unwrap() + "The ".len();
        assert_eq!(identifier_at(source, prose), None);
        assert_eq!(clickable_span_at(source, prose, "main.typ", &[]), None);
        let called = source.rfind("entry").unwrap();
        assert_eq!(identifier_at(source, called), Some("entry".into()));
        assert_eq!(
            clickable_span_at(source, called, "main.typ", &[]),
            Some(called..called + "entry".len())
        );
    }

    #[test]
    fn a_path_the_project_does_not_hold_is_not_underlined() {
        let source = "#include \"gone/one.typ\"\n";
        let at = source.find("gone/one.typ").unwrap() + 2;
        assert_eq!(clickable_span_at(source, at, "main.typ", &[]), None);
    }

    #[test]
    fn the_span_under_the_pointer_is_the_path_or_the_name() {
        let source = "#include \"entries/one.typ\"\n#show: journal-entry\n";
        let at = source.find("entries/one.typ").unwrap() + 3;
        assert_eq!(span_at(source, at), Some(10..25));
        let at = source.find("journal-entry").unwrap() + 2;
        assert_eq!(&source[span_at(source, at).unwrap()], "journal-entry");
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
    fn a_name_opens_its_own_let_and_not_a_longer_name_it_starts() {
        let style = "#let journal-entry(body) = body\n#let journal = [The journal]\n";
        assert_eq!(
            let_definition("journal", [("journal-style.typ", style)]),
            Some(("journal-style.typ".into(), 2))
        );
        assert_eq!(
            let_definition("journal-entry", [("journal-style.typ", style)]),
            Some(("journal-style.typ".into(), 1))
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
