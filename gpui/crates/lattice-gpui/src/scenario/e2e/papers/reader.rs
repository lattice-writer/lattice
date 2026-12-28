//! A saved paper in its reader, as the Tauri app reads one
//! (`paper-reader.tsx`, `document-canvas.tsx`): the full text in the visual
//! editor's reading form under its masthead, Blog and Paper, and the
//! original PDF in the text's place and back.
//!
//! The bundle gains an overview and an original PDF here, and the library
//! is read again so the paper has both; the panel steps put the bundle back.

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Entity};
use lattice_webview::Island;
use serde_json::{Value, json};

use super::super::{Steps, pdf_file::pdf_file};
use crate::{
    papers::{
        PapersPanel,
        reader::{PaperReader, ReaderView},
    },
    pdf::{CitationContent, FitMode},
    scenario::Run,
};

const BLOG: &str = "# Attention, briefly\n\nA reading of the Transformer paper.\n";

/// A small PDF: one Letter page holding the paper's title, the full text's
/// first sentence, so a passage of either can be found on it, and a citation
/// linked to its reference entry as hyperref links one, in Helvetica.
fn pdf() -> Vec<u8> {
    let content = "BT /F1 12 Tf 72 720 Td (Attention Is All You Need) Tj 0 -24 Td (The dominant sequence transduction models are based on recurrent networks.) Tj ET \
        BT /F1 12 Tf 72 672 Td (As in [1].) Tj 0 -32 Td ([1] Jimmy Lei Ba, Jamie Ryan Kiros, and Geoffrey E Hinton. Layer normalization.) Tj 16 -14 Td (arXiv preprint arXiv:1607.06450, 2016.) Tj ET";
    pdf_file(&[
        "<< /Type /Catalog /Pages 2 0 R /Names << /Dests 6 0 R >> >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R /Annots [7 0 R] >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
        "<< /Names [(cite.ba2016) [3 0 R /XYZ 72 652 null]] >>".to_string(),
        "<< /Type /Annot /Subtype /Link /Rect [101 669 117 682] /Border [0 0 0] /A << /S /GoTo /D (cite.ba2016) >> >>".to_string(),
    ])
}

/// The entry that PDF's citation links to, as a card reads it.
const CITED: &str = "[1] Jimmy Lei Ba, Jamie Ryan Kiros, and Geoffrey E Hinton. Layer normalization. arXiv preprint arXiv:1607.06450, 2016.";

/// What the reading page draws, read from its DOM: the masthead's title,
/// the editor in its reading form, KaTeX's formulas.
const PAGE: &str = "JSON.stringify({\
    title: document.querySelector('.paper-visual-header h1')?.textContent ?? null,\
    reading: Boolean(document.querySelector('.lx-md-editor.is-reading')),\
    formulas: document.querySelectorAll('.katex').length,\
})";

impl Run {
    /// The reader in front, once it shows `view` drawn on its page.
    pub(super) async fn reader_drawn(
        &self,
        cx: &mut AsyncApp,
        view: ReaderView,
    ) -> Option<Entity<PaperReader>> {
        let drawn = self
            .wait_for(cx, Duration::from_secs(20), move |shell, cx| {
                let shell = shell.read(cx);
                let in_view = shell
                    .front_reader_panel(cx)
                    .is_some_and(|reader| reader.read(cx).view() == view);
                in_view
                    && shell
                        .front_reader_state(cx)
                        .is_some_and(|(_, page, pdf)| page && !pdf)
            })
            .await;
        if !drawn {
            return None;
        }
        cx.update(|cx| self.shell.read(cx).front_reader_panel(cx))
    }

    /// The island the reader's text is drawn in.
    fn reading_island(cx: &mut AsyncApp, reader: &Entity<PaperReader>) -> Option<Entity<Island>> {
        cx.update(|cx| {
            reader
                .read(cx)
                .editor()
                .and_then(|editor| editor.read(cx).markdown_document().cloned())
                .and_then(|document| document.read(cx).island().cloned())
        })
    }

    async fn reading_page(&self, cx: &mut AsyncApp, reader: &Entity<PaperReader>) -> Value {
        match Self::reading_island(cx, reader) {
            Some(island) => self.evaluate(cx, &island, PAGE).await,
            None => Value::Null,
        }
    }

