//! The status bar's Python item: the interpreter the language server reads
//! packages from ("Python 3.12 · .venv"), which a click lists and changes.
//! When the server's tool is not installed it says so instead, and a click
//! offers the same install as the paper tools.

use gpui::{
    Anchor as Corner, AnyElement, App, InteractiveElement as _, IntoElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, WeakEntity, anchored,
    deferred, div, px,
};
use lattice_editor::lsp::host::Status;
use lattice_i18n::t;
use lattice_ui::{ActiveLattice as _, Elevation, components::StatusItem};

use crate::editor_panel::EditorPanel;

/// The item for a Python file's status bar, with its list when open.
pub(super) fn item(panel: &EditorPanel, weak: WeakEntity<EditorPanel>, cx: &App) -> AnyElement {
    let python = panel.project().read(cx).python().clone();
    let status = python.read(cx).host().read(cx).status();
    let current = python.read(cx).current().cloned();
    let (text, tooltip) = match (&status, &current) {
        (Status::Missing(_), _) => (
            t!("Set up Python tools").to_string(),
            t!("Install the tool that runs the Python language server").to_string(),
        ),
        (Status::Failed(message), _) => (t!("Python help is off").to_string(), message.clone()),
        (_, Some(env)) => (env.label(), env.python.to_string_lossy().into_owned()),
        (_, None) => (
            t!("Python · no environment").to_string(),
            t!("No Python environment was found for this project").to_string(),
        ),
    };
    let open = panel.python_menu_open();
    let base = StatusItem::new("python-environment")
        .tooltip(tooltip)
        .child(text)
        .on_click({
            let weak = weak.clone();
            let missing = matches!(status, Status::Missing(_));
            move |_, _, cx| {
                if missing {
                    crate::shell::papers::offer_paper_tools_for_python(cx);
                } else {
                    weak.update(cx, |panel, cx| panel.toggle_python_menu(cx))
                        .ok();
                }
            }
        });
    let mut holder = div().relative().child(base);
    if open {
        holder = holder.child(deferred(
            anchored()
                .anchor(Corner::BottomLeft)
                .child(list(&python, weak, cx)),
        ));
    }
    holder.into_any_element()
}

fn list(
    python: &gpui::Entity<crate::python_help::PythonProject>,
    weak: WeakEntity<EditorPanel>,
    cx: &App,
) -> AnyElement {
    let palette = cx.palette().clone();
    let project = python.read(cx);
    let current = project.current().map(|env| env.python.clone());
    let mut menu = div()
        .id("python-environments")
        .flex()
        .flex_col()
        .min_w(px(260.))
        .max_w(px(420.))
        .max_h(px(320.))
        .overflow_y_scroll()
        .p(px(4.))
        .mb(px(6.))
        .rounded(px(8.))
        .bg(palette.raised)
        .shadow(Elevation::Popover.shadows(&palette))
        .text_color(palette.text)
        .on_mouse_down_out({
            let weak = weak.clone();
            move |_, _, cx| {
                weak.update(cx, |panel, cx| panel.close_python_menu(cx))
                    .ok();
            }
        });
    if project.environments().is_empty() {
        menu = menu.child(
            div()
                .p(px(8.))
                .text_color(palette.text_secondary)
                .child(t!("No Python environment found")),
        );
    }
    for env in project.environments() {
        let selected = current.as_ref() == Some(&env.python);
        let (python, python_path, weak) = (python.clone(), env.python.clone(), weak.clone());
        menu = menu.child(
            div()
                .id(gpui::SharedString::from(format!(
                    "python-env-{}",
                    env.python.display()
                )))
                .flex()
                .flex_col()
                .px(px(8.))
                .py(px(5.))
                .rounded(px(5.))
                .cursor_pointer()
                .hover(|style| style.bg(palette.accent.opacity(0.12)))
                .child(
                    div()
                        .when_selected(selected, palette.accent)
                        .child(env.label()),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(palette.text_secondary)
                        .child(env.python.to_string_lossy().into_owned()),
                )
                .on_click(move |_, _, cx| {
                    python.update(cx, |python, cx| python.choose(python_path.clone(), cx));
                    weak.update(cx, |panel, cx| panel.close_python_menu(cx))
                        .ok();
                }),
        );
    }
    let again = python.clone();
    menu.child(
        div()
            .id("python-env-refresh")
            .px(px(8.))
            .py(px(5.))
            .rounded(px(5.))
            .cursor_pointer()
            .text_color(palette.text_secondary)
            .hover(|style| style.bg(palette.accent.opacity(0.12)))
            .child(t!("Look for environments again"))
            .on_click(move |_, _, cx| {
                again.update(cx, |python, cx| python.look(cx));
            }),
    )
    .into_any_element()
}

/// A row's text in the accent while it is the one in use.
trait Selected {
    fn when_selected(self, selected: bool, accent: gpui::Hsla) -> Self;
}

impl Selected for gpui::Div {
    fn when_selected(self, selected: bool, accent: gpui::Hsla) -> Self {
        if selected {
            self.text_color(accent)
        } else {
            self
        }
    }
}
