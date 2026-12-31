//! A TexLab language server per project, for editor diagnostics, completion,
//! hover and go-to-definition.
//!
//! One live session serves the open project; it is (re)started on demand and
//! keeps a single document open, the one the editor last synced.

use crate::commands;
use crate::models::Diagnostic;
use crate::project;
use crate::wide_event::{self, Failure};
use serde::Serialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

const FEATURE_TIMEOUT: Duration = Duration::from_millis(1200);

/// LSP `CompletionItemKind` names, in kind order (kind 1 is `text`).
const COMPLETION_KINDS: &str = "text method function constructor field variable class interface \
    module property unit value enum keyword snippet color file reference folder enumMember \
    constant struct event operator type";

struct DiagnosticSubscription {
    uri: String,
    relative: String,
    publish: Box<dyn Fn(Vec<Diagnostic>) + Send>,
}

type Subscription = Arc<Mutex<Option<DiagnosticSubscription>>>;

#[derive(Default)]
pub struct TexlabPool {
    live: Option<Session>,
    /// The kind of the last start failure, until a start succeeds. Requests
    /// retry the start on every keystroke, so a repeat of it is not logged.
    failed_start: Option<&'static str>,
}

/// What a request without the document's text gets when TexLab does not hold
/// the revision it names; the editor then sends the text
/// (`src/build/texlab-language.ts`).
pub const NEEDS_TEXT: &str = "TexLab needs the document text.";

/// Where in the editor's document a request asks: the project-relative
/// `path`, 1-based `line`/`character`, and the editor's `revision` of the
/// text. `text` is the whole document, or `None` when the editor sent TexLab
/// this revision already.
pub struct DocumentAt<'a> {
    pub path: &'a str,
    pub text: Option<&'a str>,
    pub revision: Option<u64>,
    pub line: u32,
    pub character: u32,
}

/// A project-relative `.tex` path, or `None` for anything TexLab should not see.
fn tex_path(relative_path: &str) -> Option<String> {
    let relative = relative_path.trim().replace('\\', "/");
    (!relative.is_empty() && relative.ends_with(".tex")).then_some(relative)
}

impl TexlabPool {
    pub fn reset(&mut self) {
        if let Some(mut live) = self.live.take() {
            live.shutdown();
        }
    }

    pub fn diagnostics(
        &mut self, root: &Path, relative_path: &str, text: &str,
        publish: impl Fn(Vec<Diagnostic>) + Send + 'static,
    ) -> Result<(), String> {
        let Some(relative) = tex_path(relative_path).filter(|_| commands::available("texlab"))
        else {
            publish(Vec::new());
            return Ok(());
        };
        let absolute = project::safe_path(root, &relative)?;
        let uri = path_to_uri(&absolute);
        let subscription =
            DiagnosticSubscription { uri, relative: relative.clone(), publish: Box::new(publish) };
        let live = self.live_for(root, "start")?;
        live.subscribe(Some(subscription))?;
        if live.sync_document(&absolute, &relative, text, None).is_ok() {
            return Ok(());
        }
        // Recover from a dead process once, retaining the subscription so
        // subsequent background diagnostics still reach the editor.
        let subscription = live.subscribe(None)?;
        self.reset();
        let live = self.live_for(root, "restart_after_exit")?;
        live.subscribe(subscription)?;
        let synced = live.sync_document(&absolute, &relative, text, None);
        if synced.is_err() {
            self.live = None;
        }
        synced.map(|_| ())
    }

    pub fn completion(
        &mut self, root: &Path, at: &DocumentAt,
    ) -> Result<Vec<TexlabCompletionItem>, String> {
        let result = self.request_at(root, at, "textDocument/completion")?;
        Ok(map_completions(result.as_ref()))
    }

    pub fn hover(&mut self, root: &Path, at: &DocumentAt) -> Result<Option<TexlabHover>, String> {
        let result = self.request_at(root, at, "textDocument/hover")?;
        Ok(map_hover(result.as_ref()))
    }

    pub fn definition(
        &mut self, root: &Path, at: &DocumentAt,
    ) -> Result<Option<TexlabLocation>, String> {
        let result = self.request_at(root, at, "textDocument/definition")?;
        Ok(map_definition(result.as_ref(), &canonical(root)))
    }

