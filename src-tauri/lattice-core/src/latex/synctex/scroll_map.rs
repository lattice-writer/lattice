//! One table between a document's source and its PDF, for panes that scroll
//! each other. A LaTeX document's is built from a single read of the SyncTeX
//! data; a typesetter that writes none hands over what it set instead
//! ([`ScrollMap::typeset`], which the Typst helper uses).
//!
//! The source is one line order: the document with every `\input` and
//! `\include` opened where it stands. A place in it is a *slot* (a line's
//! position in that order) plus how far through the line it is. The table is
//! a list of anchors, slot against page and height, that never runs backwards
//! on either side, so both directions are one interpolation.
//!
//! SyncTeX records far more than reading order: floats are typeset away from
//! their source, headers and footers carry whatever line TeX was reading when
//! the page broke, and two columns go down the page twice. Each rule below
//! takes one of those out.

use super::super::venue::strip_comment;
use super::{input_names, records, Inputs};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// A place in the source: a file (relative to the project), a 1-based line
/// and how far through that line, 0 to 1.
#[derive(Clone, Debug, PartialEq)]
pub struct SourcePlace {
    pub path: String,
    pub line: u32,
    pub fraction: f64,
}

/// A place in the PDF: a 1-based page and PDF points down from its top.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PdfPlace {
    pub page: u32,
    pub y: f64,
}

