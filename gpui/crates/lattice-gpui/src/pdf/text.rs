//! A page's text as PDFium reads it, and the reader's selection in it.
//!
//! The Tauri app selects through PDF.js's text layer and works around the
//! browser's DOM-order selection (`src/pdf/pdf-text-layer-selection.ts`):
//! a drag selects the glyphs between where it started and where the pointer
//! is, in reading order, never the whole page; the highlight is drawn from
//! the glyphs' boxes in the editor's selection blue at 35%
//! (`selection_shape.rs`); and what is
//! copied reads each line end as a space, joining a word hyphenated across
//! one. Here the glyphs are PDFium's characters with their boxes, so the
//! same rules are plain arithmetic.

use std::ops::Range;

/// One character on a page: its box in PDF points from the page's top-left
/// corner (`x0, y0` its top-left, `x1, y1` its bottom-right), its height held
/// to its baseline (`engine/text_read.rs`). A character
/// PDFium generated (a space between words, a line end) may have no box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextChar {
    pub ch: char,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    /// Its font size as set on the page, in points.
    pub size: f32,
    /// Where its baseline is, in points from the page's top.
    pub base: f32,
    pub generated: bool,
}

impl TextChar {
    fn has_box(&self) -> bool {
        self.x1 > self.x0 && self.y1 > self.y0
    }

    fn center_y(&self) -> f32 {
        (self.y0 + self.y1) / 2.
    }
}

/// Where a link on a page leads.
#[derive(Clone, Debug, PartialEq)]
pub enum LinkTarget {
    /// A place in this PDF: a page (0-based) and, when the link names it, the
    /// point to bring to the top of the view, in PDF points from the page's
    /// top-left corner.
    Page {
        page: usize,
        x: Option<f32>,
        y: Option<f32>,
    },
    /// A web address, opened in the browser.
    Uri(String),
}

/// Whether a link's address may be opened: http, https, mailto and tel, the
/// Tauri app's opener scope (`opener:allow-default-urls`). Anything else (a
/// file, an app's own scheme) would launch whatever handles it.
pub fn openable_uri(uri: &str) -> bool {
    ["http://", "https://", "mailto:", "tel:"]
        .iter()
        .any(|scheme| {
            uri.get(..scheme.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
        })
}

/// A link's box on its page, in PDF points from the top-left corner.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub target: LinkTarget,
    /// The named destination it goes to, as the file names it
    /// (`cite.knuth1984`); `None` for a link to a page or a web address.
    pub name: Option<String>,
}

impl Link {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1
    }
}

/// A page's characters, in PDFium's reading order, and its links.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageText {
    pub chars: Vec<TextChar>,
    pub links: Vec<Link>,
}

/// A position between two characters of a page: before `chars[index]`.
pub type Caret = usize;

/// Lines whose distances up or down from a point differ by no more than
/// this many points are as near as each other.
const SAME_HEIGHT: f32 = 0.5;

/// How far `value` lies outside `low..=high`.
fn gap(value: f32, low: f32, high: f32) -> f32 {
    if value < low {
        low - value
    } else if value > high {
        value - high
    } else {
        0.
    }
}

/// The box around a line's glyphs.
struct Bounds {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Bounds {
    /// `None` when none of `chars` has a box.
    fn of(chars: &[TextChar]) -> Option<Self> {
        chars
            .iter()
            .filter(|ch| ch.has_box())
            .fold(None, |bounds: Option<Self>, ch| {
                Some(match bounds {
                    None => Self {
                        left: ch.x0,
                        top: ch.y0,
                        right: ch.x1,
                        bottom: ch.y1,
                    },
                    Some(bounds) => Self {
                        left: bounds.left.min(ch.x0),
                        top: bounds.top.min(ch.y0),
                        right: bounds.right.max(ch.x1),
                        bottom: bounds.bottom.max(ch.y1),
                    },
                })
            })
    }

    fn dx(&self, x: f32) -> f32 {
        gap(x, self.left, self.right)
    }

