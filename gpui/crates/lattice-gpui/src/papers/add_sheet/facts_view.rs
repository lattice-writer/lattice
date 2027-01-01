//! [`facts`](super::facts) drawn under a row: what is missing with Edit
//! entry, and the two values side by side, one radio group a field.

use gpui::{
    AnyElement, App, Context, Div, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, prelude::FluentBuilder as _,
    px,
};
use lattice_core::bib_document::bib_text_to_plain;
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, Icon, TextRole, TextRoleStyle as _, components::Button, icons::ICON_SMALL,
    interaction::mix,
};

use super::{
    AddPapers, Row, RowState,
    facts::{Compared, differs_words, missing_words, update_words, updated_words},
};
use crate::papers::batch::{BatchItem, ItemState};

/// "Missing year", as a row of Add papers or of the Papers list says it.
pub(in crate::papers) fn missing_line(missing: &[String], cx: &App) -> Div {
    let palette = cx.palette();
    let warning = mix(palette.warning, palette.text, 0.28);
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_role(TextRole::Caption, cx)
        .text_color(warning)
        .child(Icon::CIRCLE_ALERT.element(ICON_SMALL, warning))
        .child(missing_words(missing))
}

impl AddPapers {
    /// The row's entry, while the row stands for it.
    pub(super) fn entry_of(&self, row: &Row, item: Option<&BatchItem>) -> Option<&Compared> {
        let id = &row.reference.id;
        let entry = self.compared.get(id)?;
        let stands = match item {
            Some(item) => {
                item.state == ItemState::Added
                    && item.citation_key.as_deref() == Some(entry.key.as_str())
            }
            None => {
                row.state == RowState::Duplicate
                    && row.existing_key.as_deref() == Some(entry.key.as_str())
            }
        };
        stands.then_some(entry)
    }

    /// What the row lacks: its entry's blanks once it has one, before that
    /// what the record it would add leaves out.
    pub(super) fn missing_in<'a>(&'a self, row: &'a Row, item: Option<&BatchItem>) -> &'a [String] {
        match self.entry_of(row, item) {
            Some(entry) => &entry.missing,
            None if item.is_none() && row.state == RowState::New => &row.missing,
            None => &[],
        }
    }

