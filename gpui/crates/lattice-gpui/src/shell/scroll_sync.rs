//! Scrolling the LaTeX or Typst source in front and the project's PDF
//! together. Both panes say what happens to them (`editor_panel/scroll_sync.rs`,
//! `pdf/view/follow.rs`); here `scroll_follow::Follow` decides which leads, and
//! the other is taken to the place in the compile's table: SyncTeX's for
//! LaTeX, the Typst helper's for Typst.
//!
//! Only the docked PDF takes part, and only while it and the source are both
//! on screen.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use gpui::{
    App, Context, Entity, EntityId, Focusable as _, Global, InteractiveElement as _, Subscription,
    Task, Window, actions,
};
use language::BufferSnapshot;
use lattice_core::latex::{
    self, PdfPlace, ScrollMap, SourcePlace,
    scroll_follow::{Carry, Follow, Pane, Report},
};
use lattice_core::project::is_typst_path;
use lattice_i18n::t;
use lattice_ui::components::ToastLevel;

use super::{
    Shell,
    arrange::on_screen,
    commands::{Command, CommandContext, Section},
    parts::Part,
};
use crate::{
    editor_panel::{
        EditorPanel,
        scroll_sync::{Written, pdf_scrolls_with},
    },
    notices::{self, Notice},
    pdf::{FollowEvent, PdfView, PdfViewEvent, preferences},
};

actions!(lattice, [ToggleSyncScroll]);

/// How long the PDF rests in another file before the source goes there, so
/// that scrolling on through a short one opens nothing.
const DWELL: Duration = Duration::from_millis(300);

pub(super) const PART: Part =
    Part {
        install: |window, cx| {
            // The docked PDF's viewer exists once the window does.
            cx.defer_in(window, Shell::start_scroll_sync);
            Box::new(ScrollSync::default())
        },
        views: &[],
        actions: |element, cx| {
            element.on_action(cx.listener(|this, _: &ToggleSyncScroll, window, cx| {
                this.toggle_scroll_sync(window, cx)
            }))
        },
        commands,
    };

/// The one switch is every window's: each redraws its button when it flips.
struct Toggled;

impl Global for Toggled {}

/// What a compile read of the open files, by their paths in the project.
pub(super) struct Buffers(HashMap<String, Written>);

/// Everything one compile left to scroll by, which answers only for the PDF it
/// wrote.
pub(super) struct Table {
    pdf: PathBuf,
    /// The SHA-256 of that PDF's bytes.
    digest: String,
    map: ScrollMap,
    buffers: Buffers,
}

/// The table of the compile that just ended, read before another can start:
/// `buffers` holds the text it read. `typeset` is a Typst compile's table,
/// which its helper read with it; a LaTeX one's is read here from SyncTeX.
pub(super) fn table_of(
    root: &Path,
    document: &str,
    typeset: Option<ScrollMap>,
    digest: Option<&str>,
    buffers: Buffers,
) -> Option<Table> {
    let map = if is_typst_path(document) {
        typeset?
    } else {
        let compiled = (buffers.0.iter())
            .map(|(path, written)| (path.clone(), written.text.clone()))
            .collect();
        latex::scroll_map_as_compiled(root, Some(document), &compiled)
            .inspect_err(|error| log::debug!("no table to scroll by: {error}"))
            .ok()??
    };
    Some(Table {
        pdf: root.join(document).with_extension("pdf"),
        digest: digest?.to_string(),
        map,
        buffers,
    })
}

/// A carry and what it was worked out from: the table, the file, and its
/// buffer as it then was.
struct KeptCarry {
    table: Arc<Table>,
    path: String,
    buffer: EntityId,
    snapshot: BufferSnapshot,
    carry: Arc<Carry>,
}

/// The tables held to scroll by, the newest first: the next compile's is in
/// before its PDF is shown.
#[derive(Default)]
struct Tables(Vec<Arc<Table>>);

