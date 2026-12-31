//! Saving, as the Tauri app's open documents save (`use-document-save.ts`,
//! `use-document-autosave.ts`): after a pause in typing, on leaving the
//! editor and when its tab closes, one save at a time, through lattice-core's
//! editor transaction with the text the buffer grew from as the base of a
//! three-way merge.

use std::time::Duration;

use anyhow::Result;
use futures::{FutureExt as _, channel::oneshot};
use gpui::{AppContext as _, Context, Task};
use lattice_core::project as core_project;
use lattice_i18n::t;

use super::{DiskVersion, EditorPanel, EditorPanelEvent, Landed, SaveStatus, vanished_key};
use crate::history::review_mode::store::Source;
use crate::notices;

/// The pause in typing after which the file saves; a build follows each save.
const AUTOSAVE_DELAY: Duration = Duration::from_millis(1200);

/// Write the buffer over `base`. What the writer typed keeps what they allowed
/// about the file (`apply_writer_save`); text from elsewhere does not.
fn write_text(
    root: &std::path::Path,
    relative: String,
    content: String,
    base: Option<String>,
    typed: bool,
) -> Result<core_project::EditorWriteResult, String> {
    if typed {
        core_project::apply_writer_save(root, relative, content, base)
    } else {
        core_project::apply_editor_transaction(root, relative, content, base, None)
    }
}