    /// What goes under the row's first line. `leaving` offers Edit entry,
    /// which closes the sheet and with it anything still waiting to be added.
    pub(super) fn facts(
        &self,
        row: &Row,
        item: Option<&BatchItem>,
        leaving: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let entry = self.entry_of(row, item);
        let missing = self.missing_in(row, item);
        let differs = entry.filter(|entry| !entry.conflicts.is_empty() || entry.error.is_some());
        if missing.is_empty() && differs.is_none() {
            return None;
        }
        let id = row.reference.id.clone();
        let lacks = (!missing.is_empty()).then(|| {
            let edit = entry.filter(|_| leaving).map(|entry| entry.key.clone());
            missing_line(missing, cx).when_some(edit, |line, key| {
                line.child(Self::edit_button(format!("add-papers-edit:{id}"), key, cx))
            })
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                // Under the title, past the kind's chip.
                .pl(px(78.))
                .pr(px(12.))
                .pb(px(10.))
                .children(lacks)
                .children(differs.map(|entry| self.comparison(row, entry, leaving, cx)))
                .into_any_element(),
        )
    }

    /// Edit entry, on the paper `key` names.
    fn edit_button(id: String, key: String, cx: &mut Context<Self>) -> Button {
        Button::new(SharedString::from(id), t!("Edit entry"))
            .ghost()
            .compact()
            .on_click(cx.listener(move |this, _, _, cx| this.edit_entry(&key, cx)))
    }

    fn comparison(
        &self,
        row: &Row,
        entry: &Compared,
        leaving: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.palette().clone();
        let id = row.reference.id.clone();
        let note = |text: String, cx: &Context<Self>| {
            div()
                .text_role(TextRole::Caption, cx)
                .text_color(palette.text_secondary)
                .child(text)
        };
        let button = |name: &str, label: SharedString| {
            Button::new(
                SharedString::from(format!("add-papers-{name}:{}", row.reference.id)),
                label,
            )
            .compact()
        };
        let error = entry.error.clone().map(|error| {
            div()
                .text_role(TextRole::Caption, cx)
                .text_color(mix(palette.danger, palette.text, 0.2))
                .child(SharedString::from(crate::host_errors::text(&error)))
        });
        // Read again after a refusal, the entry may differ in nothing.
        if entry.conflicts.is_empty() {
            return div().children(error).into_any_element();
        }
        if !entry.open {
            let updated = entry.updated();
            let (said, label) = if updated.is_empty() {
                let fields: Vec<&str> =
                    entry.conflicts.iter().map(|it| it.field.as_str()).collect();
                (differs_words(&fields), t!("Compare…"))
            } else {
                (updated_words(&updated), t!("Change"))
            };
            let id = id.clone();
            let line = div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(note(said, cx))
                .child(button("compare", label.into()).ghost().on_click(
                    cx.listener(move |this, _, _, cx| this.set_comparing(&id, true, cx)),
                ));
            return div()
                .flex()
                .flex_col()
                .child(line)
                .children(error)
                .into_any_element();
        }
        let site = Self::site_of(&row.reference.input);
        let fields: Vec<AnyElement> = entry
            .conflicts
            .iter()
            .map(|conflict| {
                let field = conflict.field.clone();
                let page = entry.picks_page(&field);
                let writable = entry.writable(&field);
                let label = match field.as_str() {
                    "title" => t!("Title"),
                    "author" => t!("Author"),
                    "year" => t!("Year"),
                    "journal" => t!("Journal"),
                    "booktitle" => t!("Conference"),
                    _ => "DOI",
                };
                let option = |of_page: bool, head: String, value: &str, cx: &mut Context<Self>| {
                    let (id, field) = (id.clone(), field.clone());
                    let chosen = page == of_page;
                    let held = of_page && !writable;
                    let ring = lattice_ui::components::focus_ring(&palette, palette.raised);
                    div()
                        .id(SharedString::from(format!(
                            "add-papers-pick:{id}:{field}:{of_page}"
                        )))
                        .tab_index(0)
                        .focus_visible(move |style| style.shadow(ring))
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(8.))
                        .p(px(8.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(if chosen { palette.accent } else { palette.line })
                        .when(chosen, |option| option.bg(palette.accent.opacity(0.06)))
                        .when(!held, |option| option.cursor_pointer())
                        .when(held, |option| option.opacity(0.5))
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.pick(&id, &field, of_page, cx)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .mt(px(2.))
                                .size(px(13.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .border_1()
                                .border_color(if chosen { palette.accent } else { palette.line })
                                .when(chosen, |radio| {
                                    radio
                                        .child(div().size(px(6.)).rounded_full().bg(palette.accent))
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .text_role(TextRole::Caption, cx)
                                .child(
                                    div()
                                        .text_color(palette.text_secondary)
                                        .truncate()
                                        .child(head),
                                )
                                .child(
                                    div()
                                        .text_color(palette.text)
                                        .child(bib_text_to_plain(value)),
                                ),
                        )
                        .into_any_element()
                };
                let joined = (!writable).then(|| {
                    let said = t!("This value is joined with #, so change it with Edit entry.");
                    let edit = leaving.then(|| {
                        let button = format!("add-papers-edit-joined:{id}:{field}");
                        Self::edit_button(button, entry.key.clone(), cx)
                    });
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .pl(px(72.))
                        .child(note(said.to_string(), cx))
                        .children(edit)
                });
                let sides = div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_none()
                            .w(px(64.))
                            .pt(px(8.))
                            .text_role(TextRole::Caption, cx)
                            .text_color(palette.text_secondary)
                            .child(label),
                    )
                    .child(option(
                        false,
                        t!("Yours").to_string(),
                        &conflict.in_file,
                        cx,
                    ))
                    .child(option(true, site.clone(), &conflict.found, cx));
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(sides)
                    .children(joined)
                    .into_any_element()
            })
            .collect();
        let changing = entry.changing();
        let blocked = changing.is_empty() || entry.busy || self.papers.read(cx).batch.adding();
        let (kept, updated) = (id.clone(), id.clone());
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(note(
                t!("The page says something different. Your entry stays as it is until you update it.")
                    .to_string(),
                cx,
            ))
            .children(fields)
            .children(error)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.))
                    .child(
                        button("keep", t!("Keep mine").into())
                            .ghost()
                            .disabled(entry.busy)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_comparing(&kept, false, cx)
                            })),
                    )
                    .child(
                        button("update", update_words(&changing).into())
                            .tinted()
                            .disabled(blocked)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.update_entry(&updated, cx)
                            })),
                    ),
            )
            .into_any_element()
    }
}
