//! The Terminal panel (terminal.rs): a shell per tab in the window's project
//! folder, typed into, resized and closed by id. Every command first checks
//! its caller is a Lattice window's own page (ipc/terminal/caller.rs), and names
//! that window, so a window reaches only the terminals it opened.

mod caller;

pub(crate) use caller::local_origins;

use super::{pinned_root, run_blocking};
use crate::app_state::AppState;
use crate::terminal::Session;
use lattice_core::run_file;
use lattice_core::terminal::{shell_launch_with, start_folder, ShellPreference, StartIn};
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody, Request};
use tauri::{Manager, Runtime, State, Webview, Window};

/// The most a page may type into a shell in one request; the page splits a
/// longer paste.
const MAX_WRITE_BYTES: usize = 256 * 1024;

/// The calling window, once its page passed [`caller::check`]. Plugins
/// (ipc/plugins.rs) hold their callers to the same rule.
pub(crate) fn caller_window<R: Runtime>(
    webview: &Webview<R>, request: &Request<'_>,
) -> Result<Window<R>, String> {
    let window = webview.window();
    let page = webview.url().map(|url| url.to_string()).unwrap_or_default();
    let origin = request.headers().get("origin").and_then(|value| value.to_str().ok());
    let caller =
        caller::Caller { window: window.label(), webview: webview.label(), page: &page, origin };
    caller::check(&caller, &caller::local_origins(webview.app_handle()))?;
    Ok(window)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedTerminal {
    id: u32,
    /// The shell's name ("zsh").
    shell: String,
}

/// What Settings › Terminal chose for a new terminal: its shell and where it
/// starts. Every field may be left out, which gives the login shell in the
/// project folder.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TerminalStart {
    /// A shell's path (or, on Windows, one of its names), else the login shell.
    shell: Option<String>,
    /// A typed shell's arguments as a command line.
    shell_args: Option<String>,
    /// Start the shell as a login shell; on by default.
    login: Option<bool>,
    /// `project`, `home` or `custom`.
    start_in: Option<String>,
    start_folder: Option<String>,
}

/// Start the shell Settings › Terminal chose (the login shell, by default) in
/// the project folder or the folder it chose, `cols` × `rows`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn terminal_open<R: Runtime>(
    state: State<'_, AppState>, webview: Webview<R>, request: Request<'_>, project_root: String,
    cols: u16, rows: u16, start: Option<TerminalStart>, on_output: Channel<InvokeResponseBody>,
) -> Result<OpenedTerminal, String> {
    let window = caller_window(&webview, &request)?;
    let root = pinned_root(&state, &window, &project_root, "the terminal could start")?;
    let label = window.label().to_string();
    let start = start.unwrap_or_default();
    let session = run_blocking("Terminal start", {
        let root = root.clone();
        move || {
            let launch = shell_launch_with(&ShellPreference {
                program: start.shell.filter(|shell| !shell.is_empty()),
                custom_args: start.shell_args.unwrap_or_default(),
                login: start.login.unwrap_or(true),
            });
            let cwd = start_folder(
                &root,
                StartIn::from_word(start.start_in.as_deref().unwrap_or_default()),
                start.start_folder.as_deref().unwrap_or_default(),
            );
            Session::spawn_with(
                &launch,
                label,
                root,
                &cwd,
                cols,
                rows,
                super::stream_sink(on_output),
            )
        }
    })
    .await?;
    let shell = session.name().to_string();
    let id = state.terminals.insert(session);
    // The project may have changed while the shell started; the sweep that
    // ran then could not see this one.
    if state.root_for(window.label())?.as_deref() != Some(root.as_path()) {
        state.terminals.close(window.label(), id);
        return Err("The project changed before the terminal could start.".into());
    }
    Ok(OpenedTerminal { id, shell })
}

/// The shells Settings › Terminal lists beside the login shell.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellChoices {
    /// The login shell's name ("zsh"), which a terminal starts when none is chosen.
    login_shell: String,
    choices: Vec<ShellChoiceItem>,
}

#[derive(Serialize)]
pub struct ShellChoiceItem {
    label: String,
    /// What Settings keeps for it: an absolute path, or on Windows a shell's name.
    program: String,
}

#[tauri::command]
pub async fn terminal_shell_choices() -> Result<ShellChoices, String> {
    run_blocking("Shell list", || {
        Ok(ShellChoices {
            login_shell: lattice_core::terminal::shell_launch().name(),
            choices: lattice_core::terminal::shell_choices()
                .into_iter()
                .map(|choice| ShellChoiceItem { label: choice.label, program: choice.program })
                .collect(),
        })
    })
    .await
}

