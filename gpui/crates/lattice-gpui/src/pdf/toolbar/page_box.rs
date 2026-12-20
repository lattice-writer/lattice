//! The toolbar's page box: the position, or the label and the position of
//! a PDF with page labels, editable on a click.

use super::*;

impl PdfView {
    /// The page value: "1 / 4" in a 44 by 28 box on the compact corner, the
    /// number editable on a click. A PDF with page labels reads "iv (4 / 120)"
    /// in a box as wide as that needs, and only "iv" in a narrow toolbar.
    pub(super) fn page_value(
        &self,
        count: usize,
        current: usize,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.palette().clone();
        let labelled = self.has_page_labels();
        let total: SharedString = count.to_string().into();
        let run = |slot: usize, text: SharedString, shown: SharedString| {
            div()
                .children(lattice_ui::parity::text_probe("pdf/page", slot, text))
                .child(shown)
        };
        let editing = self.page_field.editing;
        let frame = div()
            .id("pdf-page-value")
            .relative()
            .flex_none()
            .h(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .when(!labelled, |this| this.w(px(44.)))
            .when(labelled, |this| this.min_w(px(44.)).px(px(4.)))
            .whitespace_nowrap()
            .text_role(TextRole::Micro, cx)
            .font_weight(FONT_WEIGHT_REGULAR)
            .text_color(palette.text_secondary)
            .children(lattice_ui::parity::probe("pdf/page"));
        if editing {
            let digits = self
                .page_field
                .input
                .read(cx)
                .value()
                .chars()
                .count()
                .max(1);
            frame
                .bg(palette.input)
                .border_1()
                .border_color(palette.field_border_hover)
                .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                        this.cancel_draft(false, window, cx);
                    }
                }))
                .child(
                    div().w(px(7. * digits as f32 + 2.)).h_full().child(
                        Input::new(&self.page_field.input)
                            .appearance(false)
                            .px_0()
                            .py_0()
                            .h_full()
                            .text_size(TextRole::Micro.font_size(Default::default(), cx)),
                    ),
                )
                .child(div().pl(px(3.)).child(format!("/ {total}")))
                .into_any_element()
        } else if labelled {
            let label = self.page_name(current);
            let shown = if narrow {
                label
            } else {
                format!("{label} ({} / {count})", current + 1)
            };
            frame
                .cursor_text()
                .on_click(cx.listener(|this, _, window, cx| this.edit_draft(false, window, cx)))
                .child(shown)
                .into_any_element()
        } else {
            let page: SharedString = (current + 1).to_string().into();
            frame
                .cursor_text()
                .on_click(cx.listener(|this, _, window, cx| this.edit_draft(false, window, cx)))
                .child(run(0, page.clone(), page))
                .child(run(1, "/".into(), " / ".into()))
                .child(run(2, total.clone(), total))
                .into_any_element()
        }
    }
}
