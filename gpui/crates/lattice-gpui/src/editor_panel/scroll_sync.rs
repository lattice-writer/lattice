//! The source's half of scrolling with the PDF (`shell/scroll_sync.rs` is the
//! coordinator, `pdf/view/follow.rs` the other half): what happens to it, said
//! as [`Report`]s, the line in the middle of the view, moving there, and the
//! strip that says the PDF has gone on into another file.

use std::time::Instant;

use gpui::{
    AnyElement, Context, EntityId, Focusable as _, IntoElement as _, ParentElement as _,
    Styled as _, Subscription, Window, div, point, px,
};
use lattice_core::latex::scroll_follow::{Glide, Hand, Report};
use lattice_i18n::t;
use lattice_ui::{ActiveLattice as _, TextRole, TextRoleStyle as _, components::Button};

use super::{
    EditorPanel, EditorPanelEvent,
    markdown_view::{line_at_row, row_at_line},
};
use crate::pdf::preferences;

/// What the source tells the coordinator.
pub enum SyncEvent {
    Said(Report),
    /// The strip's Open.
    Open,
}

/// A buffer's text as the disk holds it, and the buffer's version then.
pub(crate) struct Written {
    pub buffer: EntityId,
    pub version: clock::Global,
    pub text: String,
}

pub(super) struct EditorSync {
    /// The other file the PDF has scrolled into.
    elsewhere: Option<String>,
    /// A long step under way, and the row it last left the view at.
    glide: Option<(Glide, f64)>,
    _keys: Subscription,
}

impl EditorSync {
    pub(super) fn new(cx: &mut Context<EditorPanel>) -> Self {
        let panel = cx.weak_entity();
        // Ahead of dispatch: the keys that move through the text are bound to
        // the editor's actions, which no key listener hears.
        let _keys = cx.intercept_keystrokes(move |event, window, cx| {
            let key = event.keystroke.key.as_str();
            let moves = matches!(key, "up" | "down" | "pageup" | "pagedown" | "home" | "end")
                && !event.keystroke.modifiers.alt;
            panel
                .update(cx, |panel, cx| {
                    if panel.editor.focus_handle(cx).is_focused(window) {
                        // Any key may jump.
                        panel.scroll.glide = None;
                        if moves {
                            panel.sync_hand(Hand::Key, window, cx);
                        }
                    }
                })
                .ok();
        });
        Self {
            elsewhere: None,
            glide: None,
            _keys,
        }
    }
}

impl EditorPanel {
    /// A `.tex` file showing its source.
    pub(crate) fn scrolls_with_pdf(&self, cx: &gpui::App) -> bool {
        self.relative.to_ascii_lowercase().ends_with(".tex") && !self.shows_latex_visual(cx)
    }

    /// What a compile that starts now reads of this file.
    pub(crate) fn written(&self, cx: &gpui::App) -> Written {
        let buffer = self.buffer.read(cx);
        // Edits typed and undone leave the text written under a newer version.
        let version = if buffer.text() == self.saved_text {
            buffer.version()
        } else {
            buffer.saved_version().clone()
        };
        Written {
            buffer: self.buffer.entity_id(),
            version,
            text: self.saved_text.clone(),
        }
    }

    fn say(&self, report: Report, cx: &mut Context<Self>) {
        cx.emit(EditorPanelEvent::Sync(SyncEvent::Said(report)));
    }

    /// The reader's input is about to scroll the source.
    pub(super) fn sync_hand(&mut self, hand: Hand, window: &mut Window, cx: &mut Context<Self>) {
        self.scroll.glide = None;
        // A scroll already asked for (a jump, a search) lands with this
        // input's own, and the two cannot be told apart: neither leads.
        // With the switch off, a scroll must cost the editor no extra frame.
        if !preferences::sync_scroll()
            || !self.scrolls_with_pdf(cx)
            || self.editor.read(cx).has_autoscroll_request()
        {
            return;
        }
        let at = Instant::now();
        self.say(Report::Hand(hand, at), cx);
        // The next frame scrolls to a caret the input moved; the one after
        // that starts with the input spent.
        cx.on_next_frame(window, move |_, window, cx| {
            cx.on_next_frame(window, move |this, _, cx| this.say(Report::Lapsed(at), cx));
            cx.notify();
        });
    }

    /// The program is about to move the source: a hand on it ends here.
    pub(super) fn sync_wrote(&mut self, cx: &mut Context<Self>) {
        self.scroll.glide = None;
        self.say(Report::Wrote, cx);
    }

    pub(super) fn sync_press(&mut self, cx: &mut Context<Self>) {
        self.scroll.glide = None;
        self.say(Report::Press, cx);
    }

