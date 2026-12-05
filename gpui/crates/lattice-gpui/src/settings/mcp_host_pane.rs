//! Settings › Agent › MCP, its "Lattice tools in the terminal" section
//! (lattice#1454; a page of its own until LATA-186): the switch a native CLI
//! in Lattice's terminal needs, the socket this session listens on, and the
//! one command that registers Lattice with `claude`. It sits under Synara's
//! connections, beside the servers the Agent reaches, as the other direction
//! of the same protocol.
//!
//! Off until the writer turns it on, and the socket exists only while the app
//! runs with it on. Turning it on asks first, in the app's own confirm, with
//! the write scope in plain words: a client reads the open project and writes
//! files in it, and nothing beyond that.

use gpui::{
    AnyElement, ClipboardItem, Context, InteractiveElement as _, IntoElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, px, relative,
};
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, TextRole, TextRoleStyle as _, TypeScale, components::Button,
    tokens::FONT_WEIGHT_SEMIBOLD,
};

use super::{
    controls::{self, CONTENT_MAX_WIDTH, PageWidth, Row, Wrap},
    dialog::SettingsDialog,
    editor_pane::row,
};

/// The section's share of the page at most: Synara's connections keep the
/// rest, and the section scrolls inside it when the host's rows outgrow it.
const MAX_SHARE: f32 = 0.5;

pub fn section(
    dialog: &mut SettingsDialog,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let on = super::get(cx).mcp_host;
    let supported = cfg!(unix);
    let switch = switch_row(dialog, on && supported, supported, width, cx);
    let mut rows = Vec::new();
    if !supported {
        // Why the switch is off, under it.
        rows.push(controls::joined(
            switch,
            controls::inline_message(
                controls::Level::Info,
                t!("The MCP host runs where Lattice has Unix sockets: macOS and Linux. This build has no way to open one."),
                cx,
            ),
        ));
    } else {
        rows.push(switch);
    }
    if let Some(socket) = current_socket(cx) {
        let bridge = bridge_path();
        let command = format!(
            "claude mcp add lattice -- {} {}",
            quoted(&bridge),
            quoted(&socket.display().to_string()),
        );
        rows.push(row(
            dialog,
            Row::new("mcp-socket", t!("Socket"))
                .description(t!("This session’s socket, with the token in its name. A client presents the token before Lattice hears anything it asks."), cx)
                .control(copy_button("mcp-socket-copy", socket.display().to_string()))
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
            t!("A client gains Lattice’s own tools: the open project’s files and document, the caret and selection, the build’s diagnostics, the compiled PDF’s page, and the bibliography Lattice verifies. It can write text files in the open project and move the caret; it cannot reach another project, the bibliography’s file, a figure, a slide or Overleaf."),
            cx,
        ),
    ));
    let palette = cx.palette().clone();
    gpui::div()
        .id("mcp-host-section")
        .flex_none()
        .w_full()
        .max_h(relative(MAX_SHARE))
        .overflow_y_scroll()
        .border_t_1()
        .border_color(palette.line)
        .bg(palette.panel)
        .child(
            gpui::div()
                .w_full()
                .max_w(CONTENT_MAX_WIDTH)
                .pt(px(20.))
                .px(width.inset())
                .pb(px(24.))
                .flex()
                .flex_col()
                .child(
                    gpui::div()
                        .text_role_in(TextRole::Subtitle, TypeScale::Settings, cx)
                        .font_weight(FONT_WEIGHT_SEMIBOLD)
                        .text_color(palette.text)
                        .child(t!("Lattice tools in the terminal")),
                )
                .child(
                    gpui::div()
                        .mt(px(2.))
                        .mb(px(10.))
                        .text_role_in(TextRole::Caption, TypeScale::Settings, cx)
                        .text_color(palette.text_secondary)
                        .child(t!(
                            "Lets claude or codex in Lattice’s terminal use Lattice’s own tools."
                        )),
                )
                .child(controls::group(None, rows, cx)),
        )
        .into_any_element()
}

/// This session's socket, where the app has Unix sockets to listen on.
#[cfg(unix)]
fn current_socket(cx: &gpui::App) -> Option<std::path::PathBuf> {
    crate::shell::mcp_host::session(cx).map(|session| session.socket)
}

#[cfg(not(unix))]
fn current_socket(_: &gpui::App) -> Option<std::path::PathBuf> {
    None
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
                #[cfg(not(unix))]
                {
                    // Nothing to listen on, and the switch is disabled.
                    let _ = (on, cx, &dialog_entity);
                }
                #[cfg(unix)]
                {
                let dialog_entity = dialog_entity.clone();
                if !on {
                    crate::shell::mcp_host::set_enabled(false, cx);
                    return;
                }
                // The connections' page above would hide the question.
                dialog_entity.update(cx, |dialog, cx| dialog.cover_synara(true, cx));
                let weak = dialog_entity.downgrade();
                let uncover = weak.clone();
                crate::confirm::ask(
                    crate::confirm::Confirm::new(t!("Turn on the Lattice MCP host?"))
                        .body(t!("A program you run in Lattice’s terminal can then read this window’s project — its files, the open document, what you select, the build’s diagnostics and the compiled PDF’s page — and write text files in the project, move your caret and change the bibliography through Lattice’s citation tools. It cannot reach another project, a figure, a slide or Overleaf. Every call is logged."))
                        .confirm_label(t!("Turn it on"))
                        .on_confirm(move |_, cx| {
                            crate::shell::mcp_host::set_enabled(true, cx);
                            // Settings may have closed meanwhile; a closed
                            // dialog must not show the page again.
                            weak.update(cx, |dialog, cx| {
                                dialog.cover_synara(false, cx);
                                cx.notify();
                            })
                            .ok();
                        })
                        .on_cancel(move |cx| {
                            uncover
                                .update(cx, |dialog, cx| dialog.cover_synara(false, cx))
                                .ok();
                        }),
                    cx,
                );
                }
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
