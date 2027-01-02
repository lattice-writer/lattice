//! The review bar across the top of a source editor in review mode
//! (`src/history/review-mode-bar.tsx`, `review-mode.css`), Word's Review
//! ribbon cut down to what reviewing one's own edits needs: how many changes
//! there are, the previous and next one, accept or reject the one at the
//! caret, accept or reject them all, the PDF with the changes marked, and
//! turning review mode off; under them, a notice when a co-author's edit
//! landed in text the writer had changed.
//!
//! One row that wraps at the group edges when the editor is narrow, so no
//! control is ever squeezed: at 760px or less the text buttons keep their
//! icons (named by tooltip) and lose their words, and at 520px or less the
//! title keeps only its dot (the CSS's container queries on the editor's
//! panels).
//!
//! The bar stands over every view of the file, source or not. It also counts
//! the project's changed files, and lists them (`review_files.rs`).

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_kit::component::Selectable as _;
use lattice_core::project::Untracked;
use lattice_i18n::{t, tc};
use lattice_ui::{
    ActiveLattice as _, Icon, TextRole, TextRoleStyle as _,
    components::{Button, IconButton},
    typography::tabular_nums,
};

use super::{EditorPanel, EditorPanelEvent, ReviewAction};
use crate::history::review_mode::store;

/// The container widths the bar folds at (`@container editor-panels`).
const ICONS_ONLY: f32 = 760.;
const DOT_ONLY: f32 = 520.;

/// A compact icon button (`IconButton size="compact"`): 24px, a 13px icon.
fn compact(id: &'static str, icon: Icon, label: SharedString) -> IconButton {
    IconButton::new(id, icon)
        .frame(px(24.), px(24.))
        .icon_size(px(13.))
        .tooltip(label)
}

