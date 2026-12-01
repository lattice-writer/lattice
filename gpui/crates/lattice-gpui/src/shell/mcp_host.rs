//! The MCP host on the window's side: what a tool call reads from the window
//! in front, the app-wide listener a native CLI reaches, and what a call that
//! changes something does (lattice#1454).
//!
//! The registry (`crate::mcp::tools`) decides what a call means; this module
//! gathers the [`Survey`] it is answered from, on the main thread, and runs
//! the [`Action`] it asks for — a write or a bibliography request off the main
//! thread, a reveal in the editor on it. The socket and its handshake are
//! `crate::mcp::server`'s, shared by nothing that needs a window.
//!
//! The host is off until the writer turns it on in Settings › Agent › MCP
//! host; a session's socket exists only while the app runs with it on and
//! carries a token of its own. Every call is written to the app's log with
//! the tool's name and the path it touched, which is the Settings row's
//! Open log.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use futures::{StreamExt as _, channel::mpsc};
use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Context, Entity, Global, Task, WeakEntity,
    Window,
};
use lattice_i18n::t;
use serde_json::Value;

use super::{Shell, parts::Part};
use crate::{
    app_log::{self, Level, NewEntry},
    editor_panel::EditorPanel,
    mcp::{
        protocol::{self, Step},
        server::{self, Handler, SocketServer},
        tools::{Action, Build, BuildState, Diagnostic, Document, Pdf, Selection, Survey},
    },
};

/// How long a client waits for a call before it is told Lattice did not
/// answer: the bibliography services are the slowest thing here.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(180);

pub(super) const PART: Part = Part {
    install: |window, cx| {
        register(
            ShellWindow {
                shell: cx.entity().downgrade(),
                window: window.window_handle().into(),
            },
            cx,
        );
        Box::new(Host)
    },
    views: &[],
    actions: |element, _| element,
    commands: super::parts::no_commands,
};

/// The part's own state: the service is the app's, not a window's.
struct Host;

/// A session of the host: the socket a client connects to and the token its
/// first line must carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub socket: PathBuf,
    pub token: String,
}

struct Running {
    session: Session,
    stopper: server::Stopper,
}

/// One message from a client, with the way to answer it.
struct Job {
    message: Value,
    reply: std::sync::mpsc::Sender<Option<Value>>,
}

/// The app's host, and the windows that may answer a call.
struct Service {
    /// The windows that may answer, newest last.
    shells: Vec<ShellWindow>,
    running: Option<Running>,
    /// The channel the socket threads hand messages to, while one is open.
    inbox: Option<mpsc::UnboundedSender<Job>>,
    /// The task reading that channel, kept alive with the service.
    _consumer: Option<Task<()>>,
}

impl Global for Service {}

/// A window that may answer a call: its shell and the window a reveal needs.
#[derive(Clone)]
struct ShellWindow {
    shell: WeakEntity<Shell>,
    window: AnyWindowHandle,
}

fn service(cx: &App) -> &Service {
    cx.global::<Service>()
}

fn service_mut(cx: &mut App) -> &mut Service {
    cx.global_mut::<Service>()
}

/// Remember that `shell` may answer calls. Installation, so on every window.
fn register(shell: ShellWindow, cx: &mut App) {
    if !cx.has_global::<Service>() {
        cx.set_global(Service {
            shells: Vec::new(),
            running: None,
            inbox: None,
            _consumer: None,
        });
    }
    let service = service_mut(cx);
    service.shells.retain(|kept| kept.shell.upgrade().is_some());
    let id = shell.shell.entity_id();
    if !service
        .shells
        .iter()
        .any(|kept| kept.shell.entity_id() == id)
    {
        service.shells.push(shell);
    }
    sync(cx);
}

/// Whether Settings' toggle is on.
pub fn enabled(cx: &App) -> bool {
    crate::settings::get(cx).mcp_host
}

/// The session a client connects to now, when the host is on.
pub fn session(cx: &App) -> Option<Session> {
    service(cx)
        .running
        .as_ref()
        .map(|running| running.session.clone())
}