/// Where source and PDF places answer each other.
///
/// Both lookups take `edges`, the caller's layout of the pages in PDF points:
/// where each page's top is, then where the last page ends (`pages() + 1`
/// ascending values). Interpolating across a page break needs it, and SyncTeX
/// does not record page sizes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScrollMap {
    paths: Vec<String>,
    slots: Vec<Slot>,
    /// The slot of each line of each file in `paths`.
    lines: Vec<Vec<usize>>,
    /// `at` strictly increasing; the PDF side never decreasing.
    anchors: Vec<Anchor>,
    pages: u32,
    /// The text of each file in `paths` that the table was built over.
    texts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Slot {
    file: usize,
    line: u32,
    /// The slots this line covers: itself and, for an `\input` line, all that
    /// it reads, so that scrolling through it walks the whole chapter.
    width: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Anchor {
    at: f64,
    /// Page `pages + 1` stands for the end of the last page.
    place: PdfPlace,
}

impl Anchor {
    fn offset(&self, edges: &[f64]) -> f64 {
        edges[self.place.page as usize - 1] + self.place.y
    }
}

/// A source file of a document, for [`ScrollMap::typeset`].
pub struct TypesetFile {
    /// Relative to the project, with `/`.
    pub path: String,
    pub text: String,
    /// The files its lines read, in reading order: the 0-based line and the
    /// file's index.
    pub includes: Vec<(usize, usize)>,
}

/// A point of a page that text from a source line was set at.
pub struct TypesetMark {
    /// The index of the file.
    pub file: usize,
    /// 1-based.
    pub line: u32,
    /// 1-based.
    pub page: u32,
    /// PDF points from the page's top left, `y` on the baseline.
    pub x: f64,
    pub y: f64,
}

impl ScrollMap {
    /// The table of a document of `pages` pages whose source is `files`, read
    /// from `files[main]`. `marks` are in the order the pages hold them, two
    /// or more to a typeset line (a line with no width is taken for a stray
    /// mark), and only of text that stays with its source: none of floats,
    /// footnotes or anything else set away from it. What else is out of order
    /// (repeated headers, text a function sets elsewhere) is left out here, as
    /// for LaTeX. `None` when no mark places a line.
    pub fn typeset(
        files: &[TypesetFile], main: usize, marks: &[TypesetMark], pages: u32,
    ) -> Option<Self> {
        let mut source = Source::default();
        // Where each of `files` came in reading order.
        let mut order = vec![None; files.len()];
        source.take(files, main, &mut order);
        let points: Vec<_> = marks
            .iter()
            .filter(|mark| {
                mark.line > 0
                    && (1..=pages).contains(&mark.page)
                    && mark.x.is_finite()
                    && mark.y.is_finite()
            })
            .filter_map(|mark| {
                Some(records::Point {
                    page: mark.page,
                    input: Recorded::File((*order.get(mark.file)?)?),
                    line: mark.line,
                    x: mark.x,
                    y: mark.y,
                })
            })
            .collect();
        table(source, &points, pages)
    }

    pub fn pages(&self) -> u32 {
        self.pages
    }

    /// The text of `path` as the table has it, to carry line numbers from
    /// when the file has been edited since.
    pub fn text(&self, path: &str) -> Option<&str> {
        let file = self.paths.iter().position(|known| known == path)?;
        Some(&self.texts[file])
    }

    /// Where `line` of `path` is in the PDF; `None` for a line the document
    /// does not read.
    pub fn pdf_place(
        &self, path: &str, line: u32, fraction: f64, edges: &[f64],
    ) -> Option<PdfPlace> {
        if edges.len() != self.pages as usize + 1 || !fraction.is_finite() {
            return None;
        }
        let file = self.paths.iter().position(|known| known == path)?;
        let slot = *self.lines[file].get((line as usize).checked_sub(1)?)?;
        let at = slot as f64 + fraction.clamp(0.0, 1.0) * self.slots[slot].width as f64;
        let next = self.anchors.partition_point(|anchor| anchor.at < at);
        let (before, after) =
            (self.anchors[next.saturating_sub(1)], self.anchors[next.min(self.anchors.len() - 1)]);
        let offset =
            between(at, (before.at, after.at), (before.offset(edges), after.offset(edges)));
        let page = edges[..self.pages as usize].partition_point(|top| *top <= offset).max(1);
        Some(PdfPlace { page: page as u32, y: offset - edges[page - 1] })
    }

    /// The source line at a place in the PDF.
    pub fn source_place(&self, place: PdfPlace, edges: &[f64]) -> Option<SourcePlace> {
        if edges.len() != self.pages as usize + 1 || !place.y.is_finite() {
            return None;
        }
        let offset = edges.get((place.page as usize).checked_sub(1)?)? + place.y;
        let next = self.anchors.partition_point(|anchor| anchor.offset(edges) < offset);
        let (before, after) =
            (self.anchors[next.saturating_sub(1)], self.anchors[next.min(self.anchors.len() - 1)]);
        let at =
            between(offset, (before.offset(edges), after.offset(edges)), (before.at, after.at));
        let index = (at as usize).min(self.slots.len() - 1);
        let slot = &self.slots[index];
        // Inside an `\input` line's own slot the line is only partly walked:
        // its fraction covers everything it reads, so the two directions agree.
        let fraction = ((at - index as f64) / slot.width as f64).clamp(0.0, 1.0);
        Some(SourcePlace { path: self.paths[slot.file].clone(), line: slot.line, fraction })
    }
}

/// `value` carried from the range `from` to the range `to`, held at its ends.
fn between(value: f64, from: (f64, f64), to: (f64, f64)) -> f64 {
    if from.1 <= from.0 {
        return to.0;
    }
    to.0 + ((value - from.0) / (from.1 - from.0)).clamp(0.0, 1.0) * (to.1 - to.0)
}

/// The table for the PDF at `pdf` (full path) of `document`, a file in the
/// project at `root`; `None` when the SyncTeX data places nothing of its body.
/// A file named in `compiled` (by its path in the project) is read from there
/// rather than from disk: the text the compile saw.
pub(super) fn build(
    root: &Path, document: &Path, pdf: &Path, synctex: &str, compiled: &HashMap<String, String>,
) -> Option<ScrollMap> {
    let inputs = Inputs::new(Some(synctex), pdf);
    let source = Source::read(root, document, &inputs, synctex, compiled)?;
    // A bibliography is typeset from the generated .bbl, which the writer
    // does not scroll: its records stand for the line that asked for it.
    let stem = document.file_stem();
    let (points, pages) = records::points(synctex, |name| {
        let path = inputs.path(name);
        if path.extension().is_some_and(|extension| extension == "bbl") {
            let ours = path.file_stem() == stem;
            return source.bibliography.filter(|_| ours).map(Recorded::Bibliography);
        }
        source.file_at(&path).map(Recorded::File)
    });
    table(source, &points, pages)
}

/// The table from the places the source's lines were set at.
fn table(source: Source, points: &[records::Point<Recorded>], pages: u32) -> Option<ScrollMap> {
    let rows = rows(points, &source);
    let mut chain = longest_non_decreasing(rows);
    if chain.is_empty() {
        return None;
    }
    read_columns_in_turn(&mut chain);
    let Source { paths, slots, lines, texts, body, .. } = source;
    let anchors = anchors(&chain, body, slots.len(), pages);
    Some(ScrollMap { paths, slots, lines, anchors, pages, texts })
}

/// The document's source as one line order.
#[derive(Default)]
struct Source {
    paths: Vec<String>,
    canonical: Vec<PathBuf>,
    slots: Vec<Slot>,
    lines: Vec<Vec<usize>>,
    texts: Vec<String>,
    /// Slots inside a floating environment.
    floating: Vec<bool>,
    /// Slots with no text on them.
    blank: Vec<bool>,
    /// The slot of `\begin{document}`; what is before it is the preamble.
    body: usize,
    bibliography: Option<usize>,
    float_depth: usize,
}

static INCLUDE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\(?:input|include)\s*\{([^{}]+)\}").unwrap());
static FLOAT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\\(begin|end)\{(?:figure|table|algorithm|wrapfigure|wraptable|sidewaystable|longtable)\*?\}",
    )
    .unwrap()
});

