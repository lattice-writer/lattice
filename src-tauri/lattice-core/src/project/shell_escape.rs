//! Which projects may use shell escape on this computer.
//!
//! Shell escape lets a build run any program, and both apps build a project
//! as it opens, so a folder received from someone else must not bring the
//! permission with it. The permission is the writer's answer, kept in the
//! app's own `shell-escape.json` outside every project; `trusted` in
//! `.research/project.json` only asks for it. `read_manifest` puts the answer
//! in the manifest it returns, so builds and figure converters read it there.
//!
//! `rc_consent` keeps the answers about a project's latexmkrc the same way,
//! in a file of its own.
//!
//! An answer belongs to a project id together with the folder's path or its
//! file identity: a rename or a move on one disk keeps it, a copy elsewhere,
//! another disk or another computer asks again.

use super::manifest_file::{read_manifest, read_manifest_as_written};
use crate::models::ProjectManifest;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const ANSWERS: &str = "shell-escape.json";

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Answers {
    projects: Vec<Answer>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Answer {
    project_id: String,
    path: String,
    identity: Option<(u64, u64)>,
    pub(super) allowed: bool,
    /// The hash of the file the answer was about. Only latexmkrc answers
    /// have one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) content: Option<String>,
}

pub(super) struct Folder {
    path: String,
    identity: Option<(u64, u64)>,
}

impl Folder {
    pub(super) fn at(root: &Path) -> Self {
        let resolved = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        Self {
            identity: crate::platform_fs::directory_identity(&resolved).ok(),
            path: resolved.to_string_lossy().into_owned(),
        }
    }

    fn same_identity(&self, answer: &Answer) -> bool {
        self.identity.is_some() && self.identity == answer.identity
    }

    fn holds(&self, answer: &Answer, project_id: &str) -> bool {
        answer.project_id == project_id && (answer.path == self.path || self.same_identity(answer))
    }
}

impl Answers {
    /// The answer for this folder. The file identity outranks the path: it
    /// stays with the folder that was answered for when another takes its
    /// place.
    pub(super) fn find(&self, folder: &Folder, project_id: &str) -> Option<usize> {
        (0..self.projects.len())
            .filter(|&index| folder.holds(&self.projects[index], project_id))
            .max_by_key(|&index| {
                let answer = &self.projects[index];
                (folder.same_identity(answer), answer.path == folder.path)
            })
    }

    /// Replaces only the answer [`Self::find`] would give: another folder of
    /// the same project that once sat at this path keeps its own.
    pub(super) fn record(
        &mut self, folder: &Folder, project_id: &str, allowed: bool, content: Option<String>,
    ) {
        if let Some(index) = self.find(folder, project_id) {
            self.projects.remove(index);
        }
        self.projects.push(Answer {
            project_id: project_id.to_string(),
            path: folder.path.clone(),
            identity: folder.identity,
            allowed,
            content,
        });
    }

    /// What is answered for the project in `folder`, and whether a renamed
    /// folder's answer had to follow it, which wants saving.
    fn look(&mut self, folder: &Folder, project_id: &str) -> (Option<Answer>, bool) {
        let Some(index) = self.find(folder, project_id) else {
            return (None, false);
        };
        let answer = &mut self.projects[index];
        let moved = answer.path != folder.path || answer.identity != folder.identity;
        if moved {
            answer.path.clone_from(&folder.path);
            answer.identity = folder.identity;
        }
        (Some(answer.clone()), moved)
    }
}

#[cfg(not(test))]
pub(super) fn file() -> Option<PathBuf> {
    crate::commands::app_support_dir().map(|directory| directory.join(ANSWERS))
}

#[cfg(test)]
pub(super) fn file() -> Option<PathBuf> {
    Some(tests::file())
}

/// One read-modify-write of the file at a time, across every app and process
/// that shares it. The lock is on a file of its own: saving replaces the data
/// file, and a lock on that would go with it.
pub(super) fn locked(file: &Path) -> Result<File, String> {
    let failed = |error: std::io::Error| format!("Could not lock {}: {error}", file.display());
    if let Some(directory) = file.parent() {
        fs::create_dir_all(directory).map_err(failed)?;
    }
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(file.with_extension("lock"))
        .map_err(failed)?;
    lock.lock().map_err(failed)?;
    Ok(lock)
}

/// An unreadable file is an error rather than empty, so that it is never
/// written over.
pub(super) fn load(file: &Path) -> Result<Answers, String> {
    let unreadable = |error: &dyn std::fmt::Display| {
        format!("Could not read {}: {error}. Fix or delete that file.", file.display())
    };
    match fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| unreadable(&error)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Answers::default()),
        Err(error) => Err(unreadable(&error)),
    }
}

