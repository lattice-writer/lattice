//! What a draft shows: the start card, the status bar's pill and the end card.

use gpui::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    PathBuilder, Role, SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity,
    Window, canvas, div, point, prelude::FluentBuilder as _, px,
};
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, Elevation, Palette,
    components::{Button, IconButton},
    icons::Icon,
};

use super::{DURATIONS, EditorPanel, State, count, keys::Refused};

impl EditorPanel {
    /// The start or end card, over the bottom left of the editor.
    pub(in crate::editor_panel) fn draft_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let card = match &self.draft_session.state {
            State::Choosing { minutes, focus } => {
                Some(self.start_card(*minutes, focus.clone(), cx))
            }
            State::Ended {
                words,
                minutes,
                timed_out,
                ..
            } => Some(self.end_card(*words, *minutes, *timed_out, cx)),
            State::Off | State::Running(_) => None,
        };
        // Only deferred content draws over a visual view's web page.
        card.map(|card| gpui::deferred(card).into_any_element())
    }

    fn start_card(
        &self,
        chosen: u16,
        focus: gpui::FocusHandle,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.palette().clone();
        let mut choices = Vec::new();
        for row in DURATIONS.chunks(4) {
            let mut buttons = Vec::new();
            for minutes in row {
                buttons.push(duration(*minutes, *minutes == chosen, &palette, cx));
            }
            choices.push(div().flex().gap(px(6.)).children(buttons));
        }
        card("draft-start-card", t!("Timed drafting"), &palette)
            .track_focus(&focus)
            .on_key_down(
                cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                    match event.keystroke.key.as_str() {
                        "escape" => this.close_draft_card(window, cx),
                        "enter" => this.begin_chosen_draft(window, cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }),
            )
            .child(heading(
                t!("Timed drafting"),
                &palette,
                cx.listener(|this, _, window, cx| this.close_draft_card(window, cx)),
            ))
            .child(
                div()
                    .text_color(palette.text_secondary)
                    .child(t!("Until time is up you can only write forward")),
            )
            .child(
                div()
                    .mt(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .children(choices),
            )
            .child(
                div()
                    .mt(px(14.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_color(palette.text_secondary).child(t!(
                        "Starts at line {line}",
                        line = self.draft_start_line(cx)
                    )))
                    .child(Button::new("draft-start", t!("Start")).primary().on_click(
                        cx.listener(|this, _, window, cx| this.begin_chosen_draft(window, cx)),
                    )),
            )
            .into_any_element()
    }

    fn begin_chosen_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let State::Choosing { minutes, .. } = self.draft_session.state else {
            return;
        };
        crate::settings::update_appearance(cx, |appearance| appearance.draft_minutes = minutes);
        self.draft_session.state = State::Off;
        self.start_draft(minutes, window, cx);
    }

    fn end_card(
        &self,
        words: usize,
        minutes: u64,
        timed_out: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.palette().clone();
        let title = if timed_out {
            t!("Time is up. You can edit again")
        } else {
            t!("Ended. You can edit again")
        };
        card("draft-end-card", title, &palette)
            .child(heading(
                title,
                &palette,
                cx.listener(|this, _, window, cx| this.close_draft_card(window, cx)),
            ))
            .child(
                div()
                    .mt(px(4.))
                    .flex()
                    // Line boxes this tight put the two baselines level.
                    .items_end()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(32.))
                            .line_height(px(32.))
                            .child(words.to_string()),
                    )
                    .child(
                        div()
                            .line_height(px(16.))
                            .text_color(palette.text_secondary)
                            .child(t!("words drafted")),
                    ),
            )
            .child(
                div()
                    .mt(px(8.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_color(palette.text_secondary)
                            .child(t!("Wrote for {minutes} min", minutes = minutes)),
                    )
                    .child(
                        Button::new("draft-again", t!("Write another"))
                            .tinted()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.open_draft_card(window, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The status bar's pill while drafting.
    pub(crate) fn draft_pill(&self, weak: WeakEntity<Self>, cx: &App) -> Option<AnyElement> {
        let State::Running(running) = &self.draft_session.state else {
            return None;
        };
        let palette = cx.palette().clone();
        let pill = div()
            .id("draft-pill")
            .role(Role::Status)
            .flex()
            .items_center()
            .h(px(22.))
            .gap(px(6.))
            .px(px(8.))
            .mx(px(4.))
            .rounded(px(6.))
            .bg(palette.accent_soft)
            .text_color(palette.accent)
            .text_size(px(12.));
        let button = |id: &'static str,
                      label: &'static str,
                      act: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let weak = weak.clone();
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .px(px(6.))
                .border_l_1()
                .border_color(palette.line_strong)
                .cursor_pointer()
                .hover(|style| style.text_color(palette.text))
                .child(label)
                .on_click(move |_, window, cx| {
                    weak.update(cx, |this, cx| act(this, window, cx)).ok();
                })
        };
        let elapsed = running.elapsed().as_secs();
        let clock = |seconds: u64| format!("{}:{:02}", seconds / 60, seconds % 60);
        let pill = if running.confirming {
            pill.child(t!("End now?"))
                .child(button(
                    "draft-end-confirm",
                    t!("End"),
                    |this, window, cx| {
                        this.finish_draft(window, cx);
                    },
                ))
                .child(button(
                    "draft-keep",
                    t!("Keep writing"),
                    |this, window, cx| this.confirm_end(false, window, cx),
                ))
        } else if let Some((refused, _)) = &running.notice {
            pill.child(ring(1., &palette)).child(match refused {
                Refused::Delete => t!("No deleting while drafting"),
                Refused::Cut => t!("No cutting while drafting"),
                Refused::Undo => t!("No undo while drafting"),
            })
        } else {
            let total = u64::from(running.minutes) * 60;
            let (left, time): (f32, SharedString) = if total == 0 {
                (1., t!("{time} written", time = clock(elapsed)).into())
            } else {
                let left = total.saturating_sub(elapsed);
                (left as f32 / total as f32, clock(left).into())
            };
            let words = self.lattice.read(cx).draft().map_or(0, |gate| {
                count::count(gate.read(cx).written(), self.is_latex_source())
            });
            pill.child(ring(left, &palette))
                .child(div().font_weight(gpui::FontWeight::MEDIUM).child(time))
                .child(t!("{count} words drafted", count = words))
                .child(button("draft-end", t!("End"), |this, window, cx| {
                    this.confirm_end(true, window, cx)
                }))
        };
        Some(pill.into_any_element())
    }

    pub(crate) fn confirm_end(
        &mut self,
        confirming: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let State::Running(running) = &mut self.draft_session.state {
            running.confirming = confirming;
            cx.notify();
        }
        // The press moved the keyboard off the text.
        window.focus(&gpui::Focusable::focus_handle(&self.editor, cx), cx);
    }
}

fn card(id: &'static str, label: &'static str, palette: &Palette) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .role(Role::Dialog)
        .aria_label(label)
        .occlude()
        .absolute()
        .left(px(8.))
        .bottom(px(34.))
        .w(px(304.))
        .p(px(14.))
        .flex()
        .flex_col()
        .rounded(px(10.))
        .bg(palette.raised)
        .text_color(palette.text)
        .text_size(px(12.5))
        .shadow(Elevation::Popover.shadows(palette))
}

fn heading(
    title: &'static str,
    palette: &Palette,
    close: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(palette.text)
                .child(title),
        )
        .child(
            IconButton::new("draft-close", Icon::CLOSE)
                .tooltip(t!("Close"))
                .on_click(close),
        )
}

