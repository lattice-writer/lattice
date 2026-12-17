//! Export PDF on a Markdown file's page (`gpui/islands/markdown/print.tsx`):
//! the page lays a copy of the document out for paper and says when it has
//! drawn (`md:print`, `md:printable`), the island saves the page as it prints
//! (`Island::print_pdf`), and the page takes the copy down (`md:print-done`).
//! The panel runs the steps (`editor_panel/export_pdf.rs`).

use std::path::Path;

use futures::channel::oneshot;
use gpui::{App, Context};
use serde_json::{Value, json};

use super::{StructuredDocument, text};

/// The print the page is drawing, if any, and how many were asked for, so
/// each has an id of its own.
#[derive(Default)]
pub(super) struct PendingPrint {
    asked: u64,
    /// From the ask to `end_print`: the page's web view runs one print at a
    /// time.
    busy: bool,
    waiting: Option<(String, oneshot::Sender<String>)>,
}

impl StructuredDocument {
    /// Ask the page to lay the document out for paper. The receiver hears how
    /// it drew: `drawn`; `timed-out`, its images' wait ran out and what has
    /// drawn prints; or `unavailable`, the engine cannot read the text. It
    /// hears nothing (the sender is dropped) when a later print replaces it
    /// or the page is not a Markdown file's.
    pub fn request_print(&mut self, cx: &mut Context<Self>) -> oneshot::Receiver<String> {
        let (sender, receiver) = oneshot::channel();
        let Some(session) = &mut self.markdown else {
            return receiver;
        };
        session.print.asked += 1;
        session.print.busy = true;
        let id = format!("print-{}", session.print.asked);
        session.print.waiting = Some((id.clone(), sender));
        self.post("md:print", json!({ "id": id }), cx);
        receiver
    }

    /// A print is under way, from its ask to `end_print`.
    pub fn is_printing(&self) -> bool {
        self.markdown
            .as_ref()
            .is_some_and(|session| session.print.busy)
    }

    /// The page's `md:printable`, for the print it names.
    pub(super) fn printable(&mut self, payload: &Value) {
        let Some(session) = &mut self.markdown else {
            return;
        };
        let id = text(payload, "id");
        if session.print.waiting.as_ref().map(|(waiting, _)| waiting) != id.as_ref() {
            return;
        }
        if let Some((_, sender)) = session.print.waiting.take() {
            sender
                .send(text(payload, "result").unwrap_or_default())
                .ok();
        }
    }

    /// Save the page, as it prints, to the PDF file `path`.
    pub fn save_print(&self, path: &Path, cx: &App) -> oneshot::Receiver<Result<(), String>> {
        match &self.island {
            Some(island) => island.read(cx).print_pdf(path, cx),
            None => {
                let (sender, receiver) = oneshot::channel();
                sender.send(Err("The page is not open.".to_string())).ok();
                receiver
            }
        }
    }

    /// The print is saved, or given up: the page takes its copy down.
    pub fn end_print(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = &mut self.markdown {
            session.print.busy = false;
            session.print.waiting = None;
        }
        self.post("md:print-done", Value::Null, cx);
    }
}
