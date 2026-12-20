use anyhow::{Result, anyhow};
use pdfium_render::prelude::*;

/// The pages of a document kept loaded.
const MAX_CACHED_PAGES: usize = 8;

/// A document's most recently used pages, loaded.
#[derive(Default)]
pub(super) struct PageCache {
    /// Least recently used first.
    pages: Vec<(usize, PdfPage<'static>)>,
}

impl PageCache {
    /// Page `index`, loaded now if it was not, and the page that has gone
    /// longest unused let go if that makes more than `MAX_CACHED_PAGES`.
    pub(super) fn get(
        &mut self,
        document: &PdfDocument<'static>,
        index: usize,
    ) -> Result<&PdfPage<'static>> {
        if let Some(at) = self.pages.iter().position(|(cached, _)| *cached == index) {
            let entry = self.pages.remove(at);
            self.pages.push(entry);
        } else {
            let page = document
                .pages()
                .get(index as PdfPageIndex)
                .map_err(|error| anyhow!("page {index}: {error}"))?;
            if self.pages.len() >= MAX_CACHED_PAGES {
                self.pages.remove(0);
            }
            self.pages.push((index, page));
        }
        Ok(&self.pages[self.pages.len() - 1].1)
    }

    /// Page `index` if it is loaded, without loading it or counting as a use.
    pub(super) fn peek(&self, index: usize) -> Option<&PdfPage<'static>> {
        self.pages
            .iter()
            .find(|(cached, _)| *cached == index)
            .map(|(_, page)| page)
    }
}
