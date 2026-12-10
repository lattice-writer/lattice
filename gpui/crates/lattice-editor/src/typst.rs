//! What a ⌘-click or F12 in a Typst source opens: the file an `#include` or
//! an `#import` names, the project file an `image`, a `bibliography` or a
//! data loader such as `json` names (`paths.rs`), and
//! the binding a name in code reads: its `#let`, parameter or loop variable
//! in this file, or the `#let` of the file it is imported from (`names.rs`;
//! `code.rs` tells code from prose and follows the scopes); and the colour
//! swatches before hex colour literals (`swatches.rs`). The app asks
//! ([`crate::typst`] is only the lookup); the LaTeX editor's counterpart is
//! `crate::latex::definition`.
//!
//! Typst reads a path from the folder of the file that writes it, and from
//! the project's folder when it starts with `/`. It adds no extension and
//! searches no path, so a path is looked up as written — but case is
//! ignored, as the disk on macOS ignores it and the build on Linux does not.
//! All offsets are bytes.

use std::ops::Range;

mod code;
mod names;
mod paths;
mod swatches;

use code::Scan;
pub use swatches::colour_swatches;

/// What a ⌘-click or F12 opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opens {
    /// The project file a path names; one the project does not list is
    /// still what the writer named, and the open says it is missing.
    File(String),
    /// The 1-based `line` of a project file, where a name is defined.
    Line { path: String, line: u32 },
}

/// What a click at a position acts on.
enum Pointed {
    /// The path an `#include`, an `#import` or a call such as `image(`
    /// writes, by the bytes
    /// between its quotes.
    Path { span: Range<usize>, written: String },
    /// A name that reads a binding, by its bytes, and where it may be
    /// defined.
    Name {
        span: Range<usize>,
        target: names::NameTarget,
    },
}

/// What `position` is on: a path, or a name in code or maths. A position
/// just past a name is on it, as a caret left after typing one is.
fn pointed_at(text: &str, position: usize) -> Option<Pointed> {
    pointed_with(text, position, |until| {
        let mut scan = Scan::new(text);
        scan.run(until);
        scan
    })
}

/// `pointed_at`, with `scan_to` giving the scan read up to an offset.
fn pointed_with<'t>(
    text: &'t str,
    position: usize,
    scan_to: impl FnOnce(usize) -> Scan<'t>,
) -> Option<Pointed> {
    let word = word_span(text, position, code::is_name_start, code::is_name_continue);
    let scan = scan_to(word.as_ref().map_or(position, |word| word.start));
    if let Some((string, path)) = scan.inside() {
        if !path {
            return None;
        }
        let span = code::content(text.as_bytes(), &string);
        let written = &text[span.clone()];
        let on_it = (span.start..=span.end).contains(&position);
        return (on_it && !written.contains('\n')).then(|| Pointed::Path {
            written: written.to_string(),
            span,
        });
    }
    let (span, target) = names::name_at(text, &scan, word?, position)?;
    Some(Pointed::Name { span, target })
}

/// The bytes of the word at `position` or ending there, made of
/// `continues` characters and starting with a `starts` one: past a `-`
/// that only stands before it (`-x`, `1-x`).
fn word_span(
    text: &str,
    position: usize,
    starts: fn(char) -> bool,
    continues: fn(char) -> bool,
) -> Option<Range<usize>> {
    if !text.is_char_boundary(position) {
        return None;
    }
    let (before, after) = text.split_at(position);
    let back: usize = before
        .chars()
        .rev()
        .take_while(|c| continues(*c))
        .map(char::len_utf8)
        .sum();
    let ahead: usize = after
        .chars()
        .take_while(|c| continues(*c))
        .map(char::len_utf8)
        .sum();
    if back + ahead == 0 {
        return None;
    }
    let mut start = position - back;
    while !text[start..].starts_with(starts) {
        start += text[start..position].find('-')? + 1;
    }
    Some(start..position + ahead)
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
    match pointed_at(text, position)? {
        Pointed::Path { written, .. } => paths::resolve(&written, document_path, project_paths),
        Pointed::Name { .. } => None,
    }
}

/// The Typst name under `position` that reads a binding: a word in code, or
/// of two letters or more in maths (where one letter is only a letter);
/// never a word of prose, a string, a comment, a field after `.` or a key
/// before `:`.
pub fn identifier_at(text: &str, position: usize) -> Option<String> {
    match pointed_at(text, position)? {
        Pointed::Name { span, .. } => Some(text[span].to_string()),
        Pointed::Path { .. } => None,
    }
}

/// The bytes a ⌘-hold underlines: only where a click would open something
/// — the path of an `#include`, an `#import` or a call such as `image` the
/// project lists, or
/// a name this file defines (by `let`, as a parameter or a loop variable).
pub fn clickable_span_at(
    text: &str,
    position: usize,
    document_path: &str,
    project_paths: &[String],
) -> Option<Range<usize>> {
    clickable(pointed_at(text, position)?, document_path, project_paths)
}

fn clickable(
    pointed: Pointed,
    document_path: &str,
    project_paths: &[String],
) -> Option<Range<usize>> {
    match pointed {
        Pointed::Path { span, written } => {
            let path = paths::resolve(&written, document_path, project_paths)?;
            project_paths.contains(&path).then_some(span)
        }
        Pointed::Name { span, target } => target.defined_here().then_some(span),
    }
}

/// A source a ⌘-hold asks about as the pointer moves. Each ask reads the
/// source from its start up to the pointer; the reading is kept every
/// [`Source::STRIDE`] bytes it passes, so a later ask reads on from the
/// nearest place kept before it.
pub struct Source {
    text: String,
    /// The scan as it stood at each multiple of the stride, in order.
    kept: Vec<code::State>,
}

impl Source {
    const STRIDE: usize = 1 << 16;

    pub fn new(text: String) -> Self {
        Self {
            text,
            kept: Vec::new(),
        }
    }

    /// [`clickable_span_at`] in this source.
    pub fn clickable_span_at(
        &mut self,
        position: usize,
        document_path: &str,
        project_paths: &[String],
    ) -> Option<Range<usize>> {
        let kept = &mut self.kept;
        let text = self.text.as_str();
        let pointed = pointed_with(text, position, |until| {
            let strides = until / Self::STRIDE;
            let from = strides.min(kept.len());
            let mut scan = match from.checked_sub(1) {
                Some(last) => Scan::resume(text, kept[last].clone()),
                None => Scan::new(text),
            };
            for stride in from + 1..=strides {
                scan.run(stride * Self::STRIDE);
                kept.push(scan.state().clone());
            }
            scan.run(until);
            scan
        })?;
        clickable(pointed, document_path, project_paths)
    }
}

/// What a ⌘-click or F12 at `position` in `text` (the source of
/// `document_path`) opens. `read` gives another project file's text by its
/// path; it is asked only for the files a name is imported from, or, when
/// nothing in this file binds the name, for the project's Typst files.
pub fn definition_at(
    text: &str,
    position: usize,
    document_path: &str,
    project_paths: &[String],
    mut read: impl FnMut(&str) -> Option<String>,
) -> Option<Opens> {
    match pointed_at(text, position)? {
        Pointed::Path { written, .. } => {
            paths::resolve(&written, document_path, project_paths).map(Opens::File)
        }
        Pointed::Name { target, .. } => {
            let (path, line) = names::find(&target, text, document_path, project_paths, &mut read)?;
            Some(Opens::Line { path, line })
        }
    }
}

#[cfg(test)]
mod tests;
