//! Reading a page's text and links, which the viewer selects, searches and
//! follows.

use std::sync::Arc;

use anyhow::{Result, anyhow};
use pdfium_render::prelude::*;

use super::{Open, link_name, page_space::PageSpace, tex_fonts::tex_math_char};
use crate::pdf::text::{Link, LinkTarget, PageText, TextChar};

/// The band about its baseline, in ems, that a glyph's box is held to, past
/// which only its ink reaches.
const ABOVE_BASELINE: f32 = 0.80;
const BELOW_BASELINE: f32 = 0.25;

/// A glyph's loose box held to its baseline. The loose box is as tall as the
/// embedded font declares, and some declare far more than they draw (a CMSY10
/// with a descent of -960 gives 17pt boxes on 12pt lines), and a line's boxes
/// would reach into the next, so that a press there selects the wrong line.
///
/// Boxes are `[left, bottom, right, top]` and `origin` is the glyph's point on
/// its baseline, all in user space; `matrix` is its `[a, b, c, d]`. The band is
/// measured along the text's own up direction, so turned text is held across
/// the page; text at a slant no axis follows keeps its loose box.
fn held_to_baseline(
    loose: [f32; 4],
    ink: Option<[f32; 4]>,
    origin: [f32; 2],
    size: f32,
    [a, b, c, d]: [f32; 4],
) -> [f32; 4] {
    /// How far off an axis, as a slope, a baseline may run and still be held.
    const SLOPE: f32 = 0.1;
    let em = size * c.hypot(d);
    let (axis, up) = if b.abs() <= a.abs() * SLOPE {
        (1, d)
    } else if a.abs() <= b.abs() * SLOPE {
        (0, c)
    } else {
        return loose;
    };
    if em.is_nan() || em <= 0. {
        return loose;
    }
    let (below, above) = (BELOW_BASELINE * em, ABOVE_BASELINE * em);
    let at = origin[axis];
    let (mut low, mut high) = if up >= 0. {
        (at - below, at + above)
    } else {
        (at - above, at + below)
    };
    // TeX hangs its big operators and radicals below their baseline: the band
    // moves to where such a glyph is drawn, or its box would miss it and part
    // the formula into lines of their own.
    if let Some(ink) = ink {
        let middle = (ink[axis] + ink[axis + 2]) / 2.;
        if !(low..=high).contains(&middle) {
            let half = (high - low) / 2.;
            (low, high) = (middle - half, middle + half);
        }
    }
    let mut held = loose;
    let (from, to) = (loose[axis].max(low), loose[axis + 2].min(high));
    (held[axis], held[axis + 2]) = if from < to { (from, to) } else { (low, high) };
    // What is drawn is always inside the box, so a tall bracket or radical is
    // highlighted whole and a press low on it finds it. Only the loose box is
    // ever deeper than the glyph.
    if let Some(ink) = ink {
        (held[axis], held[axis + 2]) =
            (held[axis].min(ink[axis]), held[axis + 2].max(ink[axis + 2]));
    }
    held
}

/// The box a character is selected by; `None` when PDFium gives it none.
fn char_box(ch: &PdfPageTextChar) -> Option<PdfRect> {
    let loose = ch.loose_bounds().ok()?;
    let sides = |rect: PdfRect| {
        [
            rect.left().value,
            rect.bottom().value,
            rect.right().value,
            rect.top().value,
        ]
    };
    let (Ok((x, y)), Ok(matrix)) = (ch.origin(), ch.matrix()) else {
        return Some(loose);
    };
    let ink = ch
        .tight_bounds()
        .ok()
        .map(sides)
        .filter(|[left, bottom, right, top]| right > left && top > bottom);
    let [left, bottom, right, top] = held_to_baseline(
        sides(loose),
        ink,
        [x.value, y.value],
        ch.unscaled_font_size().value,
        [matrix.a(), matrix.b(), matrix.c(), matrix.d()],
    );
    Some(PdfRect::new_from_values(bottom, left, top, right))
}