impl Tables {
    /// A build of `document` left the PDF at `pdf`: hold its table, which may
    /// be none, in place of anything held for the same bytes. A restated
    /// LaTeX failure leaves the PDF before it, which keeps its table. Typst
    /// writes a PDF only when it succeeds, whatever `rewritten` says of a
    /// file that had no fingerprint before the build. Says whether the build
    /// had a say.
    fn built(
        &mut self,
        document: &str,
        success: bool,
        rewritten: bool,
        pdf: &Path,
        digest: Option<&str>,
        table: Option<Table>,
    ) -> bool {
        let Some(digest) = digest else {
            return false;
        };
        if !(success || (rewritten && !is_typst_path(document))) {
            return false;
        }
        self.0
            .retain(|held| (held.pdf.as_path(), held.digest.as_str()) != (pdf, digest));
        if let Some(table) = table {
            self.0.insert(0, Arc::new(table));
            self.0.truncate(2);
        }
        true
    }

    fn of(&self, pdf: &Path, digest: &str) -> Option<Arc<Table>> {
        let mut held = self.0.iter();
        held.find(|table| table.pdf == pdf && table.digest == digest)
            .cloned()
    }
}

#[derive(Default)]
pub(crate) struct ScrollSync {
    follow: Follow,
    tables: Tables,
    /// The last carry worked out.
    carry: Option<KeptCarry>,
    /// The wait before the source changes file; dropping it calls that off.
    dwell: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

fn commands(context: &CommandContext, out: &mut Vec<Command>) {
    if context.latex_source || context.typst_source {
        out.push(Command::new(
            "sync-scroll",
            t!("Sync scrolling"),
            Section::Navigate,
            ToggleSyncScroll,
        ));
    }
}

fn snapshot_of(editor: &Entity<EditorPanel>, cx: &App) -> Option<(EntityId, BufferSnapshot)> {
    let buffer = editor.read(cx).editor().read(cx).buffer().read(cx);
    let buffer = buffer.as_singleton()?;
    Some((buffer.entity_id(), buffer.read(cx).snapshot()))
}

impl Shell {
    fn start_scroll_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.pdf.read(cx).docked_view().clone();
        let subscriptions = vec![
            cx.subscribe_in(&view, window, Self::on_pdf_follow),
            cx.observe_global::<Toggled>(|this, cx| this.offer_scroll_sync(cx)),
            // The PDF sent to its own window takes no part.
            cx.observe_in(&self.pdf, window, |this, pdf, _, cx| {
                if pdf.read(cx).in_window() {
                    this.stop_scroll_follow(cx);
                }
            }),
        ];
        self.parts.get_mut::<ScrollSync>()._subscriptions = subscriptions;
        self.offer_scroll_sync(cx);
    }

    /// What a compile about to start will read of the open files: `typed`
    /// for those it reads from their editors, what the disk holds of the rest.
    pub(super) fn scroll_buffers(&mut self, typed: HashMap<String, Written>, cx: &App) -> Buffers {
        let mut open: HashMap<_, _> = (self.open_editors().into_iter())
            .filter_map(|editor| {
                let editor = editor.read(cx);
                (!typed.contains_key(editor.relative()))
                    .then(|| (editor.relative().to_string(), editor.written(cx)))
            })
            .collect();
        open.extend(typed);
        Buffers(open)
    }

    /// A build of `document` left a PDF: [`Tables::built`], and what follows
    /// from it on screen.
    pub(super) fn keep_scroll_table(
        &mut self,
        document: &str,
        success: bool,
        rewritten: bool,
        digest: Option<&str>,
        table: Option<Table>,
        cx: &mut Context<Self>,
    ) {
        let Some(pdf) = (self.root(cx)).map(|root| root.join(document).with_extension("pdf"))
        else {
            return;
        };
        let tables = &mut self.parts.get_mut::<ScrollSync>().tables;
        if !tables.built(document, success, rewritten, &pdf, digest, table) {
            return;
        }
        // Neither pane moves for a table: what was under way was read from the
        // one before.
        self.stop_scroll_follow(cx);
        self.offer_scroll_sync(cx);
    }

    /// Drop whatever is under way between the panes: steps, a wait to change
    /// file and the hand on either.
    pub(super) fn stop_scroll_follow(&mut self, cx: &mut Context<Self>) {
        let sync = self.parts.get_mut::<ScrollSync>();
        (sync.follow, sync.dwell) = (Follow::default(), None);
        let view = self.pdf.read(cx).docked_view().clone();
        view.update(cx, |view, _| view.stop_following());
        for editor in self.open_editors() {
            editor.update(cx, |editor, _| editor.stop_following());
        }
    }

