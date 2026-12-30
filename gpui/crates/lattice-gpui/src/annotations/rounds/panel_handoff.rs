//! Notes on a whole picture or HTML block of a Markdown file go to the Agent
//! panel, not to a text task: what they ask for is mostly in the file the
//! block shows (a page, the script that draws a figure), which a revision of
//! the Markdown line cannot reach. The panel's Agent reads the note with its
//! annotation tools and edits under the permission the writer chose there.

use std::{ops::Range, path::Path};

use gpui::Context;
use pulldown_cmark::{Event, Options, Parser, Tag};

use super::{AnnotationRounds, Extra, RoundsEvent, model, store};

/// Whether the HTML block at `block` is what `passage` holds, its blank edges
/// aside. A comment draws nothing, so it is text.
fn is_block(source: &str, block: Range<usize>, passage: Range<usize>) -> bool {
    let html = source[block.clone()].trim_end();
    block.start + (html.len() - html.trim_start().len()) == passage.start
        && block.start + html.len() == passage.end
        && !html.trim_start().starts_with("<!--")
}

/// Whether `passage` of the file at `path` is nothing but pictures, or
/// exactly one block of HTML. A passage with words of its own, and one inside
/// a code fence, is text.
fn shows_a_file(path: &str, source: &str, passage: Range<usize>) -> bool {
    let markdown = Path::new(path).extension().is_some_and(|extension| {
        ["md", "markdown"]
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    });
    let Some(text) = source.get(passage.clone()).filter(|_| markdown) else {
        return false;
    };
    let start = passage.start + text.len() - text.trim_start().len();
    let end = passage.start + text.trim_end().len();
    if start >= end {
        return false;
    }
    let mut pictures: Vec<Range<usize>> = Vec::new();
    for (event, range) in Parser::new_ext(source, Options::ENABLE_TABLES).into_offset_iter() {
        match event {
            Event::Start(Tag::HtmlBlock) if is_block(source, range.clone(), start..end) => {
                return true;
            }
            Event::Start(Tag::Image { .. }) => pictures.push(range),
            Event::InlineHtml(html) if html.to_ascii_lowercase().starts_with("<img") => {
                pictures.push(range)
            }
            _ => {}
        }
    }
    // Only pictures, and the space between them.
    let mut at = start;
    for picture in pictures {
        if picture.start < at || picture.end > end {
            continue;
        }
        if !source[at..picture.start].trim().is_empty() {
            return false;
        }
        at = picture.end;
    }
    at == end && at > start
}

impl AnnotationRounds {
    /// Whether the note `id` is on a whole picture or HTML block now.
    pub(super) fn is_on_a_file(&self, root: &Path, id: &str, cx: &gpui::App) -> bool {
        Self::find(root, id, cx).is_some_and(|comment| {
            self.read_source(root, &comment.path, cx)
                .is_some_and(|source| {
                    model::anchor_of(&source, &comment)
                        .is_some_and(|range| shows_a_file(&comment.path, &source, range))
                })
        })
    }

    /// Ask the Agent panel about those of `ids` that are on a picture or an
    /// HTML block, with what the writer just added (an answer, what to try
    /// instead); the rest are returned for text tasks.
    pub(super) fn hand_to_panel(
        &mut self,
        root: &Path,
        ids: Vec<String>,
        extra: &impl Fn(&str) -> Extra,
        cx: &mut Context<Self>,
    ) -> Vec<String> {
        let (blocks, passages): (Vec<String>, Vec<String>) = ids
            .into_iter()
            .partition(|id| self.is_on_a_file(root, id, cx));
        if blocks.is_empty() {
            return passages;
        }
        let mut numbers = Vec::new();
        let mut words = Vec::new();
        for id in &blocks {
            let Some(comment) = Self::find(root, id, cx) else {
                continue;
            };
            numbers.push(comment.number);
            let answer = comment
                .revision
                .as_ref()
                .and_then(|revision| revision.answer.clone());
            words.extend(answer);
            words.extend(extra(id).guidance);
        }
        numbers.sort_unstable();
        // A question, a failure or a turned-down proposal is now the
        // conversation's: the note is an ordinary open one again.
        store::store(cx).update(cx, |store, cx| {
            store.commit(
                root,
                move |notes| {
                    let mut changed = false;
                    for comment in &mut notes.annotations {
                        if blocks.contains(&comment.id) && comment.revision.take().is_some() {
                            comment.updated_at = model::now();
                            changed = true;
                        }
                    }
                    changed
                },
                cx,
            );
        });
        cx.emit(RoundsEvent::AskPanel {
            annotations: numbers,
            words,
        });
        passages
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the note quoting `quote` in `source` is handed to the panel.
    fn panel(source: &str, quote: &str) -> bool {
        let start = source.find(quote).expect("the quote is in the source");
        shows_a_file("notes.md", source, start..start + quote.len())
    }

    // The captain's ask: a note on a picture or an HTML block is the Agent
    // panel's to act on, a note on text keeps propose, accept and reject.
    #[test]
    fn a_note_on_a_whole_picture_or_html_block_goes_to_the_panel_and_text_does_not() {
        let source = "# Loss\n\n\
            MoE needs less compute, see the chart.\n\n\
            - As a row:\n\n  ![Loss](figures/loss.png) ![CE](figures/ce.png)\n\n\
            <iframe src=\"moe-loss.html\" width=\"100%\" height=\"300\"></iframe>\n\n\
            <p align=\"center\">\n  <img src=\"figures/loss.png\" width=\"320\">\n</p>\n\n\
            An icon <img src=\"i.png\"> in a sentence.\n\n\
            ```html\n<iframe src=\"a.html\"></iframe>\n```\n\n\
            $$\nL = 1.65 + 117.8 C^{-0.0966}\n$$\n";
        for block in [
            "![Loss](figures/loss.png)",
            "![Loss](figures/loss.png) ![CE](figures/ce.png)",
            "<iframe src=\"moe-loss.html\" width=\"100%\" height=\"300\"></iframe>",
            "<p align=\"center\">\n  <img src=\"figures/loss.png\" width=\"320\">\n</p>\n",
            "<img src=\"i.png\">",
        ] {
            assert!(panel(source, block), "{block}");
        }
        for text in [
            "MoE needs less compute",
            "see the chart.",
            "Loss](figures/loss.png)",
            "An icon <img src=\"i.png\"> in a sentence.",
            "moe-loss.html",
            "<iframe src=\"a.html\"></iframe>",
            "L = 1.65 + 117.8 C^{-0.0966}",
        ] {
            assert!(!panel(source, text), "{text}");
        }
        assert!(!shows_a_file("main.tex", "![a](b.png)", 0..11));
    }
}
