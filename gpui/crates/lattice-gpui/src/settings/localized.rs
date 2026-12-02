//! Text a long-lived entity keeps that must follow a live language switch.
//!
//! `t!` answers in the language of the moment it runs, so a string translated
//! when an entity is made stays in that language until the entity goes: a
//! text field's placeholder is the usual case, since `InputState` keeps the
//! string it was given and only draws it. Settings › Appearance › Interface
//! language changes the language without a restart (`settings::apply`), so
//! such a field names its placeholder as a message here and reads the catalog
//! again whenever the settings change (LATA-159: the PDF's find field and the
//! Settings search kept the language they were made in).

use gpui::{App, Context, Entity, SharedString, Window};
use gpui_kit::component::input::{InputState, TextareaState};

use super::AppSettings;

/// Give `input` `placeholder` when it shows another: for a field whose
/// placeholder depends on its view's state as well as the language, called
/// from that view's `render` with the placeholder the state asks for.
pub fn sync_placeholder(
    input: &Entity<InputState>,
    placeholder: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) {
    let placeholder = placeholder.into();
    if input.read(cx).presentation().placeholder() != &placeholder {
        input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx)
        });
    }
}

pub trait LocalizedPlaceholder {
    /// The placeholder `text` gives, now and again after every change of
    /// the settings, which a switch of the interface language is one of:
    /// `.localized_placeholder(|| t!("Find in PDF"), window, cx)`.
    fn localized_placeholder<S: Into<SharedString>>(
        self,
        text: impl Fn() -> S + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self
    where
        Self: Sized;
}

// One field kind or the other: the same `InputBaseState` in its single-line
// and its textarea modes.
macro_rules! localized_placeholder {
    ($($state:ty),+) => {$(
        impl LocalizedPlaceholder for $state {
            fn localized_placeholder<S: Into<SharedString>>(
                self,
                text: impl Fn() -> S + 'static,
                window: &mut Window,
                cx: &mut Context<Self>,
            ) -> Self {
                let placeholder = text().into();
                // Ends with the field: the observer holds it weakly.
                cx.observe_global_in::<AppSettings>(window, move |input, window, cx| {
                    let now: SharedString = text().into();
                    if input.presentation().placeholder() != &now {
                        input.set_placeholder(now, window, cx);
                    }
                })
                .detach();
                self.placeholder(placeholder)
            }
        }
    )+};
}

localized_placeholder!(InputState, TextareaState);
