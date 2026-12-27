use super::*;
use crate::latex::{scroll_map, scroll_map_as_compiled};
use crate::test_support::TempDir;
use std::fs;

/// `research-env/seeds/sparse-routing` as latexmk compiled it (TeX Live 2026,
/// a grey box for its figure), its build folder renamed `/paper`; the second
/// build sets the same paper in two columns.
const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/synctex-sparse-routing");

const MAIN: &str = "main.tex";
const METHOD: &str = "sections/method.tex";
const EXPERIMENTS: &str = "sections/experiments.tex";
const APPENDIX: &str = "sections/appendix.tex";

/// The paper's lines in the order it reads them: each file's run of lines,
/// split where `main.tex` reads another.
const ORDER: [(&str, u32, u32); 7] = [
    (MAIN, 1, 55),
    (METHOD, 1, 53),
    (MAIN, 56, 56),
    (EXPERIMENTS, 1, 34),
    (MAIN, 57, 76),
    (APPENDIX, 1, 6),
    (MAIN, 77, 78),
];
/// `main.tex` lines that read a file, and how many lines that file has.
const INPUTS: [(u32, u32); 3] = [(55, 53), (56, 34), (76, 6)];

#[derive(Clone, Copy)]
enum Paper {
    OneColumn,
    TwoColumns,
}

struct Project {
    _temp: TempDir,
    root: PathBuf,
}

fn project(paper: Paper) -> Project {
    let temp = TempDir::new("scroll-map");
    let root = temp.join("paper");
    fs::create_dir_all(root.join("sections")).unwrap();
    let build = match paper {
        Paper::OneColumn => PathBuf::from(FIXTURE),
        Paper::TwoColumns => Path::new(FIXTURE).join("two-column"),
    };
    for name in [METHOD, EXPERIMENTS, APPENDIX] {
        fs::copy(Path::new(FIXTURE).join(name), root.join(name)).unwrap();
    }
    for name in [MAIN, "main.synctex.gz"] {
        fs::copy(build.join(name), root.join(name)).unwrap();
    }
    // Only its presence is read.
    fs::write(root.join("main.pdf"), "%PDF").unwrap();
    Project { _temp: temp, root }
}

fn map(paper: Paper) -> (ScrollMap, Vec<f64>) {
    let project = project(paper);
    let map = scroll_map(&project.root, Some(MAIN)).unwrap().expect("a table");
    // US Letter pages with a gap between them, as a preview stacks them.
    let mut edges: Vec<f64> = (0..map.pages()).map(|page| f64::from(page) * 802.0).collect();
    edges.push(f64::from(map.pages()) * 802.0 - 10.0);
    (map, edges)
}

/// A fixed-seed generator: the same places every run.
struct Places(u64);

impl Places {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// `count` places spread over `0..end`, in order, with both ends.
    fn sorted(&mut self, count: usize, end: f64) -> Vec<f64> {
        let mut places: Vec<f64> = (0..count).map(|_| self.unit() * end).collect();
        places.extend([0.0, end]);
        places.sort_by(f64::total_cmp);
        places
    }
}

/// Every line of the paper, in reading order.
fn lines() -> Vec<(&'static str, u32)> {
    ORDER
        .iter()
        .flat_map(|&(path, first, last)| (first..=last).map(move |line| (path, line)))
        .collect()
}

/// How far into the paper a source place is, in lines; an `\input` line's
/// fraction covers the file it reads.
fn progress(place: &SourcePlace) -> f64 {
    let index = lines().iter().position(|&at| at == (place.path.as_str(), place.line)).unwrap();
    let read = INPUTS.iter().find(|input| place.path == MAIN && input.0 == place.line);
    index as f64 + place.fraction * f64::from(1 + read.map_or(0, |input| input.1))
}

fn offset(place: PdfPlace, edges: &[f64]) -> f64 {
    edges[place.page as usize - 1] + place.y
}

fn at_offset(offset: f64, edges: &[f64]) -> PdfPlace {
    let page = edges[..edges.len() - 1].iter().rposition(|top| *top <= offset).unwrap();
    PdfPlace { page: page as u32 + 1, y: offset - edges[page] }
}

fn forward(map: &ScrollMap, edges: &[f64], path: &str, line: u32, fraction: f64) -> PdfPlace {
    map.pdf_place(path, line, fraction, edges).unwrap()
}