    /// Sync the document when the request carries its text, then ask `method`
    /// about the 1-based `line`/`character` in it; the response's `result`.
    /// A request without the text is answered only while TexLab holds the
    /// revision it names, and otherwise refused with [`NEEDS_TEXT`].
    fn request_at(
        &mut self, root: &Path, at: &DocumentAt, method: &str,
    ) -> Result<Option<Value>, String> {
        if !commands::available("texlab") {
            return Err("texlab is not installed.".to_string());
        }
        let relative =
            tex_path(at.path).ok_or_else(|| "TexLab features require a .tex file.".to_string())?;
        let absolute = project::safe_path(root, &relative)?;
        let live = self.live_for(root, "start")?;
        let uri = match at.text {
            Some(text) => live.sync_document(&absolute, &relative, text, at.revision)?,
            None if at.revision.is_some()
                && live.synced_revision == at.revision
                && live.open_relative == relative =>
            {
                path_to_uri(&absolute)
            }
            None => return Err(NEEDS_TEXT.to_string()),
        };
        let (line, character) = (at.line, at.character);
        let position =
            json!({ "line": line.saturating_sub(1), "character": character.saturating_sub(1) });
        let id =
            live.request(method, json!({ "textDocument": { "uri": uri }, "position": position }))?;
        Ok(live.wait_for_response(id, FEATURE_TIMEOUT)?.get_mut("result").map(Value::take))
    }

    /// The session for `root`, replacing one that serves another project.
    /// A start is one wide event; `reason` says why it was needed.
    fn live_for(&mut self, root: &Path, reason: &'static str) -> Result<&mut Session, String> {
        let root_canon = canonical(root);
        let mut reason = reason;
        if self.live.as_ref().is_some_and(|live| live.root != root_canon) {
            self.reset();
            reason = "project_switch";
        }
        match self.live {
            Some(ref mut live) => Ok(live),
            None => {
                let failed_start = self.failed_start;
                let kind = |result: &Result<Session, String>| {
                    result.as_ref().err().map(|error| classify_start_error(error).kind)
                };
                let operation = wide_event::Operation::start("texlab.start", classify_start_error);
                operation.record("reason", reason);
                let started = operation.run_sync_unless(
                    || {
                        wide_event::project(&root_canon);
                        Session::start(root, root_canon)
                    },
                    |result| kind(result).is_some_and(|kind| failed_start == Some(kind)),
                );
                self.failed_start = kind(&started);
                Ok(self.live.insert(started?))
            }
        }
    }
}

/// What a TexLab start failure means for whoever reads the log. Editing
/// keeps working without it; only diagnostics, completion and hover stop.
fn classify_start_error(error: &str) -> Failure {
    if error.starts_with("Could not start TexLab") {
        Failure {
            kind: "texlab_missing",
            fix: "Install texlab (brew install texlab) for live diagnostics and completion.",
        }
    } else if error.contains("timed out") {
        Failure {
            kind: "texlab_timeout",
            fix: "TexLab was slow to start; it retries on the next edit.",
        }
    } else {
        Failure {
            kind: "texlab_error",
            fix: "It restarts on the next edit; report it if it keeps failing.",
        }
    }
}

fn canonical(root: &Path) -> PathBuf {
    root.canonicalize().unwrap_or_else(|_| root.to_path_buf())
}

/// A running TexLab for one project root, and the one document it has open.
struct Session {
    root: PathBuf,
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    messages: mpsc::Receiver<Result<Value, String>>,
    subscription: Subscription,
    next_id: u64,
    open_relative: String,
    open_uri: String,
    version: i32,
    /// The editor's revision of the open document's text, when TexLab holds
    /// one (`DocumentAt::revision`); none after any other sync.
    synced_revision: Option<u64>,
}