impl EditorPanel {
    /// `body` with the bar over it, while there is one.
    pub(super) fn under_review_bar(
        &mut self,
        body: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(bar) = self.render_review_bar(window, cx) else {
            return body;
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(bar)
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }

    /// The bar, while review mode is on for this file or Overleaf Review sync
    /// is active/linked.
    fn render_review_bar(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let local_state = self.review_bar_state(cx);
        let summary = self.overleaf_review.summary.clone();
        let overleaf_linked = summary.as_ref().is_some_and(|s| s.linked);
        let overleaf_enabled = summary.as_ref().is_some_and(|s| s.enabled);
        let overleaf_active = summary.as_ref().is_some_and(|s| s.active);
        let project_sync_active = summary.as_ref().is_some_and(|s| s.project_sync_active);
        if local_state.is_none() && !overleaf_active && !project_sync_active && !overleaf_enabled {
            return None;
        }
        let state = local_state.unwrap_or(super::review_marks::BarState {
            count: 0,
            index: None,
            new: false,
            files: 0,
        });
        let root = self.project_root(cx);
        let (marked, notice, automatic) =
            store::try_store(cx).map_or((false, None, false), |store| {
                let store = store.read(cx);
                (
                    store.marked(&root),
                    store.notice(&root),
                    store.automatic(&root),
                )
            });
        let palette = cx.palette().clone();
        let width = self.editor_width.get().map_or(f32::MAX, f32::from);
        let icons_only = width <= ICONS_ONLY;
        let dot_only = width <= DOT_ONLY;
        // A new file is decided whole, though no change in it is marked.
        let unavailable = self.review_unavailable(cx);
        let remote_count = summary.as_ref().map_or(0, |s| s.remote_changes_count);
        let can_accept_remote = summary.as_ref().is_some_and(|s| s.can_accept_remote);
        let remote_busy = summary.as_ref().is_some_and(|s| s.remote_busy);
        let none = if overleaf_active {
            remote_count == 0 || !can_accept_remote || remote_busy
        } else {
            unavailable.is_some() || state.count == 0 && !state.new
        };
        let nowhere = if overleaf_active {
            remote_count == 0
        } else {
            state.count == 0 && state.files == 0
        };
        let remote_index = if overleaf_active {
            self.overleaf_current(cx)
        } else {
            None
        };
        let remote_current_id = if overleaf_active {
            self.overleaf_current_id(cx)
        } else {
            None
        };
        let at_change = if overleaf_active {
            remote_current_id.is_some() && can_accept_remote && !remote_busy
        } else {
            state.index.is_some()
        };
        // A reject rewrites written text, which a timed draft holds still.
        let drafting = self.drafting(cx);
        let this = cx.entity().downgrade();
        let act =
            move |run: fn(&mut EditorPanel, &mut Window, &mut Context<EditorPanel>)| -> Click {
                let this = this.clone();
                Box::new(
                    move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut gpui::App| {
                        this.update(cx, |panel, cx| run(panel, window, cx)).ok();
                    },
                )
            };
        let emit_overleaf = |action: ReviewAction| -> Click {
            let this = cx.weak_entity();
            Box::new(
                move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                    let action = action.clone();
                    this.update(cx, |_, cx| {
                        cx.emit(EditorPanelEvent::OverleafReview(action))
                    })
                    .ok();
                },
            )
        };
        // A text button (`.review-bar-text`): 28px, its icon and its words,
        // or in a narrow editor its icon alone; named by a tooltip either way.
        let text_button = |id: &'static str,
                           icon: Icon,
                           label: SharedString,
                           disabled: bool,
                           on_click: Click|
         -> AnyElement {
            if icons_only {
                let pad = if dot_only { 4. } else { 6. };
                IconButton::new(id, icon)
                    .frame(px(13. + pad * 2.), px(28.))
                    .icon_size(px(13.))
                    .tooltip(label)
                    .disabled(disabled)
                    .on_click(on_click)
                    .into_any_element()
            } else {
                Button::new(id, label.clone())
                    .ghost()
                    .compact()
                    .icon(icon)
                    .tooltip(label)
                    .disabled(disabled)
                    .on_click(on_click)
                    .into_any_element()
            }
        };
        let count: SharedString = if overleaf_active {
            if remote_count == 0 {
                t!("No suggestions on Overleaf").into()
            } else if let Some(idx) = remote_index {
                tc!(
                    "the tracked change at the caret, of all of them",
                    "{0} of {1}",
                    idx + 1,
                    remote_count
                )
                .into()
            } else if remote_count == 1 {
                t!("1 Overleaf suggestion").into()
            } else {
                t!("{0} Overleaf suggestions", remote_count).into()
            }
        } else if let Some(reason) = unavailable {
            untracked_label(reason)
        } else if state.new {
            SharedString::from(tc!("a file with tracked changes", "New file"))
        } else if state.count == 0 {
            SharedString::from(t!("No changes"))
        } else if let Some(index) = state.index {
            tc!(
                "the tracked change at the caret, of all of them",
                "{0} of {1}",
                index + 1,
                state.count
            )
            .into()
        } else if state.count == 1 {
            SharedString::from(t!("1 change"))
        } else {
            tc!(
                "tracked changes waiting for review",
                "{0} changes",
                state.count
            )
            .into()
        };
        let group = |gap: f32| {
            div()
                .flex()
                .items_center()
                .gap(px(if dot_only { 0. } else { gap }))
        };
        let stop_label: SharedString = t!("Stop tracking").into();
        let pdf_label: SharedString = if marked {
            t!("Show the PDF without changes").into()
        } else {
            t!("Show changes in the PDF").into()
        };
        let bar = div()
            .id("review-bar")
            .flex()
            .flex_wrap()
            .items_center()
            .gap_y(px(4.))
            .gap_x(px(if dot_only { 4. } else { 8. }))
            .pt(px(4.))
            .pb(px(4.))
            .pl(px(if dot_only { 6. } else { 10. }))
            .pr(px(if dot_only { 4. } else { 8. }))
            .min_w_0()
            .bg(palette.raised)
            .border_b_1()
            .border_color(palette.line)
            .text_role(TextRole::Caption, cx)
            .text_color(palette.text_secondary)
            .children(lattice_ui::parity::probe("review-bar"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_color(palette.text)
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .whitespace_nowrap()
                    .child(
                        div()
                            .size(px(8.))
                            .rounded_full()
                            .flex_none()
                            .bg(palette.accent),
                    )
                    .when(!dot_only, |title| title.child(t!("Tracking changes"))),
            )
            .child(
                div()
                    .min_w_0()
                    .text_role(TextRole::Micro, cx)
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .font_features(tabular_nums())
                    .whitespace_nowrap()
                    .child(count),
            )
            .children((state.files > 0).then(|| {
                let label: SharedString = if state.files == 1 {
                    t!("1 changed file").into()
                } else {
                    t!("{0} changed files", state.files).into()
                };
                Button::new("review-files", label)
                    .ghost()
                    .compact()
                    .selected(self.review_marks.listing)
                    .on_click(act(|panel, _, cx| {
                        panel.review_marks.listing = !panel.review_marks.listing;
                        cx.notify();
                    }))
            }))
            .child(
                group(2.)
                    .child(
                        compact(
                            "review-previous",
                            Icon::CHEVRON_UP,
                            t!("Previous change").into(),
                        )
                        .disabled(nowhere)
                        .on_click(if overleaf_active {
                            emit_overleaf(ReviewAction::StepRemote(false))
                        } else {
                            act(|panel, window, cx| panel.review_step(false, window, cx))
                        }),
                    )
                    .child(
                        compact("review-next", Icon::CHEVRON_DOWN, t!("Next change").into())
                            .disabled(nowhere)
                            .on_click(if overleaf_active {
                                emit_overleaf(ReviewAction::StepRemote(true))
                            } else {
                                act(|panel, window, cx| panel.review_step(true, window, cx))
                            }),
                    ),
            )
            .child(
                group(2.)
                    .child(
                        compact("review-accept", Icon::CHECK, t!("Accept").into())
                            .disabled(!at_change)
                            .on_click(if let Some(id) = remote_current_id.clone() {
                                emit_overleaf(ReviewAction::Accept(id))
                            } else {
                                act(|panel, window, cx| {
                                    panel.review_decide_at_caret(true, window, cx)
                                })
                            }),
                    )
                    .child(
                        compact("review-reject", Icon::X, t!("Reject").into())
                            .disabled(!at_change || drafting)
                            .on_click(if let Some(id) = remote_current_id {
                                emit_overleaf(ReviewAction::Reject(id))
                            } else {
                                act(|panel, window, cx| {
                                    panel.review_decide_at_caret(false, window, cx)
                                })
                            }),
                    ),
            )
            .child(
                group(2.)
                    .child(text_button(
                        "review-accept-all",
                        Icon::LIST_CHECKS,
                        t!("Accept all").into(),
                        none,
                        if overleaf_active {
                            emit_overleaf(ReviewAction::AcceptAll)
                        } else {
                            act(|panel, _, cx| panel.review_accept_file(cx))
                        },
                    ))
                    .child(text_button(
                        "review-reject-all",
                        Icon::LIST_X,
                        t!("Reject all").into(),
                        none || drafting,
                        if overleaf_active {
                            emit_overleaf(ReviewAction::RejectAll)
                        } else {
                            act(|panel, window, cx| panel.review_reject_file(window, cx))
                        },
                    )),
            )
            .children(overleaf_linked.then(|| {
                let s = summary.as_ref().unwrap();
                let dot = if s.project_sync_active {
                    palette.success
                } else if s.checking {
                    palette.warning
                } else {
                    palette.text_secondary
                };
                let pill_label: SharedString = if s.project_sync_active {
                    t!("Overleaf").into()
                } else if s.enabled {
                    t!("Overleaf paused").into()
                } else {
                    t!("Overleaf off").into()
                };
                let tip = s
                    .reason
                    .clone()
                    .unwrap_or_else(|| t!("Sync your tracked changes with Overleaf Review").into());
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(div().size(px(6.)).rounded_full().bg(dot))
                    .child(
                        Button::new("review-overleaf-pill", pill_label)
                            .ghost()
                            .compact()
                            .selected(self.overleaf_review.overleaf_menu_open)
                            .tooltip(tip)
                            .on_click(act(|panel, _, cx| {
                                panel.overleaf_review.overleaf_menu_open =
                                    !panel.overleaf_review.overleaf_menu_open;
                                cx.notify();
                            })),
                    )
            }))
            .child(
                group(4.)
                    .ml_auto()
                    .child({
                        let root = root.clone();
                        compact("review-marked-pdf", Icon::FILE_DIFF, pdf_label)
                            .selected(marked)
                            .on_click(move |_, _, cx| {
                                let store = store::store(cx);
                                store.update(cx, |store, cx| store.set_marked(&root, !marked, cx));
                            })
                    })
                    .children((!automatic && local_state.is_some()).then(|| {
                        let root = root.clone();
                        let pending = state.files > 0;
                        text_button(
                            "review-stop",
                            Icon::PEN_OFF,
                            stop_label,
                            false,
                            Box::new(move |_, _, cx| {
                                if pending {
                                    store::confirm_stop(root.clone(), cx);
                                } else {
                                    let store = store::store(cx);
                                    store.update(cx, |store, cx| store.stop(&root, cx));
                                }
                            }),
                        )
                    })),
            )
            .children(
                (self.overleaf_review.overleaf_menu_open && overleaf_linked).then(|| {
                    let s = summary.as_ref().unwrap();
                    let next_on = !s.enabled;
                    let toggle_label: SharedString = if s.enabled {
                        t!("Stop syncing to Overleaf").into()
                    } else {
                        t!("Sync to Overleaf Review").into()
                    };
                    let has_agent_local = !s.auto_move_agent_edits
                        && store::try_store(cx)
                            .is_some_and(|st| !st.read(cx).agent_pending_paths(&root).is_empty());
                    div()
                        .id("review-overleaf-popover")
                        .w_full()
                        .pt(px(6.))
                        .mt(px(4.))
                        .border_t_1()
                        .border_color(palette.line)
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            Button::new("review-overleaf-toggle", toggle_label)
                                .compact()
                                .disabled(!s.available && next_on)
                                .on_click(emit_overleaf(ReviewAction::SetOverleafSync(next_on))),
                        )
                        .child(
                            Button::new(
                                "review-overleaf-refresh",
                                if s.checking {
                                    t!("Checking…")
                                } else {
                                    t!("Refresh")
                                },
                            )
                            .ghost()
                            .compact()
                            .icon(Icon::ROTATE_CW)
                            .disabled(s.checking)
                            .on_click(emit_overleaf(ReviewAction::RefreshOverleafCapability)),
                        )
                        .children(s.can_open_settings.then(|| {
                            Button::new("review-overleaf-settings", t!("Overleaf settings"))
                                .ghost()
                                .compact()
                                .on_click(emit_overleaf(ReviewAction::OpenOverleafSettings))
                        }))
                        .children(has_agent_local.then(|| {
                            Button::new(
                                "review-overleaf-move-agent",
                                t!("Move all Agent edits to Overleaf"),
                            )
                            .compact()
                            .icon(Icon::CLOUD)
                            .disabled(!s.enabled || !s.available)
                            .on_click(emit_overleaf(ReviewAction::MoveAllAgentEdits))
                        }))
                        .children(s.last_checked.clone().map(|at| {
                            div()
                                .text_role(TextRole::Micro, cx)
                                .text_color(palette.text_secondary)
                                .child(t!(
                                    "Checked {0}",
                                    crate::overleaf::picker::relative_time(&at)
                                ))
                        }))
                        .children(s.reason.clone().map(|reason| {
                            div()
                                .w_full()
                                .text_role(TextRole::Micro, cx)
                                .text_color(palette.text_secondary)
                                .whitespace_normal()
                                .child(reason)
                        }))
                        .children(s.remote_error.clone().map(|err| {
                            div()
                                .w_full()
                                .text_role(TextRole::Micro, cx)
                                .text_color(palette.danger)
                                .whitespace_normal()
                                .child(err)
                        }))
                }),
            )
            .children(
                (self.review_marks.listing && state.files > 0)
                    .then(|| self.render_review_files(cx)),
            )
            .children(notice.map(|notice| {
                let root = root.clone();
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .w_full()
                    .min_w_0()
                    .text_color(palette.text)
                    .child(div().min_w_0().whitespace_normal().child(notice))
                    .child(
                        compact("review-notice-dismiss", Icon::X, t!("Dismiss").into()).on_click(
                            move |_, _, cx| {
                                let store = store::store(cx);
                                store.update(cx, |store, cx| store.set_notice(&root, None, cx));
                            },
                        ),
                    )
            }));
        Some(bar.into_any_element())
    }
}

/// Why a file's changes cannot be shown or decided.
pub(super) fn untracked_label(reason: Untracked) -> SharedString {
    match reason {
        Untracked::TooLarge => t!("Not tracked: over 4 MB"),
        Untracked::NotText => t!("Not tracked: not a text file"),
        Untracked::Hidden => t!("Not tracked: a build or hidden file"),
        Untracked::Link => t!("Not tracked: a link"),
    }
    .into()
}

/// A button's click handler.
type Click = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static>;