/// Turn the host on or off, now: the socket is bound while it is on.
pub fn set_enabled(on: bool, cx: &mut App) {
    crate::settings::update(cx, |settings| settings.mcp_host = on);
    sync(cx);
}

/// Make the listener match the setting: started when it is first needed,
/// stopped with the app, and never twice.
pub fn sync(cx: &mut App) {
    if !cx.has_global::<Service>() {
        return;
    }
    let wanted = enabled(cx);
    let running = service(cx).running.is_some();
    if wanted && !running {
        start(cx);
    } else if !wanted && running {
        stop(cx);
    }
}

fn start(cx: &mut App) {
    let data = crate::structured::resources::app_dirs().data;
    let token = server::new_token();
    let socket = match SocketServer::bind(&data, &token) {
        Ok(socket) => socket,
        Err(error) => {
            crate::settings::update(cx, |settings| settings.mcp_host = false);
            log(
                cx,
                Level::Error,
                "MCP host did not start",
                &format!("The socket could not be bound: {error}"),
            );
            return;
        }
    };
    let session = Session {
        socket: socket.socket_path().to_path_buf(),
        token,
    };
    let stopper = socket.stopper();
    let (inbox, mut inbox_rx) = mpsc::unbounded::<Job>();
    let sender = Arc::new(Mutex::new(inbox.clone()));
    let handler: Handler = Arc::new(move |message: &Value| {
        let (reply, answer) = std::sync::mpsc::channel();
        let Ok(sender) = sender.lock() else {
            return None;
        };
        sender
            .unbounded_send(Job {
                message: message.clone(),
                reply,
            })
            .ok()?;
        drop(sender);
        answer.recv_timeout(REQUEST_TIMEOUT).ok().flatten()
    });
    std::thread::spawn(move || socket.serve(handler));
    let consumer = cx.spawn(async move |cx| {
        while let Some(job) = inbox_rx.next().await {
            answer(job, cx);
        }
    });
    let socket_path = session.socket.display().to_string();
    let service = service_mut(cx);
    service.running = Some(Running { session, stopper });
    service.inbox = Some(inbox);
    service._consumer = Some(consumer);
    cx.on_app_quit(|cx| {
        if let Some(running) = service_mut(cx).running.take() {
            running.stopper.stop();
        }
        async {}
    })
    .detach();
    log(
        cx,
        Level::Info,
        "MCP host started",
        &format!("A client connects over {socket_path} and presents this session's token."),
    );
}

fn stop(cx: &mut App) {
    {
        let service = service_mut(cx);
        if let Some(running) = service.running.take() {
            running.stopper.stop();
        }
        service.inbox = None;
        service._consumer = None;
    }
    log(cx, Level::Info, "MCP host stopped", "The socket is gone.");
}

/// Answer one message from a client.
fn answer(job: Job, cx: &mut AsyncApp) {
    let (survey, front) = survey(cx);
    let method = job
        .message
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let name = tool_name(&job.message);
    match protocol::handle(&survey, &job.message) {
        Step::Nothing => {
            let _ = job.reply.send(None);
        }
        Step::Reply(value) => {
            if method == "tools/call" {
                log_call(cx, &name, None, &value);
            }
            let _ = job.reply.send(Some(value));
        }
        Step::Effect {
            id,
            tool,
            touched,
            action,
        } => match action {
            Action::RevealLine { line, .. } => {
                let revealed = front.as_ref().is_some_and(|(shell, window)| {
                    cx.update(|cx| {
                        cx.update_window(*window, |_, window, cx| {
                            shell.update(cx, |shell, cx| {
                                shell.reveal_line_in_front(line, window, cx)
                            })
                        })
                        .unwrap_or(false)
                    })
                });
                let value = if revealed {
                    protocol::tool_result(&serde_json::json!({ "revealed": line }))
                } else {
                    protocol::tool_error("No document is open in front in Lattice.")
                };
                log_call(cx, &tool, touched.as_deref(), &value);
                let _ = job.reply.send(Some(protocol::response(id, value)));
            }
            action => {
                let root = survey.root.clone();
                let reply = job.reply;
                let work = cx.background_spawn(async move { perform(&root, action) });
                cx.spawn(async move |cx| {
                    let outcome = work.await;
                    let value = match &outcome {
                        Ok(result) => protocol::tool_result(result),
                        Err(reason) => protocol::tool_error(reason),
                    };
                    log_call(cx, &tool, touched.as_deref(), &value);
                    let _ = reply.send(Some(protocol::response(id, value)));
                })
                .detach();
            }
        },
    }
}