impl EditorPanel {
    /// Save after a pause in typing, then build.
    pub(super) fn schedule_autosave(&mut self, cx: &mut Context<Self>) {
        if !self.is_dirty(cx) {
            self._autosave = None;
            return;
        }
        // Only the wait is replaced by the next keystroke; a save it started
        // runs on.
        self._autosave = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AUTOSAVE_DELAY).await;
            this.update(cx, |this, cx| this.save_for_build(cx)).ok();
        }));
    }

    /// The writer left the editor: save now, and build when there was
    /// something to save.
    pub(super) fn leave(&mut self, cx: &mut Context<Self>) {
        if !self.is_dirty(cx) {
            return;
        }
        self._autosave = None;
        self.save_for_build(cx);
    }

    /// The tab left the dock: what it holds is saved first, unless the file
    /// went from disk, where closing the tab discards it.
    pub(super) fn flush(&mut self, cx: &mut Context<Self>) {
        if self.vanished.is_some() {
            notices::dismiss(&vanished_key(&self.relative), cx);
            return;
        }
        if self.closed || !self.is_dirty(cx) {
            return;
        }
        self._autosave = None;
        self.save(cx).detach();
    }

    /// The app is quitting and no task on the main thread runs again: write
    /// what the buffer holds now, on this thread, merging as a save does. A
    /// write already under way lands first (it needs nothing from this
    /// thread), and the buffer grew from the text it sent. The project
    /// path it wrote, if it wrote.
    pub fn write_before_quit(&mut self, cx: &mut Context<Self>) -> Option<String> {
        if self.closed || self.vanished.is_some() || !self.is_dirty(cx) {
            return None;
        }
        let content = self.buffer.read(cx).text();
        let landing = self.writing.clone().map(futures::executor::block_on);
        let (base, typed_only) = quit_write(self.outside_text, self.saved_text.clone(), landing);
        if content == base {
            return None;
        }
        let root = self.project.read(cx).root().to_path_buf();
        if let Err(error) = write_text(
            &root,
            self.relative.clone(),
            content,
            Some(base),
            typed_only,
        ) {
            log::error!("could not save {} before quitting: {error}", self.relative);
            return None;
        }
        Some(self.relative.clone())
    }

    fn save_for_build(&mut self, cx: &mut Context<Self>) {
        let save = self.save(cx);
        cx.spawn(async move |this, cx| {
            if let Ok(true) = save.await {
                this.update(cx, |_, cx| cx.emit(EditorPanelEvent::SavedForBuild))
                    .ok();
            }
        })
        .detach();
    }

    /// Write the buffer to disk, after any save already under way. Resolves
    /// true when the buffer is on disk (nothing to write counts), false when
    /// the write is held or failed, which the save slot and a notice report.
    /// The save runs to its end even if the returned task is dropped or the
    /// tab closes, so a write is never cut off halfway through its
    /// bookkeeping.
    pub fn save(&mut self, cx: &mut Context<Self>) -> Task<Result<bool>> {
        let previous = self.save_queue.take();
        self.saves_pending += 1;
        self.save_generation += 1;
        let (done, settled) = oneshot::channel::<()>();
        let queued: Task<()> = cx.background_spawn(async move {
            settled.await.ok();
        });
        self.save_queue = Some(queued.shared());
        let (answer, answered) = oneshot::channel::<Result<bool>>();
        let panel = cx.entity();
        cx.spawn(async move |this, cx| {
            if let Some(previous) = previous {
                previous.await;
            }
            let result = match this.update(cx, |this, cx| this.write(cx)) {
                Ok(write) => write.await,
                Err(error) => Err(error),
            };
            this.update(cx, |this, cx| {
                this.saves_pending -= 1;
                cx.notify();
            })
            .ok();
            done.send(()).ok();
            answer.send(result).ok();
            drop(panel);
        })
        .detach();
        cx.background_spawn(async move {
            answered
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("the save stopped before it ended")))
        })
    }

    fn write(&mut self, cx: &mut Context<Self>) -> Task<Result<bool>> {
        let (content, version) = {
            let buffer = self.buffer.read(cx);
            (buffer.text(), buffer.version())
        };
        if self.vanished.is_none() && (!self.is_dirty(cx) || content == self.saved_text) {
            // Nothing of the writer's to write: a clean buffer (one whose
            // reload is still on its way included), or edits typed and
            // undone back to the saved text.
            if self.is_dirty(cx) {
                self.buffer
                    .update(cx, |buffer, cx| buffer.did_save(version, None, cx));
            }
            if matches!(self.status, SaveStatus::Failed(_)) {
                self.status = SaveStatus::Saved;
                cx.notify();
            }
            return Task::ready(Ok(true));
        }
        // The file left its path while these edits were unsaved: writing
        // them waits for the writer's choice, offered again here, unless
        // they chose to recreate it, when there is no file to merge with.
        if let Some(vanished) = &self.vanished
            && !vanished.recreate
        {
            self.announce_vanished(cx);
            return Task::ready(Ok(false));
        }
        let recreating = self.vanished.is_some();
        let root = self.project.read(cx).root().to_path_buf();
        let relative = self.relative.clone();
        let base = (!recreating).then(|| self.saved_text.clone());
        self.status = SaveStatus::Saving;
        cx.notify();
        let outside = std::mem::take(&mut self.outside_text);
        let (landed, landing) = oneshot::channel::<Landed>();
        self.writing = Some(landing.shared());
        let written = cx.background_spawn({
            let content = content.clone();
            let relative = relative.clone();
            async move {
                let written = write_text(&root, relative, content.clone(), base, !outside);
                let ended = if written.is_ok() {
                    Ok(content)
                } else {
                    Err(outside)
                };
                landed.send(ended).ok();
                written
            }
        });
        cx.spawn(async move |this, cx| {
            let written = written.await;
            let merged = this.update(cx, |this, cx| {
                this.writing = None;
                let result = match written {
                    Ok(result) => result,
                    Err(error) => {
                        this.outside_text |= outside;
                        this.status = SaveStatus::Failed(error.clone().into());
                        notices::error(
                            t!("Could not save {failedPath}", failedPath = relative),
                            error,
                            cx,
                        );
                        cx.notify();
                        return None;
                    }
                };
                if recreating {
                    this.vanished = None;
                    notices::dismiss(&vanished_key(&relative), cx);
                }
                let written_text = normalize_breaks(&result.content);
                let same_file = this.relative == relative;
                let typed_on = this.buffer.read(cx).version() != version;
                if result.had_conflicts {
                    notices::warning(
                        t!(
                            "Kept overlapping external edits in {path} with conflict markers.",
                            path = relative
                        ),
                        cx,
                    );
                }
                // The saved text is the base the next save merges against,
                // so it must be what the buffer grew from: when this save
                // merged in an outside edit, the buffer grew from `content`
                // until the merge comes back into it, and if typing goes on
                // before it does, the next save merges again.
                this.saved_text = if written_text != content {
                    content.clone()
                } else {
                    written_text.clone()
                };
                // The next check reads the file whatever its version: an
                // outside write may land between this save and its stat.
                this.disk = DiskVersion::Unread;
                this.status = SaveStatus::Saved;
                this.note_saved(cx);
                log::debug!("saved {relative}");
                this.buffer
                    .update(cx, |buffer, cx| buffer.did_save(version.clone(), None, cx));
                this.count_words(cx);
                cx.emit(EditorPanelEvent::Saved);
                cx.notify();
                // A merge brought in edits made outside: the buffer takes
                // them when nothing was typed meanwhile.
                (written_text != content && same_file && !typed_on).then_some(written_text)
            })?;
            let Some(merged) = merged else {
                return this.update(cx, |this, _| this.status == SaveStatus::Saved);
            };
            this.update(cx, |this, cx| {
                // Signed as the outside's before the buffer takes it.
                this.review_seen(&merged, Source::Disk, cx);
                this.replace_text(merged, cx)
            })?;
            Ok(true)
        })
    }

    /// Put `text` in the buffer as what is on disk, and take it as the saved
    /// text, as a reload does: the change is computed as a diff so the caret
    /// and scroll stay where the text allows, it is not the writer's to undo,
    /// and the buffer is clean after it. Until it lands the disk check waits
    /// and the saved text stays what the buffer grew from, so a save
    /// meanwhile merges against that. Typing while the diff is computed
    /// keeps the buffer as typed, with the disk version unread, so the next
    /// save merges `text` in.
    pub(super) fn replace_text(&mut self, text: String, cx: &mut Context<Self>) {
        self.saves_pending += 1;
        let diff = self
            .buffer
            .update(cx, |buffer, cx| buffer.diff(text.clone(), cx));
        cx.spawn(async move |this, cx| {
            let diff = diff.await;
            this.update(cx, |this, cx| {
                this.saves_pending -= 1;
                let replaced = this.buffer.update(cx, |buffer, cx| {
                    if buffer.version() != diff.base_version {
                        return false;
                    }
                    buffer.finalize_last_transaction();
                    if let Some(transaction) = buffer.apply_diff(diff, cx) {
                        buffer.forget_transaction(transaction);
                    }
                    let version = buffer.version();
                    buffer.did_save(version, None, cx);
                    true
                });
                if replaced {
                    this.saved_text = text;
                    this.count_words(cx);
                } else {
                    this.disk = DiskVersion::Unread;
                }
            })
            .ok();
        })
        .detach();
    }
}

