//! Settings › Agent › MCP host (lattice#1454): the switch a native CLI in
//! Lattice's terminal needs, the socket this session listens on, and the one
//! command that registers Lattice with `claude`.
//!
//! Off until the writer turns it on, and the socket exists only while the app
//! runs with it on. Turning it on asks first, in the app's own confirm, with
//! the write scope in plain words: a client reads the open project and writes
//! files in it, and nothing beyond that.

use gpui::{AnyElement, ClipboardItem, Context, IntoElement as _, ParentElement as _, Styled as _};
use lattice_i18n::t;
use lattice_ui::components::Button;

use super::{
    controls::{self, PageWidth, Row, Wrap},
    dialog::SettingsDialog,
    editor_pane::row,
};

pub fn render(
    dialog: &mut SettingsDialog,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let on = super::get(cx).mcp_host;
    let supported = cfg!(unix);
    let mut rows = vec![switch_row(dialog, on && supported, supported, width, cx)];
    if !supported {
        rows.push(controls::block(
            controls::inline_message(
                controls::Level::Info,
                t!("The MCP host runs where Lattice has Unix sockets: macOS and Linux. This build has no way to open one."),
                cx,
            ),
            true,
        ));
    } else if let Some(session) = crate::shell::mcp_host::session(cx) {
        let bridge = bridge_path();
        let command = format!(
            "claude mcp add lattice -- {} {}",
            quoted(&bridge),
            quoted(&session.socket.display().to_string()),
        );
        rows.push(row(
            dialog,
            Row::new("mcp-socket", t!("Socket"))
                .description(t!("This session’s socket, with the token in its name. A client presents the token before Lattice hears anything it asks."), cx)
                .control(copy_button("mcp-socket-copy", session.socket.display().to_string()))
                .wrap(Wrap::Line),
            width,
            cx,
        ));
        rows.push(row(
            dialog,
            Row::new("mcp-command", t!("Setup command"))
                .description_element(
                    gpui::div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(gpui::div().child(command.clone()))
                        .child(controls::inline_message(
                            controls::Level::Info,
                            t!("Registers Lattice with Claude Code. Another MCP client takes the same two arguments: the bridge, then this socket."),
                            cx,
                        )),
                )
                .control(copy_button("mcp-command-copy", command))
                .wrap(Wrap::Line),
            width,
            cx,
        ));
        rows.push(row(
            dialog,
            Row::new("mcp-log", t!("Log"))
                .description(
                    t!("Every call is logged with its tool and the path it touched."),
                    cx,
                )
                .control(
                    Button::new("mcp-open-log", t!("Open log"))
                        .compact()
                        .on_click(|_, _, cx| {
                            if let Some(folder) = crate::app_log::global(cx).read(cx).log_folder() {
                                cx.reveal_path(&folder);
                            }
                        })
                        .into_any_element(),
                ),
            width,
            cx,
        ));
    }
    rows.push(controls::block(
        super::controls::inline_message(
            controls::Level::Info,
            crate::shell::mcp_host::scope_note(),
            cx,
        ),
        true,
    ));
    controls::page(
        t!("MCP host"),
        width,
        vec![controls::first_group(None, rows, cx)],
        cx,
    )
}

fn switch_row(
    dialog: &mut SettingsDialog,
    on: bool,
    supported: bool,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let description = if on {
        t!(
            "On. A client that registered Lattice's socket reaches this window’s project while Lattice runs; turn the host off to close it now."
        )
    } else {
        t!(
            "Off. Turn it on to let a CLI in Lattice’s terminal reach Lattice’s own tools: the project’s files and document, the selection, the build’s diagnostics and the bibliography, and to write files in the project."
        )
    };
    let dialog_entity = cx.entity();
    row(
        dialog,
        Row::new("mcp-host", t!("MCP host"))
            .description(description, cx)
            .control(controls::switch("mcp-host", on, !supported, move |on, _, cx| {
                if !on {
                    crate::shell::mcp_host::set_enabled(false, cx);
                    return;
                }
                let dialog_entity = dialog_entity.clone();
                crate::confirm::ask(
                    crate::confirm::Confirm::new(t!("Turn on the Lattice MCP host?"))
                        .body(t!("A program you run in Lattice’s terminal can then read this window’s project — its files, the open document, what you select, the build’s diagnostics and the compiled PDF’s page — and write text files in the project, move your caret and change the bibliography through Lattice’s citation tools. It cannot reach another project, a figure, a slide or Overleaf. Every call is logged."))
                        .confirm_label(t!("Turn it on"))
                        .on_confirm(move |_, cx| {
                            crate::shell::mcp_host::set_enabled(true, cx);
                            dialog_entity.update(cx, |_, cx| cx.notify());
                        }),
                    cx,
                );
            }))
            .wrap(Wrap::Line),
        width,
        cx,
    )
}

fn copy_button(id: &'static str, text: String) -> AnyElement {
    Button::new(id, t!("Copy"))
        .compact()
        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone())))
        .into_any_element()
}

/// The bridge beside the app's own binary, which is where the bundle puts it.
fn bridge_path() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("lattice-mcp-bridge")))
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "lattice-mcp-bridge".to_string())
}

/// A path as a shell needs it: quoted when it holds a space.
fn quoted(path: &str) -> String {
    if path.contains(' ') {
        format!("\"{path}\"")
    } else {
        path.to_string()
    }
}