/// What a file's includes are resolved against and checked with.
struct Reading<'a> {
    root: PathBuf,
    inputs: &'a Inputs,
    /// The names SyncTeX recorded, by file name: most are the TeX
    /// installation's, and only a name the source asks for is resolved.
    recorded: HashMap<&'a std::ffi::OsStr, Vec<&'a str>>,
    seen: HashSet<PathBuf>,
    compiled: &'a HashMap<String, String>,
}

impl Reading<'_> {
    /// The file `\input{name}` read: beside the document, where TeX runs, or
    /// at the project root, which a build also searches. A file TeX did not
    /// read (skipped by `\includeonly` or a conditional) has no place in the
    /// order.
    fn resolve(&self, name: &str) -> Option<PathBuf> {
        let mut name = PathBuf::from(name.trim().trim_matches('"'));
        if name.extension().is_none() {
            name.set_extension("tex");
        }
        let found = [&self.inputs.folder, &self.root]
            .into_iter()
            .find_map(|folder| folder.join(&name).canonicalize().ok())?;
        let recorded = self.recorded.get(found.file_name()?)?;
        recorded
            .iter()
            .any(|name| self.inputs.path(name).canonicalize().is_ok_and(|path| path == found))
            .then_some(found)
    }
}

impl Source {
    fn read(
        root: &Path, document: &Path, inputs: &Inputs, synctex: &str,
        compiled: &HashMap<String, String>,
    ) -> Option<Self> {
        let mut recorded: HashMap<_, Vec<_>> = HashMap::new();
        for name in input_names(synctex) {
            if let Some(file) = Path::new(name).file_name() {
                recorded.entry(file).or_default().push(name);
            }
        }
        let root = root.canonicalize().ok()?;
        let mut reading = Reading { root, inputs, recorded, seen: HashSet::new(), compiled };
        let mut source = Self::default();
        source.open(&mut reading, document.canonicalize().ok()?);
        (!source.slots.is_empty()).then_some(source)
    }

    /// Append `file`'s lines, and behind each `\input` line the lines it
    /// reads. A file read twice keeps its first place, which also ends a loop.
    fn open(&mut self, reading: &mut Reading, file: PathBuf) {
        let Ok(relative) = file.strip_prefix(&reading.root) else { return };
        let relative = relative.to_string_lossy().replace('\\', "/");
        if !reading.seen.insert(file.clone()) {
            return;
        }
        let text = match reading.compiled.get(&relative) {
            Some(text) => text.clone(),
            None => {
                let Ok(bytes) = std::fs::read(&file) else { return };
                String::from_utf8_lossy(&bytes).into_owned()
            }
        };
        let index = self.file(relative);
        self.canonical.push(file);
        for (number, text) in text.lines().enumerate() {
            let (floating, includes) = self.scan(self.slots.len(), text);
            let slot = self.line(index, number, floating, strip_comment(text).trim().is_empty());
            for name in includes {
                if let Some(included) = reading.resolve(&name) {
                    self.open(reading, included);
                }
            }
            self.close(slot);
        }
        // Behind the files it reads, which took their places above.
        self.texts[index] = text;
    }