    pub(super) async fn paper_reader(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
        papers: &Entity<PapersPanel>,
        bundle: &str,
    ) -> Result<()> {
        std::fs::write(root.join(bundle).join("blog.md"), BLOG)?;
        std::fs::write(root.join(bundle).join("original.pdf"), pdf())?;
        cx.update(|cx| papers.update(cx, |papers, cx| papers.reload(cx)));
        let listed = self
            .wait_for(cx, Duration::from_secs(15), |_, cx| {
                papers
                    .read(cx)
                    .papers
                    .iter()
                    .any(|paper| paper.has_blog && paper.has_local_pdf && paper.has_full_text)
            })
            .await;
        steps.check(
            "a saved paper with an overview and its original PDF is listed with both",
            listed,
            json!({}),
        );
        if !listed {
            return Ok(());
        }
        self.with_window(cx, |_, window, cx| {
            papers.update(cx, |panel, cx| {
                panel.open_titled("Attention Is All You Need", window, cx)
            })
        })?;
        let Some(reader) = self.reader_drawn(cx, ReaderView::FullText).await else {
            steps.check(
                "the paper's full text is drawn in its reader",
                false,
                json!({}),
            );
            return Ok(());
        };

        // The full text reads in the Tauri app's engine: the masthead names
        // the paper, the editor is in its reading form, the formula is
        // KaTeX's.
        let page = self.reading_page(cx, &reader).await;
        steps.check(
            "the full text reads in the visual editor's reading form under its masthead, with KaTeX",
            page["title"] == "Attention Is All You Need"
                && page["reading"] == true
                && page["formulas"].as_u64().is_some_and(|count| count >= 1),
            json!({ "page": page }),
        );
        // Blog shows the overview, with no masthead over it.
        self.with_window(cx, |_, window, cx| {
            reader.update(cx, |reader, cx| {
                reader.show(ReaderView::Overview, window, cx)
            })
        })?;
        let overview = self.reader_drawn(cx, ReaderView::Overview).await;
        let (path, page) = match &overview {
            Some(reader) => (
                cx.update(|cx| reader.read(cx).path()),
                self.reading_page(cx, reader).await,
            ),
            None => (String::new(), Value::Null),
        };
        steps.check(
            "Blog shows the paper's overview without the full text's masthead",
            path == format!("{bundle}/blog.md") && page["title"].is_null(),
            json!({ "path": path, "page": page }),
        );

        // Back on the full text, still at its top, the strip keeps leaving
        // out the identity: the island has no new intersection to report, so
        // the reader must keep what the full text last reported.
        self.with_window(cx, |_, window, cx| {
            reader.update(cx, |reader, cx| {
                reader.show(ReaderView::FullText, window, cx)
            })
        })?;
        let back_on_paper = self.reader_drawn(cx, ReaderView::FullText).await.is_some();
        let still_hidden = back_on_paper
            && self
                .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                    shell
                        .read(cx)
                        .front_reader_panel(cx)
                        .is_some_and(|reader| reader.read(cx).masthead_on_screen(cx))
                })
                .await;
        steps.check(
            "back from Blog on the full text's top, the strip still leaves out the title and authors",
            still_hidden,
            json!({ "drawn": back_on_paper }),
        );
        self.with_window(cx, |_, window, cx| {
            reader.update(cx, |reader, cx| {
                reader.show(ReaderView::Overview, window, cx)
            })
        })?;
        if self.reader_drawn(cx, ReaderView::Overview).await.is_none() {
            steps.check("Blog is shown again before the PDF", false, json!({}));
        }

        // The original PDF stands in the text's place, the text's page put
        // away while it does, and the way back brings the text again.
        self.with_window(cx, |_, window, cx| {
            reader.update(cx, |reader, cx| reader.open_pdf(window, cx))
        })?;
        let pdf_shown = self
            .wait_for(cx, Duration::from_secs(10), |shell, cx| {
                shell
                    .read(cx)
                    .front_reader_state(cx)
                    .is_some_and(|(_, page, pdf)| pdf && !page)
                    && shell
                        .read(cx)
                        .front_reader_panel(cx)
                        .is_some_and(|reader| reader.read(cx).pdf_pages(cx) == 1)
            })
            .await;
        steps.check(
            "the original PDF opens in the reader in the text's place",
            pdf_shown,
            json!({}),
        );
        self.island_shot(cx, "paper-reader-pdf").await?;
        if pdf_shown {
            self.paper_pdf_citation(cx, steps, &reader).await?;
            self.paper_pdf_fit_width(cx, steps, &reader).await?;
            self.paper_pdf_actions(cx, steps, root, bundle, &reader)
                .await?;
        }
        self.with_window(cx, |_, window, cx| {
            reader.update(cx, |reader, cx| {
                let view = reader.view();
                reader.show(view, window, cx)
            })
        })?;
        let back = self.reader_drawn(cx, ReaderView::Overview).await.is_some();
        steps.check(
            "the way back from the PDF shows the text again",
            back,
            json!({}),
        );
        self.paper_text_actions(cx, steps, root, bundle, &reader)
            .await?;
        self.paper_browser_failure(cx, steps, &reader).await?;

        self.press(cx, 'w', true).await?;
        Ok(())
    }

    /// A citation in the paper's own PDF, whose key is its authors': the
    /// card reads the entry it links to, which the library does not have.
    async fn paper_pdf_citation(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        reader: &Entity<PaperReader>,
    ) -> Result<()> {
        let Some(view) = cx.update(|cx| reader.read(cx).pdf_view()) else {
            return Ok(());
        };
        let mut at = None;
        for _ in 0..50 {
            at = cx.update(|cx| view.read(cx).named_link_center("cite.ba2016"));
            if at.is_some() {
                break;
            }
            self.real_time(cx, Duration::from_millis(200), "poll for link position")
                .await;
        }
        let mut shown = None;
        if let Some(at) = at {
            for position in [at, gpui::point(at.x, at.y - gpui::px(200.))] {
                self.with_window(cx, move |_, window, cx| {
                    window.dispatch_event(
                        gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                            position,
                            pressed_button: None,
                            modifiers: gpui::Modifiers::default(),
                        }),
                        cx,
                    );
                })?;
                self.real_time(
                    cx,
                    Duration::from_millis(500),
                    "the card opens, then closes",
                )
                .await;
                if position == at {
                    shown = cx.update(|cx| view.read(cx).citation_card().cloned());
                }
            }
        }
        steps.check(
            "the paper's PDF shows a citation's reference entry on hover",
            shown == Some(CitationContent::Entry(CITED.into())),
            json!({ "link": at.is_some(), "card": format!("{shown:?}") }),
        );
        Ok(())
    }

    /// Fit page to width pressed while the page is already fitted fits it
    /// again and stays on; only a zoom leaves the fit, and the button then
    /// brings the fitted scale back.
    async fn paper_pdf_fit_width(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        reader: &Entity<PaperReader>,
    ) -> Result<()> {
        let Some(view) = cx.update(|cx| reader.read(cx).pdf_view()) else {
            return Ok(());
        };
        let state =
            |cx: &mut AsyncApp| cx.update(|cx| (view.read(cx).fit(), view.read(cx).scale()));
        cx.update(|cx| view.update(cx, |view, cx| view.apply_fit(FitMode::Width, cx)));
        self.flushed(cx).await;
        let fitted = state(cx);
        cx.update(|cx| view.update(cx, |view, cx| view.apply_fit(FitMode::Width, cx)));
        self.flushed(cx).await;
        let again = state(cx);
        cx.update(|cx| view.update(cx, |view, cx| view.step_zoom(-1., cx)));
        self.flushed(cx).await;
        let zoomed = state(cx);
        cx.update(|cx| view.update(cx, |view, cx| view.apply_fit(FitMode::Width, cx)));
        self.flushed(cx).await;
        let refitted = state(cx);
        steps.check(
            "the paper's PDF: Fit page to width pressed when fitted stays on, and refits after a zoom",
            fitted.0 == Some(FitMode::Width)
                && again == fitted
                && zoomed.0.is_none()
                && zoomed.1 < fitted.1
                && refitted.0 == Some(FitMode::Width)
                && (refitted.1 - fitted.1).abs() < 0.01,
            json!({ "fitted": format!("{fitted:?}"), "again": format!("{again:?}"), "zoomed": format!("{zoomed:?}"), "refitted": format!("{refitted:?}") }),
        );
        Ok(())
    }
}