    /// The table for the PDF the docked viewer shows.
    fn scroll_table(&self, cx: &App) -> Option<Arc<Table>> {
        let view = self.pdf.read(cx).docked_view().read(cx);
        let (pdf, digest) = view.shown()?;
        self.parts.get::<ScrollSync>().tables.of(pdf, &digest)
    }

    fn offer_scroll_sync(&mut self, cx: &mut Context<Self>) {
        let on = preferences::sync_scroll();
        let ready = self.scroll_table(cx).is_some();
        let view = self.pdf.read(cx).docked_view().clone();
        view.update(cx, |view, cx| view.offer_sync(Some((on, ready)), cx));
        if !(on && ready) {
            self.parts.get_mut::<ScrollSync>().dwell = None;
            for editor in self.open_editors() {
                editor.update(cx, |editor, _| editor.stop_following());
            }
        }
    }

    fn toggle_scroll_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.scroll_table(cx).is_none() {
            let hint = t!("Compile once to sync scrolling");
            notices::show(Notice::new(ToastLevel::Info, hint).key("sync-scroll"), cx);
            return;
        }
        let on = !preferences::sync_scroll();
        preferences::update(|preferences| preferences.sync_scroll = Some(on));
        cx.set_global(Toggled);
        self.offer_scroll_sync(cx);
        // Turned on, the PDF goes to where the source is.
        if on && let Some(editor) = self.active_editor() {
            self.lead_from_source(&editor, cx);
        }
        window.refresh();
    }

    fn on_pdf_follow(
        &mut self,
        _: &Entity<PdfView>,
        event: &PdfViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let PdfViewEvent::Follow(event) = event else {
            return;
        };
        match event {
            FollowEvent::Said(report) => {
                let sync = self.parts.get_mut::<ScrollSync>();
                if sync.follow.hear(Pane::Pdf, *report) && preferences::sync_scroll() {
                    self.lead_from_pdf(window, cx);
                } else if matches!(report, Report::Scrolled { .. } | Report::Press) {
                    // A jump or a click is not the reader scrolling there.
                    sync.dwell = None;
                }
            }
            FollowEvent::Toggle => self.toggle_scroll_sync(window, cx),
            FollowEvent::Shown => self.offer_scroll_sync(cx),
        }
    }

    pub(super) fn on_source_sync(
        &mut self,
        editor: &Entity<EditorPanel>,
        report: Report,
        cx: &mut Context<Self>,
    ) {
        let pane = Pane::Source(editor.entity_id().as_u64());
        let sync = self.parts.get_mut::<ScrollSync>();
        // The reader is busy in the source: it stays on this file.
        if matches!(report, Report::Hand(..) | Report::Press | Report::Wrote) {
            sync.dwell = None;
        }
        if sync.follow.hear(pane, report) && preferences::sync_scroll() {
            self.lead_from_source(editor, cx);
        }
    }

    /// Whether the docked PDF is on screen.
    fn docked_pdf_in_front(&self, cx: &App) -> bool {
        !self.pdf.read(cx).in_window() && on_screen(self.workspace.read(cx), "pdf")
    }

    /// Whether `editor` shows source that scrolls with the PDF, on screen.
    fn source_in_front(&self, editor: &Entity<EditorPanel>, cx: &App) -> bool {
        editor.read(cx).scrolls_with_pdf(cx)
            && self
                .view_of_editor(editor)
                .is_some_and(|view| on_screen(self.workspace.read(cx), &view))
    }

    /// The source line in the middle of the PDF's view.
    fn pdf_middle(&self, table: &Table, cx: &App) -> Option<SourcePlace> {
        let view = self.pdf.read(cx).docked_view().read(cx);
        let (page, y, edges) = view.middle_place()?;
        table.map.source_place(PdfPlace { page, y }, &edges)
    }

    /// The carry between `editor`'s text and what `table` was compiled from:
    /// by the buffer's own record of its edits where it was open then, else by
    /// comparing the texts.
    fn carry(
        &mut self,
        table: &Arc<Table>,
        path: &str,
        editor: &Entity<EditorPanel>,
        cx: &App,
    ) -> Option<Arc<Carry>> {
        let (buffer, now) = snapshot_of(editor, cx)?;
        let sync = self.parts.get_mut::<ScrollSync>();
        if let Some(kept) = &sync.carry
            && Arc::ptr_eq(&kept.table, table)
            && (kept.path.as_str(), kept.buffer) == (path, buffer)
            && kept.snapshot.version() == now.version()
        {
            return Some(kept.carry.clone());
        }
        let carry = Arc::new(match table.buffers.0.get(path) {
            Some(then) if then.buffer == buffer => Carry::from_edits(
                now.edits_since::<language::Point>(&then.version)
                    .map(|edit| {
                        let ends = |range: std::ops::Range<language::Point>| {
                            (range.start.row, range.start.column)..(range.end.row, range.end.column)
                        };
                        (ends(edit.old), ends(edit.new))
                    }),
                &then.text,
                &now.text(),
            ),
            _ => Carry::new(table.map.text(path)?, &now.text()),
        });
        sync.carry = Some(KeptCarry {
            table: table.clone(),
            path: path.to_string(),
            buffer,
            snapshot: now,
            carry: carry.clone(),
        });
        Some(carry)
    }

    fn lead_from_source(&mut self, editor: &Entity<EditorPanel>, cx: &mut Context<Self>) {
        let Some(table) = self.scroll_table(cx) else {
            return;
        };
        if !self.docked_pdf_in_front(cx) || !self.source_in_front(editor, cx) {
            return;
        }
        let path = editor.read(cx).relative().to_string();
        let line = editor.update(cx, |editor, cx| editor.middle_line(cx));
        let (Some(line), Some(carry)) = (line, self.carry(&table, &path, editor, cx)) else {
            return;
        };
        let then = carry.to_compiled(line);
        let view = self.pdf.read(cx).docked_view().clone();
        let edges = view.read(cx).page_edges();
        // A file the table does not read (`\subfile`, `\import`) moves nothing.
        let place = table
            .map
            .pdf_place(&path, then as u32 + 1, then.fract(), &edges);
        if let Some(place) = place {
            view.update(cx, |view, cx| view.follow_to(place.page, place.y, cx));
        }
    }

    fn lead_from_pdf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(table), Some(editor)) = (self.scroll_table(cx), self.active_editor()) else {
            return;
        };
        if !self.docked_pdf_in_front(cx) || !self.source_in_front(&editor, cx) {
            return;
        }
        let Some(place) = self.pdf_middle(&table, cx) else {
            return;
        };
        // A file already on screen beside this one is followed where it is.
        let shown = (self.open_editors().into_iter()).find(|other| {
            other.read(cx).relative() == place.path && self.source_in_front(other, cx)
        });
        let Some(shown) = shown else {
            self.follow_after_dwell(&editor, &place.path, window, cx);
            return;
        };
        self.parts.get_mut::<ScrollSync>().dwell = None;
        let Some(carry) = self.carry(&table, &place.path, &shown, cx) else {
            return;
        };
        let line = carry.to_current(f64::from(place.line - 1) + place.fraction);
        shown.update(cx, |editor, cx| editor.follow_to_line(line, window, cx));
    }

    /// The PDF has scrolled into `path`, which is not on screen: change
    /// `editor`'s place for it once the PDF has rested there. Each scroll of
    /// the PDF starts the wait again.
    fn follow_after_dwell(
        &mut self,
        editor: &Entity<EditorPanel>,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        editor.update(cx, |editor, _| editor.stop_following());
        let from = editor.downgrade();
        let typed = snapshot_of(editor, cx).map(|(_, text)| text.version().clone());
        let wait = pdf_scrolls_with(path).then(|| {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(DWELL).await;
                this.update_in(cx, |this, window, cx| {
                    // Another tab chosen or text typed meanwhile: the writer
                    // is at work here.
                    let Some(from) = from.upgrade() else {
                        return;
                    };
                    if this.active_editor().as_ref() == Some(&from)
                        && snapshot_of(&from, cx).map(|(_, text)| text.version().clone()) == typed
                    {
                        this.change_file(&from, window, cx);
                    }
                })
                .ok();
            })
        });
        self.parts.get_mut::<ScrollSync>().dwell = wait;
    }

    /// Put the file in the middle of the PDF's view in front in place of
    /// `from`, without taking the keyboard from anything but `from`.
    fn change_file(
        &mut self,
        from: &Entity<EditorPanel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(table), Some(root)) = (self.scroll_table(cx), self.root(cx)) else {
            return;
        };
        if !preferences::sync_scroll()
            || !self.docked_pdf_in_front(cx)
            || !self.source_in_front(from, cx)
        {
            return;
        }
        let Some(place) = self.pdf_middle(&table, cx) else {
            return;
        };
        let file = root.join(&place.path);
        if place.path == from.read(cx).relative()
            || !pdf_scrolls_with(&place.path)
            || !file.is_file()
        {
            return;
        }
        let had_keyboard = from.focus_handle(cx).contains_focused(window, cx);
        // Read first: opening may close `from`, where it is the preview.
        let from_panel = self.panel_of_editor(from, cx);
        let Some(editor) = self.follow_look(file, window, cx) else {
            return;
        };
        let covered = from_panel == self.panel_of_editor(&editor, cx);
        // A `from` still on screen keeps being the editor the writer is in.
        if covered || !had_keyboard {
            self.set_active_editor(Some(editor.downgrade()), cx);
        }
        // Covered, `from` is drawn no longer and would swallow every key.
        if covered && had_keyboard {
            window.focus(&editor.focus_handle(cx), cx);
        }
        self.follow_active_document(cx);
        self.refresh_outline(window, cx);
        self.follow_once_drawn(editor, 4, window, cx);
    }

    /// The panel `editor`'s tab is in.
    fn panel_of_editor(&self, editor: &Entity<EditorPanel>, cx: &App) -> Option<String> {
        let view = self.view_of_editor(editor)?;
        let doc = self.document(cx);
        Some(trellis::model::panel_of_view(&doc, &view)?.id.clone())
    }

    /// An editor just put in front knows no lines in view until it is drawn.
    fn follow_once_drawn(
        &mut self,
        editor: Entity<EditorPanel>,
        frames: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.on_next_frame(window, move |this, window, cx| {
            if editor
                .update(cx, |editor, cx| editor.middle_line(cx))
                .is_some()
            {
                this.lead_from_pdf(window, cx);
            } else if frames > 0 {
                this.follow_once_drawn(editor, frames - 1, window, cx);
            }
        });
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use lattice_core::latex::{TypesetFile, TypesetMark};

    use super::*;

    /// The approved plan keeps the last table through a failed compile, and a
    /// table answers only for the compile that wrote its PDF.
    #[test]
    fn a_table_outlives_a_failed_compile_and_not_a_newer_one() {
        let pdf = Path::new("/paper/book.pdf");
        let file = TypesetFile {
            path: "book.typ".into(),
            text: "Text.\n".into(),
            includes: Vec::new(),
        };
        let marks = [72.0, 96.0].map(|x| TypesetMark {
            file: 0,
            line: 1,
            page: 1,
            x,
            y: 96.0,
        });
        let table = || Table {
            pdf: pdf.to_path_buf(),
            digest: "first".into(),
            map: ScrollMap::typeset(std::slice::from_ref(&file), 0, &marks, 1).unwrap(),
            buffers: Buffers(HashMap::new()),
        };
        let mut tables = Tables::default();
        tables.built("book.typ", true, true, pdf, Some("first"), Some(table()));

        // Failed, over a PDF the build had no fingerprint of.
        tables.built("book.typ", false, true, pdf, Some("first"), None);
        assert!(tables.of(pdf, "first").is_some());

        // Written again with the same bytes, and no table came with it.
        tables.built("book.typ", true, false, pdf, Some("first"), None);
        assert!(tables.of(pdf, "first").is_none());

        // LaTeX writes a PDF past its errors.
        tables.built("book.tex", true, true, pdf, Some("first"), Some(table()));
        tables.built("book.tex", false, false, pdf, Some("first"), None);
        assert!(tables.of(pdf, "first").is_some());
        tables.built("book.tex", false, true, pdf, Some("first"), None);
        assert!(tables.of(pdf, "first").is_none());
    }
}
