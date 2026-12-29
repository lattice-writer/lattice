//! Where a draft of a Markdown file starts writing: the page's caret when the
//! writer was in the page, the source's when they were in the source.

use std::{path::Path, time::Duration};

use anyhow::{Context as _, Result};
use gpui::{AsyncApp, Entity};
use lattice_webview::Island;
use serde_json::json;

use super::super::{Steps, drops::PointerStep};
use crate::{
    editor_panel::{DocumentView, EditorPanel},
    scenario::Run,
};

const NOTES: &str = "First line\n\nSecond line\n";

impl Run {
    pub(super) async fn drafting_pages(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let file = root.join("chapters/drafting-pages.md");
        std::fs::write(&file, NOTES)?;
        let result = self.drafting_page_steps(cx, steps, &file).await;
        std::fs::remove_file(&file).ok();
        // The watcher closes the deleted file's tab a moment later.
        self.wait_for(cx, Duration::from_secs(10), |shell, cx| {
            shell.update(cx, |shell, cx| shell.open_editor(&file, cx).is_none())
        })
        .await;
        result
    }

    async fn drafting_page_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        file: &Path,
    ) -> Result<()> {
        let panel = self.open(cx, file, Some(1))?;
        let before = cx.update(|cx| panel.read(cx).document_view());
        self.show_view(cx, &panel, DocumentView::Split)?;
        self.wait_for(cx, Duration::from_secs(40), |_, cx| {
            panel
                .read(cx)
                .markdown_document()
                .is_some_and(|document| document.read(cx).is_drawn())
        })
        .await;
        let island: Entity<Island> = cx
            .update(|cx| {
                let document = panel.read(cx).markdown_document()?;
                document.read(cx).island().cloned()
            })
            .context("no Markdown page")?;

        // Preview gives the page the keyboard; position 11 ends the first
        // paragraph.
        self.show_view(cx, &panel, DocumentView::Preview)?;
        self.evaluate(
            cx,
            &island,
            "JSON.stringify(document.querySelector('.lx-md-surface').editor.commands.setTextSelection(11))",
        )
        .await;
        self.real_time(cx, Duration::from_millis(500), "the page reports its caret")
            .await;
        let words = self.draft_one(cx, &panel, "X").await?;
        let paged = self.editor_text(cx, &panel);
        steps.check(
            "drafting: a start from the preview writes at the page's caret, and counts it",
            paged == "First lineX\n\nSecond line\n" && words == Some(1),
            json!({ "text": paged, "words": words }),
        );

        self.show_view(cx, &panel, DocumentView::Split)?;
        let end = paged.trim_end().len();
        // The page keeps the keyboard from Preview until a press in the
        // source takes it back.
        let lattice = cx.update(|cx| panel.read(cx).lattice_editor().clone());
        let (_, at) = self.text_point(cx, &panel, &lattice, "Second", 0).await?;
        self.pointer(cx, PointerStep::Move, at.center()).await?;
        self.pointer(cx, PointerStep::Down, at.center()).await?;
        self.pointer(cx, PointerStep::Up, at.center()).await?;
        self.flushed(cx).await;
        self.select(cx, &panel, end, end)?;
        self.type_text(cx, "a").await?;
        self.real_time(cx, Duration::from_millis(1500), "the page loads the edit")
            .await;
        let line = cx.update(|cx| panel.read(cx).draft_start_line(cx));
        steps.check(
            "drafting: the start card names the source caret's line",
            line == 3,
            json!({ "line": line }),
        );
        self.draft_one(cx, &panel, "b").await?;
        let split = self.editor_text(cx, &panel);
        steps.check(
            "drafting: a start from the split's source stays at its caret",
            split == "First lineX\n\nSecond lineab\n",
            json!({ "text": split }),
        );
        self.show_view(cx, &panel, DocumentView::Preview)?;
        // A writer who was in the page: it keeps its DOM focus while the card
        // has the keyboard.
        self.with_window(cx, |_, window, cx| {
            island.update(cx, |island, cx| island.focus_page(window, cx))
        })?;
        self.evaluate(
            cx,
            &island,
            "JSON.stringify(document.querySelector('.lx-md-surface').editor.view.focus())",
        )
        .await;
        self.real_time(cx, Duration::from_millis(500), "the page takes focus")
            .await;
        self.with_window(cx, |_, window, cx| {
            panel.update(cx, |panel, cx| panel.open_draft_card(window, cx))
        })?;
        self.flushed(cx).await;
        // Drawn again only if the preview has a status bar.
        cx.update(|cx| panel.read(cx).status_width().set(None));
        self.with_window(cx, |_, window, cx| {
            panel.update(cx, |panel, cx| panel.start_draft(5, window, cx))
        })?;
        self.real_time(cx, Duration::from_millis(1000), "the page locks")
            .await;
        self.type_text(cx, "Y").await?;
        self.real_time(cx, Duration::from_millis(1500), "the page publishes")
            .await;
        let typed = self.editor_text(cx, &panel);
        steps.check(
            "drafting: typing right after Start in the preview writes into the page",
            typed.matches('Y').count() == 1,
            json!({ "text": typed }),
        );
        let bar = cx.update(|cx| panel.read(cx).status_width().get().is_some());
        steps.check(
            "drafting: the preview shows the status bar while drafting",
            bar,
            json!({ "bar": bar }),
        );
        self.with_window(cx, |_, window, cx| {
            panel.update(cx, |panel, cx| panel.request_end(false, window, cx))
        })?;
        self.wait_for(cx, Duration::from_secs(10), |_, cx| {
            !panel.read(cx).drafting(cx)
        })
        .await;
        self.with_window(cx, |_, window, cx| {
            panel.update(cx, |panel, cx| {
                panel.open_draft_card(window, cx);
                panel.close_draft_card(window, cx)
            })
        })?;
        self.flushed(cx).await;
        let focused = self.with_window(cx, |_, window, cx| {
            gpui::Focusable::focus_handle(panel.read(cx), cx).contains_focused(window, cx)
                && island.read(cx).holds_keyboard(cx)
        })?;
        steps.check(
            "drafting: cancelling the start card returns the keyboard to the preview",
            focused,
            json!({ "focused": focused }),
        );
        if let Some(view) = before {
            self.show_view(cx, &panel, view)?;
        }
        Ok(())
    }

    fn show_view(
        &self,
        cx: &mut AsyncApp,
        panel: &Entity<EditorPanel>,
        view: DocumentView,
    ) -> Result<()> {
        self.with_window(cx, |_, window, cx| {
            panel.update(cx, |panel, cx| panel.set_document_view(view, window, cx))
        })
    }

    /// Start a draft, type `text` and end it as the End button does; the words it counted.
    async fn draft_one(
        &self,
        cx: &mut AsyncApp,
        panel: &Entity<EditorPanel>,
        text: &str,
    ) -> Result<Option<usize>> {
        self.with_window(cx, |_, window, cx| {
            panel.update(cx, |panel, cx| panel.start_draft(5, window, cx))
        })?;
        self.flushed(cx).await;
        self.type_text(cx, text).await?;
        // Ended at once: the page still holds what it has not published.
        self.with_window(cx, |_, window, cx| {
            panel.update(cx, |panel, cx| panel.request_end(false, window, cx))
        })?;
        self.wait_for(cx, Duration::from_secs(10), |_, cx| {
            !panel.read(cx).drafting(cx)
        })
        .await;
        Ok(cx.update(|cx| panel.read(cx).drafted_words()))
    }
}