pub(super) fn save(file: &Path, answers: &Answers) -> Result<(), String> {
    let temporary = file.with_file_name(crate::util::atomic_write_temporary(file.as_os_str()));
    let bytes = serde_json::to_vec_pretty(answers).map_err(|error| error.to_string())?;
    fs::write(&temporary, bytes).map_err(|error| error.to_string())?;
    fs::rename(&temporary, file).map_err(|error| error.to_string())
}

/// What `file` holds for the project in `root`.
pub(super) fn answered(
    file: &Path, root: &Path, project_id: &str,
) -> Result<Option<Answer>, String> {
    let folder = Folder::at(root);
    let _lock = locked(file)?;
    let mut answers = load(file)?;
    let (answer, moved) = answers.look(&folder, project_id);
    if moved {
        if let Err(error) = save(file, &answers) {
            log::warn!("could not update {}: {error}", file.display());
        }
    }
    Ok(answer)
}

fn allows(root: &Path, manifest: &ProjectManifest) -> Result<Option<bool>, String> {
    let Some(file) = file() else { return Ok(None) };
    Ok(answered(&file, root, &manifest.project_id)?.map(|answer| answer.allowed))
}

/// Whether the project at `root`, whose file reads as `manifest`, may use
/// shell escape on this computer. Off when the answers cannot be read.
pub(super) fn allowed(root: &Path, manifest: &ProjectManifest) -> bool {
    allows(root, manifest).is_ok_and(|answer| answer == Some(true))
}

/// Keep the writer's answer for the project they were shown. The caller has
/// checked that `project_id` is that one.
pub(super) fn record(root: &Path, project_id: &str, allow: bool) -> Result<(), String> {
    let file = file().ok_or("Lattice can't find its Application Support folder.")?;
    record_in(&file, root, project_id, allow, None)
}

pub(super) fn record_in(
    file: &Path, root: &Path, project_id: &str, allow: bool, content: Option<String>,
) -> Result<(), String> {
    let folder = Folder::at(root);
    let _lock = locked(file)?;
    let mut answers = load(file)?;
    answers.record(&folder, project_id, allow, content);
    save(file, &answers)
}

/// Move the answer about the bytes `before` to `after`, if that is still what
/// it is about.
pub(super) fn follow_content(
    file: &Path, root: &Path, project_id: &str, before: &str, after: String,
) -> Result<(), String> {
    let folder = Folder::at(root);
    let _lock = locked(file)?;
    let mut answers = load(file)?;
    let Some(index) = answers.find(&folder, project_id) else { return Ok(()) };
    let answer = &mut answers.projects[index];
    if answer.content.is_none() && answer.content.as_deref() != Some(before) {
        return Ok(());
    }
    answer.content = Some(after);
    save(file, &answers)
}

/// An answer given about one project is not for another that has since taken
/// its folder.
pub(super) fn still_shown(manifest: &ProjectManifest, shown_project: &str) -> Result<(), String> {
    if manifest.project_id == shown_project {
        Ok(())
    } else {
        Err("This folder now holds a different project. Open it again to choose.".to_string())
    }
}

