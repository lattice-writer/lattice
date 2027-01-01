//! The end of a row: what happens to it (New, the duplicate's key, the
//! choice to make, and once adding, its own progress), with Try again or
//! the citation command to copy.

use gpui::{
    AnyElement, Context, Hsla, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, prelude::FluentBuilder as _,
    px,
};
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, Icon, TextRole, TextRoleStyle as _, components::IconButton,
    icons::ICON_SMALL, interaction::mix,
};

use super::{AddPapers, Row, RowState};
use crate::papers::batch::{BatchItem, ItemState};

impl AddPapers {
    /// What happens to the row: New in the success ink, the duplicate's key,
    /// the choice to make, and once adding, the row's own progress.
    pub(super) fn state(
        &self,
        row: &Row,
        item: Option<&BatchItem>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.palette().clone();
        let success = mix(palette.success, palette.text, 0.2);
        let failed = mix(palette.danger, palette.text, 0.2);
        let line = |ink: Hsla, icon: Option<Icon>, text: String, cx: &Context<Self>| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .max_w(px(340.))
                .text_role(TextRole::Caption, cx)
                .text_color(ink)
                .whitespace_nowrap()
                .children(icon.map(|icon| {
                    lattice_ui::loading::mark("add-sheet-mark", icon, ICON_SMALL, ink, cx)
                }))
                .child(div().min_w_0().truncate().child(text))
                .into_any_element()
        };
        if let Some(item) = item {
            return match item.state {
                ItemState::Added => {
                    let said = if item.already_imported {
                        t!("Already in Papers")
                    } else {
                        t!("Added")
                    };
                    let said = line(
                        if item.already_imported {
                            palette.text_secondary
                        } else {
                            success
                        },
                        (!item.already_imported).then_some(Icon::CHECK),
                        said.into(),
                        cx,
                    );
                    self.with_cite(said, &item.id, item.citation_key.as_deref(), cx)
                }
                ItemState::Adding => {
                    line(palette.text, Some(Icon::LOADER), t!("Adding…").into(), cx)
                }
                ItemState::Waiting => line(
                    palette.text_secondary,
                    Some(Icon::CIRCLE_DOT),
                    t!("Waiting").into(),
                    cx,
                ),
                ItemState::Failed => {
                    let id = item.id.clone();
                    let papers = self.papers.downgrade();
                    let said = line(
                        failed,
                        Some(Icon::CIRCLE_ALERT),
                        t!("Couldn't add").into(),
                        cx,
                    );
                    retry(said, format!("add-papers-retry:{}", item.id), move |cx| {
                        papers
                            .update(cx, |papers, cx| papers.retry_batch_item(&id, cx))
                            .ok();
                    })
                }
                ItemState::Cancelled => {
                    line(palette.text_secondary, None, t!("Not added").into(), cx)
                }
            };
        }
        match row.state {
            RowState::Resolving => line(
                palette.text_secondary,
                Some(Icon::LOADER),
                String::new(),
                cx,
            ),
            RowState::Failed => {
                // Its lookup asked again: a DOI pasted offline is found
                // once the network is back.
                let id = row.reference.id.clone();
                let view = cx.entity().downgrade();
                let said = line(failed, Some(Icon::CIRCLE_ALERT), t!("Not found").into(), cx);
                retry(said, format!("add-papers-lookup:{id}"), move |cx| {
                    view.update(cx, |this, cx| this.retry_lookup(&id, cx)).ok();
                })
            }
            RowState::Duplicate => {
                let said = line(
                    palette.text_secondary,
                    None,
                    t!("Already in Papers").into(),
                    cx,
                );
                self.with_cite(said, &row.reference.id, row.existing_key.as_deref(), cx)
            }
            RowState::Choose | RowState::New if !row.candidates.is_empty() => {
                let id = row.reference.id.clone();
                let pending = row.state == RowState::Choose;
                let warning = mix(palette.warning, palette.text, 0.28);
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .when(!pending, |state| {
                        state.child(
                            div()
                                .text_role(TextRole::Caption, cx)
                                .text_color(success)
                                .child(t!("New")),
                        )
                    })
                    .child(
                        div()
                            .id(format!("choose:{id}").as_str().to_string())
                            .h(px(24.))
                            .px(px(8.))
                            .flex()
                            .items_center()
                            .rounded(px(4.))
                            .cursor_pointer()
                            .when(pending, |button| {
                                button.bg(palette.warning_soft).text_color(warning)
                            })
                            .when(!pending, |button| {
                                button
                                    .text_color(palette.text_secondary)
                                    .hover(|style| style.bg(palette.hover))
                            })
                            .text_role(TextRole::Caption, cx)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.open_candidates(&id, cx)),
                            )
                            .child(if pending {
                                t!("Choose…")
                            } else {
                                t!("Change")
                            }),
                    )
                    .into_any_element()
            }
            _ => line(success, None, t!("New").into(), cx),
        }
    }

    /// A row's state with its citation key after it, which copies the whole
    /// `\cite` command a manuscript needs (`CiteCopy`); a long key
    /// truncates, the copy is whole.
    fn with_cite(
        &self,
        said: AnyElement,
        id: &str,
        key: Option<&str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(key) = key.map(str::to_string) else {
            return said;
        };
        let palette = cx.palette().clone();
        let editor = cx.lattice().fonts.editor.clone();
        let view = cx.entity().downgrade();
        let copied = key.clone();
        let command = format!("\\cite{{{key}}}");
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .child(said)
            .child(
                div()
                    .id(SharedString::from(format!("add-papers-cite:{id}")))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .max_w(px(180.))
                    .h(px(20.))
                    .px(px(5.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|style| style.bg(palette.hover))
                    .tooltip(|_, cx| {
                        lattice_ui::components::LatticeTooltip::view(
                            t!("Copy \\cite command"),
                            None,
                            cx,
                        )
                    })
                    .on_click(move |_, _, cx| {
                        view.update(cx, |this, cx| this.copy_cite(&copied, cx)).ok();
                    })
                    .child(lattice_ui::copy_flash::mark_icon(
                        &command,
                        px(11.),
                        palette.text_secondary,
                        cx,
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(editor)
                            .text_size(px(11.))
                            .text_color(palette.text_secondary)
                            .child(key),
                    ),
            )
            .into_any_element()
    }
}

/// A row's state with Try again after it (`RetryButton`).
fn retry(said: AnyElement, id: String, again: impl Fn(&mut gpui::App) + 'static) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.))
        .child(said)
        .child(
            IconButton::new(SharedString::from(id), Icon::ROTATE_CW)
                .frame(px(20.), px(20.))
                .icon_size(px(11.))
                .tooltip(t!("Try again"))
                .on_click(move |_, _, cx| again(cx)),
        )
        .into_any_element()
}
