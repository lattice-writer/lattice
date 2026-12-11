//! Settings › Agent › MCP, its "Lattice tools in the terminal" section
//! (lattice#1454; a page of its own until LATA-186): the switch a native CLI
//! in Lattice's terminal needs, the socket this session listens on, and the
//! one command that registers Lattice with `claude`, once for good. It sits under Synara's
//! connections, beside the servers the Agent reaches, as the other direction
//! of the same protocol.
//!
//! The connections are Synara's page, which scrolls inside its island, so
//! the section is drawn in that page under them (`mcp-host-section.tsx`)
//! and the two scroll as one; drawn natively beside the island, it could only
//! stand pinned under it. The app keeps what the section shows and does:
//! [`state`] is what the page is told, [`act`] answers its presses.
//!
//! Off until the writer turns it on, and the socket exists only while the app
//! runs with it on. Turning it on asks first, in the app's own confirm, with
//! the write scope in plain words: a client reads the open project and writes
//! files in it, and nothing beyond that.

use gpui::{App, ClipboardItem, Context};
use serde_json::{Value, json};

use super::dialog::SettingsDialog;
use crate::agent::McpHostAction;

/// The host as the section shows it (`McpHostState`): whether this build
/// can open a socket, whether the host is on, and this session's socket and
/// setup command while it listens.
pub fn state(cx: &App) -> Value {
    let supported = cfg!(unix);
    let socket = current_socket(cx);
    let on = super::get(cx).mcp_host && supported;
    json!({
        "supported": supported,
        "on": on,
        "command": on.then(setup_command),
        "socket": socket.map(|socket| socket.display().to_string()),
    })
}

/// A press in the section.
pub fn act(dialog: &SettingsDialog, action: McpHostAction, cx: &mut Context<SettingsDialog>) {
    match action {
        McpHostAction::Switch(on) => switch(dialog, on, cx),
        McpHostAction::CopySocket => {
            if let Some(socket) = current_socket(cx) {
                copy(socket.display().to_string(), cx);
            }
        }
        McpHostAction::CopyCommand => {
            if super::get(cx).mcp_host && cfg!(unix) {
                copy(setup_command(), cx);
            }
        }
        McpHostAction::OpenLog => {
            if let Some(folder) = crate::app_log::global(cx).read(cx).log_folder() {
                cx.reveal_path(&folder);
            }
        }
    }
}

fn copy(text: String, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}

/// The switch was pressed towards `on`: off at once, on only once the
/// writer agrees.
#[cfg(unix)]
fn switch(dialog: &SettingsDialog, on: bool, cx: &mut Context<SettingsDialog>) {
    use lattice_i18n::t;

    // A press the page made from a state it had not yet heard changed.
    if on == super::get(cx).mcp_host {
        return;
    }
    if !on {
        crate::shell::mcp_host::set_enabled(false, cx);
        return;
    }
    // Synara's page stands above everything Settings draws, so it would hide
    // the question.
    dialog.cover_synara(true, cx);
    let weak = cx.entity().downgrade();
    let uncover = weak.clone();
    crate::confirm::ask(
        crate::confirm::Confirm::new(t!("Turn on the Lattice MCP host?"))
            .body(t!("A program you run on this computer can then read the projects open in Lattice — their files, annotations and open documents, and for the project on screen what you select, the build’s diagnostics and the compiled PDF’s page — write text files in them, add notes, replies, questions and proposals to their annotations under its own name, open a file at a line and change the bibliography through Lattice’s citation tools. It cannot reach a project that is not open, or Overleaf. Several programs can be connected at once, each listed in the title bar, and every call is logged."))
            .confirm_label(t!("Turn it on"))
            .on_confirm(move |_, cx| {
                crate::shell::mcp_host::set_enabled(true, cx);
                // Settings may have closed meanwhile; a closed dialog must
                // not show the page again.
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

/// Nothing to listen on, and the page draws the switch disabled.
#[cfg(not(unix))]
fn switch(_: &SettingsDialog, _: bool, _: &mut Context<SettingsDialog>) {}

/// This session's socket, where the app has Unix sockets to listen on.
#[cfg(unix)]
fn current_socket(cx: &App) -> Option<std::path::PathBuf> {
    crate::shell::mcp_host::session(cx).map(|session| session.socket)
}

#[cfg(not(unix))]
fn current_socket(_: &App) -> Option<std::path::PathBuf> {
    None
}

/// The command that registers Lattice with Claude Code: the bridge alone.
/// It finds the running app through the session file, so the registration
/// outlives a restart; this session's socket is not part of it.
/// `--scope user` is required: claude's default scope is local, which
/// registers the server only for the folder the command ran in.
fn setup_command() -> String {
    format!(
        "claude mcp add --scope user lattice -- {}",
        quoted(&bridge_path())
    )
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

#[cfg(test)]
mod tests {
    use super::*;

    // LATT-134: a registration made in one folder must list in every folder.
    #[test]
    fn setup_command_registers_at_user_scope() {
        let command = setup_command();
        assert!(
            command.starts_with("claude mcp add --scope user lattice -- "),
            "{command}"
        );
    }
}
