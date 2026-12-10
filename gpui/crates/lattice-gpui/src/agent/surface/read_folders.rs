//! The folders outside the project the Agent may read: the list the page
//! puts in the Agent's context (`readableFolders`, `agent:read-folders`),
//! and the Agent's `request_folder_access` question, asked in the app's
//! confirm dialog: Allow Once, Always Allow (for this project), or Don't
//! Allow (`src/agent/agent-folder-access-tools.ts` sends it).
//!
//! A provider gives up on a tool call after a minute (Codex), so the page
//! asks for an answer within `waitMs` and gets "pending" when the writer
//! has not answered by then. The question stays up, and the answer is kept
//! for a while, so the Agent's next call for the same folder gets it. One
//! question is up at a time; others wait their turn, as does a question
//! asked while another part of the app has the dialog, or while the
//! project is in the background of its window (`away.rs`).
//!
//! This steers the Agent and is not a sandbox: on macOS the Agent can read
//! what the writer can (`lattice_core::project::agent_read_folders`).

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui::{App, AppContext as _, Context};
use lattice_core::project::{self, ReadTarget};
use lattice_i18n::t;
use serde_json::{Value, json};

use super::{SynaraSurface, away::DIALOG_BUSY_RETRY, events::SurfaceEvent};

/// The longest the page may wait for the writer, whatever it asks for.
const MAX_WAIT: Duration = Duration::from_secs(45);
/// How long an answer nobody was waiting for is kept for the Agent's next
/// call.
const REMEMBERED: Duration = Duration::from_secs(600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Decision {
    Once,
    Always,
    Denied,
}

impl Decision {
    fn word(self) -> &'static str {
        match self {
            Decision::Once => "once",
            Decision::Always => "always",
            Decision::Denied => "denied",
        }
    }

    fn message(self) -> &'static str {
        match self {
            Decision::Once => {
                "The user lets you read this folder for this request only. Read what you need now; ask again for a later request."
            }
            Decision::Always => {
                "The user lets you read this folder in this project. It is in readableFolders from now on."
            }
            Decision::Denied => {
                "The user does not let you read this folder. Do not read it or try another way to reach it; go on without it, or ask the user."
            }
        }
    }
}

const PENDING: &str = "Lattice is asking the user, who has not answered yet. Tell the user Lattice is waiting for their answer, stop here, and call request_folder_access again with the same path on the user's next message; do not call it again before then.";

struct Question {
    /// The project asked for: the window may show another by the answer.
    root: PathBuf,
    folder: PathBuf,
    reason: String,
    /// The page's calls waiting for this answer.
    waiting: Vec<u64>,
}

/// What the page was told, and the Agent's questions.
#[derive(Default)]
pub(super) struct ReadFolders {
    /// The list the page was last told, `Null` before it was.
    pub(super) told: Value,
    questions: FolderQuestions,
}

/// The questions asked, waiting, and lately answered.
#[derive(Default)]
struct FolderQuestions {
    /// In the order asked; the first is in the dialog while `showing`.
    queue: Vec<Question>,
    showing: bool,
    answers: HashMap<PathBuf, (Decision, Instant)>,
}

/// One answer for the page.
fn answer(decision: &str, folder: &Path, message: &str, readable: Option<&[PathBuf]>) -> Value {
    let mut value = json!({
        "decision": decision,
        "folder": folder.to_string_lossy(),
        "message": message,
    });
    if let Some(readable) = readable {
        value["readableFolders"] = json!(
            readable
                .iter()
                .map(|folder| folder.to_string_lossy())
                .collect::<Vec<_>>()
        );
    }
    value
}