/// The line that runs the project file `relative` in terminal `id`, quoted
/// for that terminal's shell and ended by Return: the writer's own command
/// (`command`, kept in this app's settings, never read from the project) or
/// the default for the file. The page types it; nothing is run here.
#[tauri::command]
pub async fn terminal_run_line<R: Runtime>(
    state: State<'_, AppState>, webview: Webview<R>, request: Request<'_>, id: u32,
    relative: String, command: Option<String>,
) -> Result<String, String> {
    let window = caller_window(&webview, &request)?;
    check_relative(&relative)?;
    let (root, shell) = state.terminals.with(window.label(), id, |session| {
        (session.root().to_path_buf(), session.program().to_path_buf())
    })?;
    run_blocking("Run command", move || {
        let template = run_file::resolve_template(&root, &relative, command.as_deref(), &shell)
            .ok_or_else(|| "This file has no command to run.".to_string())?;
        let family = run_file::shell_family(&shell);
        // The shell is somewhere unknown by now: always go to the project first.
        run_file::typed_line(&template, &relative, family, &root, None).map_err(|error| match error
        {
            run_file::LineError::ControlCharacter => {
                "This file's name holds a control character the terminal cannot type.".to_string()
            }
            run_file::LineError::Newline => {
                "A command is one line; it holds a line break.".to_string()
            }
        })
    })
    .await
}

/// The command `relative` runs with when its writer chose none, as the
/// default template (`{file}` stands for its quoted path), or null.
#[tauri::command]
pub async fn run_file_default_command<R: Runtime>(
    state: State<'_, AppState>, window: Window<R>, project_root: String, relative: String,
) -> Result<Option<String>, String> {
    check_relative(&relative)?;
    let root = pinned_root(&state, &window, &project_root, "the command could be read")?;
    let shell = lattice_core::terminal::shell_launch().program;
    run_blocking("Run command", move || {
        Ok(run_file::resolve_template(&root, &relative, None, &shell))
    })
    .await
}

/// A project-relative path: no folder above the project, none from outside.
fn check_relative(relative: &str) -> Result<(), String> {
    let escapes = relative.is_empty()
        || relative.starts_with(['/', '\\'])
        || relative.split(['/', '\\']).any(|part| part == "..")
        || relative.contains(':') && cfg!(windows);
    if escapes {
        Err("That file is not in the project.".into())
    } else {
        Ok(())
    }
}

#[tauri::command]
pub async fn terminal_write<R: Runtime>(
    state: State<'_, AppState>, webview: Webview<R>, request: Request<'_>, id: u32, data: String,
) -> Result<(), String> {
    let window = caller_window(&webview, &request)?;
    if data.len() > MAX_WRITE_BYTES {
        return Err("Too much to type into the terminal at once.".into());
    }
    state.terminals.with(window.label(), id, |session| session.write(data.into_bytes()))?
}

#[tauri::command]
pub async fn terminal_resize<R: Runtime>(
    state: State<'_, AppState>, webview: Webview<R>, request: Request<'_>, id: u32, cols: u16,
    rows: u16,
) -> Result<(), String> {
    let window = caller_window(&webview, &request)?;
    state.terminals.with(window.label(), id, |session| session.resize(cols, rows))?
}

/// The window has drawn `bytes` more of terminal `id`'s output.
#[tauri::command]
pub async fn terminal_ack<R: Runtime>(
    state: State<'_, AppState>, webview: Webview<R>, request: Request<'_>, id: u32, bytes: usize,
) -> Result<(), String> {
    let window = caller_window(&webview, &request)?;
    state.terminals.with(window.label(), id, |session| session.acknowledge(bytes))
}

/// The command running in terminal `id` ("latexmk"; empty when its name is
/// unknown), or null at the prompt: what closing it would stop.
#[tauri::command]
pub async fn terminal_running_command<R: Runtime>(
    state: State<'_, AppState>, webview: Webview<R>, request: Request<'_>, id: u32,
) -> Result<Option<String>, String> {
    let window = caller_window(&webview, &request)?;
    state.terminals.with(window.label(), id, Session::running_command)
}

