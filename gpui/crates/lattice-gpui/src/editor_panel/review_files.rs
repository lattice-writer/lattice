//! The project's changed files, listed under the review bar: each to open,
//! accept or reject, and all of them at once.

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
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
                                let (this, shown) = (this.clone(), all.clone());
                                crate::confirm::ask(
                                    crate::confirm::Confirm::new(t!(
                                        "Reject all changes in the project?"
                                    ))
                                    .body(t!(
                                        "Every changed file goes back to how it was, and new files move to the Trash."
                                    ))
                                    .confirm_label(t!("Reject all files"))
                                    .on_confirm(
                                        move |window, cx| {
                                            this.update(cx, |panel, cx| {
                                                panel.review_files(shown.clone(), false, window, cx)
                                            })
                                            .ok();
                                        },
                                    ),
                                    cx,
                                );
                            }),
                    ),
            )
            .into_any_element()
    }
}
