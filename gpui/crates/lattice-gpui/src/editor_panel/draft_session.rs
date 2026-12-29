//! Timed drafting on one file: write forward until the time is up. The lock
//! and the only way to type are `lattice_editor::draft`; here are the session
//! (start, clock, saving, end) and the keys on the panel.

use std::{
    path::Path,
    time::{Duration, Instant, SystemTime},
};

use editor::{SelectionEffects, ToPoint as _, scroll::Autoscroll};
use gpui::{App, Context, FocusHandle, Focusable as _, Subscription, Task, Window};
use language::{Bias, Point, PointUtf16, Unclipped};
use lattice_editor::draft::DraftGate;
use lattice_i18n::t;
use lattice_ui::components::ToastLevel;

use super::{DocumentView, EditorPanel, EditorPanelEvent};
use crate::notices::{self, Notice};

mod cards;
mod count;
mod keys;
mod page;

gpui::actions!(
    lattice,
    [
        /// Open the Timed drafting card on the active file.
        StartTimedDraft
    ]
);

/// Minutes a draft can run; 0 is no limit.
const DURATIONS: [u16; 8] = [5, 10, 15, 25, 45, 60, 90, 0];
const TICK: Duration = Duration::from_millis(250);
/// Spec: changed text is saved this often while drafting, without a build.
const SAVE_EVERY: Duration = Duration::from_secs(5);
/// How long the end of a draft waits for the page.
const PAGE_ANSWER: Duration = Duration::from_millis(500);
const NOTICE: Duration = Duration::from_millis(1600);
const END_CARD: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(crate) struct Session {
    state: State,
    /// The source stands in for a visual view or preview while drafting.
    source_only: bool,
    page_caret: Option<(u32, u32)>,
    /// The LaTeX page has a composition under way.
    page_composing: bool,
}

#[derive(Default)]
enum State {
    #[default]
    Off,
    Choosing {
        minutes: u16,
        focus: FocusHandle,
    },
    Running(Running),
    Ended {
        words: usize,
        minutes: u64,
        timed_out: bool,
        _fade: Task<()>,
    },
}

struct Running {
    /// Wall-clock, so that time asleep counts.
    started: SystemTime,
    minutes: u16,
    confirming: bool,
    notice: Option<(keys::Refused, Task<()>)>,
    /// The Markdown view to go back to.
    came_from: Option<DocumentView>,
    /// An end waiting for the page's last words: whether time ran out.
    finishing: Option<(bool, Task<()>)>,
    saved: Instant,
    /// The second the status bar last showed.
    shown: u64,
    /// Whether the editor took typing when last seen (Vim's modes).
    inserting: bool,
    _tick: Task<()>,
    _editor: Subscription,
}

impl Running {
    fn elapsed(&self) -> Duration {
        self.started.elapsed().unwrap_or_default()
    }

    fn time_up(&self) -> bool {
        self.minutes > 0 && self.elapsed() >= Duration::from_secs(u64::from(self.minutes) * 60)
    }
}

impl Session {
    pub(super) fn shows_source_only(&self) -> bool {
        self.source_only
    }
}

impl EditorPanel {
    pub(crate) fn drafting(&self, cx: &App) -> bool {
        self.lattice.read(cx).draft().is_some()
    }

    /// [`Self::drafting`] for what the source editor draws, such as a hover
    /// card: reading the editor while it is being updated panics.
    pub(super) fn draft_running(&self) -> bool {
        matches!(self.draft_session.state, State::Running(_))
    }

    /// Whether a draft can start here: a text file that may be edited.
    pub(crate) fn can_draft(&self, cx: &App) -> bool {
        self.structured.is_none()
            && self.vanished.is_none()
            && !self.drafting(cx)
            && !self.editor.read(cx).read_only(cx)
    }