    /// The editor scrolled, by anyone.
    pub(super) fn sync_scrolled(&mut self, autoscroll: bool, cx: &mut Context<Self>) {
        let by_bar = self.lattice.read(cx).take_hand_scroll();
        if !self.scrolls_with_pdf(cx) {
            return;
        }
        let at = Instant::now();
        if by_bar {
            self.scroll.glide = None;
            self.say(Report::Hand(Hand::Pointer, at), cx);
        }
        self.say(Report::Scrolled { autoscroll, at }, cx);
        if by_bar {
            self.say(Report::Lapsed(at), cx);
        }
    }

    /// The 0-based buffer line, with how far through it, in the middle of the
    /// view.
    pub(crate) fn middle_line(&mut self, cx: &mut Context<Self>) -> Option<f64> {
        self.editor.update(cx, |editor, cx| {
            let half = editor.visible_line_count()? / 2.;
            let top = editor.scroll_position(cx).y.max(0.);
            let snapshot = editor.display_snapshot(cx);
            Some(line_at_row(&snapshot, top + half))
        })
    }

    /// Put buffer line `line` (as [`Self::middle_line`] has it) in the middle
    /// of the view.
    pub(crate) fn follow_to_line(
        &mut self,
        line: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let reduce_motion = cx.reduce_motion();
        self.say(Report::Wrote, cx);
        let glide = self.editor.update(cx, |editor, cx| {
            let view = editor.visible_line_count()?;
            let snapshot = editor.display_snapshot(cx);
            let last = snapshot.max_point().row().0 as f64;
            let to = (row_at_line(&snapshot, line) - view / 2.).clamp(0., last);
            let from = editor.scroll_position(cx);
            let glide = Glide::new(from.y, to, view, reduce_motion, Instant::now());
            if glide.is_none() {
                editor.set_scroll_position(point(from.x, to), window, cx);
            }
            glide.map(|glide| (glide, from.y))
        });
        let stepping = self.scroll.glide.is_some();
        self.scroll.glide = glide;
        if glide.is_some() && !stepping {
            cx.on_next_frame(window, Self::step_glide);
        }
    }

    fn step_glide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((glide, left)) = self.scroll.glide.take() else {
            return;
        };
        // Someone else has moved the view since, or it is source no longer:
        // theirs stands.
        if !self.scrolls_with_pdf(cx)
            || self
                .editor
                .update(cx, |editor, cx| editor.scroll_position(cx).y)
                != left
        {
            return;
        }
        let (to, done) = glide.at(Instant::now());
        self.say(Report::Wrote, cx);
        let reached = self.editor.update(cx, |editor, cx| {
            let x = editor.scroll_position(cx).x;
            editor.set_scroll_position(point(x, to), window, cx);
            editor.scroll_position(cx).y
        });
        if !done {
            self.scroll.glide = Some((glide, reached));
            cx.on_next_frame(window, Self::step_glide);
        }
        cx.notify();
    }

    /// Say that the PDF has scrolled into another file.
    pub(crate) fn show_pdf_elsewhere(&mut self, path: String, cx: &mut Context<Self>) {
        self.scroll.glide = None;
        if self.scroll.elsewhere.as_ref() != Some(&path) {
            self.scroll.elsewhere = Some(path);
            cx.notify();
        }
    }

    pub(crate) fn pdf_elsewhere(&self) -> Option<&str> {
        self.scroll.elsewhere.as_deref()
    }

    /// Take the strip down.
    pub(crate) fn hide_pdf_elsewhere(&mut self, cx: &mut Context<Self>) {
        if self.scroll.elsewhere.take().is_some() {
            cx.notify();
        }
    }

    /// Nothing here still answers the PDF: no step, no strip.
    pub(crate) fn stop_following(&mut self, cx: &mut Context<Self>) {
        self.scroll.glide = None;
        self.hide_pdf_elsewhere(cx);
    }

    /// The strip at the foot of the source, while the PDF is in another file.
    pub(super) fn sync_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let path = self.scroll.elsewhere.as_deref()?;
        if !self.scrolls_with_pdf(cx) {
            return None;
        }
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        let palette = cx.palette().clone();
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .px(px(12.))
                .py(px(6.))
                .border_t_1()
                .border_color(palette.line)
                .bg(palette.raised)
                .text_role(TextRole::Caption, cx)
                .text_color(palette.text)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(t!("The PDF has scrolled into {0}", name)),
                )
                .child(
                    Button::new("scroll-sync-open", t!("Open"))
                        .primary()
                        .compact()
                        .on_click(cx.listener(|_, _, _, cx| {
                            cx.emit(EditorPanelEvent::Sync(SyncEvent::Open))
                        })),
                )
                .into_any_element(),
        )
    }
}