    /// [`Self::open`] for files a typesetter has read already.
    fn take(&mut self, files: &[TypesetFile], at: usize, order: &mut [Option<usize>]) {
        let Some(file) = files.get(at) else { return };
        if order[at].is_some() {
            return;
        }
        let index = self.file(file.path.clone());
        order[at] = Some(index);
        let mut includes = file.includes.iter().peekable();
        for (number, _) in file.text.lines().enumerate() {
            // No mark is on a line that sets nothing, and the typesetter
            // leaves floats out itself.
            let slot = self.line(index, number, false, false);
            while let Some(&(_, included)) = includes.next_if(|(line, _)| *line == number) {
                self.take(files, included, order);
            }
            self.close(slot);
        }
        self.texts[index] = file.text.clone();
    }

    /// A file's place among the files; its lines follow.
    fn file(&mut self, path: String) -> usize {
        self.paths.push(path);
        self.lines.push(Vec::new());
        self.texts.push(String::new());
        self.paths.len() - 1
    }

    /// The next slot: line `number` (0-based) of the file `index`.
    fn line(&mut self, index: usize, number: usize, floating: bool, blank: bool) -> usize {
        let slot = self.slots.len();
        self.slots.push(Slot { file: index, line: number as u32 + 1, width: 1 });
        self.lines[index].push(slot);
        self.floating.push(floating);
        self.blank.push(blank);
        slot
    }

    /// Everything the line at `slot` reads has its place.
    fn close(&mut self, slot: usize) {
        self.slots[slot].width = self.slots.len() - slot;
    }

    /// Read one line: whether it is part of a float, and what it includes.
    fn scan(&mut self, slot: usize, text: &str) -> (bool, Vec<String>) {
        let text = strip_comment(text);
        let mut floating = self.float_depth > 0;
        for found in FLOAT.captures_iter(text) {
            if &found[1] == "begin" {
                self.float_depth += 1;
                floating = true;
            } else {
                self.float_depth = self.float_depth.saturating_sub(1);
            }
        }
        if self.body == 0 && text.contains("\\begin{document}") {
            self.body = slot;
        }
        if self.bibliography.is_none()
            && (text.contains("\\bibliography{") || text.contains("\\printbibliography"))
        {
            self.bibliography = Some(slot);
        }
        let includes = INCLUDE.captures_iter(text).map(|found| found[1].to_string()).collect();
        (floating, includes)
    }

    fn file_at(&self, path: &Path) -> Option<usize> {
        // Most inputs are the TeX installation's: only a name the source has
        // is resolved.
        let name = path.file_name()?;
        if !self.canonical.iter().any(|known| known.file_name() == Some(name)) {
            return None;
        }
        let path = path.canonicalize().ok()?;
        self.canonical.iter().position(|known| *known == path)
    }
}

/// What a SyncTeX input stands for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Recorded {
    File(usize),
    Bibliography(usize),
}

/// Records at one height of one file: a typeset line of the PDF, holding the
/// slots `first..=last`.
struct Row {
    page: u32,
    y: f64,
    input: Recorded,
    first: usize,
    last: usize,
    left: f64,
    right: f64,
}

/// Records within this many PDF points of a row's first are on its line.
const SAME_LINE: f64 = 2.0;

/// The body's typeset lines, floats left out, in the order TeX shipped them.
fn rows(points: &[records::Point<Recorded>], source: &Source) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for point in points {
        let slot = match point.input {
            Recorded::File(file) => {
                let Some(&slot) = source.lines[file].get(point.line as usize - 1) else { continue };
                // TeX breaks a paragraph into lines only once it reads the
                // blank line that ends it, and records each line's right edge
                // there. Counted, they would drag every line of the paragraph
                // towards its end.
                if source.blank[slot] {
                    continue;
                }
                slot
            }
            Recorded::Bibliography(slot) => slot,
        };
        match rows.last_mut() {
            Some(row)
                if row.page == point.page
                    && row.input == point.input
                    && (row.y - point.y).abs() < SAME_LINE =>
            {
                row.first = row.first.min(slot);
                row.last = row.last.max(slot);
                row.left = row.left.min(point.x);
                row.right = row.right.max(point.x);
            }
            _ => rows.push(Row {
                page: point.page,
                y: point.y,
                input: point.input,
                first: slot,
                last: slot,
                left: point.x,
                right: point.x,
            }),
        }
    }
    // A row with no extent is a stray mark, not a line of text.
    rows.retain(|row| {
        row.right > row.left && !source.floating[row.first] && row.first >= source.body
    });
    rows
}

