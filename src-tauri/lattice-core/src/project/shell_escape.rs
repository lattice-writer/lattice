//! Which projects may use shell escape on this computer.
//!
//! Shell escape lets a build run any program, and both apps build a project
//! as it opens, so a folder received from someone else must not bring the
//! permission with it. The permission is the writer's answer, kept in the
//! app's own `shell-escape.json` outside every project; `trusted` in
//! `.research/project.json` only asks for it. `read_manifest` puts the answer
//! in the manifest it returns, so builds and figure converters read it there.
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
struct Answers {
    projects: Vec<Answer>,
    /// Recent projects from before answers were kept, whose files asked for
    /// shell escape then, none opened since. The first read of one that still
    /// asks takes that as the writer's own setting.
    from_before: Vec<Folder>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Answer {
    project_id: String,
    path: String,
    identity: Option<(u64, u64)>,
    allowed: bool,
}

#[derive(Serialize, Deserialize)]
struct Folder {
    path: String,
    identity: Option<(u64, u64)>,
}

impl Folder {
    fn at(root: &Path) -> Self {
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
    fn find(&self, folder: &Folder, project_id: &str) -> Option<usize> {
        (0..self.projects.len())
            .filter(|&index| folder.holds(&self.projects[index], project_id))
            .max_by_key(|&index| {
                let answer = &self.projects[index];
                (folder.same_identity(answer), answer.path == folder.path)
            })
    }

    /// Replaces only the answer [`Self::find`] would give: another folder of
    /// the same project that once sat at this path keeps its own.
    fn record(&mut self, folder: &Folder, project_id: &str, allowed: bool) {
        if let Some(index) = self.find(folder, project_id) {
            self.projects.remove(index);
        }
        self.projects.push(Answer {
            project_id: project_id.to_string(),
            path: folder.path.clone(),
            identity: folder.identity,
            allowed,
        });
    }

    /// What is answered for the project in `folder`: the first look at a
    /// project from before takes its file's word, and a renamed folder's
    /// answer follows it.
    fn look(&mut self, folder: &Folder, manifest: &ProjectManifest) -> Look {
        // Not another folder put in its place since it was listed.
        let listed = self
            .from_before
            .iter()
            .any(|listed| listed.path == folder.path && listed.identity == folder.identity);
        let before = self.from_before.len();
        // Both apps may have listed it: one look spends every listing.
        self.from_before.retain(|listed| listed.path != folder.path);
        let mut changed = self.from_before.len() != before;
        let granted =
            listed && manifest.trusted && self.find(folder, &manifest.project_id).is_none();
        if granted {
            self.record(folder, &manifest.project_id, true);
        }
        let Some(index) = self.find(folder, &manifest.project_id) else {
            return Look { answer: None, changed, granted };
        };
        let answer = &mut self.projects[index];
        if answer.path != folder.path || answer.identity != folder.identity {
            answer.path.clone_from(&folder.path);
            answer.identity = folder.identity;
            changed = true;
        }
        Look { answer: Some(answer.allowed), changed, granted }
    }
}

struct Look {
    answer: Option<bool>,
    /// What is stored changed and wants saving.
    changed: bool,
    /// The answer was made by this look, from a listing.
    granted: bool,
}

#[cfg(not(test))]
fn file() -> Option<PathBuf> {
    crate::commands::app_support_dir().map(|directory| directory.join(ANSWERS))
}

#[cfg(test)]
fn file() -> Option<PathBuf> {
    Some(tests::file())
}

/// One read-modify-write of the file at a time, across every app and process
/// that shares it. The lock is on a file of its own: saving replaces the data
/// file, and a lock on that would go with it.
fn locked(file: &Path) -> Result<File, String> {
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
fn load(file: &Path) -> Result<Answers, String> {
    let unreadable = |error: &dyn std::fmt::Display| {
        format!("Could not read {}: {error}. Fix or delete that file.", file.display())
    };
    match fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| unreadable(&error)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Answers::default()),
        Err(error) => Err(unreadable(&error)),
    }
}

fn save(file: &Path, answers: &Answers) -> Result<(), String> {
    let temporary = file.with_file_name(crate::util::atomic_write_temporary(file.as_os_str()));
    let bytes = serde_json::to_vec_pretty(answers).map_err(|error| error.to_string())?;
    fs::write(&temporary, bytes).map_err(|error| error.to_string())?;
    fs::rename(&temporary, file).map_err(|error| error.to_string())
}

fn answered(root: &Path, manifest: &ProjectManifest) -> Result<Option<bool>, String> {
    let Some(file) = file() else { return Ok(None) };
    let folder = Folder::at(root);
    let _lock = locked(&file)?;
    let mut answers = load(&file)?;
    let look = answers.look(&folder, manifest);
    if look.changed {
        if let Err(error) = save(&file, &answers) {
            log::warn!("could not update {ANSWERS}: {error}");
            // A listing not yet spent on disk allows nothing: it could be
            // spent again, on whatever the file says by then.
            if look.granted {
                return Ok(None);
            }
        }
    }
    Ok(look.answer)
}

/// Whether the project at `root`, whose file reads as `manifest`, may use
/// shell escape on this computer. Off when the answers cannot be read.
pub(super) fn allowed(root: &Path, manifest: &ProjectManifest) -> bool {
    answered(root, manifest).is_ok_and(|answer| answer == Some(true))
}

/// Keep the writer's answer for the project they were shown. The caller has
/// checked that `project_id` is that one.
pub(super) fn record(root: &Path, project_id: &str, allow: bool) -> Result<(), String> {
    let file = file().ok_or("Lattice can't find its Application Support folder.")?;
    let folder = Folder::at(root);
    let _lock = locked(&file)?;
    let mut answers = load(&file)?;
    answers.from_before.retain(|listed| listed.path != folder.path);
    answers.record(&folder, project_id, allow);
    save(&file, &answers)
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
        manifest.trusted && answered(root, &manifest).is_ok_and(|answer| answer.is_none())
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
/// answers, taken but not yet looked at. It holds the answers' lock, so
/// nothing is read for any project before [`Handover::finish`].
#[must_use]
pub struct Handover {
    file: PathBuf,
    _lock: File,
    roots: Vec<PathBuf>,
}

impl Handover {
    /// Reads each folder, which may be slow (an offline network drive).
    pub fn finish(self) -> Result<(), String> {
        // One whose file does not ask now has nothing to keep: a request that
        // arrives later is someone else's.
        let listed: Vec<Folder> = self
            .roots
            .iter()
            .filter(|root| read_manifest_as_written(root).is_ok_and(|manifest| manifest.trusted))
            .map(|root| Folder::at(root))
            .collect();
        let mut answers = load(&self.file)?;
        answers.from_before.extend(listed);
        save(&self.file, &answers)
    }
}

/// `None` once `app` has handed over before. The mark is a file of its own,
/// made before anything else, so that neither a failed save nor a deleted
/// answers file lets a later, longer list pass for the one from before.
pub fn begin_handover(app: &str, roots: Vec<PathBuf>) -> Result<Option<Handover>, String> {
    let Some(file) = file() else { return Ok(None) };
    let lock = locked(&file)?;
    let mark = file.with_file_name(format!("shell-escape-handover-{app}"));
    match File::options().write(true).create_new(true).open(&mark) {
        Ok(_) => Ok(Some(Handover { file, _lock: lock, roots })),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(None),
        Err(error) => Err(format!("Could not create {}: {error}", mark.display())),
    }
}

/// Hand over the recent projects `app` had when it first ran a version that
/// keeps these answers: their shell escape was the writer's own setting, and
/// stays on without a question. Only the first call of each app counts.
pub fn remember_projects_from_before_update(app: &str, roots: &[PathBuf]) -> Result<(), String> {
    match begin_handover(app, roots.to_vec())? {
        Some(handover) => handover.finish(),
        None => Ok(()),
    }
}

#[cfg(test)]
pub(crate) mod tests;