/// `text` with "\n" line breaks, as the buffer holds it. lattice-core puts
/// a CRLF file's own breaks back on save (project/editor_save.rs).
pub(crate) fn normalize_breaks(text: &str) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_breaks_normalize_to_the_buffers() {
        assert_eq!(normalize_breaks("a\r\nb\r\n"), "a\nb\n");
        assert_eq!(normalize_breaks("a\rb"), "a\nb");
        assert_eq!(normalize_breaks("plain\n"), "plain\n");
    }
}

/// What a write made while quitting replaces, and whether all it adds is the
/// writer's own typing. `outside` is whether text from elsewhere is still to
/// be written, `landing` the write that was under way.
fn quit_write(
    outside: bool,
    saved: String,
    landing: Option<Result<Landed, oneshot::Canceled>>,
) -> (String, bool) {
    match landing {
        None => (saved, !outside),
        Some(Ok(Ok(written))) => (written, !outside),
        Some(Ok(Err(held_outside))) => (saved, !outside && !held_outside),
        Some(Err(_)) => (saved, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The review's rule for quitting while a save runs: what was typed stays
    /// the writer's own, unless text from elsewhere is, or may be, in what
    /// still has to be written.
    #[test]
    fn typing_during_a_save_is_still_the_writers_own_at_quit() {
        let saved = || "old".to_string();
        let landed = |ended| Some(Ok(ended));
        assert_eq!(
            quit_write(false, saved(), landed(Ok("sent".to_string()))),
            ("sent".to_string(), true)
        );
        assert_eq!(quit_write(false, saved(), None), (saved(), true));
        assert_eq!(quit_write(true, saved(), None), (saved(), false));
        assert_eq!(
            quit_write(false, saved(), landed(Err(false))),
            (saved(), true)
        );
        assert_eq!(
            quit_write(false, saved(), landed(Err(true))),
            (saved(), false)
        );
        assert_eq!(
            quit_write(false, saved(), Some(Err(oneshot::Canceled))),
            (saved(), false)
        );
    }
}