fn duration(
    minutes: u16,
    chosen: bool,
    palette: &Palette,
    cx: &mut Context<EditorPanel>,
) -> AnyElement {
    let label: SharedString = if minutes == 0 {
        t!("No time limit").into()
    } else {
        t!("{minutes} min", minutes = minutes).into()
    };
    div()
        .id(("draft-duration", u64::from(minutes)))
        .role(Role::RadioButton)
        .aria_label(label.clone())
        .aria_selected(chosen)
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .h(px(32.))
        .rounded(px(6.))
        .border_1()
        .border_color(gpui::transparent_black())
        .bg(palette.tinted)
        .cursor_pointer()
        .hover(|style| style.bg(palette.tinted_hover))
        .when(chosen, |this| {
            this.bg(palette.accent_soft)
                .border_color(palette.accent)
                .text_color(palette.accent)
        })
        .child(label)
        .on_click(cx.listener(move |this, _, _, cx| {
            if let State::Choosing {
                minutes: chosen, ..
            } = &mut this.draft_session.state
            {
                *chosen = minutes;
                cx.notify();
            }
        }))
        .into_any_element()
}

/// A ring with `left` (0 to 1) of it still drawn.
fn ring(left: f32, palette: &Palette) -> impl gpui::IntoElement {
    let (ink, track) = (palette.accent, palette.line_strong);
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let center = bounds.center();
            let radius = px(4.5);
            for (share, color) in [(1., track), (left, ink)] {
                if share <= 0. {
                    continue;
                }
                // Short chords: one arc cannot close a full circle.
                let mut path = PathBuilder::stroke(px(1.5));
                for step in 0..=32 {
                    let turn = share * step as f32 / 32. * std::f32::consts::TAU;
                    let at = point(
                        center.x + radius * turn.sin(),
                        center.y - radius * turn.cos(),
                    );
                    if step == 0 {
                        path.move_to(at);
                    } else {
                        path.line_to(at);
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .size(px(12.))
}