impl Session {
    fn start(root: &Path, root_canon: PathBuf) -> Result<Self, String> {
        let mut command = commands::command("texlab");
        command
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        rc_block::apply(&mut command)?;
        let mut child = commands::spawn_in_new_process_group(&mut command)
            .map_err(|error| format!("Could not start TexLab: {error}"))?;
        let stdin = child.stdin.take().ok_or_else(|| "Could not open TexLab stdin.".to_string())?;
        let stdout =
            child.stdout.take().ok_or_else(|| "Could not open TexLab stdout.".to_string())?;
        let stdin = Arc::new(Mutex::new(stdin));
        let subscription = Subscription::default();
        let messages =
            read_messages(BufReader::new(stdout), Arc::clone(&stdin), Arc::clone(&subscription));
        let mut session = Self {
            root: root_canon,
            child,
            stdin,
            messages,
            subscription,
            next_id: 1,
            open_relative: String::new(),
            open_uri: String::new(),
            version: 0,
            synced_revision: None,
        };
        let init_id = session.request(
            "initialize",
            json!({
                "processId": null,
                "rootUri": path_to_uri(root),
                "capabilities": {
                    "textDocument": { "publishDiagnostics": { "relatedInformation": false } },
                    "workspace": { "workspaceFolders": false }
                },
                "clientInfo": { "name": "Lattice", "version": env!("CARGO_PKG_VERSION") }
            }),
        )?;
        session.wait_for_response(init_id, Duration::from_millis(1500))?;
        session.notify("initialized", json!({}))?;
        Ok(session)
    }

    /// Replace where published diagnostics go, returning the previous target.
    fn subscribe(
        &self, subscription: Option<DiagnosticSubscription>,
    ) -> Result<Option<DiagnosticSubscription>, String> {
        let mut guard = self.subscription.lock().map_err(|_| "TexLab subscription unavailable.")?;
        Ok(std::mem::replace(&mut *guard, subscription))
    }

    fn request(&mut self, method: &str, params: Value) -> Result<u64, String> {
        let id = self.next_id;
        self.next_id += 1;
        write_message(
            &self.stdin,
            &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }),
        )?;
        Ok(id)
    }

    fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        write_message(&self.stdin, &json!({ "jsonrpc": "2.0", "method": method, "params": params }))
    }

    fn wait_for_response(&mut self, id: u64, timeout: Duration) -> Result<Value, String> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let message =
                self.messages.recv_timeout(remaining).map_err(|error| match error {
                    mpsc::RecvTimeoutError::Timeout => "TexLab read timed out.".to_string(),
                    mpsc::RecvTimeoutError::Disconnected => "TexLab closed stdout.".to_string(),
                })??;
            if message.get("id").and_then(Value::as_u64) == Some(id) {
                if let Some(error) = message.get("error") {
                    return Err(format!("TexLab initialize failed: {error}"));
                }
                return Ok(message);
            }
        }
        Err("TexLab timed out during initialize.".to_string())
    }

    fn sync_document(
        &mut self, absolute: &Path, relative: &str, text: &str, revision: Option<u64>,
    ) -> Result<String, String> {
        // Unknown until the notification is written: a failed write leaves
        // TexLab's copy unknown too.
        self.synced_revision = None;
        let file_uri = path_to_uri(absolute);
        if self.open_relative == relative && !self.open_uri.is_empty() {
            self.version += 1;
            let document = json!({ "uri": file_uri, "version": self.version });
            let change = json!({ "textDocument": document, "contentChanges": [{ "text": text }] });
            self.notify("textDocument/didChange", change)?;
            self.synced_revision = revision;
            return Ok(file_uri);
        }
        if !self.open_uri.is_empty() && self.open_uri != file_uri {
            let close = json!({ "textDocument": { "uri": self.open_uri } });
            let _ = self.notify("textDocument/didClose", close);
        }
        self.version = 1;
        self.open_relative = relative.to_string();
        self.open_uri = file_uri.clone();
        let document = json!({
            "uri": file_uri, "languageId": "latex", "version": self.version, "text": text
        });
        self.notify("textDocument/didOpen", json!({ "textDocument": document }))?;
        self.synced_revision = revision;
        Ok(file_uri)
    }

    fn shutdown(&mut self) {
        let _ = self.request("shutdown", Value::Null);
        let _ = self.notify("exit", Value::Null);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// TexLab publishes unversioned diagnostics, including updates long after a
// didChange (filesystem/build-log and ChkTeX results). Always consume them,
// even while idle or waiting for completion/hover responses. A single reader
// also makes request timeouts independent of partial JSON-RPC frames.
fn read_messages(
    mut stdout: impl BufRead + Send + 'static, stdin: Arc<Mutex<impl Write + Send + 'static>>,
    subscription: Subscription,
) -> mpsc::Receiver<Result<Value, String>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || loop {
        let message = read_message(&mut stdout);
        if let Ok(value) = &message {
            if value.get("method").and_then(Value::as_str)
                == Some("textDocument/publishDiagnostics")
            {
                if let Some(target) = subscription.lock().ok().as_deref().and_then(Option::as_ref) {
                    if let Some(items) =
                        publish_diagnostics_for(value, &target.uri, &target.relative)
                    {
                        (target.publish)(items);
                    }
                }
                continue;
            }
            // Unhandled notifications must not accumulate while the app is idle.
            if value.get("id").is_none() {
                continue;
            }
            if value.get("method").is_some() {
                // Answer server requests even when no feature call is waiting.
                let reply = json!({ "jsonrpc": "2.0", "id": value["id"], "result": null });
                if let Err(error) = write_message(&stdin, &reply) {
                    let _ = sender.send(Err(error));
                    break;
                }
                continue;
            }
        }
        let failed = message.is_err();
        if sender.send(message).is_err() || failed {
            break;
        }
    });
    receiver
}

