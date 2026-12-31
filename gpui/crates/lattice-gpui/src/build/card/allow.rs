//! The button beside a message that says what the build was not allowed.

use gpui::{App, Div, Entity, ParentElement as _, Styled as _, div, px};
use lattice_core::models::Diagnostic;
use lattice_i18n::t;
use lattice_ui::components::Button;
use lattice_ui::{ActiveLattice as _, TextRole, TextRoleStyle as _};

use crate::build_panel::{BuildAction, BuildPanel};
use crate::shell::build_permissions::{Permission, allow_label, shell_escape_label};

pub(super) fn allow_button(
    ix: usize,
    diagnostic: &Diagnostic,
    panel: &BuildPanel,
    build: &Entity<BuildPanel>,
) -> Option<Button> {
    let last = panel.last()?;
    let permission = Permission::asked_by(diagnostic, &last.project, &last.root_document)?;
    // Beside a TeX error nothing else says what would be allowed.
    let label = match permission.version {
        Some(_) => allow_label(),
        None => shell_escape_label(),
    };
    let build = build.clone();
    Some(
        Button::new(("compile-diagnostic-allow", ix), label)
            .ghost()
            .compact()
            .on_click(move |_, _, cx| {
                build.update(cx, |build, cx| {
                    build.act(BuildAction::Allow(permission.clone()), cx)
                });
            }),
    )
}

/// What allowing shell escape lets a build do, said under its message.
pub(super) fn allow_warning(diagnostic: &Diagnostic, cx: &App) -> Option<Div> {
    diagnostic.params.contains_key("shellEscape").then(|| {
        div()
            .px(px(8.))
            .text_role(TextRole::Caption, cx)
            .text_color(cx.palette().text)
            .child(t!(
                "With shell escape on, TeX can run any program on this computer."
            ))
    })
}
