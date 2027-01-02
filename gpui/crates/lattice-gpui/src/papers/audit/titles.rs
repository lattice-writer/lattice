//! Titles a PDF cannot print (`bibliography-tidy.tsx`): each entry's title
//! as written and as repaired, with Fix title, which writes that one value,
//! and then Undo, which writes the old one back.

use gpui::{
    AnyElement, AppContext as _, Context, IntoElement, ParentElement as _, Styled as _, div,
    prelude::FluentBuilder as _, px,
};
use lattice_core::citation_audit::{TitleFault, TitleRepair, content_fingerprint};
use lattice_editor::write::disk;
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, Icon, TextRole, TextRoleStyle as _, components::Button, icons::ICON_SMALL,
    interaction::mix,
};

use super::{Audit, AuditEvent};

/// A row of the list: its repair, and whether the file now holds it.
pub(super) struct TitleRow {
    repair: TitleRepair,
    fixed: bool,
    /// Written in this sheet, so a fresh scan keeps the row for its Undo.
    written: bool,
}

/// A fresh scan's repairs, beside the rows written here.
pub(super) fn adopt(rows: &mut Vec<TitleRow>, found: Vec<TitleRepair>) {
    let same = |a: &TitleRepair, b: &TitleRepair| a.path == b.path && a.key == b.key;
    rows.retain(|row| row.written);
    for repair in found {
        if !rows.iter().any(|row| same(&row.repair, &repair)) {
            rows.push(TitleRow {
                repair,
                fixed: false,
                written: false,
            });
        }
    }
    rows.sort_by(|a, b| (&a.repair.path, a.repair.line).cmp(&(&b.repair.path, b.repair.line)));
}

impl Audit {
    /// Write row `at`'s repair, or take it back.
    fn write_title(&mut self, at: usize, cx: &mut Context<Self>) {
        if self.loading || self.busy || self.applying {
            return;
        }
        let Some(row) = self.titles.get(at) else {
            return;
        };
        let (path, key, fixed) = (row.repair.path.clone(), row.repair.key.clone(), row.fixed);
        let (mut before, mut after) = (row.repair.before.clone(), row.repair.after.clone());
        if fixed {
            std::mem::swap(&mut before, &mut after);
        }
        let root = self.root.clone();
        let written = root.join(&path);
        let touches = move |file: &std::path::Path| super::same_file(&written, file);
        let Some(permit) = super::permit_or_say(&root, touches, cx) else {
            return;
        };
        self.applying = true;
        self.error = None;
        self._task = Some(cx.spawn(async move |this, cx| {
            let write = (path.clone(), key.clone(), after.clone());
            let result = cx
                .background_spawn(async move {
                    let (path, key, after) = write;
                    disk::set_citation_title(&permit, &root, &path, &key, &before, &after)
                })
                .await;
            this.update(cx, |this, cx| {
                this.applying = false;
                match result {
                    Ok(bibtex) => {
                        if let Some(row) = this.titles.get_mut(at) {
                            row.fixed = !fixed;
                            row.written = true;
                        }
                        this.retitled(&path, &key, &after, &bibtex);
                        this.save(cx);
                        cx.emit(AuditEvent::Applied);
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The reference now reads `bibtex`: what was checked against the old
    /// title would write it back, so its result goes.
    fn retitled(&mut self, path: &str, key: &str, title: &str, bibtex: &str) {
        for (index, entry) in self.entries.iter_mut().enumerate() {
            if entry.inline.is_some() || entry.path != path || entry.key != key {
                continue;
            }
            entry.title = title.trim().to_string();
            entry.bibtex = bibtex.to_string();
            entry.fingerprint = content_fingerprint(bibtex);
            self.results.remove(&index);
            self.applied.remove(&index);
            self.kept.remove(&index);
        }
    }

    /// The rows under their count; none when every title prints.
    pub(super) fn titles_list(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.titles.is_empty() {
            return None;
        }
        let palette = cx.palette().clone();
        let editor = cx.lattice().fonts.editor.clone();
        let warning = mix(palette.warning, palette.text, 0.22);
        let count = self.titles.len();
        let heading = if count == 1 {
            t!("1 title will not print properly").to_string()
        } else {
            t!("{0} titles will not print properly", count)
        };
        let mut list = div().flex().flex_col().gap(px(6.)).child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_role(TextRole::Caption, cx)
                .text_color(warning)
                .child(Icon::TRIANGLE_ALERT.element(ICON_SMALL, warning))
                .child(heading),
        );
        for (at, row) in self.titles.iter().enumerate() {
            let value = |label: String, text: &str| {
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_none()
                            .w(px(48.))
                            .text_color(palette.text_secondary)
                            .child(label),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(editor.clone())
                            .child(text.to_string()),
                    )
            };
            let manual = row.repair.fault == TitleFault::Manual;
            let fault = match row.repair.fault {
                TitleFault::Error | TitleFault::Manual => {
                    t!("pdfLaTeX stops with an error on this title.")
                }
                TitleFault::Code => {
                    t!("The PDF prints the formula as code.")
                }
            };
            let label = if row.fixed {
                t!("Undo")
            } else {
                t!("Fix title")
            };
            let button = Button::new(("audit-title", at), label)
                .compact()
                .disabled(self.loading || self.busy || self.applying)
                .on_click(cx.listener(move |this, _, _, cx| this.write_title(at, cx)));
            let mut actions = self.actions();
            if row.fixed {
                actions = actions.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(Icon::CHECK.element(ICON_SMALL, palette.text_secondary))
                        .child(t!("Title fixed").to_string()),
                );
            }
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .pl(px(19.))
                    .pb(px(8.))
                    .text_role(TextRole::Caption, cx)
                    .text_color(palette.text)
                    .child(
                        div()
                            .font_family(editor.clone())
                            .text_size(px(11.))
                            .text_color(palette.text_secondary)
                            .child(format!("{}, {}", row.repair.path, row.repair.key)),
                    )
                    .child(fault.to_string())
                    .when(manual, |row| {
                        row.child(
                            t!("It may be a formula or plain text, so edit it by hand.")
                                .to_string(),
                        )
                    })
                    .child(value(t!("Before").to_string(), &row.repair.before))
                    .when(!manual, |item| {
                        item.child(value(t!("After").to_string(), &row.repair.after))
                            .child(actions.child(if row.fixed {
                                button.ghost()
                            } else {
                                button.tinted()
                            }))
                    }),
            );
        }
        Some(list.into_any_element())
    }
}
