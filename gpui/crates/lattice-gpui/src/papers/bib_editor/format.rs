//! Format .bib (`bib-format-button.tsx`): which entries of this file the
//! Literature setting would lay out differently, shown before anything is
//! written. Apply writes what was shown as one step History can undo, and is
//! refused by lattice-core when the file moved on since.

use crate::leave::permit_or_say;
use lattice_editor::write::{disk, same_file};
use std::path::PathBuf;

use gpui::{
    AnyElement, AppContext as _, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    WeakEntity, Window, anchored, deferred, div, point, px,
};
use lattice_core::citation_format::{self, FormatChange, FormatPreview};
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, Icon, TextRole, TextRoleStyle as _,
    components::Button,
    scrollbar::{FluidScrollbar, ScrollbarFeel},
};

use super::BibEditor;
use crate::search::sheet::SheetFrame;

enum State {
    Reading,
    Ready(FormatPreview),
    Writing,
    Failed(SharedString),
}

pub struct FormatSheet {
    editor: WeakEntity<BibEditor>,
    root: PathBuf,
    path: String,
    state: State,
    scroll: ScrollHandle,
    _task: Option<Task<()>>,
}

impl FormatSheet {
    pub fn new(
        editor: WeakEntity<BibEditor>,
        root: PathBuf,
        path: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut sheet = Self {
            editor,
            root,
            path,
            state: State::Reading,
            scroll: ScrollHandle::new(),
            _task: None,
        };
        sheet.read(cx);
        sheet
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let (root, path) = (self.root.clone(), self.path.clone());
        let work = cx.background_spawn(async move {
            citation_format::preview_file(&root, &path, &citation_format::load())
        });
        self._task = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                this.state = match result {
                    Ok(preview) => State::Ready(preview),
                    Err(error) => State::Failed(error.into()),
                };
                cx.notify();
            })
            .ok();
        }));
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        let State::Ready(preview) = std::mem::replace(&mut self.state, State::Reading) else {
            return;
        };
        let (root, path, changes) = (
            self.root.clone(),
            self.path.clone(),
            preview.changes.clone(),
        );
        let written = root.join(&path);
        let touches = move |file: &std::path::Path| same_file(&written, file);
        let Some(permit) = permit_or_say(&root, touches, cx) else {
            self.state = State::Ready(preview);
            return;
        };
        self.state = State::Writing;
        let work = cx.background_spawn(async move {
            disk::apply_citation_format(&permit, &root, &path, &citation_format::load(), &changes)
        });
        self._task = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| match result {
                Ok(_) => this.close_later(cx),
                Err(error) => {
                    this.state = State::Failed(error.into());
                    cx.notify();
                }
            })
            .ok();
        }));
        cx.notify();
    }

    fn close_later(&mut self, cx: &mut Context<Self>) {
        let editor = self.editor.clone();
        cx.defer(move |cx| {
            editor.update(cx, |editor, _| editor.formatting = None).ok();
            cx.refresh_windows();
        });
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.close_later(cx);
    }
}

fn pair(change: &FormatChange, cx: &gpui::App) -> AnyElement {
    let palette = cx.palette().clone();
    let block = |text: &str| {
        div()
            .flex_1()
            .min_w_0()
            .p(px(8.))
            .rounded(px(6.))
            .border_1()
            .border_color(palette.line)
            .text_role(TextRole::Caption, cx)
            .text_color(palette.text)
            .child(SharedString::from(text.to_string()))
    };
    div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_role(TextRole::Subtitle, cx)
                .text_color(palette.text)
                .child(SharedString::from(change.key.clone())),
        )
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(block(&change.before))
                .child(block(&change.after)),
        )
        .into_any_element()
}

impl Render for FormatSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette().clone();
        let line = |text: SharedString| {
            div()
                .text_role(TextRole::Body, cx)
                .text_color(palette.text)
                .child(text)
                .into_any_element()
        };
        let (body, can_apply): (Vec<AnyElement>, bool) = match &self.state {
            State::Reading | State::Writing => (vec![line(t!("Working…").into())], false),
            State::Failed(error) => (vec![line(error.clone())], false),
            State::Ready(preview) => match &preview.unavailable {
                Some(reason) => (vec![line(reason.clone().into())], false),
                None if preview.changes.is_empty() => (
                    vec![line(t!("Every entry already matches your setting.").into())],
                    false,
                ),
                None => {
                    let mut body = vec![line(
                        t!(
                            "{count} entries would change. {rest} stay as they are. Keys never change.",
                            count = preview.changes.len(),
                            rest = preview.unchanged,
                        )
                        .into(),
                    )];
                    body.extend(preview.changes.iter().map(|change| pair(change, cx)));
                    (body, true)
                }
            },
        };
        let view = cx.entity().downgrade();
        let actions = vec![
            Button::new("bib-format-cancel", t!("Cancel"))
                .ghost()
                .on_click({
                    let view = view.clone();
                    move |_, _, cx| {
                        view.update(cx, |this, cx| this.close(cx)).ok();
                    }
                })
                .into_any_element(),
            Button::new("bib-format-apply", t!("Apply"))
                .disabled(!can_apply)
                .on_click(move |_, _, cx| {
                    view.update(cx, |this, cx| this.apply(cx)).ok();
                })
                .into_any_element(),
        ];
        // The entries scroll by themselves, above the pinned buttons.
        let body = div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("bib-format-body")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .pr(px(12.))
                    .children(body),
            )
            .child(
                FluidScrollbar::vertical("bib-format-scrollbar", &self.scroll)
                    .feel(ScrollbarFeel::LIST),
            )
            .into_any_element();
        let viewport = window.viewport_size();
        let view = cx.entity().downgrade();
        let sheet = SheetFrame {
            id: "bib-format",
            icon: Icon::WAND_SPARKLES,
            title: t!("Format .bib"),
            body: vec![body],
            actions,
            scrim_closes: true,
        }
        .render(window, cx, move |_, cx| {
            view.update(cx, |this, cx| this.close(cx)).ok();
        });
        deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .relative()
                    .w(viewport.width)
                    .h(viewport.height)
                    .child(sheet),
            ),
        )
        .with_priority(1)
        .into_any_element()
    }
}
