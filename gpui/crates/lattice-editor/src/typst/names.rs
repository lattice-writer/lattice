//! Which binding a name in code reads, and where it is defined: in this
//! file, in the file it is imported from, or — for a name nothing here
//! binds — in the project's Typst files.

use std::{ops::Range, rc::Rc};

use lattice_core::project::is_typst_path;

use super::{
    code::{self, Bound, Mode, Scan},
    paths, word_span,
};

/// Where the binding a name reads may be defined.
pub(super) struct NameTarget {
    name: String,
    /// The files to ask first, nearest first: by the path written and the
    /// name the binding has there.
    imports: Vec<(String, String)>,
    /// The 1-based line of the binding this file holds.
    here: Option<u32>,
    /// Whether this file binds the name; a free name is looked for across
    /// the project.
    bound: bool,
}

impl NameTarget {
    /// Whether the binding is this file's own, known without reading
    /// another file.
    pub(super) fn defined_here(&self) -> bool {
        self.here.is_some() && self.imports.is_empty()
    }
}

/// The name `word` (or, in maths, the part of it at `position`) as read by
/// `scan`, which stands at `word`'s start; `None` when it reads no binding.
pub(super) fn name_at(
    text: &str,
    scan: &Scan,
    word: Range<usize>,
    position: usize,
) -> Option<(Range<usize>, NameTarget)> {
    let mode = scan.mode();
    let span = match mode {
        Mode::Code => word,
        // In maths `_` and `-` are operators, and one letter is a letter.
        Mode::Math => word_span(text, position, char::is_alphabetic, char::is_alphanumeric)
            .filter(|span| text[span.clone()].chars().nth(1).is_some())?,
        Mode::Markup | Mode::Text => return None,
    };
    let name = &text[span.clone()];
    if code::is_keyword(name) {
        return None;
    }
    let line = |at: usize| line_of(text, at);
    let target = |here: Option<u32>, imports: Vec<(String, String)>, bound: bool| NameTarget {
        name: name.to_string(),
        imports,
        here,
        bound,
    };
    let import = |path: &Range<usize>, original: &Range<usize>| {
        (
            text[path.clone()].to_string(),
            text[original.clone()].to_string(),
        )
    };
    if let Some(site) = scan.binding_at(&span) {
        let target = match &site.kind {
            Bound::Import { path, original } => target(None, vec![import(path, original)], true),
            _ => target(Some(line(span.start)), Vec::new(), true),
        };
        return Some((span, target));
    }
    // In maths `=>` is an arrow, not a closure's.
    if scan.at_pattern_item(&span) || (mode == Mode::Code && scan.at_closure_parameter(&span)) {
        return Some((
            span.clone(),
            target(Some(line(span.start)), Vec::new(), true),
        ));
    }
    let bytes = text.as_bytes();
    let key = scan.in_group()
        && text[span.end..]
            .trim_start_matches([' ', '\t'])
            .starts_with(':');
    if code::is_field(bytes, span.start) || key {
        return None;
    }
    let (binding, everything) = scan.lookup(name);
    let mut imports: Vec<_> = everything
        .iter()
        .filter_map(|star| match &star.kind {
            Bound::Everything { path } => Some((text[path.clone()].to_string(), name.to_string())),
            _ => None,
        })
        .collect();
    let target = match binding.map(|binding| &binding.kind) {
        Some(Bound::Import { path, original }) => {
            imports.push(import(path, original));
            target(None, imports, true)
        }
        Some(_) => target(
            binding.map(|binding| line(binding.name.start)),
            imports,
            true,
        ),
        None => target(None, imports, false),
    };
    Some((span, target))
}

/// Where `target` is defined: in a file it is imported from, here, or for
/// a free name, at a `let` later in `text` (the source of `document_path`)
/// or in another of the project's Typst files.
pub(super) fn find(
    target: &NameTarget,
    text: &str,
    document_path: &str,
    project_paths: &[String],
    read: &mut dyn FnMut(&str) -> Option<String>,
) -> Option<(String, u32)> {
    let mut search = Search {
        project_paths,
        read,
        texts: vec![(document_path.to_string(), Some(Rc::from(text)))],
        asked: vec![(document_path.to_string(), target.name.clone())],
    };
    for (written, name) in &target.imports {
        let found = paths::resolve(written, document_path, project_paths)
            .and_then(|path| search.file(&path, name));
        if found.is_some() {
            return found;
        }
    }
    if let Some(line) = target.here {
        return Some((document_path.to_string(), line));
    }
    if target.bound {
        return None;
    }
    search
        .exported(text, document_path, &target.name)
        .or_else(|| {
            project_paths
                .iter()
                .filter(|path| is_typst_path(path))
                .find_map(|path| search.file(path, &target.name))
        })
}

/// A walk through the files a name may come from, each read once.
struct Search<'a> {
    project_paths: &'a [String],
    read: &'a mut dyn FnMut(&str) -> Option<String>,
    /// Each file read so far, by its path; `None` when it could not be.
    texts: Vec<(String, Option<Rc<str>>)>,
    /// Each file asked for a name so far, by its path and the name: an
    /// import cycle would ask one again, but another name may be asked of a
    /// file already read (`helper as h` and `*` from one file).
    asked: Vec<(String, String)>,
}

impl Search<'_> {
    fn file(&mut self, path: &str, name: &str) -> Option<(String, u32)> {
        if self
            .asked
            .iter()
            .any(|(file, asked)| file == path && asked == name)
        {
            return None;
        }
        self.asked.push((path.to_string(), name.to_string()));
        let text = self.text(path)?;
        self.exported(&text, path, name)
    }

    fn text(&mut self, path: &str) -> Option<Rc<str>> {
        if let Some((_, text)) = self.texts.iter().find(|(file, _)| file == path) {
            return text.clone();
        }
        let text: Option<Rc<str>> = (self.read)(path).map(Rc::from);
        self.texts.push((path.to_string(), text.clone()));
        text
    }

    /// Where the file at `path` defines what its top level ends up calling
    /// `name`, following it into the file it imports it from.
    fn exported(&mut self, text: &str, path: &str, name: &str) -> Option<(String, u32)> {
        let mut scan = Scan::new(text);
        scan.finish();
        let (binding, everything) = scan.lookup(name);
        for star in everything {
            let Bound::Everything { path: written } = &star.kind else {
                continue;
            };
            let found = paths::resolve(&text[written.clone()], path, self.project_paths)
                .and_then(|from| self.file(&from, name));
            if found.is_some() {
                return found;
            }
        }
        let binding = binding?;
        match &binding.kind {
            Bound::Import {
                path: written,
                original,
            } => {
                let from = paths::resolve(&text[written.clone()], path, self.project_paths)?;
                self.file(&from, &text[original.clone()])
            }
            _ => Some((path.to_string(), line_of(text, binding.name.start))),
        }
    }
}

/// The 1-based line `at` is on.
fn line_of(text: &str, at: usize) -> u32 {
    text[..at].matches('\n').count() as u32 + 1
}