/// Run an action that does not need the window, off the main thread.
fn perform(root: &Option<PathBuf>, action: Action) -> Result<Value, String> {
    let root = root
        .as_deref()
        .ok_or_else(|| "No project is open in Lattice.".to_string())?;
    match action {
        Action::WriteFile { relative, content } => {
            lattice_core::project::write_text(root, &relative, &content)?;
            Ok(serde_json::json!({ "written": relative }))
        }
        Action::Literature(request) => request.run(root),
        // A reveal is the window's; `answer` runs it, never this.
        Action::RevealLine { .. } => Err("A reveal is not a background action.".to_string()),
    }
}

/// The survey the newest window with an open project answers from, and that
/// window, which a reveal needs.
fn survey(cx: &mut AsyncApp) -> (Survey, Option<(Entity<Shell>, AnyWindowHandle)>) {
    let shells: Vec<ShellWindow> = cx.update(|cx| service(cx).shells.clone());
    for entry in shells.iter().rev() {
        let Some(shell) = entry.shell.upgrade() else {
            continue;
        };
        if let Some(gathered) = shell.update(cx, |shell, cx| shell.mcp_survey(cx))
            && gathered.root.is_some()
        {
            return (gathered, Some((shell, entry.window)));
        }
    }
    // No project open anywhere: a call still gets an answer, one that says
    // what is missing.
    let newest = shells
        .iter()
        .rev()
        .find_map(|entry| entry.shell.upgrade().map(|shell| (shell, entry.window)));
    let gathered = newest
        .as_ref()
        .and_then(|(shell, _)| shell.update(cx, |shell, cx| shell.mcp_survey(cx)))
        .unwrap_or_default();
    (gathered, newest)
}

