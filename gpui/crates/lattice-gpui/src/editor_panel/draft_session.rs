//! Timed drafting on one file: write forward until the time is up. The lock
//! and the only way to type are `lattice_editor::draft`; here are the session
//! (start, clock, saving, end) and the keys on the panel.

use std::time::{Duration, Instant, SystemTime};

use gpui::{App, Context, FocusHandle, Focusable as _, Subscription, Task, Window};
use lattice_editor::draft::DraftGate;

use super::{DocumentView, EditorPanel, EditorPanelEvent};

mod cards;
mod count;
mod keys;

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
const NOTICE: Duration = Duration::from_millis(1600);
const END_CARD: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(crate) struct Session {
    state: State,
    /// The source stands in for a visual view or preview while drafting.
    source_only: bool,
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

    /// Whether a draft can start here: a text file that may be edited.
    pub(crate) fn can_draft(&self, cx: &App) -> bool {
        self.structured.is_none()
            && self.vanished.is_none()
            && !self.drafting(cx)
            && !self.editor.read(cx).read_only(cx)
    }

    /// For scenarios: as if the running session's time had passed.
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
        cx.notify();
    }

    fn close_draft_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.draft_session.state, State::Choosing { .. }) {
            window.focus(&self.editor.focus_handle(cx), cx);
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
        // The source takes a visual view's place before the gate reads the
        // caret.
        self.draft_session.source_only = true;
        self.sync_latex_view(window, cx);
        let came_from = self
            .views
            .as_ref()
            .map(|views| views.view())
            .filter(|view| *view == DocumentView::Preview);
        if came_from.is_some() {
            self.set_document_view(DocumentView::Source, window, cx);
        }
        let file = self.path.clone();
        self.lattice
            .update(cx, |lattice, cx| lattice.start_draft(file, window, cx));
        window.focus(&self.editor.focus_handle(cx), cx);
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
        cx.on_next_frame(window, |this, window, cx| {
            if let Some(gate) = this.draft_gate(cx)
                && !gate.update(cx, |gate, cx| gate.takes_input(window, cx))
            {
                window.dispatch_action(Box::new(vim::SwitchToInsertMode), cx);
            }
        });
        cx.emit(EditorPanelEvent::Drafting);
        cx.notify();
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
        let composing = gate.update(cx, |gate, cx| gate.composing(window, cx));
        let focused = self.editor.focus_handle(cx).is_focused(window);
        let dirty = self.is_dirty(cx);
        let State::Running(running) = &mut self.draft_session.state else {
            return;
        };
        // A composition under way is let finish; one left behind in another
        // file is committed by the end.
        if running.time_up() && !(composing && focused) {
            self.end_draft(true, window, cx);
            return;
        }
        let second = running.elapsed().as_secs();
        if std::mem::replace(&mut running.shown, second) != second {
            cx.notify();
        }
        if dirty && !composing && running.saved.elapsed() >= SAVE_EVERY {
            running.saved = Instant::now();
            self.save(cx).detach();
        }
    }

    /// End the draft, unlock the file and give back what was written.
    pub(crate) fn finish_draft(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        self.end_draft(false, window, cx)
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
        self.draft_session.source_only = false;
        self.sync_latex_view(window, cx);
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