/// LATT-911's acceptance: with a fixed seed, neither side runs backwards as
/// the other advances.
#[test]
fn neither_side_ever_runs_backwards() {
    for paper in [Paper::OneColumn, Paper::TwoColumns] {
        let (map, edges) = map(paper);
        let lines = lines();
        let mut places = Places(0x9E37_79B9_7F4A_7C15);
        let mut last = 0.0;
        for at in places.sorted(4000, lines.len() as f64 - 1e-9) {
            let (path, line) = lines[at as usize];
            // An `\input` line's own fraction runs over its whole file, past
            // the lines that follow it here.
            let fraction = if path == MAIN && INPUTS.iter().any(|input| input.0 == line) {
                0.0
            } else {
                at.fract()
            };
            let there = offset(forward(&map, &edges, path, line, fraction), &edges);
            assert!(there >= last - 1e-9, "{path}:{line} went back from {last} to {there}");
            last = there;
        }
        for (input, _) in INPUTS {
            let mut last = 0.0;
            for fraction in places.sorted(500, 1.0) {
                let there = offset(forward(&map, &edges, MAIN, input, fraction), &edges);
                assert!(there >= last - 1e-9, "line {input} went back at {fraction}");
                last = there;
            }
        }
        let mut last = 0.0;
        for at in places.sorted(4000, edges[edges.len() - 1]) {
            let there = progress(&map.source_place(at_offset(at, &edges), &edges).unwrap());
            assert!(there >= last - 1e-9, "PDF offset {at} went back from {last} to {there}");
            last = there;
        }
    }
}

/// LATT-911's acceptance: with a fixed seed, converting there and back comes
/// to the same place.
#[test]
fn there_and_back_is_the_same_place() {
    for paper in [Paper::OneColumn, Paper::TwoColumns] {
        let (map, edges) = map(paper);
        let mut places = Places(0x2545_F491_4F6C_DD1D);
        for at in places.sorted(4000, edges[edges.len() - 1]) {
            let source = map.source_place(at_offset(at, &edges), &edges).unwrap();
            let back = forward(&map, &edges, &source.path, source.line, source.fraction);
            assert!((offset(back, &edges) - at).abs() < 1e-6, "{at} came back as {back:?}");
        }
        // The preamble (`main.tex` to line 33) is all one place, and an
        // `\input` line answers with the lines of its file.
        let body = lines()
            .into_iter()
            .filter(|&(path, line)| {
                path != MAIN || (line > 33 && !INPUTS.iter().any(|input| input.0 == line))
            })
            .collect::<Vec<_>>();
        for _ in 0..4000 {
            let (path, line) = body[(places.unit() * body.len() as f64) as usize];
            let fraction = 0.001 + 0.998 * places.unit();
            let there = forward(&map, &edges, path, line, fraction);
            let back = map.source_place(there, &edges).unwrap();
            assert_eq!((back.path.as_str(), back.line), (path, line), "via {there:?}");
            assert!((back.fraction - fraction).abs() < 1e-6, "{path}:{line} {fraction} {back:?}");
        }
    }
}

/// Where the one-column PDF prints things, read from it with `pdftotext
/// -bbox-layout`: each source line lands on the page and in the band of
/// heights where its text is.
#[test]
fn source_lines_land_where_the_pdf_prints_them() {
    let (map, edges) = map(Paper::OneColumn);
    for (path, line, fraction, page, band) in [
        // The preamble is the top of page 1.
        (MAIN, 1, 0.0, 1, 0.0..=0.0),
        (MAIN, 20, 0.7, 1, 0.0..=0.0),
        // "In each case the router must avoid", in the introduction.
        (MAIN, 46, 0.5, 1, 380.0..=470.0),
        // The `\input` of the method walks it from its heading on page 1 to
        // its end on page 2, the experiments' walks on to the foot of page 2.
        (MAIN, 55, 0.0, 1, 470.0..=525.0),
        (MAIN, 55, 0.999, 2, 480.0..=575.0),
        (MAIN, 56, 0.999, 2, 690.0..=792.0),
        // "The idea of combining specialised experts".
        (MAIN, 61, 0.5, 3, 188.0..=213.0),
        // The bibliography's line walks the reference list, from under its
        // heading to above the appendix.
        (MAIN, 73, 0.05, 3, 340.0..=420.0),
        (MAIN, 73, 0.95, 3, 560.0..=632.0),
    ] {
        let there = forward(&map, &edges, path, line, fraction);
        assert!(
            there.page == page && band.contains(&there.y),
            "{path}:{line} at {fraction} is {there:?}, not page {page} {band:?}"
        );
    }
}