    fn dy(&self, y: f32) -> f32 {
        gap(y, self.top, self.bottom)
    }

    /// How far `y` is from the box's middle height.
    fn off_centre(&self, y: f32) -> f32 {
        (y - (self.top + self.bottom) / 2.).abs()
    }
}

impl PageText {
    /// The line each character is on: characters that follow one another
    /// and overlap vertically share one. A generated character joins the
    /// line before it.
    pub fn lines(&self) -> Vec<Range<usize>> {
        let mut lines = Vec::new();
        let mut start = 0;
        let mut band: Option<(f32, f32)> = None;
        for (ix, ch) in self.chars.iter().enumerate() {
            if !ch.has_box() {
                continue;
            }
            match band {
                Some((top, bottom)) if ch.center_y() >= top && ch.center_y() <= bottom => {
                    band = Some((top.min(ch.y0), bottom.max(ch.y1)));
                }
                Some(_) => {
                    lines.push(start..ix);
                    start = ix;
                    band = Some((ch.y0, ch.y1));
                }
                None => band = Some((ch.y0, ch.y1)),
            }
        }
        if start < self.chars.len() {
            lines.push(start..self.chars.len());
        }
        lines
    }

    /// The caret nearest the point (`x`, `y`), in PDF points: on the line
    /// under it (or the nearest line of its column), before or after the
    /// character under it by which half of it the point is in. `None` on a
    /// page with no text.
    pub fn caret_at(&self, x: f32, y: f32) -> Option<Caret> {
        let lines: Vec<(Range<usize>, Bounds)> = self
            .lines()
            .into_iter()
            .filter_map(|line| {
                let bounds = Bounds::of(&self.chars[line.clone()])?;
                Some((line, bounds))
            })
            .collect();
        // A two-column page has lines at the same heights in both columns,
        // and PDFium reads the whole left column before the right one, so a
        // line chosen by height alone would be the left column's and a
        // press on the right column would select nothing. The line is
        // chosen in the point's own column: the lines beside the nearest
        // one spanning `x` across, which a short line ending a paragraph
        // still is.
        let column = lines
            .iter()
            .filter(|(_, bounds)| bounds.dx(x) == 0.)
            .min_by(|(_, a), (_, b)| a.dy(y).total_cmp(&b.dy(y)))
            .map(|(_, bounds)| (bounds.left, bounds.right));
        let mut nearest: Option<&(Range<usize>, Bounds)> = None;
        for line in &lines {
            let bounds = &line.1;
            if column.is_some_and(|(left, right)| bounds.right < left || bounds.left > right) {
                continue;
            }
            // The Tauri app's rule (`src/pdf/pdf-glyph-caret.ts`): of lines
            // as near up or down, the one nearer across. Where two boxes
            // overlap and both hold the point, the one it is deeper in.
            let nearer = nearest.is_none_or(|(_, best)| {
                let (dy, best_dy) = (bounds.dy(y), best.dy(y));
                dy < best_dy - SAME_HEIGHT
                    || ((dy - best_dy).abs() <= SAME_HEIGHT
                        && (bounds.dx(x), bounds.off_centre(y)) < (best.dx(x), best.off_centre(y)))
            });
            if nearer {
                nearest = Some(line);
            }
        }
        let (line, _) = nearest?;
        let mut best: Option<((f32, f32), Caret)> = None;
        for ix in line.clone() {
            let ch = &self.chars[ix];
            if !ch.has_box() {
                continue;
            }
            let caret = if x < (ch.x0 + ch.x1) / 2. { ix } else { ix + 1 };
            // Up and down counts too: a formula's row is one line, its
            // numerator over its denominator.
            let away = (
                gap(x, ch.x0, ch.x1) + gap(y, ch.y0, ch.y1),
                (y - ch.center_y()).abs(),
            );
            if best.is_none_or(|(nearest, _)| away < nearest) {
                best = Some((away, caret));
            }
        }
        best.map(|(_, caret)| caret)
    }