/// Whether to ask the writer: the project's file says shell escape is on and
/// nobody has answered for it on this computer.
pub fn shell_escape_question(root: &Path) -> bool {
    read_manifest_as_written(root).is_ok_and(|manifest| {
        manifest.trusted && allows(root, &manifest).is_ok_and(|answer| answer.is_none())
    })
}

/// The writer's answer to [`shell_escape_question`], about the project whose
/// id they were shown. Keeping it off leaves the project's file as it was.
pub fn answer_shell_escape(
    root: &Path, shown_project: &str, allow: bool,
) -> Result<ProjectManifest, String> {
    still_shown(&read_manifest_as_written(root)?, shown_project)?;
    record(root, shown_project, allow)?;
    read_manifest(root)
}

/// The recent projects of an app's first run of a version that keeps these
/// answers, taken but not yet read. It holds the answers' locks, so
/// nothing is read for any project before [`Handover::finish`].
#[must_use]
pub struct Handover {
    /// Each `None` once an earlier version handed that one over.
    shell: Option<(PathBuf, File)>,
    latexmkrc: Option<(PathBuf, File)>,
    roots: Vec<PathBuf>,
}

impl Handover {
    /// Reads each folder, which may be slow (an offline network drive). A
    /// file that asks for shell escape now holds the writer's own setting, and
    /// a latexmkrc there has been running, so both are answered for here; an
    /// answer already given stands.
    pub fn finish(self) -> Result<(), String> {
        let shell = self.shell.as_ref().map_or(Ok(()), |(file, _)| {
            let mut answers = load(file)?;
            for root in &self.roots {
                let Ok(manifest) = read_manifest_as_written(root) else {
                    continue;
                };
                let folder = Folder::at(root);
                if manifest.trusted && answers.find(&folder, &manifest.project_id).is_none() {
                    answers.record(&folder, &manifest.project_id, true, None);
                }
            }
            save(file, &answers)
        });
        let latexmkrc = self
            .latexmkrc
            .as_ref()
            .map_or(Ok(()), |(file, _)| super::rc_consent::hand_over(file, &self.roots));
        shell.and(latexmkrc)
    }
}

/// The lock on `file` when this is the first time `app` hands over to it. The
/// mark is a file of its own, made before anything else, so that neither a
/// failed save nor a deleted answers file lets a later, longer list pass for
/// the one from before.
fn first_handover(file: PathBuf, mark: &str) -> Result<Option<(PathBuf, File)>, String> {
    let lock = locked(&file)?;
    let mark = file.with_file_name(mark);
    match File::options().write(true).create_new(true).open(&mark) {
        Ok(_) => Ok(Some((file, lock))),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(None),
        Err(error) => Err(format!("Could not create {}: {error}", mark.display())),
    }
}

/// `None` once `app` has handed over before. latexmkrc answers came later
/// than shell escape's, so each has a mark of its own.
pub fn begin_handover(app: &str, roots: Vec<PathBuf>) -> Result<Option<Handover>, String> {
    let Some(file) = file() else { return Ok(None) };
    let latexmkrc = file.with_file_name(super::rc_consent::ANSWERS);
    let shell = first_handover(file, &format!("shell-escape-handover-{app}"))?;
    let latexmkrc = first_handover(latexmkrc, &format!("latexmkrc-handover-{app}"))?;
    let due = shell.is_some() || latexmkrc.is_some();
    Ok(due.then_some(Handover { shell, latexmkrc, roots }))
}

/// Hand over the recent projects `app` had when it first ran a version that
/// keeps these answers: their shell escape was the writer's own setting, and
/// their latexmkrc had been running, so both stay on without a question. Only
/// the first call of each app counts.
pub fn remember_projects_from_before_update(app: &str, roots: &[PathBuf]) -> Result<(), String> {
    match begin_handover(app, roots.to_vec())? {
        Some(handover) => handover.finish(),
        None => Ok(()),
    }
}

#[cfg(test)]
pub(crate) mod tests;