fn write_message(stdin: &Mutex<impl Write>, value: &Value) -> Result<(), String> {
    let body = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    let mut stdin = stdin.lock().map_err(|_| "TexLab stdin unavailable.")?;
    write!(stdin, "Content-Length: {}\r\n\r\n", body.len())
        .map_err(|error| format!("Could not write TexLab headers: {error}"))?;
    stdin.write_all(&body).map_err(|error| format!("Could not write TexLab body: {error}"))?;
    stdin.flush().map_err(|error| format!("Could not flush TexLab stdin: {error}"))
}

fn read_message(stdout: &mut impl BufRead) -> Result<Value, String> {
    let mut content_length = None;
    loop {
        let mut line = String::new();
        let bytes = stdout
            .read_line(&mut line)
            .map_err(|error| format!("Could not read TexLab header: {error}"))?;
        if bytes == 0 {
            return Err("TexLab closed stdout.".to_string());
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        if let Some(rest) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            let rest = rest.trim();
            let length = rest.parse::<usize>();
            content_length =
                Some(length.map_err(|_| format!("Invalid TexLab Content-Length: {rest}"))?);
        }
    }
    let length =
        content_length.ok_or_else(|| "TexLab message missing Content-Length.".to_string())?;
    let mut body = vec![0u8; length];
    stdout.read_exact(&mut body).map_err(|error| format!("Could not read TexLab body: {error}"))?;
    serde_json::from_slice(&body).map_err(|error| format!("Invalid TexLab JSON: {error}"))
}

fn path_to_uri(path: &Path) -> String {
    url::Url::from_file_path(canonical(path)).map(|url| url.to_string()).unwrap_or_default()
}

fn uri_to_path(uri: &str) -> Option<PathBuf> {
    url::Url::parse(uri).ok()?.to_file_path().ok()
}

/// The diagnostics a `textDocument/publishDiagnostics` notification carries
/// for `file_uri`.
fn publish_diagnostics_for(
    message: &Value, file_uri: &str, relative: &str,
) -> Option<Vec<Diagnostic>> {
    let params = message.get("params")?;
    let uri = params.get("uri").and_then(Value::as_str)?;
    if !uri.eq_ignore_ascii_case(file_uri) {
        return None;
    }
    let items = params.get("diagnostics")?.as_array()?;
    Some(items.iter().filter_map(|item| map_diagnostic(item, relative)).collect())
}