    /// The boxes that mark the characters in `range` as a Find hit or a
    /// note on this page (the selection is painted as `selection_shape`):
    /// one box per line, from its first to its last selected glyph,
    /// as tall as the line.
    pub fn highlight(&self, range: Range<usize>) -> Vec<[f32; 4]> {
        let mut boxes = Vec::new();
        for line in self.lines() {
            let start = line.start.max(range.start);
            let end = line.end.min(range.end);
            if start >= end {
                continue;
            }
            let (top, bottom) = self.chars[line.clone()]
                .iter()
                .filter(|ch| ch.has_box())
                .fold((f32::MAX, f32::MIN), |(top, bottom), ch| {
                    (top.min(ch.y0), bottom.max(ch.y1))
                });
            let (left, right) = self.chars[start..end]
                .iter()
                .filter(|ch| ch.has_box())
                .fold((f32::MAX, f32::MIN), |(left, right), ch| {
                    (left.min(ch.x0), right.max(ch.x1))
                });
            if left < right && top < bottom {
                boxes.push([left, top, right, bottom]);
            }
        }
        boxes
    }

    /// The characters in `range` as they are copied: a line end is a line
    /// end until the text is joined (`copied`).
    pub fn raw_text(&self, range: Range<usize>) -> String {
        let lines = self.lines();
        let mut text = String::new();
        for (ix, ch) in self.chars[range.clone()].iter().enumerate() {
            let ix = range.start + ix;
            match ch.ch {
                '\r' | '\n' => {
                    if !text.ends_with('\n') {
                        text.push('\n');
                    }
                }
                ch => text.push(ch),
            }
            // A line that ends without a generated line end still ends.
            if lines
                .iter()
                .any(|line| line.end == ix + 1 && line.end < range.end)
                && !text.ends_with('\n')
                && !matches!(
                    self.chars.get(ix + 1).map(|next| next.ch),
                    Some('\r' | '\n')
                )
            {
                text.push('\n');
            }
        }
        text
    }
}

/// What a selection copies (`textFromRange` then `normalizePdfSelection`):
/// a hyphen ending a line joins the word across it, then every run of
/// spaces and line ends is one space, trimmed. PDFium reads a hyphen that
/// ends a line as U+0002; one whose line end is not selected is a hyphen.
pub fn copied(raw: &str) -> String {
    let mut joined = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '-' || ch == '\u{2}' {
            // `-[\t ]*\n\s*` is dropped.
            let rest: String = chars.clone().collect();
            let trimmed = rest.trim_start_matches([' ', '\t']);
            if let Some(after) = trimmed.strip_prefix('\n') {
                let after = after.trim_start();
                let skip = rest.chars().count() - after.chars().count();
                for _ in 0..skip {
                    chars.next();
                }
                continue;
            }
        }
        joined.push(match ch {
            '\u{a0}' => ' ',
            '\u{2}' => '-',
            ch => ch,
        });
    }
    joined.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A selection across pages: from the caret where the drag started to the
/// one under the pointer, in reading order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: (usize, Caret),
    pub focus: (usize, Caret),
}

