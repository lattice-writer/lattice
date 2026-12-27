//! The table that scrolls a Typst document's source and its PDF together:
//! where the pages set each source line, read from the spans of the kept
//! document's glyphs and handed to lattice-core, which builds the same
//! [`ScrollMap`] it builds for LaTeX from SyncTeX.
//!
//! The line order is the main file with every `#include` of a literal path
//! opened where it stands. A file read some other way (an `#import`, a
//! computed path) has no place in it.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use lattice_core::latex::{ScrollMap, TypesetFile, TypesetMark};
use typst::{
    introspection::{Location, Tag},
    layout::{Abs, Frame, FrameItem, PlaceElem, Point},
    model::{FigureElem, FootnoteEntry, OutlineElem},
    syntax::{FileId, LinkedNode, RootedPath, Span, SyntaxKind, VirtualRoot, ast},
    text::TextItem,
};

use crate::{jump::Kept, world::project_path};

/// The table of the kept document; `None` when its pages set none of the
/// project's text.
pub(crate) fn table(kept: &Kept) -> Option<ScrollMap> {
    let mut files = Files::default();
    let main = files.add(kept, kept.main)?;
    let mut walk = Walk {
        files: &files,
        apart: HashSet::new(),
        height: Abs::zero(),
        marks: Vec::new(),
    };
    let pages = kept.document.pages();
    for (page, number) in pages.iter().zip(1..) {
        walk.height = page.frame.height();
        walk.frame(&page.frame, &|point| point, number);
    }
    let marks = walk.marks;
    ScrollMap::typeset(&files.read, main, &marks, u32::try_from(pages.len()).ok()?)
}

/// The document's source files, as [`ScrollMap::typeset`] takes them.
#[derive(Default)]
struct Files {
    read: Vec<TypesetFile>,
    /// Where each line of each file starts.
    starts: Vec<Vec<usize>>,
    index: HashMap<FileId, usize>,
    /// The file and bytes each span that places text covers.
    spans: HashMap<Span, (usize, Range<usize>)>,
}

impl Files {
    /// `id` and the files it includes; `None` for a package's file or one the
    /// compile did not read.
    fn add(&mut self, kept: &Kept, id: FileId) -> Option<usize> {
        if let Some(&at) = self.index.get(&id) {
            return Some(at);
        }
        let path = project_path(id)?;
        let source = kept.sources.get(&id)?;
        let text = source.text();
        let starts: Vec<usize> = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        let at = self.read.len();
        self.index.insert(id, at);
        self.read.push(TypesetFile {
            path,
            text: text.into(),
            includes: Vec::new(),
        });
        self.starts.push(starts);
        let root = LinkedNode::new(source.root());
        spans(&root, at, &mut self.spans);
        let mut included = Vec::new();
        includes(&root, &mut included);
        for (offset, name) in included {
            let line = self.line_of(at, offset);
            if let Some(child) = resolve(id, &name).and_then(|id| self.add(kept, id)) {
                self.read[at].includes.push((line, child));
            }
        }
        Some(at)
    }

    /// The 0-based line of byte `offset` of the file at `at`.
    fn line_of(&self, at: usize, offset: usize) -> usize {
        self.starts[at].partition_point(|start| *start <= offset) - 1
    }
}

/// Every `include "…"` under `node`, in source order, with where it stands.
fn includes(node: &LinkedNode, out: &mut Vec<(usize, String)>) {
    if let Some(include) = node.cast::<ast::ModuleInclude>()
        && let ast::Expr::Str(name) = include.source()
    {
        out.push((node.offset(), name.get().to_string()));
    }
    for child in node.children() {
        includes(&child, out);
    }
}

/// The project file `name` means in the file `from`: beside it, or from the
/// project's root when it starts with `/` (which `join` takes so).
fn resolve(from: FileId, name: &str) -> Option<FileId> {
    if name.starts_with('@') {
        return None;
    }
    let path = from.vpath().parent()?.join(name).ok()?;
    Some(RootedPath::new(VirtualRoot::Project, path).intern())
}

