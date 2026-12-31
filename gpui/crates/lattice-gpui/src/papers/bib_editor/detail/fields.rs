//! The form's fields (`bib-entry-detail.tsx`'s fields): each by name with the
//! box that edits it, then the boxes that add one.

use gpui::{
    AnyElement, ClickEvent, Context, Entity, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, Styled as _, div, prelude::FluentBuilder as _, px,
};
use gpui_kit::component::input::{Input, InputState, Textarea};
use lattice_core::bib_document::BibValueStyle;
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, Icon, TextRole, TextRoleStyle as _,
    components::{Button, IconButton},
    interaction::mix,
};

use super::{
    super::{BibEditor, list::DETAIL_MIN_WIDTH},
    Detail,
    field_box::FieldBox,
};

impl BibEditor {
    pub(super) fn fields_section(
        &self,
        detail: &Detail,
        width: f32,
        stacked: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Narrower than the reference's least width beside the list, a button
        // beside a value leaves it a few letters a line: the remove button
        // joins the name and Add field goes under its boxes.
        let tight = stacked && width < DETAIL_MIN_WIDTH;
        let palette = cx.palette().clone();
        let editor_font = cx.lattice().fonts.editor.clone();
        let error_ink = mix(palette.danger, palette.text, 0.2);
        let mut card = div()
            .flex()
            .flex_col()
            .px(px(12.))
            .py(px(8.))
            .rounded(px(10.))
            .bg(palette.raised)
            .shadow(lattice_ui::elevation::Elevation::Raised.shadows(&palette));
        for (at, field) in detail.fields.iter().enumerate() {
            let name = field.name.clone();
            let value: AnyElement = match &field.input {
                FieldBox::Line(input) => Input::new(input)
                    .appearance(false)
                    .bordered(false)
                    .px_0()
                    .into_any_element(),
                FieldBox::Long(input) => Textarea::new(input)
                    .appearance(false)
                    .bordered(false)
                    .px_0()
                    .into_any_element(),
            };
            let value = div()
                .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        this.revert_field(at, window, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(value)
                .into_any_element();
            let invalid = field.invalid;
            let label = div()
                .map(|label| {
                    if stacked {
                        label.w_full()
                    } else {
                        label.flex_none().w(px(84.)).pt(px(5.))
                    }
                })
                .truncate()
                .font_family(editor_font.clone())
                .text_role(TextRole::Caption, cx)
                .text_color(palette.text_secondary)
                .child(name.clone());
            let value_box = div()
                .flex_1()
                .min_w_0()
                .min_h(px(28.))
                .px(px(6.))
                .rounded(px(6.))
                .border_1()
                .border_color(if invalid {
                    palette.danger
                } else {
                    gpui::transparent_black()
                })
                .hover(|style| style.border_color(palette.field_border))
                .font_family(editor_font.clone())
                .child(value);
            let remove = IconButton::new(("bib-remove-field", at), Icon::X)
                .tooltip(t!("Remove the {name} field", name = name))
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.remove_field(at, cx)),
                );
            let line = div().flex().items_start().gap(px(8.));
            card = card.child(
                div()
                    .flex()
                    .flex_col()
                    .when(at > 0, |row| row.border_t_1().border_color(palette.line))
                    .py(px(4.))
                    .map(|row| {
                        if tight {
                            row.gap(px(2.))
                                .child(
                                    line.items_center()
                                        .child(label.flex_1().min_w_0())
                                        .child(remove),
                                )
                                .child(value_box)
                        } else if stacked {
                            row.gap(px(2.))
                                .child(label)
                                .child(line.child(value_box).child(remove))
                        } else {
                            row.child(line.child(label).child(value_box).child(remove))
                        }
                    })
                    .when(invalid, |row| {
                        row.child(
                            div()
                                .when(!stacked, |error| error.pl(px(120.)))
                                .text_role(TextRole::Caption, cx)
                                .text_color(error_ink)
                                .child(if field.style == BibValueStyle::Raw {
                                    t!("This value joins strings with #; keep it valid BibTeX.")
                                } else {
                                    t!("Braces in the value must be balanced.")
                                }),
                        )
                    }),
            );
        }
        let field_box = |input: &Entity<InputState>, width: Option<f32>| {
            div()
                .when_some(width, |field, width| field.flex_none().w(px(width)))
                .when(width.is_none(), |field| field.flex_1().min_w_0())
                .h(px(28.))
                .px(px(8.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .bg(palette.input)
                .border_1()
                .border_color(palette.field_border)
                .font_family(editor_font.clone())
                .child(Input::new(input).appearance(false).bordered(false).px_0())
        };
        let can_add = !detail.new_name.read(cx).value().trim().is_empty();
        div()
            .flex()
            .flex_col()
            .child(Self::section_title(t!("Fields"), cx))
            .child(card)
            .child({
                let name = field_box(&detail.new_name, (!stacked).then_some(112.));
                let line = div().flex().items_center().gap(px(8.));
                let value = field_box(&detail.new_value, None);
                let add = Button::new("bib-add-field", t!("Add field"))
                    .compact()
                    .disabled(!can_add)
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.add_field(window, cx)),
                    );
                if stacked {
                    // `field_box` grows along a row; in the column it keeps
                    // its height.
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .mt(px(12.))
                        .child(div().flex().child(name))
                        .map(|column| {
                            if tight {
                                column
                                    .child(div().flex().child(value))
                                    .child(div().flex().child(add))
                            } else {
                                column.child(line.child(value).child(add))
                            }
                        })
                } else {
                    line.mt(px(12.)).child(name).child(value).child(add)
                }
            })
            .when_some(detail.new_error.clone(), |section, error| {
                section.child(
                    div()
                        .mt(px(6.))
                        .text_role(TextRole::Caption, cx)
                        .text_color(error_ink)
                        .child(error),
                )
            })
            .into_any_element()
    }
}