impl Selection {
    /// Its start and end, in reading order.
    pub fn ordered(&self) -> ((usize, Caret), (usize, Caret)) {
        if self.anchor <= self.focus {
            (self.anchor, self.focus)
        } else {
            (self.focus, self.anchor)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.focus
    }

    /// The characters it covers on `page`, which has `len` of them.
    pub fn range_on(&self, page: usize, len: usize) -> Option<Range<usize>> {
        let ((start_page, start), (end_page, end)) = self.ordered();
        if page < start_page || page > end_page {
            return None;
        }
        let from = if page == start_page {
            start.min(len)
        } else {
            0
        };
        let to = if page == end_page { end.min(len) } else { len };
        (from < to).then_some(from..to)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn only_web_mail_and_phone_links_open() {
        for uri in [
            "https://arxiv.org/abs/1706.03762",
            "HTTP://example.com",
            "mailto:someone@example.com",
            "tel:+15551234567",
        ] {
            assert!(openable_uri(uri), "{uri}");
        }
        for uri in [
            "file:///Applications/Utilities/Terminal.app",
            "javascript:alert(1)",
            "x-apple-systempreferences:com.apple.preference.security",
            "httpx://example.com",
            "",
        ] {
            assert!(!openable_uri(uri), "{uri}");
        }
    }

    /// A page of `lines`, each 10pt tall, glyphs 5pt wide, a generated line
    /// end after each line but the last.
    pub fn page(lines: &[&str]) -> PageText {
        let mut chars = Vec::new();
        for (row, line) in lines.iter().enumerate() {
            let y0 = 100. + row as f32 * 14.;
            for (col, ch) in line.chars().enumerate() {
                let x0 = 72. + col as f32 * 5.;
                chars.push(TextChar {
                    ch,
                    x0,
                    y0,
                    x1: x0 + 5.,
                    y1: y0 + 10.,
                    size: 10.,
                    base: y0 + 8.,
                    generated: false,
                });
            }
            if row + 1 < lines.len() {
                for ch in ['\r', '\n'] {
                    chars.push(TextChar {
                        ch,
                        x0: 0.,
                        y0: 0.,
                        x1: 0.,
                        y1: 0.,
                        size: 0.,
                        base: 0.,
                        generated: true,
                    });
                }
            }
        }
        PageText {
            chars,
            links: Vec::new(),
        }
    }

    #[test]
    fn lines_follow_the_glyphs_vertical_bands() {
        let text = page(&["first line", "second"]);
        let lines = text.lines();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], 0..12);
        assert_eq!(lines[1], 12..18);
    }

    #[test]
    fn a_point_finds_the_caret_on_the_nearest_line() {
        let text = page(&["abcdef", "ghijkl"]);
        // Inside "c", in its left half: before it.
        assert_eq!(text.caret_at(72. + 2. * 5. + 1., 105.), Some(2));
        // Its right half: after it.
        assert_eq!(text.caret_at(72. + 2. * 5. + 4., 105.), Some(3));
        // Past the end of the second line, below it: after its last glyph.
        assert_eq!(text.caret_at(400., 200.), Some(14));
        // Above the text: the first line.
        assert_eq!(text.caret_at(60., 10.), Some(0));
    }

    /// A Letter page set as pdfTeX sets LaTeX's two-column article: columns
    /// 229.7pt wide and 10pt apart from 72pt in, 10pt type on baselines
    /// 12pt apart from the same height in both, the whole left column drawn
    /// before the right one; an empty line is a line's height of space.
    /// Read by PDFium.
    fn two_columns(left: &[&str], right: &[&str]) -> PageText {
        let mut content = String::from("BT /F1 10 Tf 12 TL\n");
        for (x, lines) in [(72., left), (311.7, right)] {
            content.push_str(&format!("1 0 0 1 {x} 710 Tm\n"));
            for line in lines {
                if !line.is_empty() {
                    content.push_str(&format!("({line}) Tj "));
                }
                content.push_str("T*\n");
            }
        }
        content.push_str("ET");
        read(&content)
    }