#[test]
fn pdf_places_answer_with_the_source_printed_there() {
    let (map, edges) = map(Paper::OneColumn);
    for (page, y, path, lines) in [
        (1, 0.0, MAIN, 1..=1),
        // "The bound holds for any input".
        (2, 503.0, METHOD, 47..=47),
        // The first line of "We compare the balanced router": a paragraph's
        // lines answer with their own source lines, not the blank one after.
        (2, 598.0, EXPERIMENTS, 4..=4),
        // The footnote, recorded on line 4, is out of reading order: the foot
        // of the page answers with the text read last on it.
        (2, 718.0, EXPERIMENTS, 15..=34),
        // In the middle of the reference list.
        (3, 480.0, MAIN, 73..=73),
        // "The capacity rule of section 2", in the appendix.
        (3, 653.0, APPENDIX, 3..=4),
    ] {
        let source = map.source_place(PdfPlace { page, y }, &edges).unwrap();
        assert!(
            source.path == path && lines.contains(&source.line),
            "page {page} at {y} is {source:?}, not {path} {lines:?}"
        );
    }
}

#[test]
fn a_second_column_is_read_after_the_first_down_one_page() {
    let (map, edges) = map(Paper::TwoColumns);
    // Page 1 prints "In each case the router" low in the left column and
    // "Each expert is a two-layer network" higher up in the right one.
    let left = forward(&map, &edges, MAIN, 46, 0.5);
    let right = forward(&map, &edges, METHOD, 15, 0.5);
    assert_eq!((left.page, right.page), (1, 1));
    assert!(right.y > left.y + 20.0, "left {left:?}, right {right:?}");
    // Each column takes its length's share of the page: the right one starts
    // at 348 under a float and is read from just past halfway down, so that
    // line, printed at 440, is some 550 points of progress.
    assert!((520.0..=600.0).contains(&right.y), "right {right:?}");
}

/// Page 2 of the two-column paper prints the reference list in its right
/// column, while headers, footers and floats carry lines out of order.
#[test]
fn rows_out_of_reading_order_do_not_push_out_the_text_after_them() {
    let (map, edges) = map(Paper::TwoColumns);
    let references = forward(&map, &edges, MAIN, 73, 0.5);
    assert!(references.page == 2 && (420.0..=640.0).contains(&references.y), "{references:?}");
}

#[test]
fn says_there_is_no_table_without_a_pdf_or_synctex_data() {
    for missing in ["main.pdf", "main.synctex.gz"] {
        let project = project(Paper::OneColumn);
        fs::remove_file(project.root.join(missing)).unwrap();
        assert!(scroll_map(&project.root, Some(MAIN)).unwrap().is_none(), "without {missing}");
    }
    let project = project(Paper::OneColumn);
    assert!(scroll_map(&project.root, Some("../main.tex")).is_err());
}

/// The task's acceptance: edits not yet compiled are carried. The table is
/// built over the text the compile read, whatever the file holds by now.
#[test]
fn a_table_built_over_the_compiled_text_ignores_typing_since() {
    let project = project(Paper::OneColumn);
    let (before, edges) = map(Paper::OneColumn);
    let compiled = fs::read_to_string(project.root.join(METHOD)).unwrap();
    fs::write(project.root.join(METHOD), format!("Typed since.\n\n{compiled}")).unwrap();
    let texts = std::collections::HashMap::from([(METHOD.to_string(), compiled.clone())]);
    let kept = scroll_map_as_compiled(&project.root, Some(MAIN), &texts).unwrap().expect("a table");
    assert_eq!(kept.text(METHOD), Some(compiled.as_str()));
    for line in 1..=53 {
        assert_eq!(
            kept.pdf_place(METHOD, line, 0.5, &edges),
            before.pdf_place(METHOD, line, 0.5, &edges),
            "line {line}"
        );
    }
}

#[test]
fn a_line_the_document_does_not_read_has_no_place() {
    let (map, edges) = map(Paper::OneColumn);
    assert_eq!(map.pdf_place("sections/unused.tex", 1, 0.0, &edges), None);
    assert_eq!(map.pdf_place(MAIN, 79, 0.0, &edges), None);
    assert_eq!(map.pdf_place(MAIN, 0, 0.0, &edges), None);
}