    /// For scenarios: as if the running session's time had passed.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn expire_draft(&mut self) {
        if let State::Running(running) = &mut self.draft_session.state {
            running.started -= Duration::from_secs(u64::from(running.minutes) * 60);
        }
    }

    pub(crate) fn open_draft_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_draft(cx) {
            return;
        }
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let remembered = crate::settings::get(cx).appearance.draft_minutes;
        self.draft_session.state = State::Choosing {
            minutes: remembered,
            focus,
        };
        self.clear_the_caret_line(window, cx);
        self.clear_the_page_caret_line(cx);
        cx.notify();
    }

    pub(crate) fn close_draft_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.draft_session.state, State::Choosing { .. }) {
            // A visual view hides the source editor: back to what shows.
            window.focus(&gpui::Focusable::focus_handle(self, cx), cx);
            if self.drafts_in_page() {
                self.focus_markdown_page(window, cx);
            }
        }
        self.draft_session.state = State::Off;
        cx.notify();
    }

    /// The card sits over the bottom of the editor; a caret down there is
    /// scrolled up out of its way.
    fn clear_the_caret_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            let Some(lines) = editor.visible_line_count() else {
                return;
            };
            let snapshot = editor.snapshot(window, cx);
            let caret = editor.selections.newest_display(&snapshot.display_snapshot);
            let below = f64::from(caret.head().row().0) - editor.scroll_position(cx).y;
            if below > lines / 2. {
                editor.request_autoscroll(editor::scroll::Autoscroll::center(), cx);
            }
        });
    }

    /// Lock the file and start writing at the caret, for `minutes` (0: no
    /// limit).
    pub(crate) fn start_draft(
        &mut self,
        minutes: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_draft(cx) {
            return;
        }
        // A Markdown page and a `.tex` file's Visual view draft in place;
        // elsewhere the source takes a visual view's place. The gate reads the
        // source editor's caret, so the page's is taken there first.
        let at = self.page_caret(cx);
        let on_page = self.shows_latex_visual(cx);
        let paged = self.has_markdown_page();
        self.draft_session.source_only = !(paged || on_page);
        self.draft_session.page_composing = false;
        self.sync_latex_view(window, cx);
        let came_from = self
            .views
            .as_ref()
            .map(|views| views.view())
            .filter(|view| *view == DocumentView::Preview && !paged);
        if came_from.is_some() {
            self.set_document_view(DocumentView::Source, window, cx);
        }
        if let Some(at) = at {
            self.editor.update(cx, |editor, cx| {
                editor.change_selections(
                    SelectionEffects::scroll(Autoscroll::center()),
                    window,
                    cx,
                    |selections| selections.select_ranges([at..at]),
                );
            });
        }
        let file = self.path.clone();
        self.lattice
            .update(cx, |lattice, cx| lattice.start_draft(file, window, cx));
        // Conflict choices show only where the file can be edited.
        self.paint_conflicts(cx);
        if let Some(page) = self.markdown_document().cloned() {
            self.show_page_draft(&page, cx);
        }
        self.focus_writing(window, cx);
        let tick = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this
                    .update_in(cx, |this, window, cx| this.draft_tick(window, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        self.draft_session.state = State::Running(Running {
            started: SystemTime::now(),
            minutes,
            confirming: false,
            notice: None,
            came_from,
            finishing: None,
            saved: Instant::now(),
            shown: 0,
            inserting: true,
            _tick: tick,
            _editor: cx.observe_in(&self.editor, window, |this, _, window, cx| {
                this.follow_vim_mode(window, cx)
            }),
        });
        // Vim starts in insert mode. The editor has to be drawn before it
        // can take the action.
        if !on_page && !self.drafts_in_page() {
            cx.on_next_frame(window, |this, window, cx| {
                if let Some(gate) = this.draft_gate(cx)
                    && !gate.update(cx, |gate, cx| gate.takes_input(window, cx))
                {
                    window.dispatch_action(Box::new(vim::SwitchToInsertMode), cx);
                }
            });
        }
        self.forward_latex_draft(cx);
        cx.emit(EditorPanelEvent::Drafting);
        cx.notify();
    }

    /// The 1-based line a draft started now would write on.
    pub(crate) fn draft_start_line(&self, cx: &App) -> u32 {
        let at = self.page_caret(cx).unwrap_or_else(|| {
            let editor = self.editor.read(cx);
            let text = editor.buffer().read(cx).snapshot(cx);
            editor.selections.newest_anchor().head().to_point(&text)
        });
        at.row + 1
    }

    /// Where the writer is in a visual view, as a place in the source; `None`
    /// when the source editor's own caret is the writer's.
    fn page_caret(&self, cx: &App) -> Option<Point> {
        // The LaTeX page mirrors its caret into the source editor.
        if self.shows_latex_visual(cx) {
            let editor = self.editor.read(cx);
            let text = editor.buffer().read(cx).snapshot(cx);
            return Some(editor.selections.newest_anchor().head().to_point(&text));
        }
        let view = self.views.as_ref()?.view();
        let (line, column) = self
            .draft_session
            .page_caret
            .filter(|_| view != DocumentView::Source && self.markdown_document().is_some())?;
        let text = self.buffer.read(cx).snapshot();
        let at = PointUtf16::new(line.saturating_sub(1), column);
        Some(text.point_utf16_to_point(text.clip_point_utf16(Unclipped(at), Bias::Left)))
    }

    /// The writer's caret in the Markdown page, a 1-based line and 0-based
    /// UTF-16 column, or `None` once the source editor has been used since.
    pub(super) fn note_page_caret(&mut self, caret: Option<(u32, u32)>) {
        self.draft_session.page_caret = caret;
    }

    fn draft_gate(&self, cx: &App) -> Option<gpui::Entity<DraftGate>> {
        self.lattice.read(cx).draft().cloned()
    }

    /// Coming back to insert mode goes back to the writing point, wherever
    /// the reading in normal mode left the caret.
    fn follow_vim_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(gate) = self.draft_gate(cx) else {
            return;
        };
        let inserting = gate.update(cx, |gate, cx| gate.takes_input(window, cx));
        let State::Running(running) = &mut self.draft_session.state else {
            return;
        };
        if std::mem::replace(&mut running.inserting, inserting) != inserting && inserting {
            gate.update(cx, |gate, cx| gate.return_to_point(window, cx));
        }
    }

    fn draft_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(gate) = self.draft_gate(cx) else {
            return;
        };
        let page = self.markdown_document().map(|page| page.read(cx));
        // A page's composition is let finish while the page is up.
        let page_composing = page.is_some_and(|page| page.composing_in_page())
            || (self.draft_session.page_composing && self.shows_latex_visual(cx));
        let page_focused = page
            .and_then(|page| page.focus_handle(cx))
            .is_some_and(|focus| focus.contains_focused(window, cx));
        let composing = gate.update(cx, |gate, cx| gate.composing(window, cx)) || page_composing;
        let focused = self.editor.focus_handle(cx).is_focused(window) || page_focused;
        let dirty = self.is_dirty(cx);
        let State::Running(running) = &mut self.draft_session.state else {
            return;
        };
        // A composition under way is let finish; one left behind in another
        // file is committed by the end.
        if running.time_up() && !(composing && focused) && !page_composing {
            self.request_end(true, window, cx);
            return;
        }
        let second = running.elapsed().as_secs();
        if std::mem::replace(&mut running.shown, second) != second {
            cx.notify();
        }
        if dirty && !composing && !page_composing && running.saved.elapsed() >= SAVE_EVERY {
            running.saved = Instant::now();
            self.save(cx).detach();
        }
    }

    /// The words the draft that just ended counted, while its card is up.
    // Only the macOS journeys call it.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn drafted_words(&self) -> Option<usize> {
        match self.draft_session.state {
            State::Ended { words, .. } => Some(words),
            _ => None,
        }
    }

    /// End the draft, unlock the file and give back what was written.
    // Only the macOS journeys call it.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn finish_draft(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        self.end_draft(false, window, cx)
    }

    /// End the draft, after a Markdown page has written what it still holds:
    /// those words count too.
    pub(crate) fn request_end(
        &mut self,
        timed_out: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = self
            .markdown_document()
            .filter(|_| self.has_markdown_page())
            .cloned();
        let State::Running(running) = &mut self.draft_session.state else {
            return;
        };
        let Some(page) = page else {
            self.end_draft(timed_out, window, cx);
            return;
        };
        if running.finishing.is_some() {
            return;
        }
        // A page that never answers does not hold the draft open.
        let timeout = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(PAGE_ANSWER).await;
            this.update_in(cx, |this, window, cx| this.page_finished(window, cx))
                .ok();
        });
        running.finishing = Some((timed_out, timeout));
        page.update(cx, |page, cx| page.finish_page_draft(cx));
    }

    fn page_finished(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let State::Running(Running {
            finishing: Some((timed_out, _)),
            ..
        }) = &self.draft_session.state
        {
            self.end_draft(*timed_out, window, cx);
        }
    }

    fn end_draft(
        &mut self,
        timed_out: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let written = self
            .lattice
            .update(cx, |lattice, cx| lattice.finish_draft(window, cx))?;
        let State::Running(running) = std::mem::take(&mut self.draft_session.state) else {
            return Some(written);
        };
        let minutes = if timed_out {
            u64::from(running.minutes)
        } else {
            ((running.elapsed().as_secs() + 30) / 60).max(1)
        };
        self.paint_conflicts(cx);
        self.draft_session.source_only = false;
        self.sync_latex_view(window, cx);
        self.forward_latex_draft(cx);
        if let Some(page) = self.markdown_document().cloned() {
            self.show_page_draft(&page, cx);
        }
        if let Some(view) = running.came_from {
            self.set_document_view(view, window, cx);
        }
        let fade = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(END_CARD).await;
            this.update(cx, |this, cx| {
                this.draft_session.state = State::Off;
                cx.notify();
            })
            .ok();
        });
        self.draft_session.state = State::Ended {
            words: count::count(&written, self.is_latex_source()),
            minutes,
            timed_out,
            _fade: fade,
        };
        cx.emit(EditorPanelEvent::Drafting);
        cx.notify();
        Some(written)
    }

    fn is_latex_source(&self) -> bool {
        super::latex_view::is_latex_document(&self.path)
    }
}