fn folder_name(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

impl SynaraSurface {
    /// The folders outside the project the writer lets the Agent read, for
    /// the page's context.
    pub fn set_read_folders(&mut self, folders: &[PathBuf], cx: &mut App) {
        let folders = json!({
            "folders": folders.iter().map(|folder| folder.to_string_lossy()).collect::<Vec<_>>(),
        });
        if self.read_folders.told == folders {
            return;
        }
        self.read_folders.told = folders.clone();
        self.post("agent:read-folders", folders, cx);
    }

    /// The folders the page was last told of.
    pub fn told_read_folders(&self) -> Vec<String> {
        self.read_folders.told["folders"]
            .as_array()
            .map(|folders| {
                folders
                    .iter()
                    .filter_map(|folder| folder.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The page's `request_agent_folder_access`.
    pub(crate) fn request_folder_access(&mut self, id: u64, args: &Value, cx: &mut Context<Self>) {
        let text = |key: &str| {
            args.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        let (path, reason) = (text("path"), text("reason"));
        let Some(root) = self.root.clone() else {
            self.respond(id, Err("No project is open.".into()), cx);
            return;
        };
        if path.is_empty() {
            self.respond(id, Err("No path to ask about.".into()), cx);
            return;
        }
        let wait = args
            .get("waitMs")
            .and_then(Value::as_u64)
            .map_or(MAX_WAIT, Duration::from_millis)
            .min(MAX_WAIT);
        if !Path::new(&path).exists() {
            self.respond(
                id,
                Err(format!("There is no file or folder at {path}.")),
                cx,
            );
            return;
        }
        let folder = match project::read_target(&root, Path::new(&path)) {
            Err(refusal) => {
                let message =
                    format!("Lattice can't let the Agent read this: {refusal} Go on without it.");
                self.respond(
                    id,
                    Ok(answer("denied", Path::new(&path), &message, None)),
                    cx,
                );
                return;
            }
            Ok(ReadTarget::InProject(inside)) => {
                let message = "This is inside the project: read it as any project file.";
                self.respond(id, Ok(answer("always", &inside, message, None)), cx);
                return;
            }
            Ok(ReadTarget::Granted(folder)) => {
                let message =
                    "The user already lets you read this folder: it is in readableFolders.";
                self.respond(id, Ok(answer("always", &folder, message, None)), cx);
                return;
            }
            Ok(ReadTarget::Ask(folder)) => folder,
        };
        let questions = &mut self.read_folders.questions;
        if let Some((decision, at)) = questions.answers.get(&folder).copied()
            && at.elapsed() < REMEMBERED
        {
            // An answer once is spent by the call it reaches.
            if decision == Decision::Once {
                questions.answers.remove(&folder);
            }
            self.respond(
                id,
                Ok(answer(decision.word(), &folder, decision.message(), None)),
                cx,
            );
            return;
        }
        match questions
            .queue
            .iter_mut()
            .find(|question| question.folder == folder)
        {
            Some(question) => question.waiting.push(id),
            None => {
                questions.queue.push(Question {
                    root,
                    folder: folder.clone(),
                    reason,
                    waiting: vec![id],
                });
                let question = t!(
                    "Allow the Agent to read “{name}”?",
                    name = folder_name(&folder)
                );
                self.announce_question(folder_key(&folder, cx), Some(question.to_string()), cx);
            }
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |this, cx| this.folder_wait_over(id, cx))
                .ok();
        })
        .detach();
        self.ask_next_folder(cx);
        self.relight(cx);
    }

    /// A call's wait ran out: it hears "pending", and the question stays.
    fn folder_wait_over(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(question) = self
            .read_folders
            .questions
            .queue
            .iter_mut()
            .find(|question| question.waiting.contains(&id))
        else {
            return;
        };
        question.waiting.retain(|waiting| *waiting != id);
        let folder = question.folder.clone();
        self.respond(id, Ok(answer("pending", &folder, PENDING, None)), cx);
    }

    /// Ask the first question waiting, once the project is in front and the
    /// dialog is free.
    pub(super) fn ask_next_folder(&mut self, cx: &mut Context<Self>) {
        if self.is_away() {
            return;
        }
        let questions = &mut self.read_folders.questions;
        let Some(question) = questions.queue.first().filter(|_| !questions.showing) else {
            return;
        };
        if crate::confirm::is_pending(cx) {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(DIALOG_BUSY_RETRY).await;
                this.update(cx, |this, cx| this.ask_next_folder(cx)).ok();
            })
            .detach();
            return;
        }
        questions.showing = true;
        crate::notices::dismiss(&folder_key(&question.folder, cx), cx);
        let name = folder_name(&question.folder);
        let mut body = question.folder.display().to_string();
        if !question.reason.is_empty() {
            body.push_str("\n\n");
            body.push_str(&t!("The Agent says: {reason}", reason = question.reason));
        }
        body.push_str("\n\n");
        body.push_str(t!("Lattice tells the Agent to only read this folder; this isn’t a sandbox. Always Allow keeps it for this project until you remove it in Settings › Agent › Display."));
        let this = cx.entity().downgrade();
        let (once, always, denied, replaced) = (this.clone(), this.clone(), this.clone(), this);
        let dialog =
            crate::confirm::Confirm::new(t!("Allow the Agent to read “{name}”?", name = name))
                .body(body)
                .cancel_label(t!("Don’t Allow"))
                // A click's answer runs inside the dialog's own update
                // (`confirm.rs`), where asking the next folder, which reads
                // and replaces the dialog's question, would panic: it runs
                // after. A refusal comes deferred already.
                .alternative(t!("Always Allow"), move |_, cx| {
                    let always = always.clone();
                    cx.defer(move |cx| {
                        always
                            .update(cx, |this, cx| this.folder_answered(Decision::Always, cx))
                            .ok();
                    });
                })
                .confirm_label(t!("Allow Once"))
                .on_confirm(move |_, cx| {
                    let once = once.clone();
                    cx.defer(move |cx| {
                        once.update(cx, |this, cx| this.folder_answered(Decision::Once, cx))
                            .ok();
                    });
                })
                .on_cancel(move |cx| {
                    denied
                        .update(cx, |this, cx| this.folder_answered(Decision::Denied, cx))
                        .ok();
                })
                .on_replaced(move |cx| {
                    replaced
                        .update(cx, |this, cx| this.folder_question_replaced(cx))
                        .ok();
                });
        crate::confirm::ask(dialog, cx);
    }

    fn folder_answered(&mut self, decision: Decision, cx: &mut Context<Self>) {
        let questions = &mut self.read_folders.questions;
        if !questions.showing || questions.queue.is_empty() {
            return;
        }
        questions.showing = false;
        let question = questions.queue.remove(0);
        // Kept for a call that comes later; an answer once only when no call
        // waiting has spent it. Always is not kept: the grant is written, and
        // a folder removed in Settings since must be asked about again. An
        // answer for a project the window has left is not this one's.
        if decision != Decision::Always
            && (decision != Decision::Once || question.waiting.is_empty())
            && Some(&question.root) == self.root.as_ref()
        {
            questions
                .answers
                .insert(question.folder.clone(), (decision, Instant::now()));
        }
        if decision == Decision::Always {
            self.grant_asked_folder(question, cx);
        } else {
            for id in question.waiting {
                self.respond(
                    id,
                    Ok(answer(
                        decision.word(),
                        &question.folder,
                        decision.message(),
                        None,
                    )),
                    cx,
                );
            }
        }
        self.ask_next_folder(cx);
        self.relight(cx);
    }

    fn grant_asked_folder(&mut self, question: Question, cx: &mut Context<Self>) {
        let root = question.root.clone();
        let folder = question.folder.clone();
        let written =
            cx.background_spawn(async move { project::grant_read_folder(&root, &folder) });
        cx.spawn(async move |this, cx| {
            let granted = written.await;
            this.update(cx, |this, cx| {
                let reply = match &granted {
                    Ok(folders) => answer("always", &question.folder, Decision::Always.message(), Some(folders)),
                    Err(error) => {
                        this.read_folders.questions.answers.remove(&question.folder);
                        let message = format!("Lattice could not keep the user's permission ({error}). Read this folder for this request only.");
                        answer("once", &question.folder, &message, None)
                    }
                };
                for id in &question.waiting {
                    this.respond(*id, Ok(reply.clone()), cx);
                }
                if granted.is_ok() {
                    cx.emit(SurfaceEvent::ReadFoldersChanged);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Another question took the dialog before the writer answered this
    /// one: it waits its turn again rather than count as Don't Allow.
    fn folder_question_replaced(&mut self, cx: &mut Context<Self>) {
        if !self.read_folders.questions.showing {
            return;
        }
        let questions = &mut self.read_folders.questions;
        questions.showing = false;
        // The question kept through a project switch is not asked again in
        // the next project's window.
        if questions
            .queue
            .first()
            .is_some_and(|question| Some(&question.root) != self.root.as_ref())
        {
            let left = questions.queue.remove(0);
            for id in left.waiting {
                self.respond(id, Ok(answer("pending", &left.folder, PENDING, None)), cx);
            }
        }
        self.ask_next_folder(cx);
    }

    /// Another project: its questions and answers are not this one's.
    pub(super) fn forget_folder_questions(&mut self, cx: &mut Context<Self>) {
        let questions = &mut self.read_folders.questions;
        questions.answers.clear();
        // A question in the dialog still closes through it; the rest go,
        // and the calls waiting on them hear "pending" now.
        let dropped = questions.queue.split_off(usize::from(questions.showing));
        self.read_folders.told = Value::Null;
        for question in dropped {
            crate::notices::dismiss(&folder_key(&question.folder, cx), cx);
            for id in question.waiting {
                self.respond(
                    id,
                    Ok(answer("pending", &question.folder, PENDING, None)),
                    cx,
                );
            }
        }
    }

    /// A question about a folder waits on the writer.
    pub(super) fn asks_folder(&self) -> bool {
        !self.read_folders.questions.queue.is_empty()
    }

    /// The tab is closing or moving: the notices announcing its questions go
    /// with the page.
    pub(super) fn forget_folder_notices(&mut self, cx: &mut Context<Self>) {
        let keys: Vec<String> = self
            .read_folders
            .questions
            .queue
            .iter()
            .map(|question| folder_key(&question.folder, cx))
            .collect();
        for key in keys {
            crate::notices::dismiss(&key, cx);
        }
    }
}

/// The notice announcing the question about `folder`, asked while the
/// project was in the background: one per surface and folder.
fn folder_key(folder: &Path, cx: &Context<SynaraSurface>) -> String {
    format!("synara-folder:{}:{}", cx.entity_id(), folder.display())
}
