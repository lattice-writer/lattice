//! The button beside a message that says what the build was not allowed.

use gpui::Entity;
use lattice_core::models::Diagnostic;
use lattice_ui::components::Button;

use crate::build_panel::{BuildAction, BuildPanel};

pub(super) fn allow_button(
    ix: usize,
    diagnostic: &Diagnostic,
    build: &Entity<BuildPanel>,
) -> Option<Button> {
    if diagnostic.code != Some("latexmkrc-not-run")
        && !diagnostic.params.contains_key("shellEscape")
    {
        return None;
    }
    let build = build.clone();
    Some(
        Button::new(
            ("compile-diagnostic-allow", ix),
            crate::shell::build_permissions::allow_label(),
        )
        .ghost()
        .compact()
        .on_click(move |_, _, cx| {
            build.update(cx, |build, cx| build.act(BuildAction::Allow(ix), cx));
        }),
    )
}