/// A page's text and links, read once per document copy. A page loaded for
/// it does not join the document's loaded pages: only drawing does, since the
/// pages on screen are drawn, and a search or a long copy reads many pages.
pub(super) fn page_text(open: &mut Open, index: usize) -> Result<Arc<PageText>> {
    if let Some(text) = open.texts.get(&index) {
        return Ok(text.clone());
    }
    let fresh;
    let page = if let Some(page) = open.pages.peek(index) {
        page
    } else {
        fresh = open
            .document
            .pages()
            .get(index as PdfPageIndex)
            .map_err(|error| anyhow!("page {index}: {error}"))?;
        &fresh
    };
    let on_page = PageSpace::of(page);
    let flip = |rect: PdfRect| {
        let (x0, y0) = on_page.to_view(rect.left().value, rect.top().value);
        let (x1, y1) = on_page.to_view(rect.right().value, rect.bottom().value);
        (x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1))
    };
    let mut chars = Vec::new();
    if let Ok(text) = page.text() {
        // A letter outside the Basic Multilingual Plane (math italic γ is
        // U+1D6FE) comes as its two UTF-16 halves, each a character of its
        // own that is no `char` alone.
        let mut high: Option<(u32, PdfPageTextChar)> = None;
        for ch in text.chars().iter() {
            let value = ch.unicode_value();
            if (0xD800..0xDC00).contains(&value) {
                high = Some((value, ch));
                continue;
            }
            let first = high.take();
            let (unicode, first) = if (0xDC00..0xE000).contains(&value) {
                let Some((high, first)) = first else {
                    continue;
                };
                let code = 0x10000 + ((high - 0xD800) << 10) + (value - 0xDC00);
                (char::from_u32(code), Some(first))
            } else {
                (char::from_u32(value), None)
            };
            let Some(unicode) = unicode else {
                continue;
            };
            let generated = ch.is_generated().unwrap_or(false);
            // Before the line ends are told apart: γ and Ω sit on theirs.
            // Only an ASCII value can be a slot.
            let unicode = (!generated && unicode.is_ascii())
                .then(|| tex_math_char(&ch.font_name(), u32::from(unicode)))
                .flatten()
                .unwrap_or(unicode);
            let (x0, y0, x1, y1) = (!matches!(unicode, '\r' | '\n'))
                .then(|| {
                    // Either half may be the one with the glyph's box.
                    [first.as_ref(), Some(&ch)]
                        .into_iter()
                        .flatten()
                        .filter_map(char_box)
                        .map(flip)
                        .filter(|(x0, y0, x1, y1)| x1 > x0 && y1 > y0)
                        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
                })
                .flatten()
                .unwrap_or_default();
            let first = first.as_ref().unwrap_or(&ch);
            let size = first.matrix().map_or(0., |matrix| {
                first.unscaled_font_size().value * matrix.c().hypot(matrix.d())
            });
            let origin = first.origin().ok().map(|(x, y)| (x.value, y.value));
            let base = origin.map_or(0., |(x, y)| on_page.to_view(x, y).1);
            chars.push(TextChar {
                ch: unicode,
                x0,
                y0,
                x1,
                y1,
                size,
                base,
                origin: origin.unwrap_or_default(),
                generated,
            });
        }
    }
    let pages = open.document.pages();
    let mut links = Vec::new();
    let mut link_rects = Vec::new();
    for link in page.links().iter() {
        let Ok(rect) = link.rect() else {
            continue;
        };
        // Where a destination points: its page, and the point the link names
        // to bring to the top of the view, from the page's top-left corner.
        let place = |destination: PdfDestination| {
            let page = destination.page_index().ok()? as usize;
            let target = pages
                .get(page as PdfPageIndex)
                .map(|page| PageSpace::of(&page))
                .unwrap_or(on_page);
            let (x, y) = match destination.view_settings().ok()? {
                PdfDestinationViewSettings::SpecificCoordinatesAndZoom(x, y, _) => {
                    (x.map(|x| x.value), y.map(|y| y.value))
                }
                PdfDestinationViewSettings::FitPageHorizontallyToWindow(y)
                | PdfDestinationViewSettings::FitBoundsHorizontallyToWindow(y) => {
                    (None, y.map(|y| y.value))
                }
                _ => (None, None),
            };
            let (x, y) = target.point_to_view(x, y);
            Some(LinkTarget::Page { page, x, y })
        };
        let target = link.destination().and_then(place).or_else(|| {
            let action = link.action()?;
            if let Some(local) = action.as_local_destination_action() {
                return local.destination().ok().and_then(place);
            }
            let uri = action.as_uri_action()?.uri().ok()?;
            crate::pdf::text::openable_uri(&uri).then_some(LinkTarget::Uri(uri))
        });
        let Some(target) = target else {
            continue;
        };
        let raw = [
            rect.left().value,
            rect.bottom().value,
            rect.right().value,
            rect.top().value,
        ];
        let name = link_name(&open.names, index, raw);
        link_rects.push(raw);
        let (x0, y0, x1, y1) = flip(rect);
        links.push(Link {
            x0,
            y0,
            x1,
            y1,
            target,
            name,
        });
    }
    let text = Arc::new(PageText { chars, links });
    open.texts.insert(index, text.clone());
    open.link_rects.insert(index, link_rects);
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::held_to_baseline;

    #[track_caller]
    fn close(held: [f32; 4], expected: [f32; 4]) {
        assert!(
            held.iter()
                .zip(expected)
                .all(|(held, expected)| (held - expected).abs() < 0.01),
            "{held:?} is not {expected:?}"
        );
    }

    // A drag over a paragraph with math must stop at the pointer, so no box
    // may reach into the next line. The `\sim` above equation (8) of
    // arXiv 2006.11239, as PDFium reads it: a 17pt box at 10pt.
    #[test]
    fn a_symbol_fonts_deep_box_stops_a_quarter_em_under_the_baseline() {
        let held = held_to_baseline(
            [424.526, 284.868, 432.267, 302.153],
            Some([425.074, 295.757, 431.719, 298.088]),
            [424.526, 294.432],
            9.963,
            [1., 0., 0., 1.],
        );
        close(held, [424.526, 291.941, 432.267, 302.153]);
    }

    // A formula is selected where it is drawn: a CMEX10 sum, as pdfTeX sets
    // it, hangs a whole em under its baseline.
    #[test]
    fn a_hanging_operator_keeps_its_box_over_its_ink() {
        let held = held_to_baseline(
            [341.309, 653.26, 351.82, 663.612],
            Some([341.867, 653.26, 351.262, 663.213]),
            [341.309, 663.213],
            9.963,
            [1., 0., 0., 1.],
        );
        close(held, [341.309, 653.26, 351.82, 663.467]);
    }

    // A tall bracket is highlighted whole and a press low on it finds it:
    // the left one of equation (8) of arXiv 2006.11239, 24pt at 10pt.
    #[test]
    fn a_tall_bracket_keeps_all_its_ink() {
        let held = held_to_baseline(
            [251.045, 200.998, 256.295, 224.889],
            Some([253.536, 200.998, 256.156, 224.889]),
            [251.045, 224.49],
            9.963,
            [1., 0., 0., 1.],
        );
        close(held, [251.045, 200.998, 256.295, 224.889]);
    }

    // Turned text is held along its own direction: a letter of arXiv
    // 1706.03762's margin stamp, read bottom to top.
    #[test]
    fn a_turned_glyph_is_held_across_the_page() {
        let held = held_to_baseline(
            [14.18, 237., 36.3, 245.88],
            Some([22.8, 237.72, 32.16, 245.84]),
            [32., 237.],
            20.,
            [0., 1., -1., 0.],
        );
        close(held, [16., 237., 36.3, 245.88]);
    }
}