/// A string field, trimmed, when it has any text.
fn text_field(item: &Value, key: &str) -> Option<String> {
    let text = item.get(key)?.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// A 0-based LSP position number at `pointer`, as the 1-based one the UI uses.
fn one_based(item: &Value, pointer: &str) -> Option<u32> {
    item.pointer(pointer)?.as_u64().map(|value| value as u32 + 1)
}

fn map_completions(result: Option<&Value>) -> Vec<TexlabCompletionItem> {
    let items =
        result.and_then(|result| result.as_array().or_else(|| result.get("items")?.as_array()));
    items.into_iter().flatten().filter_map(map_completion_item).take(80).collect()
}

fn map_completion_item(item: &Value) -> Option<TexlabCompletionItem> {
    let label = item.get("label")?.as_str()?.trim().to_string();
    if label.is_empty() {
        return None;
    }
    let kind = item.get("kind").and_then(Value::as_u64).map(|kind| {
        let name = kind.checked_sub(1).and_then(|index| {
            COMPLETION_KINDS.split_whitespace().nth(usize::try_from(index).ok()?)
        });
        name.unwrap_or("text").to_string()
    });
    Some(TexlabCompletionItem {
        label,
        detail: text_field(item, "detail"),
        kind,
        insert_text: text_field(item, "insertText"),
        documentation: markup_to_string(item.get("documentation")),
    })
}

fn map_hover(result: Option<&Value>) -> Option<TexlabHover> {
    let contents = markup_to_string(result?.get("contents"))?;
    (!contents.trim().is_empty()).then_some(TexlabHover { contents })
}

fn map_definition(result: Option<&Value>, root: &Path) -> Option<TexlabLocation> {
    let result = result?;
    let location = if let Some(array) = result.as_array() { array.first()? } else { result };
    let uri = location.get("uri").or_else(|| location.get("targetUri")).and_then(Value::as_str)?;
    // A Location has `range`; a LocationLink has `targetRange` and
    // `targetSelectionRange`. The first one present wins.
    let start = |field: &str| {
        ["/range/start/", "/targetRange/start/", "/targetSelectionRange/start/"]
            .iter()
            .find_map(|prefix| location.pointer(&format!("{prefix}{field}")))
            .and_then(Value::as_u64)
            .map(|value| value as u32 + 1)
    };
    let line = start("line")?;
    let column = start("character").unwrap_or(1);
    let path = uri_to_path(uri)?;
    // File URLs use ordinary drive paths, while the session root may carry
    // Windows' canonical verbatim prefix. Compare like path forms.
    #[cfg(windows)]
    let path = canonical(&path);
    #[cfg(windows)]
    let root = canonical(root);
    let path = path
        .strip_prefix(root)
        .ok()
        .map(|value| value.to_string_lossy().replace('\\', "/"))
        .filter(|value| !value.is_empty())?;
    Some(TexlabLocation { path, line, column })
}

/// LSP markup: a string, a `MarkupContent`, or an array of `MarkedString`s.
fn markup_to_string(value: Option<&Value>) -> Option<String> {
    let value = value?;
    let text =
        |item: &Value| item.as_str().or_else(|| item.get("value")?.as_str()).map(str::to_string);
    if let Some(text) = text(value) {
        return Some(text.trim().to_string());
    }
    let joined = value.as_array()?.iter().filter_map(text).collect::<Vec<_>>().join("\n\n");
    let trimmed = joined.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn map_diagnostic(item: &Value, relative: &str) -> Option<Diagnostic> {
    let message = item.get("message")?.as_str()?.trim().to_string();
    if message.is_empty() || crate::latex::is_pass_noise_warning(&message) {
        return None;
    }
    // texlab reports its lints (unused label, unused BibTeX entry, …) at
    // Information/Hint severity. Surfacing those as "info" draws CodeMirror's
    // blue-grey square in the gutter; they read as warnings to the user, so
    // keep the yellow-triangle warning marker for anything short of an error.
    let error = item.get("severity").and_then(Value::as_u64) == Some(1);
    Some(Diagnostic {
        file: Some(relative.replace('\\', "/")),
        line: one_based(item, "/range/start/line"),
        column: one_based(item, "/range/start/character"),
        end_line: one_based(item, "/range/end/line"),
        end_column: one_based(item, "/range/end/character"),
        level: if error { "error" } else { "warning" }.to_string(),
        message,
        code: None,
        params: Default::default(),
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TexlabCompletionItem {
    pub label: String,
    pub detail: Option<String>,
    pub kind: Option<String>,
    pub insert_text: Option<String>,
    pub documentation: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TexlabHover {
    pub contents: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TexlabLocation {
    pub path: String,
    pub line: u32,
    pub column: u32,
}

mod rc_block;
#[cfg(test)]
mod tests;