/// Whether a command that would change written text has to wait for a draft,
/// saying so: true when a drafted file is one it `touches`. Every command of
/// the writer's that rewrites project files on disk asks first.
pub(crate) fn waits_for_draft(touches: impl Fn(&Path) -> bool, cx: &mut App) -> bool {
    let Some(message) = drafted_message(touches, cx) else {
        return false;
    };
    notices::show(Notice::new(ToastLevel::Warning, message), cx);
    true
}

/// [`waits_for_draft`] for a command whose own window says why it failed.
pub(crate) fn drafted_message(touches: impl Fn(&Path) -> bool, cx: &App) -> Option<String> {
    let file = lattice_editor::draft::locked_files(cx)
        .into_iter()
        .find(|file| touches(file))?;
    let file = file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let message = t!(
        "{file} is being drafted. Try again when the draft ends.",
        file = file
    );
    Some(message.to_string())
}

/// For a command that picks which files of the project at `root` it writes
/// only as it runs: whether `file` is one of these kinds there.
pub(crate) fn of_kind(file: &Path, root: &Path, extensions: &[&str]) -> bool {
    file.starts_with(root)
        && file.extension().is_some_and(|own| {
            extensions
                .iter()
                .any(|extension| own.eq_ignore_ascii_case(extension))
        })
}