    /// A Letter page drawing `content`, read by PDFium. `F1` is Helvetica;
    /// `F3` is Helvetica whose `g` stands for math italic γ, outside the
    /// Basic Multilingual Plane, as TeX's Unicode maps do; `F2` declares the descent of the CMSY10 some papers embed, -960 units
    /// where the glyphs reach 194.
    fn read(content: &str) -> PageText {
        let widths = ["778"; 95].join(" ");
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R /F2 5 0 R /F3 8 0 R >> >> /Contents 7 0 R >>".to_string(),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
            format!("<< /Type /Font /Subtype /Type1 /BaseFont /CMSY10 /FirstChar 32 /LastChar 126 /Widths [{widths}] /Encoding /WinAnsiEncoding /FontDescriptor 6 0 R >>"),
            "<< /Type /FontDescriptor /FontName /CMSY10 /Flags 4 /FontBBox [-29 -960 1116 775] /ItalicAngle 0 /Ascent 40 /Descent -960 /CapHeight 683 /StemV 40 >>".to_string(),
            format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len() + 1
            ),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /ToUnicode 9 0 R >>".to_string(),
            format!("<< /Length {} >>\nstream\n{MATH_GAMMA}\nendstream", MATH_GAMMA.len() + 1),
        ];
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (ix, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend(format!("{} 0 obj\n{object}\nendobj\n", ix + 1).bytes());
        }
        let xref = pdf.len();
        pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
        for offset in offsets {
            pdf.extend(format!("{offset:010} 00000 n \n").bytes());
        }
        pdf.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .bytes(),
        );
        let engine = crate::pdf::engine::tests::engine();
        let doc = engine.new_document();
        let info = futures::executor::block_on(engine.open(doc, pdf))
            .unwrap()
            .unwrap();
        let text = futures::executor::block_on(engine.text(doc, info.generation, 0))
            .unwrap()
            .unwrap();
        engine.close(doc);
        (*text).clone()
    }

    const MATH_GAMMA: &str = "/CIDInit /ProcSet findresource begin 12 dict begin begincmap \
        /CMapName /Math def /CMapType 2 def 1 begincodespacerange <00> <FF> endcodespacerange \
        1 beginbfchar <67> <D835DEFE> endbfchar endcmap \
        CMapName currentdict /CMap defineresource pop end end";

    // PDFium hands a letter outside the Basic Multilingual Plane over as two
    // UTF-16 halves. The bug it guards: both were dropped, so copying, Find
    // and notes lost every such γ.
    #[test]
    fn a_math_letter_is_read_found_and_copied() {
        let text = read(
            "BT /F1 10 Tf 72 710 Td (the gain ) Tj /F3 10 Tf (g) Tj /F1 10 Tf ( is high) Tj ET",
        );
        let (index, gamma) = find(&text, "\u{1d6fe}");
        assert!(gamma.x1 > gamma.x0 && gamma.y1 > gamma.y0, "{gamma:?}");
        assert_eq!(
            copied(&text.raw_text(0..text.chars.len())),
            "the gain \u{1d6fe} is high"
        );
        let found = crate::pdf::find::find_in_page(&text, "gain \u{3b3} is", Default::default());
        assert_eq!(found.len(), 1);
        assert!(found[0].contains(&index));
    }

    /// The first character of `word`'s first match on the page, and its
    /// index.
    fn find(text: &PageText, word: &str) -> (usize, TextChar) {
        let read: String = text.chars.iter().map(|ch| ch.ch).collect();
        let byte = read
            .find(word)
            .unwrap_or_else(|| panic!("{word:?} not in {read:?}"));
        let index = read[..byte].chars().count();
        (index, text.chars[index])
    }

    // A press at the top of a two-column page's right column, level with
    // the left column's first line, lands between the right column's
    // glyphs. The bug it guards: a line chosen by height alone is the left
    // column's, so a drag there selects nothing.
    #[test]
    fn a_press_on_the_right_column_lands_in_it() {
        let text = two_columns(
            &["Alpha bravo charlie delta", "Echo foxtrot golf hotel"],
            &["India juliet kilo lima", "mike.", "November oscar papa"],
        );
        // In the left half of the "k" of "kilo": before it.
        let (kilo, k) = find(&text, "kilo");
        assert_eq!(text.caret_at(k.x0 + 1., (k.y0 + k.y1) / 2.), Some(kilo));
        // Past the end of the short line ending a paragraph, level with the
        // left column's second line: after "mike.".
        let (mike, m) = find(&text, "mike.");
        assert_eq!(
            text.caret_at(390., (m.y0 + m.y1) / 2.),
            Some(mike + "mike.".len())
        );
    }

    // Just under a line of the right column, in the space a display
    // equation or a heading leaves below it, level with a line of the left
    // column: the caret stays on the right column's line, so a drag down
    // that column does not jump into the other one.
    #[test]
    fn under_a_right_column_line_the_caret_stays_in_that_column() {
        let text = two_columns(
            &[
                "Alpha bravo charlie delta",
                "Echo foxtrot golf hotel",
                "Quebec romeo sierra tango",
            ],
            &["India juliet kilo lima", "", "November oscar papa"],
        );
        let (kilo, k) = find(&text, "kilo");
        assert_eq!(text.caret_at(k.x0 + 1., k.y1 + 2.), Some(kilo));
    }

    // The wrong-line bug: a symbol from a font that declares a deep descent
    // made its line's boxes cover the line below, so a press there, straight
    // under the symbol, selected the line above.
    #[test]
    fn a_press_under_a_deep_symbol_lands_on_its_own_line() {
        let text = read(
            "BT /F1 10 Tf 72 710 Td (we write x ) Tj /F2 10 Tf (~) Tj \
             /F1 10 Tf ( N for short) Tj 0 -12 Td (and apply the formula below it) Tj ET",
        );
        let (_, symbol) = find(&text, "~");
        let (start, _) = find(&text, "and apply");
        let (_, m) = find(&text, "mula");
        let caret = text
            .caret_at((symbol.x0 + symbol.x1) / 2., (m.y0 + m.y1) / 2.)
            .unwrap();
        assert!(caret >= start, "caret {caret} is above the line at {start}");
    }

    // Where two lines' boxes overlap, the press belongs to the one whose
    // middle is nearer, not to the upper one.
    #[test]
    fn a_point_in_two_overlapping_lines_takes_the_nearer_middle() {
        let mut text = page(&["abcdef", "ghijkl"]);
        // The second line from 107 to 119, over the first's 100 to 111.
        for (ix, ch) in text
            .chars
            .iter_mut()
            .enumerate()
            .filter(|(_, ch)| !ch.generated)
        {
            (ch.y0, ch.y1) = if ix < 6 { (100., 111.) } else { (107., 119.) };
        }
        assert_eq!(text.caret_at(73., 110.), Some(8));
        assert_eq!(text.caret_at(73., 108.), Some(0));
    }

    // A word hyphenated at a line end copies as one word: PDFium reads that
    // hyphen as U+0002 (page 3 of arXiv 2006.11239, "parameteri-zation").
    #[test]
    fn a_hyphen_pdfium_reads_at_a_line_end_joins_the_word() {
        assert_eq!(
            copied("straightforward parameteri\u{2}\nzation of"),
            "straightforward parameterization of"
        );
        assert_eq!(copied("parameteri\u{2}"), "parameteri-");
    }

    #[test]
    fn the_highlight_is_one_box_per_line() {
        let text = page(&["abcdef", "ghijkl"]);
        let boxes = text.highlight(3..11);
        assert_eq!(boxes.len(), 2);
        assert_eq!(boxes[0], [87., 100., 102., 110.]);
        assert_eq!(boxes[1], [72., 114., 87., 124.]);
    }

    #[test]
    fn copying_joins_lines_and_hyphenated_words() {
        let text = page(&["a hyphen-", "ated word", "and more"]);
        let raw = text.raw_text(0..text.chars.len());
        assert_eq!(raw, "a hyphen-\nated word\nand more");
        assert_eq!(copied(&raw), "a hyphenated word and more");
        assert_eq!(copied("  spaced\u{a0} out \n"), "spaced out");
        // A hyphen inside a line stays.
        assert_eq!(copied("well-known"), "well-known");
    }

    #[test]
    fn a_selection_covers_pages_in_reading_order() {
        let selection = Selection {
            anchor: (2, 5),
            focus: (0, 3),
        };
        assert_eq!(selection.range_on(0, 10), Some(3..10));
        assert_eq!(selection.range_on(1, 7), Some(0..7));
        assert_eq!(selection.range_on(2, 10), Some(0..5));
        assert_eq!(selection.range_on(3, 10), None);
        let collapsed = Selection {
            anchor: (1, 4),
            focus: (1, 4),
        };
        assert!(collapsed.is_empty());
        assert_eq!(collapsed.range_on(1, 10), None);
    }
}
