//! Add papers drawn (`add-papers-sheet.css`): the paste box, the tabs that
//! sort what it found (pills that wrap before a label clips), and one card
//! row per reference in a raised list, each with its kind, its title in the
//! reading face, its byline, and what will happen to it; at the foot what
//! the batch will do, and Add. While a batch runs the sheet shows the batch,
//! each row with its own progress.

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, Icon, TextRole, TextRoleStyle as _,
    components::{Button, Textarea},
    tokens::FONT_WEIGHT_MEDIUM,
};

use super::{AddPapers, Row, RowState, Tab};
use crate::{
    papers::batch::{BatchItem, ItemState},
    search::sheet::SheetFrame,
};

impl AddPapers {
    fn tabs(&self, rows: &[Row], cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.palette().clone();
        let count = |tab: Tab| rows.iter().filter(|row| tab.keeps(row.state)).count();
        div()
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .children(
                [Tab::All, Tab::New, Tab::Duplicate, Tab::Choose]
                    .into_iter()
                    // A tab with nothing in it is left out (All aside, and
                    // the one in view).
                    .filter(|tab| *tab == Tab::All || *tab == self.tab || count(*tab) > 0)
                    .map(|tab| {
                        let selected = tab == self.tab;
                        div()
                            .id(tab.label())
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .h(px(26.))
                            .px(px(8.))
                            .rounded_full()
                            .cursor_pointer()
                            .when(selected, |pill| pill.bg(palette.text.opacity(0.07)))
                            .when(!selected, |pill| {
                                pill.hover(|style| style.bg(palette.hover))
                            })
                            .text_role(TextRole::Caption, cx)
                            .text_color(if selected {
                                palette.text
                            } else {
                                palette.text_secondary
                            })
                            .on_click(cx.listener(move |this, _, _, cx| this.set_tab(tab, cx)))
                            .child(div().min_w_0().truncate().child(tab.label()))
                            .child(div().flex_none().child(count(tab).to_string()))
                    }),
            )
            .into_any_element()
    }

    /// The records a title matched, to choose one (`.add-papers-candidates`).
    fn candidates(
        &self,
        row: &Row,
        chosen: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.entity().downgrade();
        let focused = self.candidates_focus.is_focused(window) && window.last_input_was_keyboard();
        let count = row.candidates.len();
        let list = crate::papers::candidates::candidate_list(
            "add-papers-candidate",
            &row.candidates,
            chosen,
            focused,
            move |at, take, _, cx| {
                view.update(cx, |this, cx| {
                    this.highlight_candidate(at, cx);
                    if take {
                        this.use_candidate(cx);
                    }
                })
                .ok();
            },
            window,
            cx,
        );
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(12.))
            .pb(px(12.))
            .child(
                div()
                    .id("add-papers-candidates-keys")
                    .track_focus(&self.candidates_focus)
                    .on_key_down(cx.listener(move |this, event, window, cx| {
                        this.candidates_key(event, count, window, cx)
                    }))
                    .child(list),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.))
                    .child(
                        Button::new("candidates-cancel", t!("Cancel"))
                            .ghost()
                            .compact()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.choosing = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("candidates-use", t!("Use this record"))
                            .tinted()
                            .compact()
                            .on_click(cx.listener(|this, _, _, cx| this.use_candidate(cx))),
                    ),
            )
            .into_any_element()
    }

    fn card(
        &self,
        row: &Row,
        item: Option<&BatchItem>,
        leaving: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let facts = self.facts(row, item, leaving, cx);
        let palette = cx.palette().clone();
        let reading = cx.lattice().fonts.ui.clone();
        let editor = cx.lattice().fonts.editor.clone();
        let code_title =
            matches!(row.state, RowState::Resolving | RowState::Failed) && item.is_none();
        let note = item.and_then(|item| item.note.clone());
        let byline =
            crate::papers::model::byline_of([row.byline.as_str(), note.as_deref().unwrap_or("")]);
        let open = self
            .choosing
            .as_ref()
            .filter(|(id, _)| item.is_none() && *id == row.reference.id)
            .map(|(_, at)| *at);
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(12.))
                    .py(px(10.))
                    .child(
                        div().flex_none().w(px(56.)).child(
                            div()
                                .h(px(18.))
                                .px(px(6.))
                                .flex()
                                .items_center()
                                .max_w_full()
                                .rounded(px(4.))
                                .bg(palette.text.opacity(0.06))
                                .text_role(TextRole::Micro, cx)
                                .text_color(palette.text_secondary)
                                .child(match row.reference.kind {
                                    crate::papers::model::ReferenceKind::Url
                                        if !crate::papers::model::names_pdf(
                                            &row.reference.input,
                                        ) =>
                                    {
                                        t!("Link")
                                    }
                                    kind => crate::papers::model::reference_label(
                                        kind,
                                        &row.reference.input,
                                    ),
                                }),
                        ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .flex_1()
                            .min_w_0()
                            .when(
                                row.state == RowState::Duplicate
                                    && item.is_none()
                                    && facts.is_none(),
                                |main| main.opacity(0.62),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .map(|title| {
                                        if code_title {
                                            title
                                                .font_family(editor)
                                                .text_role(TextRole::Caption, cx)
                                        } else {
                                            title
                                                .font_family(reading)
                                                .text_role(TextRole::Typeset, cx)
                                        }
                                    })
                                    .text_color(palette.text)
                                    .child(row.title.clone()),
                            )
                            .when(!byline.is_empty(), |main| {
                                // Why a lookup or an import failed, in full.
                                let why = note
                                    .clone()
                                    .or_else(|| row.error.clone())
                                    .map(|why| crate::host_errors::text(&why));
                                main.child(
                                    div()
                                        .id(format!("why:{}", row.reference.id)
                                            .as_str()
                                            .to_string())
                                        .truncate()
                                        .text_role(TextRole::Caption, cx)
                                        .text_color(palette.text_secondary)
                                        .when_some(why, |line, why| {
                                            line.tooltip(move |_, cx| {
                                                lattice_ui::components::LatticeTooltip::view(
                                                    why.clone(),
                                                    None,
                                                    cx,
                                                )
                                            })
                                        })
                                        .child(byline),
                                )
                            }),
                    )
                    .child(self.state(row, item, cx)),
            )
            .children(facts)
            .when_some(open, |card, chosen| {
                card.child(self.candidates(row, chosen, window, cx))
            })
            .into_any_element()
    }
}

