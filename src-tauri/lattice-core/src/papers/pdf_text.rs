//! A PDF's text layer as markdown, with the pages it could not read named.
//!
//! A paper with a few unreadable pages is still worth having, and a scan is
//! still the paper's PDF, so neither fails an import. What must not happen is
//! partial text reading as complete: every caller gets a `TextGap` to keep
//! beside the text and to tell the writer about.

use pdf_inspector::markdown::MarkdownOptions;
use pdf_inspector::{PdfError, PdfOptions};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};

/// Less text than this in a whole PDF is a scan's stamps, not a paper.
const MIN_BODY_BYTES: usize = 200;

/// The pages of a PDF whose text the library lacks, wholly or in part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextGap {
    /// 1-based, ascending.
    pub pages: Vec<u32>,
    pub page_count: u32,
    /// No page gave usable text: the paper is its PDF alone.
    pub no_text: bool,
}

impl TextGap {
    /// The pages as a reader writes them: `3–4, 9`.
    pub fn page_ranges(&self) -> String {
        let mut ranges: Vec<(u32, u32)> = Vec::new();
        for &page in &self.pages {
            match ranges.last_mut() {
                Some((_, end)) if *end + 1 == page => *end = page,
                _ => ranges.push((page, page)),
            }
        }
        ranges
            .iter()
            .map(
                |&(start, end)| {
                    if start == end {
                        start.to_string()
                    } else {
                        format!("{start}–{end}")
                    }
                },
            )
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// In plain English, for the Agent and the paper's own file.
    pub fn note(&self) -> String {
        if self.no_text {
            "This PDF has no readable text (a scan needs OCR, which is not available), so there is no full text; only the PDF is kept.".to_string()
        } else {
            format!(
                "The full text is incomplete: page(s) {} of {} could not be fully read (they need OCR). Check them in the PDF.",
                self.page_ranges(),
                self.page_count
            )
        }
    }
}

/// What a PDF's text layer gave.
pub(super) struct PdfText {
    /// Empty when there is no usable text.
    pub(super) body: String,
    pub(super) gap: Option<TextGap>,
}

impl PdfText {
    /// The body as a bundle keeps it: a partial one says so where it is read.
    pub(super) fn marked_body(&self) -> String {
        match &self.gap {
            Some(gap) if !gap.no_text => format!("> **Note:** {}\n\n{}", gap.note(), self.body),
            _ => self.body.clone(),
        }
    }

    /// For the callers whose whole purpose is the text.
    pub(super) fn require_text(self) -> Result<Self, String> {
        if self.body.is_empty() {
            return Err(
                "The PDF has almost no text layer; a scanned paper needs OCR, which is not available."
                    .to_string(),
            );
        }
        Ok(self)
    }
}

pub(super) fn pdf_text(bytes: &[u8]) -> Result<PdfText, String> {
    let failed = |error: PdfError| format!("PDF conversion failed: {error}");
    let result = pdf_inspector::process_pdf_mem(bytes).map_err(failed)?;
    let page_count = result.page_count;
    let mut markdown = result.markdown.unwrap_or_default();
    let mut unread = BTreeSet::new();
    if !result.pages_needing_ocr.is_empty() {
        // Detection samples content streams and over-reports short or
        // image-heavy text pages; extraction knows which of them yielded none.
        let flagged: Vec<u32> = result.pages_needing_ocr.iter().map(|page| page - 1).collect();
        let extracted =
            pdf_inspector::extract_pages_markdown_mem(bytes, Some(&flagged)).map_err(failed)?;
        unread.extend(extracted.pages_needing_ocr.iter().copied());
        let only_garbled = |page: &u32| {
            extracted
                .ocr_reasons_by_page
                .iter()
                .filter(|reasons| reasons.page == *page)
                .flat_map(|reasons| &reasons.reasons)
                .all(|reason| reason == pdf_inspector::OCR_REASON_SUSPECTED_GARBLED_TEXT)
        };
        let suspects: HashSet<u32> = unread.iter().copied().filter(only_garbled).collect();
        let contents = contents_pages(bytes, &suspects).map_err(failed)?;
        if !contents.is_empty() {
            for (page, _) in &contents {
                unread.remove(page);
            }
            // The converter dropped these pages' text, so put it back where
            // the pages were.
            let options = PdfOptions::new().markdown(MarkdownOptions {
                include_page_numbers: true,
                ..MarkdownOptions::default()
            });
            let marked =
                pdf_inspector::process_pdf_mem_with_options(bytes, options).map_err(failed)?;
            markdown = insert_pages(&marked.markdown.unwrap_or_default(), &contents);
        }
    }
    let body = if markdown.trim().len() < MIN_BODY_BYTES { String::new() } else { markdown };
    let gap = if body.is_empty() {
        Some(TextGap { pages: (1..=page_count).collect(), page_count, no_text: true })
    } else if unread.is_empty() {
        None
    } else {
        Some(TextGap { pages: unread.into_iter().collect(), page_count, no_text: false })
    };
    Ok(PdfText { body, gap })
}

/// A table of contents whose dot leaders are spaced (`. . . .`) reads to the
/// converter as garbled text, being mostly punctuation. Such a page among
/// `suspects` is one that is ordinary text once its dots are set aside.
fn contents_pages(bytes: &[u8], suspects: &HashSet<u32>) -> Result<Vec<(u32, String)>, PdfError> {
    if suspects.is_empty() {
        return Ok(Vec::new());
    }
    let items =
        pdf_inspector::extractor::extract_text_with_positions_mem_pages(bytes, Some(suspects))?;
    let mut pages: Vec<u32> = suspects.iter().copied().collect();
    pages.sort_unstable();
    Ok(pages
        .into_iter()
        .filter_map(|page| {
            let own: Vec<_> = items.iter().filter(|item| item.page == page).cloned().collect();
            let text = own.iter().map(|item| item.text.as_str()).collect::<Vec<_>>().join(" ");
            is_leadered_text(&text).then(|| {
                (page, pdf_inspector::to_markdown_from_items(own, MarkdownOptions::default()))
            })
        })
        .collect())
}

fn is_leadered_text(text: &str) -> bool {
    if !text.contains(". . . .") {
        return false;
    }
    let rest = text.chars().filter(|ch| !ch.is_whitespace() && *ch != '.');
    let (words, other): (Vec<char>, Vec<char>) = rest.partition(|ch| ch.is_alphanumeric());
    words.len() >= 50 && words.len() >= other.len()
}

/// `marked` without its page markers, each of `pages` (ascending) placed ahead
/// of the first page that follows it.
fn insert_pages(marked: &str, pages: &[(u32, String)]) -> String {
    let mut pending = pages.iter().peekable();
    let mut out = String::new();
    for line in marked.split_inclusive('\n') {
        let marker = line
            .trim()
            .strip_prefix("<!-- Page ")
            .and_then(|rest| rest.strip_suffix(" -->"))
            .and_then(|number| number.parse::<u32>().ok());
        let Some(number) = marker else {
            out.push_str(line);
            continue;
        };
        while let Some((_, text)) = pending.next_if(|(page, _)| *page < number) {
            out.push_str(text.trim_end());
            out.push_str("\n\n");
        }
    }
    for (_, text) in pending {
        out.push_str("\n\n");
        out.push_str(text.trim_end());
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests;
