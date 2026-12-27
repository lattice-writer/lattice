//! The source's half of scrolling with the PDF (`shell/scroll_sync.rs` is the
//! coordinator, `pdf/view/follow.rs` the other half): which of its scrolls are
//! the writer's own, the line in the middle of the view, moving there, and the
//! strip that says the PDF has gone on into another file.

use std::time::Instant;

use editor::Editor;
use gpui::{
    AnyElement, Context, Focusable as _, IntoElement as _, ParentElement as _, Styled as _,
    Subscription, Window, div, point, px,
};
use lattice_core::latex::scroll_follow::{Glide, Hand};
use lattice_i18n::t;
use lattice_ui::{ActiveLattice as _, TextRole, TextRoleStyle as _, components::Button};

use super::{
    EditorPanel, EditorPanelEvent,
    markdown_view::{line_at_row, row_at_line},
};

/// What the source tells the coordinator.
pub enum SyncEvent {
    /// The writer's hand is scrolling the source.
    Hand(Hand, Instant),
    /// A click: no scroll of the hand's.
    Press,
    Scrolled {
        /// It moved to keep the caret in view.
        autoscroll: bool,
        at: Instant,
    },
    /// The strip's Open, at the 1-based line the PDF is at.
    Open { path: String, line: u32 },
}

pub(super) struct EditorSync {
    /// The other file the PDF has scrolled into, and the line there.
    elsewhere: Option<(String, u32)>,
    glide: Option<Glide>,
    _keys: Subscription,
}

impl EditorSync {
    pub(super) fn new(cx: &mut Context<EditorPanel>) -> Self {
        let panel = cx.weak_entity();
        // Ahead of dispatch: the keys that move through the text are bound to
        // the editor's actions, which no key listener hears.
        let _keys = cx.intercept_keystrokes(move |event, window, cx| {
            let key = event.keystroke.key.as_str();
            let moves = matches!(key, "up" | "down" | "pageup" | "pagedown" | "home" | "end");
            if moves && !event.keystroke.modifiers.alt {
                panel
                    .update(cx, |panel, cx| {
                        if panel.editor.focus_handle(cx).is_focused(window) {
                            panel.sync_hand(Hand::Key, cx);
                        }
                    })
                    .ok();
            }
        });
        Self {
            elsewhere: None,
            glide: None,
            _keys,
        }
    }
}

impl EditorPanel {
    fn scrolls_with_pdf(&self) -> bool {
        self.relative.to_ascii_lowercase().ends_with(".tex")
    }

    pub(super) fn sync_hand(&mut self, hand: Hand, cx: &mut Context<Self>) {
        if self.scrolls_with_pdf() {
            self.scroll.glide = None;
            cx.emit(EditorPanelEvent::Sync(SyncEvent::Hand(
                hand,
                Instant::now(),
            )));
        }
    }

    pub(super) fn sync_press(&mut self, cx: &mut Context<Self>) {
        if self.scrolls_with_pdf() {
            self.scroll.glide = None;
            cx.emit(EditorPanelEvent::Sync(SyncEvent::Press));
        }
    }

    /// The editor scrolled, by anyone.
    pub(super) fn sync_scrolled(
        &mut self,
        editor: &gpui::Entity<Editor>,
        autoscroll: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.scrolls_with_pdf() {
            return;
        }
        // The scrollbar is Zed's: its drag shows only here.
        if editor.read(cx).scroll_manager.any_scrollbar_dragged() {
            self.sync_hand(Hand::Pointer, cx);
        }
        cx.emit(EditorPanelEvent::Sync(SyncEvent::Scrolled {
            autoscroll,
            at: Instant::now(),
        }));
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
            glide
        });
        let stepping = self.scroll.glide.is_some();
        self.scroll.glide = glide;
        if glide.is_some() && !stepping {
            cx.on_next_frame(window, Self::step_glide);
        }
    }

    fn step_glide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(glide) = self.scroll.glide else {
            return;
        };
        let (to, done) = glide.at(Instant::now());
        self.editor.update(cx, |editor, cx| {
            let x = editor.scroll_position(cx).x;
            editor.set_scroll_position(point(x, to), window, cx);
        });
        if done {
            self.scroll.glide = None;
        } else {
            cx.on_next_frame(window, Self::step_glide);
        }
        cx.notify();
    }

    /// Say that the PDF has scrolled into another file (`None`: it has not).
    pub(crate) fn show_pdf_elsewhere(
        &mut self,
        elsewhere: Option<(String, u32)>,
        cx: &mut Context<Self>,
    ) {
        if self.scroll.elsewhere != elsewhere {
            self.scroll.elsewhere = elsewhere;
            cx.notify();
        }
    }

    /// The strip at the foot of the source, while the PDF is in another file.
    pub(super) fn sync_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (path, line) = self.scroll.elsewhere.clone()?;
        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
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
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(EditorPanelEvent::Sync(SyncEvent::Open {
                                path: path.clone(),
                                line,
                            }))
                        })),
                )
                .into_any_element(),
        )
    }
}
