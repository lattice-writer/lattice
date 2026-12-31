//! What the History panel does to the project, each behind a question when
//! it cannot be taken back: version tracking started, a version saved under
//! a name, a file or the whole project restored to a version, an agent's
//! edit reverted, an activity entry deleted, and the Save version field.

use crate::editor_panel::draft_session::waits_for_draft;
use std::{path::Path, rc::Rc};

use gpui::{AppContext as _, Context, Window};
use gpui_kit::component::input::{InputEvent, InputState};
use lattice_i18n::t;
use lattice_ui::components::ToastLevel;

use crate::settings::localized::LocalizedPlaceholder as _;
use crate::{
    confirm::{self, Confirm},
    history::{messages, review_mode::store},
    notices::{self, Notice},
};

use super::HistoryPanel;

/// Files a restore put back, each with its text now; none for one it removed.
type Restored = Vec<(String, Option<String>)>;

impl HistoryPanel {
    /// Ask `question`, and on `answer` run `then` on the panel.
    pub(in crate::history) fn ask(
        &self,
        question: String,
        answer: &'static str,
        destructive: bool,
        then: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let (title, body) = match question.split_once("\n\n") {
            Some((title, body)) => (title.to_string(), Some(body.to_string())),
            None => (question, None),
        };
        let this = cx.entity().downgrade();
        let then = Rc::new(then);
        let mut confirm = Confirm::new(title)
            .confirm_label(answer)
            .on_confirm(move |_, cx| {
                let then = then.clone();
                this.update(cx, |this, cx| then(this, cx)).ok();
            });
        if let Some(body) = body {
            confirm = confirm.body(body);
        }
        if destructive {
            confirm = confirm.destructive();
        }
        confirm::ask(confirm, cx);
    }

    /// Run one git action, then read the versions again (`runAction`). The
    /// work answers its message and whether it changed the project's files,
    /// which brings the project, the open files and the PDF up to date
    /// (`onVersionsChanged`, `reloadAfterRestore`).
    fn run_action(
        &mut self,
        work: impl FnOnce(&Path) -> Result<(String, bool), String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.run_restoring(
            move |root| work(root).map(|(message, changed)| (message, changed, Vec::new())),
            cx,
        );
    }

