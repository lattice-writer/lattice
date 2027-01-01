//! Export PDF… in a Markdown file's ⋯ menu: the file's preview, as its page
//! draws it, saved as a PDF (`structured/markdown/print.rs`), so its images
//! travel with it. It asks where to save `<name>.pdf`, first in Downloads as
//! the PDF tab's Save As does (the project gains no file it did not ask
//! for), shows the preview while the page lays the document out for paper,
//! and says where the PDF went or why none was written.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use futures::future::Either;
use gpui::{AsyncWindowContext, Context, Task, WeakEntity, Window};
use lattice_editor::write::permit_copy;
use lattice_i18n::t;

use super::{DocumentView, EditorPanel};
use crate::confirm;

/// How long the preview may take to draw the document once the save panel
/// closes (a page that was never shown opens first), read every `POLL`.
const SHOW_WAIT: Duration = Duration::from_secs(20);
const POLL: Duration = Duration::from_millis(100);
/// How long the page may take to lay the document out for paper. Its own
/// wait for images ends after 20 s (`print-drawn.ts`), so a page that has
/// said nothing by this has reloaded or hung.
const LAYOUT_WAIT: Duration = Duration::from_secs(40);

/// How a print ended.
enum Outcome {
    /// Written; `partial` when some images were still loading and print
    /// without their picture.
    Saved {
        partial: bool,
    },
    Failed(&'static str),
    /// The place the writer chose may not be written.
    Refused(String),
    /// Nothing to say: another print of this page is under way and answers
    /// for itself, or the tab closed.
    Quiet,
}

/// The PDF's suggested name: `notes.md` prints to `notes.pdf`.
fn pdf_name(path: &Path) -> String {
    path.with_extension("pdf")
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document.pdf".to_string())
}

impl EditorPanel {
    pub(super) fn export_pdf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.start_export(window, cx) {
            return;
        }
        let directory = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(std::env::temp_dir);
        let chosen = cx.prompt_for_new_path(&directory, Some(&pdf_name(&self.path)));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(chosen))) = chosen.await else {
                return;
            };
            let Ok(destination) = cx.update(|_, cx| confirm::save_destination(chosen, "pdf", cx))
            else {
                return;
            };
            let Some(destination) = destination.await else {
                return;
            };
            export_to(&this, destination, cx).await;
        })
        .detach();
    }

    /// Export PDF to `destination` without asking where, for scenarios; the
    /// task ends once the notice that ends the export is up.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn export_pdf_to(
        &mut self,
        destination: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        if !self.start_export(window, cx) {
            return Task::ready(());
        }
        cx.spawn_in(window, async move |this, cx| {
            export_to(&this, destination, cx).await;
        })
    }

    /// Whether an export may start: a Markdown file with a view, no print
    /// of its page under way. From Edit it switches to Preview first.
    fn start_export(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !lattice_editor::markdown::is_markdown(&self.path) {
            return false;
        }
        let Some(view) = self.document_view() else {
            return false;
        };
        if self
            .markdown_document()
            .is_some_and(|document| document.read(cx).is_printing())
        {
            return false;
        }
        // The PDF is the preview's: a writer in the source sees what prints.
        if view == DocumentView::Source {
            self.set_document_view(DocumentView::Preview, window, cx);
        }
        true
    }
}

/// Print to `destination` and say how it went.
async fn export_to(
    this: &WeakEntity<EditorPanel>,
    destination: PathBuf,
    cx: &mut AsyncWindowContext,
) {
    let outcome = print_to(this, &destination, cx).await;
    cx.update(|_, cx| match outcome {
        Outcome::Saved { partial } => {
            crate::notices::saved(destination, cx);
            if partial {
                crate::notices::warning(
                    t!("Some images were still loading and are missing from the PDF"),
                    cx,
                );
            }
        }
        Outcome::Failed(detail) => crate::notices::error(t!("Could not save the PDF"), detail, cx),
        Outcome::Refused(detail) => crate::notices::error(t!("Could not save the PDF"), detail, cx),
        Outcome::Quiet => {}
    })
    .ok();
}

/// Wait for the preview to draw the document, have its page lay it out for
/// paper, and save the page as it prints to `destination`.
async fn print_to(
    this: &WeakEntity<EditorPanel>,
    destination: &Path,
    cx: &mut AsyncWindowContext,
) -> Outcome {
    // The page holds the document's text once it has drawn it.
    let mut waited = Duration::ZERO;
    let document = loop {
        let drawn = this.update(cx, |this, cx| {
            this.markdown_document()
                .filter(|document| document.read(cx).is_drawn())
                .cloned()
        });
        match drawn {
            Ok(Some(document)) => break document,
            Err(_) => return Outcome::Quiet,
            Ok(None) if waited >= SHOW_WAIT => {
                return Outcome::Failed(t!("The preview did not open in time."));
            }
            Ok(None) => {}
        }
        cx.background_executor().timer(POLL).await;
        waited += POLL;
    };
    let Some(laid_out) = document.update(cx, |document, cx| {
        (!document.is_printing()).then(|| document.request_print(cx))
    }) else {
        return Outcome::Quiet;
    };
    let timer = cx.background_executor().timer(LAYOUT_WAIT);
    let result = match futures::future::select(laid_out, timer).await {
        Either::Left((Ok(result), _)) => Some(result),
        // The page reloaded, or never answered.
        Either::Left((Err(_), _)) | Either::Right(_) => None,
    };
    let outcome = match result.as_deref() {
        Some(result @ ("drawn" | "timed-out")) => {
            let partial = result == "timed-out";
            // Asked as the page is saved: a draft may have started meanwhile.
            if let Ok(Err(refusal)) = cx.update(|_, cx| permit_copy(destination, cx)) {
                document.update(cx, |document, cx| document.end_print(cx));
                return Outcome::Refused(refusal.message());
            }
            let saved = document.read_with(cx, |document, cx| document.save_print(destination, cx));
            match saved.await {
                Ok(Ok(())) => Outcome::Saved { partial },
                Ok(Err(reason)) => {
                    log::warn!("Export PDF: {reason}");
                    Outcome::Failed(t!("macOS could not write the PDF."))
                }
                Err(_) => Outcome::Failed(t!("macOS could not write the PDF.")),
            }
        }
        Some(_) => Outcome::Failed(t!(
            "The preview cannot read this Markdown, so there is nothing to print."
        )),
        None => Outcome::Failed(t!("The preview stopped before the PDF was ready.")),
    };
    document.update(cx, |document, cx| document.end_print(cx));
    outcome
}
