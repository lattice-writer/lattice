//! Showing a file in the viewer: reading it, handing it to PDFium, and
//! the lopdf read of its page signatures and link names beside that.

use std::{path::PathBuf, sync::Arc, time::Instant};

use gpui::{AppContext as _, Context, Window};
use lattice_i18n::t;

use super::{HostLoad, PdfView};

impl PdfView {
    /// Show `path`, or show it again after a build: the pages a rebuild did
    /// not change keep their images, the changed ones show their old image
    /// until the new one is drawn, and the scroll position and zoom stay.
    pub fn open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(engine) = self.engine.clone() else {
            return;
        };
        // The host has the PDF now.
        self.host_load = HostLoad::Ready;
        self.opens += 1;
        let reload = self.source.as_ref() == Some(&path) && self.document.is_some();
        if !reload {
            // Another file: what was shown goes at once.
            self.reset(window);
        }
        self.source = Some(path.clone());
        let doc = *self.doc.get_or_insert_with(|| engine.new_document());
        if !self.loading {
            self.loading_since = Instant::now();
        }
        self.loading = true;
        cx.notify();
        self._open_task = Some(cx.spawn_in(window, async move |this, cx| {
            let read = cx
                .background_spawn({
                    let path = path.clone();
                    async move { std::fs::read(&path) }
                })
                .await;
            let bytes = match read {
                Ok(bytes) if bytes.starts_with(b"%PDF-") => bytes,
                Ok(_) => {
                    this.update(cx, |this, cx| {
                        this.failed(t!("The PDF could not be read: it is not a PDF.").into(), cx)
                    })
                    .ok();
                    return;
                }
                Err(error) => {
                    this.update(cx, |this, cx| {
                        this.failed(t!("The PDF could not be read: {0}", error).into(), cx)
                    })
                    .ok();
                    return;
                }
            };
            // One lopdf parse reads each page's signature (lattice-core's
            // `pdf_pages`), which tells a rebuild's changed pages from the
            // rest, and each link's name, beside PDFium's load.
            let bytes: Arc<[u8]> = bytes.into();
            let digest = cx.background_spawn({
                let bytes = bytes.clone();
                async move { lattice_core::review_pdf::digest(&bytes) }
            });
            let analysis = cx.background_spawn({
                let bytes = bytes.clone();
                async move { crate::pdf::named_links::analyse(&bytes) }
            });
            let opened = engine.open(doc, bytes).await;
            let info = match opened {
                Ok(Ok(info)) => info,
                Ok(Err(error)) => {
                    this.update(cx, |this, cx| {
                        if this.source.as_ref() == Some(&path) {
                            this.failed(
                                t!("The PDF could not be read: {0}", format!("{error:#}")).into(),
                                cx,
                            )
                        }
                    })
                    .ok();
                    return;
                }
                Err(_) => {
                    this.update(cx, |this, cx| {
                        if this.source.as_ref() == Some(&path) {
                            this.failed(t!("The PDFium worker stopped.").into(), cx)
                        }
                    })
                    .ok();
                    return;
                }
            };
            let digest = digest.await;
            let generation = info.generation;
            // A rebuild with the pages as they were drawn redraws only those
            // whose signatures changed, so it waits for them while the old
            // images stay on screen. Any other document shows at once, and
            // the signatures join it when they arrive.
            let same_shape = this
                .update(cx, |this, _| {
                    reload
                        && this.source.as_ref() == Some(&path)
                        && this
                            .document
                            .as_ref()
                            .is_some_and(|old| old.info.page_sizes == info.page_sizes)
                })
                .unwrap_or(false);
            if same_shape {
                // The names reach the worker before the pages' text is asked
                // for, so the text the viewer keeps for unchanged pages and
                // the text it reads for changed ones carry them.
                let (signatures, names) = analysis.await;
                this.update_in(cx, |this, window, cx| {
                    if this.source.as_ref() != Some(&path) {
                        return;
                    }
                    // The worker holds these bytes now, so no page is kept.
                    if this.other_engine(&digest) {
                        this.close(window, cx);
                        return;
                    }
                    if !names.is_empty() {
                        engine.set_names(doc, generation, names);
                    }
                    this.shown_digest = Some(digest);
                    this.set_document(info, signatures, reload, window, cx);
                })
                .ok();
                return;
            }
            let shown = this.update_in(cx, |this, window, cx| {
                if this.source.as_ref() != Some(&path) {
                    return false;
                }
                if this.other_engine(&digest) {
                    this.close(window, cx);
                    return false;
                }
                this.shown_digest = Some(digest);
                this.set_document(info, None, reload, window, cx);
                true
            });
            if !matches!(shown, Ok(true)) {
                return;
            }
            let (signatures, names) = analysis.await;
            this.update_in(cx, |this, window, cx| {
                if this.source.as_ref() != Some(&path) {
                    return;
                }
                let current = this
                    .document
                    .as_mut()
                    .filter(|shown| shown.info.generation == generation);
                let Some(shown) = current else {
                    return;
                };
                if shown.signatures.is_none() {
                    shown.signatures = signatures;
                }
                if !names.is_empty() {
                    engine.set_names(doc, generation, names);
                    this.names_arrived(window, cx);
                }
            })
            .ok();
        }));
    }

    /// Link names reached the PDFium worker after pages' text was read, so
    /// the text on screen is read again, with them.
    fn names_arrived(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut stale = false;
        for slot in &mut self.pages {
            if slot.text.is_some() || slot.text_pending.is_some() {
                slot.text = None;
                slot.text_pending = None;
                stale = true;
            }
        }
        if stale {
            self.sync_pages(window, cx);
        }
    }
}