    /// [`Self::run_action`] for work that restores files: what it put back is
    /// another version, not a change to review.
    fn run_restoring(
        &mut self,
        work: impl FnOnce(&Path) -> Result<(String, bool, Restored), String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.root.clone() else {
            return;
        };
        self.versions.busy = true;
        cx.notify();
        let work_root = root.clone();
        let run = cx
            .background_executor()
            .spawn(async move { work(&work_root) });
        cx.spawn(async move |this, cx| {
            let outcome = run.await;
            this.update(cx, |this, cx| {
                this.versions.busy = false;
                match outcome {
                    Ok((message, changed, restored)) => {
                        store::store(cx)
                            .update(cx, |store, cx| store.restored(&root, restored, cx));
                        notices::show(Notice::new(ToastLevel::Success, message), cx);
                        if changed {
                            cx.emit(super::HistoryEvent::Restored);
                        }
                    }
                    Err(error) => notices::error(t!("Versions"), error, cx),
                }
                this.reload(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Whether a restore of `path`, or of the whole project, would rewrite a
    /// file being drafted.
    pub(in crate::history) fn waits_for_draft(
        &self,
        path: Option<&str>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(root) = &self.root else {
            return false;
        };
        let restored = path.map_or_else(|| root.clone(), |path| root.join(path));
        waits_for_draft(|file| file.starts_with(&restored), cx)
    }

    pub(crate) fn enable_tracking(&mut self, cx: &mut Context<Self>) {
        self.run_action(
            |root| {
                lattice_core::git::init(root)?;
                Ok((t!("Now tracking versions of this project.").into(), false))
            },
            cx,
        );
    }

    /// Save the working tree as a version named `label` (or "Saved version").
    pub(crate) fn save_version(&mut self, label: String, cx: &mut Context<Self>) {
        let message = if label.trim().is_empty() {
            messages::SAVED.to_string()
        } else {
            label.trim().to_string()
        };
        self.run_action(
            move |root| {
                let hash = lattice_core::git::auto_commit(root, &message, None)?;
                Ok(match hash {
                    Some(_) => (t!("Version saved.").into(), true),
                    None => (t!("No changes since the last version.").into(), false),
                })
            },
            cx,
        );
    }

    /// The files of the open project that Track changes follows.
    fn reviewed_paths(&self, cx: &mut Context<Self>) -> Vec<String> {
        self.root.as_ref().map_or_else(Vec::new, |root| {
            store::store(cx).read(cx).tracked_paths(root)
        })
    }

    pub(in crate::history) fn restore_file(
        &mut self,
        hash: String,
        path: String,
        cx: &mut Context<Self>,
    ) {
        // A linked project's restore reaches Overleaf at the next sync.
        let question = if self.overleaf_linked {
            t!(
                "Restore {path} to this version? The current state is saved as a local version first. Syncing then replaces the file on Overleaf too, including co-authors' changes made there since this version; Overleaf's history keeps those.",
                path = &path
            )
        } else {
            t!(
                "Restore {path} to this version? The current state is saved as a version first.",
                path = &path
            )
        };
        self.ask(
            question,
            t!("Restore file"),
            false,
            move |this, cx| {
                let (hash, path) = (hash.clone(), path.clone());
                if this.waits_for_draft(Some(&path), cx) {
                    return;
                }
                this.run_restoring(
                    move |root| {
                        lattice_core::git::restore_file(root, &hash, &path)?;
                        let restored = lattice_core::git::restored_files(
                            root,
                            &hash,
                            std::slice::from_ref(&path),
                        );
                        Ok((t!("Restored {path}.", path = &path), true, restored))
                    },
                    cx,
                );
            },
            cx,
        );
    }

    pub(crate) fn restore_project(&mut self, hash: String, cx: &mut Context<Self>) {
        let question = if self.overleaf_linked {
            t!(
                "Restore the project to this version?\n\nThe current state is saved as a local version first. Syncing then replaces the project on Overleaf too, including co-authors' changes made there since this version; Overleaf's history keeps those."
            )
        } else {
            t!(
                "Restore the project to this version?\n\nNothing is lost: the current state is saved as a version first"
            )
        }
        .to_string();
        self.ask(
            question,
            t!("Restore project"),
            false,
            move |this, cx| {
                if this.waits_for_draft(None, cx) {
                    return;
                }
                let hash = hash.clone();
                let mut paths = this.reviewed_paths(cx);
                this.run_restoring(
                    move |root| {
                        // One already missing was not removed by this restore.
                        let existed: Vec<String> = paths
                            .iter()
                            .filter(|path| root.join(path).exists())
                            .cloned()
                            .collect();
                        lattice_core::git::restore_project(root, &hash)?;
                        // What the restore brought back is followed too.
                        if let Ok((files, _)) = lattice_core::project::tracked_files(root) {
                            paths.extend(files.into_keys());
                        }
                        paths.sort();
                        paths.dedup();
                        let mut restored = lattice_core::git::restored_files(root, &hash, &paths);
                        restored.retain(|(path, text)| text.is_some() || existed.contains(path));
                        Ok((t!("Project restored.").into(), true, restored))
                    },
                    cx,
                );
            },
            cx,
        );
    }

    /// Put back what an activity entry changed, as a new entry.
    pub(in crate::history) fn revert_entry(
        &mut self,
        id: String,
        only: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let question = match &only {
            Some(path) => t!(
                "Restore only “{path}” to the state before this change? The restore will be added as a new history entry.",
                path = path
            ),
            None => t!(
                "Restore the project to the state before this change? The restore will be added as a new history entry."
            )
            .to_string(),
        };
        let answer = if only.is_some() {
            t!("Restore file")
        } else {
            t!("Restore project")
        };
        self.ask(
            question,
            answer,
            false,
            move |this, cx| {
                if this.waits_for_draft(only.as_deref(), cx) {
                    return;
                }
                let Some(root) = this.root.clone() else {
                    return;
                };
                let (id, only) = (id.clone(), only.clone());
                let work_root = root.clone();
                let run = cx.background_executor().spawn(async move {
                    // What the revert wrote, not the disk as it is by now.
                    lattice_core::project::revert(&work_root, &id, only.as_deref()).map(|record| {
                        record
                            .changes
                            .into_iter()
                            .map(|change| (change.path, change.after))
                            .collect::<Restored>()
                    })
                });
                cx.spawn(async move |this, cx| {
                    let outcome = run.await;
                    this.update(cx, |this, cx| {
                        match outcome {
                            Err(error) => notices::error(t!("History"), error, cx),
                            Ok(restored) => {
                                store::store(cx)
                                    .update(cx, |store, cx| store.restored(&root, restored, cx));
                                cx.emit(super::HistoryEvent::Restored);
                            }
                        }
                        this.reload(cx);
                    })
                    .ok();
                })
                .detach();
            },
            cx,
        );
    }

    pub(in crate::history) fn delete_entry(&mut self, id: String, cx: &mut Context<Self>) {
        self.ask(
            t!("Delete this history entry? This cannot be undone.").into(),
            t!("Delete entry"),
            true,
            move |this, cx| {
                let Some(root) = this.root.clone() else {
                    return;
                };
                let id = id.clone();
                let run = cx
                    .background_executor()
                    .spawn(async move { lattice_core::project::delete_history(&root, &id) });
                cx.spawn(async move |this, cx| {
                    let outcome = run.await;
                    this.update(cx, |this, cx| {
                        if let Err(error) = outcome {
                            notices::error(t!("History"), error, cx);
                        }
                        this.load_activity(cx);
                    })
                    .ok();
                })
                .detach();
            },
            cx,
        );
    }

    /// Open the field a version's name is typed in.
    pub(in crate::history) fn open_save_field(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = cx.new(|cx| {
            InputState::new(window, cx).localized_placeholder(
                || t!("Name this version…"),
                window,
                cx,
            )
        });
        let subscription = cx.subscribe(&field, |this, field, event, cx| {
            if let InputEvent::PressEnter { .. } = event {
                let label = field.read(cx).value().to_string();
                this.submit_save(label, cx);
            }
        });
        field.update(cx, |field, cx| field.focus(window, cx));
        self.save_field = Some((field, subscription));
        cx.notify();
    }

    pub(in crate::history) fn submit_save(&mut self, label: String, cx: &mut Context<Self>) {
        self.save_field = None;
        self.save_version(label, cx);
    }

    pub(in crate::history) fn close_save_field(&mut self, cx: &mut Context<Self>) {
        self.save_field = None;
        cx.notify();
    }
}
