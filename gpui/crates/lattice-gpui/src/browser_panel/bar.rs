//! The Browser panel's bar: Back, Forward, Reload, the address field and
//! Open in Default Browser (`gpui/docs/browser.md`, "The panel"). Each
//! button's label is its tooltip and its accessible name.

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, KeyDownEvent,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, div, px,
};
use lattice_i18n::{t, tc};
use lattice_ui::{
    ActiveLattice as _, Icon,
    components::{Field, IconButton, Surface},
};
use lattice_webview::WebState;

use super::{BrowserPanel, BrowserPanelEvent};

/// The bar's height, the asset preview's heading's.
const HEIGHT: f32 = 38.;

impl BrowserPanel {
    pub(super) fn bar(&self, state: &WebState, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.palette().clone();
        let address: Option<SharedString> = state.address.clone().map(Into::into);
        let back = button(
            "browser-back",
            Icon::ARROW_LEFT,
            tc!("Browser page", "Back"),
        )
        .disabled(!state.can_go_back)
        .on_click(cx.listener(|this, _, _, cx| this.step_history(false, cx)));
        let forward = button(
            "browser-forward",
            Icon::ARROW_RIGHT,
            tc!("Browser page", "Forward"),
        )
        .disabled(!state.can_go_forward)
        .on_click(cx.listener(|this, _, _, cx| this.step_history(true, cx)));
        let reload = button("browser-reload", Icon::ROTATE_CW, t!("Reload"))
            .disabled(address.is_none())
            .on_click(cx.listener(|this, _, _, cx| this.reload(cx)));
        let shown = address.clone();
        let elsewhere = button(
            "browser-open-elsewhere",
            Icon::EXTERNAL_LINK,
            t!("Open in Default Browser"),
        )
        .disabled(address.is_none())
        .on_click(cx.listener(move |_, _, _, cx| {
            if let Some(address) = &shown {
                cx.emit(BrowserPanelEvent::OpenElsewhere(address.to_string()));
            }
        }));
        div()
            .id("browser-bar")
            .flex_none()
            .h(px(HEIGHT))
            .px(px(6.))
            .border_b_1()
            .border_color(palette.line)
            .flex()
            .items_center()
            .gap(px(2.))
            .child(back)
            .child(forward)
            .child(reload)
            .child(
                div()
                    .id("browser-address")
                    .flex_1()
                    .min_w_0()
                    .mx(px(4.))
                    // Escape drops what was typed, before the field reads the
                    // key, as a browser's address bar does.
                    .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "escape" {
                            cx.stop_propagation();
                            this.leave_address(window, cx);
                        }
                    }))
                    .child(Field::new(&self.address).compact()),
            )
            .child(elsewhere)
            .into_any_element()
    }
}

/// An icon button of the bar's, on the sheet the panel stands on, labelled
/// for the pointer and for assistive technology alike.
fn button(id: &'static str, icon: Icon, label: impl Into<SharedString>) -> IconButton {
    let label = label.into();
    IconButton::new(id, icon)
        .surface(Surface::Sheet)
        .tooltip(label.clone())
        .aria_label(label)
}