/// End terminal `id`: its shell and whatever it runs.
#[tauri::command]
pub async fn terminal_close<R: Runtime>(
    state: State<'_, AppState>, webview: Webview<R>, request: Request<'_>, id: u32,
) -> Result<(), String> {
    let window = caller_window(&webview, &request)?;
    state.terminals.close(window.label(), id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::app_state::AppState;
    use crate::test_support::TempDir;
    use serde_json::{json, Value};
    use tauri::ipc::{CallbackFn, InvokeBody};
    use tauri::test::{
        get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY,
    };
    use tauri::webview::InvokeRequest;
    use tauri::{App, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

    const LOCAL_PAGE: &str =
        if cfg!(windows) { "http://tauri.localhost" } else { "tauri://localhost" };
    const REFUSED: &str = "The terminal is only available in a Lattice window.";
    const CLOSED: &str = "This terminal has closed.";

    fn app(project: &std::path::Path) -> App<MockRuntime> {
        let app = mock_builder()
            .manage(AppState::from_environment())
            .invoke_handler(tauri::generate_handler![
                super::terminal_open,
                super::terminal_write,
                super::terminal_resize,
                super::terminal_ack,
                super::terminal_running_command,
                super::terminal_close,
            ])
            .build(mock_context(noop_assets()))
            .unwrap();
        for label in ["main", "project-2", "browser-1"] {
            app.state::<AppState>().bind_window(label, project.to_path_buf()).unwrap();
        }
        app
    }

    fn window(app: &App<MockRuntime>, label: &str, url: WebviewUrl) -> WebviewWindow<MockRuntime> {
        WebviewWindowBuilder::new(app, label, url).build().unwrap()
    }

    /// The command's error, as the page would receive it, from a request a
    /// frame on `frame_url` sent with `origin`.
    fn call(
        webview: &WebviewWindow<MockRuntime>, cmd: &str, body: Value, frame_url: &str,
        origin: Option<&str>,
    ) -> Result<(), String> {
        let mut headers = tauri::http::HeaderMap::new();
        if let Some(origin) = origin {
            headers.insert("origin", origin.parse().unwrap());
        }
        let request = InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: frame_url.parse().unwrap(),
            body: InvokeBody::Json(body),
            headers,
            invoke_key: INVOKE_KEY.into(),
        };
        get_ipc_response(webview, request).map(|_| ()).map_err(|error| match error {
            Value::String(text) => text,
            other => other.to_string(),
        })
    }

    #[test]
    fn lattice_s_own_page_in_a_workspace_window_reaches_the_terminal_commands() {
        let dir = TempDir::new("terminal-ipc");
        let app = app(&dir);
        let main = window(&app, "main", WebviewUrl::App("index.html".into()));
        // Past the gate: the command itself answers (there is no terminal 99).
        let reached = call(
            &main,
            "terminal_running_command",
            json!({ "id": 99 }),
            LOCAL_PAGE,
            Some(LOCAL_PAGE),
        );
        assert_eq!(reached, Err(CLOSED.to_string()));
        assert_eq!(call(&main, "terminal_close", json!({ "id": 99 }), LOCAL_PAGE, None), Ok(()));
    }

    #[test]
    fn other_windows_pages_frames_and_origins_cannot_open_or_drive_a_shell() {
        let dir = TempDir::new("terminal-ipc");
        let app = app(&dir);
        let root = dir.to_string_lossy().into_owned();
        let open =
            json!({ "projectRoot": root, "cols": 80, "rows": 24, "onOutput": "__CHANNEL__:7" });
        let main = window(&app, "main", WebviewUrl::App("index.html".into()));
        // The hidden host that relays a browser tab.
        let browser = window(&app, "browser-1", WebviewUrl::App("index.html".into()));
        // A workspace window whose page navigated off Lattice.
        let navigated = window(
            &app,
            "project-2",
            WebviewUrl::External("https://evil.example/".parse().unwrap()),
        );
        // Any other window Lattice opens (the Overleaf sign-in).
        let other = window(
            &app,
            "overleaf-login",
            WebviewUrl::External("https://www.overleaf.com/login".parse().unwrap()),
        );
        for (webview, frame, origin) in [
            (&browser, LOCAL_PAGE, Some(LOCAL_PAGE)),
            (&navigated, LOCAL_PAGE, Some(LOCAL_PAGE)),
            (&other, LOCAL_PAGE, None),
            // A frame inside Lattice's page on another origin: the Synara
            // panel or an Open Slide deck on loopback, a sandboxed preview.
            (&main, LOCAL_PAGE, Some("http://127.0.0.1:51234")),
            (&main, LOCAL_PAGE, Some("null")),
        ] {
            for (cmd, body) in [
                ("terminal_open", open.clone()),
                ("terminal_write", json!({ "id": 1, "data": "ls\r" })),
                ("terminal_running_command", json!({ "id": 1 })),
            ] {
                let answer = call(webview, cmd, body, frame, origin);
                assert_eq!(
                    answer,
                    Err(REFUSED.to_string()),
                    "{} {cmd} {origin:?}",
                    webview.label()
                );
            }
        }
        // A request whose frame is not Lattice's never reaches the command:
        // Tauri refuses it, as no capability grants a remote URL.
        let remote = call(
            &main,
            "terminal_open",
            open,
            "http://127.0.0.1:51234/",
            Some("http://127.0.0.1:51234"),
        );
        assert!(
            remote.is_err_and(|error| error != REFUSED && error != CLOSED),
            "remote frame reached the command"
        );
        assert_eq!(app.state::<AppState>().terminals.len(), 0);
    }
}
