//! Reading a page's text and links, which the viewer selects, searches and
//! follows.

use std::sync::Arc;

use anyhow::{Result, anyhow};
use pdfium_render::prelude::*;

use super::{Open, link_name, page_space::PageSpace};
use crate::pdf::text::{Link, LinkTarget, PageText, TextChar};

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
        for ch in text.chars().iter() {
            let Some(unicode) = ch.unicode_char() else {
                continue;
            };
            let generated = ch.is_generated().unwrap_or(false);
            let (x0, y0, x1, y1) = ch
                .loose_bounds()
                .ok()
                .filter(|_| !matches!(unicode, '\r' | '\n'))
                .map(flip)
                .unwrap_or_default();
            chars.push(TextChar {
                ch: unicode,
                x0,
                y0,
                x1,
                y1,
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