/// The longest run of rows whose source never goes back: what it leaves out
/// (headers, footers, footnotes, moved text) is out of reading order.
fn longest_non_decreasing(rows: Vec<Row>) -> Vec<Row> {
    // `ends[n]` is the row ending the best run of n + 1 rows seen so far.
    let mut ends: Vec<usize> = Vec::new();
    let mut previous = vec![None; rows.len()];
    for (index, row) in rows.iter().enumerate() {
        let length = ends.partition_point(|&end| rows[end].first <= row.first);
        previous[index] = length.checked_sub(1).map(|shorter| ends[shorter]);
        if length == ends.len() {
            ends.push(index);
        } else {
            ends[length] = index;
        }
    }
    let mut kept = vec![false; rows.len()];
    let mut next = ends.last().copied();
    while let Some(index) = next {
        kept[index] = true;
        next = previous[index];
    }
    rows.into_iter().zip(kept).filter_map(|(row, kept)| kept.then_some(row)).collect()
}

/// A rise this large between two lines in reading order is a new column.
const COLUMN_BREAK: f64 = 40.0;
/// What a column's height adds to the distance between its first and last
/// baselines: about one line.
const LINE_HEIGHT: f64 = 12.0;

/// On a page with several columns, turn each row's height into progress down
/// the whole page, every column taking a share in proportion to its length.
/// Otherwise the PDF would have to run back up for each new column.
fn read_columns_in_turn(rows: &mut [Row]) {
    for page in rows.chunk_by_mut(|a, b| a.page == b.page) {
        let mut columns = vec![0];
        columns.extend((1..page.len()).filter(|&at| page[at].y < page[at - 1].y - COLUMN_BREAK));
        if columns.len() == 1 {
            continue;
        }
        columns.push(page.len());
        let top = page.iter().map(|row| row.y).fold(f64::INFINITY, f64::min);
        let bottom = page.iter().map(|row| row.y).fold(f64::NEG_INFINITY, f64::max);
        let spans: Vec<(usize, usize, f64, f64)> = columns
            .windows(2)
            .map(|column| {
                let (from, to) = (column[0], column[1]);
                let start = page[from].y;
                (from, to, start, (page[to - 1].y - start).max(1.0) + LINE_HEIGHT)
            })
            .collect();
        let total: f64 = spans.iter().map(|span| span.3).sum();
        let mut before = 0.0;
        for (from, to, start, length) in spans {
            for row in &mut page[from..to] {
                // A column's rows may climb above its first in small steps,
                // which would put them off the page.
                let through = ((before + row.y - start) / total).clamp(0.0, 1.0);
                row.y = top + through * (bottom - top);
            }
            before += length;
        }
    }
}

fn anchors(rows: &[Row], body: usize, slots: usize, pages: u32) -> Vec<Anchor> {
    let top = PdfPlace { page: 1, y: 0.0 };
    // The preamble typesets nothing: all of it is the top of the first page.
    let mut anchors = vec![Anchor { at: 0.0, place: top }];
    if body > 0 {
        anchors.push(Anchor { at: body as f64, place: top });
    }
    let mut add = |at: f64, place: PdfPlace| {
        let last = anchors[anchors.len() - 1];
        let lower = (place.page, place.y) > (last.place.page, last.place.y);
        if at > last.at && at < slots as f64 && lower {
            anchors.push(Anchor { at, place });
        }
    };
    let mut rest = rows;
    while let Some(row) = rest.first() {
        // The typeset lines one source line alone fills share it evenly.
        let alone = rest
            .iter()
            .take_while(|next| next.first == row.first && next.last == row.first)
            .count();
        for (index, part) in rest[..alone].iter().enumerate() {
            let at = row.first as f64 + (index as f64 + 0.5) / alone as f64;
            add(at, PdfPlace { page: part.page, y: part.y });
        }
        if alone == 0 {
            // Several source lines in one typeset line: the middle of them.
            add((row.first + row.last + 1) as f64 / 2.0, PdfPlace { page: row.page, y: row.y });
        }
        rest = &rest[alone.max(1)..];
    }
    anchors.push(Anchor { at: slots as f64, place: PdfPlace { page: pages + 1, y: 0.0 } });
    anchors
}

#[cfg(test)]
mod tests;