/// The file and bytes each span under `node` covers, but for text set away
/// from where it is written, or somewhere else each time: a float or
/// footnote, what a rule or a function body writes. One walk of the tree:
/// `Source::find` searches from the root for every span it is asked.
fn spans(node: &LinkedNode, file: usize, out: &mut HashMap<Span, (usize, Range<usize>)>) {
    let apart = match node.kind() {
        SyntaxKind::SetRule | SyntaxKind::ShowRule | SyntaxKind::Closure => true,
        SyntaxKind::FuncCall => node.cast::<ast::FuncCall>().is_some_and(|call| {
            matches!(call.callee(), ast::Expr::Ident(name)
                if matches!(name.as_str(), "figure" | "place" | "footnote"))
        }),
        _ => false,
    };
    if apart {
        return;
    }
    out.insert(node.span(), (file, node.range()));
    for child in node.children() {
        spans(&child, file, out);
    }
}

struct Walk<'a> {
    files: &'a Files,
    /// The floats, footnotes and outlines the walk is inside: a template can
    /// set these without the source saying so where the text is written.
    apart: HashSet<Location>,
    /// The height of the page the walk is on.
    height: Abs,
    marks: Vec<TypesetMark>,
}

impl Walk<'_> {
    fn frame(&mut self, frame: &Frame, place: &dyn Fn(Point) -> Point, page: u32) {
        for (at, item) in frame.items() {
            match item {
                FrameItem::Group(group) => {
                    let (at, transform) = (*at, group.transform);
                    self.frame(
                        &group.frame,
                        &|point| place(at + point.transform(transform)),
                        page,
                    );
                }
                FrameItem::Tag(Tag::Start(element, _))
                    if element.is::<FigureElem>()
                        || element.is::<PlaceElem>()
                        || element.is::<FootnoteEntry>()
                        || element.is::<OutlineElem>() =>
                {
                    self.apart.extend(element.location());
                }
                FrameItem::Tag(Tag::End(location, ..)) => {
                    self.apart.remove(location);
                }
                FrameItem::Text(text) if self.apart.is_empty() => {
                    self.run(*at, text, place, page);
                }
                _ => {}
            }
        }
    }

    /// Mark both ends of each stretch of the run that one source line wrote.
    fn run(&mut self, at: Point, text: &TextItem, place: &dyn Fn(Point) -> Point, page: u32) {
        let mut x = at.x;
        let mut stretch: Option<((usize, u32), Abs, Abs)> = None;
        for glyph in &text.glyphs {
            let next = x + glyph.x_advance.at(text.size);
            let line = self.line(glyph.span);
            match &mut stretch {
                Some((held, _, right)) if Some(*held) == line => *right = next,
                _ => {
                    self.mark(stretch.take(), at.y, place, page);
                    stretch = line.map(|line| (line, x, next));
                }
            }
            x = next;
        }
        self.mark(stretch, at.y, place, page);
    }

    fn mark(
        &mut self,
        stretch: Option<((usize, u32), Abs, Abs)>,
        baseline: Abs,
        place: &dyn Fn(Point) -> Point,
        page: u32,
    ) {
        let Some(((file, line), left, right)) = stretch else {
            return;
        };
        for x in [left, right] {
            let point = place(Point::new(x, baseline));
            // `#move` and the like set text off the page: a place there is
            // one of its neighbours' in the PDF as the pane scrolls it.
            if point.y < Abs::zero() || point.y > self.height {
                continue;
            }
            self.marks.push(TypesetMark {
                file,
                line,
                page,
                x: point.x.to_pt(),
                y: point.y.to_pt(),
            });
        }
    }

    /// The file and 1-based line a glyph was written on.
    fn line(&self, (span, within): (Span, u16)) -> Option<(usize, u32)> {
        let (file, range) = self.files.spans.get(&span)?;
        let offset = (range.start + usize::from(within)).min(range.end.saturating_sub(1));
        Some((
            *file,
            u32::try_from(self.files.line_of(*file, offset) + 1).ok()?,
        ))
    }
}