/// PDFs dropped from Finder on the sheet's box or list go in as lines.
fn drop_pdfs(
    this: &mut AddPapers,
    paths: &gpui::ExternalPaths,
    window: &mut Window,
    cx: &mut Context<AddPapers>,
) {
    cx.stop_propagation();
    this.add_pdf_paths(paths.paths(), window, cx);
}

impl AddPapers {
    /// The paste box: a paste is read at once, and ⌘/Ctrl+Enter adds
    /// rather than breaking the line.
    fn paste_box(&self, rows: usize, cx: &mut Context<Self>) -> AnyElement {
        use gpui_kit::component::input::{Enter, Paste};
        div()
            .on_drop(cx.listener(drop_pdfs))
            .capture_action(cx.listener(|this, _: &Paste, _, cx| {
                this.pasted = true;
                cx.spawn(async move |this, cx| this.update(cx, |this, _| this.pasted = false).ok())
                    .detach();
            }))
            .capture_action(cx.listener(|this, action: &Enter, _, cx| {
                if action.secondary {
                    cx.stop_propagation();
                    this.add(cx);
                }
            }))
            .child(Textarea::new(&self.text).height(px(if rows == 0 { 112. } else { 92. })))
            .into_any_element()
    }
}

impl Render for AddPapers {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette().clone();
        let batch: Vec<BatchItem> = self.papers.read(cx).batch.items.clone();
        if let Some(zotero) = self.zotero.clone().filter(|_| batch.is_empty()) {
            let view = cx.entity().downgrade();
            let dirty = self.dirty(cx);
            return SheetFrame {
                id: "add-papers",
                icon: Icon::BOOK_MARKED,
                title: t!("Add papers"),
                body: vec![zotero.into_any_element()],
                actions: Vec::new(),
                scrim_closes: !dirty,
            }
            .render(window, cx, move |_, cx| {
                view.update(cx, |this, cx| this.close(cx)).ok();
            });
        }
        let adding = self.papers.read(cx).batch.adding();
        let importing_elsewhere = self.papers.read(cx).importing.is_some() && !adding;
        let rows = self.rows(cx);
        // An entry Papers holds reads as the entry, not as what its page says.
        let entry_line = |key: &str, cx: &gpui::App| {
            let paper = self
                .library(cx)
                .iter()
                .find(|paper| paper.citation_key.as_deref() == Some(key))?;
            let authors = crate::papers::model::short_authors(paper).unwrap_or_default();
            let year = paper.year.as_deref().unwrap_or("");
            Some((
                paper.title.clone(),
                crate::papers::model::byline_of([authors.as_str(), year]),
            ))
        };
        let as_row = |item: &BatchItem| {
            let held = item
                .citation_key
                .as_deref()
                .filter(|_| item.state == ItemState::Added)
                .and_then(|key| entry_line(key, cx));
            let (title, byline) = held.unwrap_or_else(|| {
                let title = item.title.clone().unwrap_or_else(|| item.label.clone());
                (title, item.byline.clone())
            });
            let row = Row {
                reference: crate::papers::model::PastedReference {
                    id: item.id.clone(),
                    kind: item.kind,
                    input: item.input.clone(),
                    label: item.label.clone(),
                    record: None,
                },
                state: RowState::New,
                title,
                byline,
                existing_key: None,
                candidates: Vec::new(),
                import_input: None,
                error: None,
                pdf: None,
                missing: Vec::new(),
            };
            // A PDF is added from its file; its row keeps the line it was
            // pasted as.
            let row = match self.references.iter().find(|it| it.id == item.id) {
                Some(reference) => Row {
                    reference: reference.clone(),
                    ..row
                },
                None => row,
            };
            (row, Some(item.clone()))
        };
        let listed: Vec<(Row, Option<BatchItem>)> = if batch.is_empty() {
            self.shown(&rows)
                .into_iter()
                .map(|row| (row, None))
                .collect()
        } else {
            // In the order pasted, the rows Papers held among those added.
            let mut listed: Vec<(Row, Option<BatchItem>)> = Vec::new();
            for reference in &self.references {
                if let Some(item) = batch.iter().find(|item| item.id == reference.id) {
                    listed.push(as_row(item));
                } else if self.held.contains(&reference.id)
                    && let Some(row) = rows.iter().find(|row| row.reference.id == reference.id)
                {
                    listed.push((row.clone(), None));
                }
            }
            listed.extend(
                batch
                    .iter()
                    .filter(|item| self.references.iter().all(|it| it.id != item.id))
                    .map(as_row),
            );
            listed
        };
        let mut body: Vec<AnyElement> = Vec::new();
        if batch.is_empty() {
            body.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_role(TextRole::Caption, cx)
                            .font_weight(FONT_WEIGHT_MEDIUM)
                            .text_color(palette.text_secondary)
                            .child(t!("Paste references")),
                    )
                    .child(self.paste_box(rows.len(), cx))
                    .into_any_element(),
            );
            // Other ways in: by hand, or from Zotero.
            body.push(self.tools_row(cx));
        }
        if !listed.is_empty() || !rows.is_empty() {
            if batch.is_empty() {
                body.push(self.tabs(&rows, cx));
            }
            let mut list = div()
                .id("add-papers-rows")
                .on_drop(cx.listener(drop_pdfs))
                .flex()
                .flex_col()
                .min_h_0()
                .overflow_y_scroll()
                .rounded(px(10.))
                .border_1()
                .border_color(palette.line)
                .bg(palette.raised);
            // Edit entry closes the sheet: offered once nothing is left to add,
            // to choose or to look up.
            let leaving = rows
                .iter()
                .filter(|row| batch.iter().all(|item| item.id != row.reference.id))
                .all(|row| {
                    !matches!(row.state, RowState::Choose | RowState::Resolving)
                        && (!batch.is_empty() || row.addable().is_none())
                });
            for (ix, (row, item)) in listed.iter().enumerate() {
                list = list.child(
                    div()
                        .when(ix > 0, |card| card.border_t_1().border_color(palette.line))
                        .child(self.card(row, item.as_ref(), leaving, window, cx)),
                );
            }
            if listed.is_empty() {
                list = list.child(
                    div()
                        .p(px(12.))
                        .text_role(TextRole::Caption, cx)
                        .text_color(palette.text_secondary)
                        .text_center()
                        .child(t!("Nothing here")),
                );
            }
            body.push(list.into_any_element());
        } else {
            body.push(self.empty_art(cx));
        }

        let count = |state: RowState| rows.iter().filter(|row| row.state == state).count();
        let addable = rows.iter().filter(|row| row.addable().is_some()).count();
        let done = batch
            .iter()
            .filter(|item| item.state == ItemState::Added)
            .count();
        let added = batch
            .iter()
            .filter(|item| item.state == ItemState::Added && !item.already_imported)
            .count();
        let differs = |row: &Row, item: Option<&BatchItem>| {
            self.entry_of(row, item)
                .is_some_and(|entry| entry.differs())
        };
        let differing = listed
            .iter()
            .filter(|(row, item)| differs(row, item.as_ref()))
            .count();
        let missing = listed
            .iter()
            .filter(|(row, item)| !self.missing_in(row, item.as_ref()).is_empty())
            .count();
        let [differing_words, missing_words] = super::facts::counts(differing, missing);
        let summary = if !batch.is_empty() {
            // The batch adds in parallel: it counts what has landed, and a
            // paper Papers held already is not one it added.
            let landed = if !adding && done == batch.len() {
                match added {
                    0 => String::new(),
                    1 => t!("Added 1 paper").to_string(),
                    added => t!("Added {done} papers", done = added),
                }
            } else {
                t!("Added {done} of {0}", batch.len()).replace("{done}", &done.to_string())
            };
            crate::papers::model::byline_of([
                landed.as_str(),
                differing_words.as_str(),
                missing_words.as_str(),
            ])
        } else {
            let plural = |count: usize, one: &str, many: String| match count {
                0 => String::new(),
                1 => one.to_string(),
                _ => many,
            };
            // The counts are of every row, whichever tab is in view.
            let every: Vec<&Row> = rows.iter().collect();
            let differing = every.iter().filter(|row| differs(row, None)).count();
            let missing = every
                .iter()
                .filter(|row| !self.missing_in(row, None).is_empty())
                .count();
            let [differing_words, missing_words] = super::facts::counts(differing, missing);
            let duplicate = count(RowState::Duplicate) - differing;
            let choose = count(RowState::Choose);
            let failed = count(RowState::Failed);
            let resolving = count(RowState::Resolving);
            crate::papers::model::byline_of([
                differing_words.as_str(),
                missing_words.as_str(),
                plural(
                    duplicate,
                    t!("1 already in Papers is skipped"),
                    t!("{0} already in Papers are skipped", duplicate),
                )
                .as_str(),
                plural(
                    choose,
                    t!("1 waits for your choice"),
                    t!("{0} wait for your choice", choose),
                )
                .as_str(),
                plural(
                    failed,
                    t!("1 not found"),
                    t!("{failed} not found", failed = failed),
                )
                .as_str(),
                (if resolving > 0 {
                    t!("Looking up {resolving}…", resolving = resolving)
                } else {
                    String::new()
                })
                .as_str(),
            ])
        };
        let mut actions: Vec<AnyElement> = vec![
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_role(TextRole::Caption, cx)
                .text_color(palette.text_secondary)
                .child(summary)
                .into_any_element(),
        ];
        if adding {
            actions.push(
                Button::new("add-papers-stop", t!("Stop"))
                    .ghost()
                    .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
                    .into_any_element(),
            );
            actions.push(
                Button::new("add-papers-close", t!("Close"))
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx)))
                    .into_any_element(),
            );
        } else if !batch.is_empty() {
            actions.push(
                Button::new("add-papers-done", t!("Done"))
                    .primary()
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx)))
                    .into_any_element(),
            );
        } else {
            actions.push(
                Button::new("add-papers-cancel", t!("Cancel"))
                    .ghost()
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx)))
                    .into_any_element(),
            );
            let label = match addable {
                0 => t!("Add papers").to_string(),
                1 => t!("Add 1 paper").to_string(),
                count => t!("Add {0} papers", count),
            };
            // Add can hold the keyboard (`focus_on_open`): Enter or Space
            // there adds, with the ring a focused button shows.
            let ring = lattice_ui::components::focus_ring(&palette, palette.raised);
            actions.push(
                div()
                    .track_focus(&self.add_focus)
                    .rounded(px(6.))
                    .when(self.add_focus.is_focused(window), |wrap| wrap.shadow(ring))
                    .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            cx.stop_propagation();
                            this.add(cx);
                        }
                    }))
                    .child(
                        Button::new("add-papers-add", label)
                            .primary()
                            .icon(Icon::PLUS)
                            .disabled(addable == 0 || importing_elsewhere)
                            .when(importing_elsewhere, |button| {
                                button.tooltip(t!("Another paper is being added"))
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.add(cx))),
                    )
                    .into_any_element(),
            );
        }
        let dirty = self.dirty(cx);
        let view = cx.entity().downgrade();
        SheetFrame {
            id: "add-papers",
            icon: Icon::BOOK_MARKED,
            title: t!("Add papers"),
            body,
            actions,
            scrim_closes: !dirty,
        }
        .render(window, cx, move |_, cx| {
            view.update(cx, |this, cx| this.close(cx)).ok();
        })
    }
}