fn tool_name(message: &Value) -> String {
    message
        .get("params")
        .and_then(|params| params.get("name"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Log a call and how it ended, with the path it touched.
fn log_call(cx: &mut AsyncApp, tool: &str, touched: Option<&str>, value: &Value) {
    if tool.is_empty() {
        return;
    }
    let refused = value
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let detail = match (touched, refused) {
        (Some(path), false) => format!("{tool} · {path} · ok"),
        (Some(path), true) => format!("{tool} · {path} · refused"),
        (None, false) => format!("{tool} · ok"),
        (None, true) => format!("{tool} · refused"),
    };
    let detail = match value
        .get("content")
        .and_then(|content| content.get(0))
        .and_then(|content| content.get("text"))
        .and_then(Value::as_str)
    {
        Some(reason) if refused => format!("{detail}: {reason}"),
        _ => detail,
    };
    cx.update(|cx| {
        log(
            cx,
            if refused { Level::Warning } else { Level::Info },
            "MCP tool call",
            &detail,
        )
    });
}

fn log(cx: &mut App, level: Level, title: &str, detail: &str) {
    let log = app_log::global(cx);
    log.update(cx, |log, cx| {
        log.add(
            NewEntry {
                level,
                source: "mcp".to_string(),
                title: title.to_string(),
                detail: detail.to_string(),
                context: None,
            },
            None,
            false,
            cx,
        );
    });
}

impl Shell {
    /// What a tool may read of this window: its project, the document in
    /// front with its caret and selection, the build and the PDF's place.
    pub(crate) fn mcp_survey(&self, cx: &App) -> Option<Survey> {
        let root = self
            .project
            .as_ref()
            .map(|project| project.read(cx).root().to_path_buf());
        let (document, selection) = match self.editor_in_front(cx) {
            Some(editor) => {
                let panel = editor.read(cx);
                let state = crate::agent::workspace::of_editor(panel, cx);
                let text = panel
                    .editor()
                    .read(cx)
                    .buffer()
                    .read(cx)
                    .snapshot(cx)
                    .text()
                    .to_string();
                let line = state.position["line"].as_u64().unwrap_or(1) as u32;
                let column = state.position["column"].as_u64().unwrap_or(0) as u32;
                let selection = (!state.selected.text.is_empty()).then(|| Selection {
                    text: state.selected.text.clone(),
                    length: state
                        .selected
                        .length
                        .unwrap_or_else(|| state.selected.text.chars().count()),
                    lines: state.selected.lines.unwrap_or((line, line)),
                });
                (
                    Some(Document {
                        path: state.relative,
                        text,
                        caret: (line, column),
                    }),
                    selection,
                )
            }
            None => (None, None),
        };
        let build = {
            let panel = self.build_panel.read(cx);
            let state = if panel.running().is_some() {
                BuildState::Running
            } else {
                match panel.outcome() {
                    Some(outcome) if outcome.succeeded => BuildState::Succeeded,
                    Some(_) => BuildState::Failed,
                    None => BuildState::Idle,
                }
            };
            let diagnostics = panel
                .diagnostics()
                .iter()
                .map(|diagnostic| Diagnostic {
                    file: diagnostic.file.clone(),
                    line: diagnostic.line,
                    severity: match crate::build::diagnostics::severity(&diagnostic.level) {
                        crate::build::diagnostics::Severity::Error => "error",
                        crate::build::diagnostics::Severity::Warning => "warning",
                        crate::build::diagnostics::Severity::Info => "info",
                    },
                    message: diagnostic.message.clone(),
                })
                .collect();
            Some(Build {
                state,
                root_document: panel
                    .outcome()
                    .and_then(|outcome| outcome.root_document.clone()),
                diagnostics,
            })
        };
        let pdf = {
            let view = self.pdf.read(cx).live_view().read(cx);
            let page_count = view.page_count();
            (page_count > 0).then(|| Pdf {
                page: (view.current_page() + 1).min(page_count),
                page_count,
            })
        };
        Some(Survey {
            root,
            document,
            selection,
            build,
            pdf,
        })
    }

    /// The editor of the document in front: the one the writer was last in,
    /// else the open editor on the document in front, else the only one open.
    /// A window nobody has clicked yet — a scripted run, or a launch whose
    /// editor never took focus — still has one.
    fn editor_in_front(&self, cx: &App) -> Option<Entity<EditorPanel>> {
        if let Some(editor) = self.active_editor() {
            return Some(editor);
        }
        let editors: Vec<Entity<EditorPanel>> = self
            .editors
            .iter()
            .filter_map(gpui::WeakEntity::upgrade)
            .collect();
        let front = self.active_document(cx);
        editors
            .iter()
            .find(|editor| Some(editor.read(cx).relative().to_string()) == front)
            .cloned()
            .or_else(|| (editors.len() == 1).then(|| editors[0].clone()))
    }

    /// Put the caret at the start of `line` in the document in front.
    fn reveal_line_in_front(
        &mut self,
        line: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(editor) = self.editor_in_front(cx) else {
            return false;
        };
        editor.update(cx, |editor, cx| editor.go_to_line(line, window, cx));
        true
    }
}

/// Settings' paragraph: what a client gains and what it may write.
pub fn scope_note() -> String {
    t!("A client gains Lattice's own tools: the open project's files and document, the caret and selection, the build's diagnostics, the compiled PDF's page, and the bibliography Lattice verifies. It can write text files in the open project and move the caret; it cannot reach another project, the bibliography's file, a figure, a slide or Overleaf.").to_string()
}
