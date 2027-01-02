//! The project's changed files, listed under the review bar: each to open,
//! accept or reject, and all of them at once.

use gpui::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity, div, px,
};
use lattice_editor::write::same_file;
use lattice_i18n::{t, tc};
use lattice_ui::{ActiveLattice as _, Icon, components::Button};

use super::{EditorPanel, EditorPanelEvent, review_bar::untracked_label, review_marks::names};
use crate::history::review_mode::store::{self, Change};

/// The list scrolls past this height.
const LIST_HEIGHT: f32 = 168.;

impl EditorPanel {
    pub(super) fn render_review_files(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let root = self.project_root(cx);
        let files =
            store::try_store(cx).map_or_else(Vec::new, |store| store.read(cx).changes(&root));
        let palette = cx.palette().clone();
        // Each button acts on the version it was drawn from.
        let version = |path: &str| {
            store::try_store(cx).map_or(0, |store| store.read(cx).version(&root, path))
        };
        let all: Vec<(String, u64)> = files
            .iter()
            .map(|(path, _)| (path.clone(), version(path)))
            .collect();
        let overleaf_summary = self.overleaf_review.summary.as_ref();
        let can_move_any = overleaf_summary.is_some_and(|s| s.enabled && s.available);
        let auto_move = overleaf_summary.is_some_and(|s| s.auto_move_agent_edits);
        let locked_files = lattice_editor::draft::locked_files(cx);
        let rows = files
            .into_iter()
            .enumerate()
            .map(|(index, (path, change))| {
                let blocked =
                    store::try_store(cx).and_then(|store| store.read(cx).blocked(&root, &path));
                let kind: SharedString = match (blocked, change) {
                    (Some(reason), _) => untracked_label(reason),
                    (None, Change::Edited) => tc!("a file with tracked changes", "Edited").into(),
                    (None, Change::New) => tc!("a file with tracked changes", "New file").into(),
                    (None, Change::Deleted) => tc!("a file with tracked changes", "Deleted").into(),
                };
                let authors = store::try_store(cx)
                    .map_or_else(Vec::new, |store| store.read(cx).file_authors(&root, &path));
                let open = path.clone();
                let move_path = path.clone();
                let target_file = root.join(&path);
                let drafted = locked_files
                    .iter()
                    .any(|locked| same_file(locked, &target_file));
                let unpromoted_here =
                    overleaf_summary.is_some_and(|s| s.unpromoted_paths.contains(&path));
                let show_move = can_move_any
                    && (!auto_move || unpromoted_here)
                    && blocked.is_none()
                    && change == Change::Edited;
                let accepted = all[index].clone();
                let rejected = accepted.clone();
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_w_0()
                    .child(
                        div()
                            .id(("review-file", index))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(palette.text)
                            .cursor_pointer()
                            .child(SharedString::from(path))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                // A deleted file has nothing to open.
                                if change != Change::Deleted {
                                    cx.emit(EditorPanelEvent::OpenFile { path: open.clone() });
                                }
                            })),
                    )
                    .child(div().flex_none().child(names(&authors)))
                    .child(div().flex_none().child(kind))
                    .children(show_move.then(|| {
                        Button::new(("review-file-move-overleaf", index), t!("Move to Overleaf"))
                            .ghost()
                            .compact()
                            .disabled(drafted)
                            .icon(Icon::CLOUD)
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(EditorPanelEvent::OverleafReview(
                                    super::ReviewAction::MoveFileToOverleaf {
                                        path: move_path.clone(),
                                    },
                                ))
                            }))
                    }))
                    .child(
                        Button::new(("review-file-accept", index), t!("Accept"))
                            .ghost()
                            .compact()
                            .disabled(blocked.is_some())
                            .on_click(cx.listener(move |panel, _, window, cx| {
                                panel.review_files(vec![accepted.clone()], true, window, cx)
                            })),
                    )
                    .child(
                        Button::new(("review-file-reject", index), t!("Reject"))
                            .ghost()
                            .compact()
                            .disabled(blocked.is_some())
                            .on_click(cx.listener(move |panel, _, window, cx| {
                                panel.review_files(vec![rejected.clone()], false, window, cx)
                            })),
                    )
            });
        let rows: Vec<_> = rows.collect();
        let accept = all.clone();
        let this = cx.weak_entity();
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .id("review-files-list")
                    .flex()
                    .flex_col()
                    .max_h(px(LIST_HEIGHT))
                    .overflow_y_scroll()
                    .children(rows),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(4.))
                    .child(
                        Button::new("review-project-accept", t!("Accept all files"))
                            .ghost()
                            .compact()
                            .icon(Icon::LIST_CHECKS)
                            .on_click(cx.listener(move |panel, _, window, cx| {
                                panel.review_files(accept.clone(), true, window, cx)
                            })),
                    )
                    .child(
                        Button::new("review-project-reject", t!("Reject all files"))
                            .ghost()
                            .compact()
                            .icon(Icon::LIST_X)
                            .on_click(move |_, _, cx| {
                                ask_reject_all(this.clone(), all.clone(), cx)
                            }),
                    ),
            )
            .into_any_element()
    }
}

/// Ask before every changed file goes back, saying how many there are.
fn ask_reject_all(panel: WeakEntity<EditorPanel>, shown: Vec<(String, u64)>, cx: &mut App) {
    let title = if shown.len() == 1 {
        t!("Reject all changes in 1 file?").to_string()
    } else {
        t!("Reject all changes in {count} files?", count = shown.len())
    };
    crate::confirm::ask(
        crate::confirm::Confirm::new(title)
            .body(t!(
                "Every changed file goes back to how it was, and new files move to the Trash."
            ))
            .confirm_label(t!("Reject all files"))
            .destructive()
            .on_confirm(move |window, cx| {
                panel
                    .update(cx, |panel, cx| {
                        panel.review_files(shown.clone(), false, window, cx)
                    })
                    .ok();
            }),
        cx,
    );
}
