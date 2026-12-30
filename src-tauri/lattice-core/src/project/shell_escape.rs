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

use super::manifest_file::{
    read_manifest, read_manifest_as_written, write_manifest_without_request,
};
use crate::models::ProjectManifest;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

const ANSWERS: &str = "shell-escape.json";

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Answers {
    projects: Vec<Answer>,
    /// Recent projects from before answers were kept, none opened since. The
    /// first read of one takes what its file says as the writer's own.
    from_before: Vec<Folder>,
    /// The apps that have handed over their recent projects, once each.
    listed_by: Vec<String>,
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

    fn record(&mut self, folder: &Folder, project_id: &str, allowed: bool) {
        self.projects.retain(|answer| !folder.holds(answer, project_id));
        self.projects.push(Answer {
            project_id: project_id.to_string(),
            path: folder.path.clone(),
            identity: folder.identity,
            allowed,
        });
    }

    /// What is answered for the project in `folder`, and whether looking
    /// changed what is stored: the first look at a project from before takes
    /// its file's word, and a renamed folder's answer follows it.
    fn look(&mut self, folder: &Folder, manifest: &ProjectManifest) -> (Option<bool>, bool) {
        let mut changed = false;
        if let Some(at) = self.from_before.iter().position(|listed| listed.path == folder.path) {
            // Not another folder put in its place since it was listed.
            let same = self.from_before.remove(at).identity == folder.identity;
            changed = true;
            if same && manifest.trusted && self.find(folder, &manifest.project_id).is_none() {
                self.record(folder, &manifest.project_id, true);
            }
        }
        let Some(index) = self.find(folder, &manifest.project_id) else {
            return (None, changed);
        };
        let answer = &mut self.projects[index];
        if answer.path != folder.path || answer.identity != folder.identity {
            answer.path.clone_from(&folder.path);
            answer.identity = folder.identity;
            changed = true;
        }
        (Some(answer.allowed), changed)
    }
}

#[cfg(not(test))]
fn file() -> Option<PathBuf> {
    crate::commands::app_support_dir().map(|directory| directory.join(ANSWERS))
}

#[cfg(test)]
fn file() -> Option<PathBuf> {
    Some(tests::file())
}

/// One read-modify-write of the file at a time.
fn locked() -> MutexGuard<'static, ()> {
    static WRITES: Mutex<()> = Mutex::new(());
    WRITES.lock().unwrap_or_else(PoisonError::into_inner)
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
    if let Some(directory) = file.parent() {
        fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    }
    let temporary = file.with_file_name(crate::util::atomic_write_temporary(file.as_os_str()));
    let bytes = serde_json::to_vec_pretty(answers).map_err(|error| error.to_string())?;
    fs::write(&temporary, bytes).map_err(|error| error.to_string())?;
    fs::rename(&temporary, file).map_err(|error| error.to_string())
}

fn answered(root: &Path, manifest: &ProjectManifest) -> Result<Option<bool>, String> {
    let Some(file) = file() else { return Ok(None) };
    let folder = Folder::at(root);
    let _lock = locked();
    let mut answers = load(&file)?;
    let (answer, changed) = answers.look(&folder, manifest);
    if changed {
        // The answer holds for this read even if it cannot be stored.
        if let Err(error) = save(&file, &answers) {
            log::warn!("could not update {ANSWERS}: {error}");
        }
    }
    Ok(answer)
}

/// Whether the project at `root`, whose file reads as `manifest`, may use
/// shell escape on this computer. Off when the answers cannot be read.
pub(super) fn allowed(root: &Path, manifest: &ProjectManifest) -> bool {
    answered(root, manifest).is_ok_and(|answer| answer == Some(true))
}

fn record(root: &Path, project_id: &str, allow: bool) -> Result<(), String> {
    let file = file().ok_or("Lattice can't find its Application Support folder.")?;
    let folder = Folder::at(root);
    let _lock = locked();
    let mut answers = load(&file)?;
    answers.from_before.retain(|listed| listed.path != folder.path);
    answers.record(&folder, project_id, allow);
    save(&file, &answers)
}

/// The writer's own switch: remember it here, and on turning it off also
/// withdraw the project file's request, which other computers read.
pub(super) fn switch(root: &Path, on: bool) -> Result<(), String> {
    record(root, &read_manifest_as_written(root)?.project_id, on)?;
    if !on {
        write_manifest_without_request(root)?;
    }
    Ok(())
}

/// Whether to ask the writer: the project's file says shell escape is on and
/// nobody has answered for it on this computer.
pub fn shell_escape_question(root: &Path) -> bool {
    read_manifest_as_written(root).is_ok_and(|manifest| {
        manifest.trusted && answered(root, &manifest).is_ok_and(|answer| answer.is_none())
    })
}

/// The writer's answer to [`shell_escape_question`]. Keeping it off leaves
/// the project's file as it was.
pub fn answer_shell_escape(root: &Path, allow: bool) -> Result<ProjectManifest, String> {
    record(root, &read_manifest_as_written(root)?.project_id, allow)?;
    read_manifest(root)
}

/// Hand over the recent projects `app` had when it first ran a version that
/// keeps these answers: their shell escape was the writer's own setting, and
/// stays on without a question. Only the first call of each app counts.
pub fn remember_projects_from_before_update(app: &str, roots: &[PathBuf]) -> Result<(), String> {
    let Some(file) = file() else { return Ok(()) };
    let folders: Vec<Folder> = roots.iter().map(|root| Folder::at(root)).collect();
    let _lock = locked();
    let mut answers = load(&file)?;
    if answers.listed_by.iter().any(|listed| listed == app) {
        return Ok(());
    }
    answers.listed_by.push(app.to_string());
    answers.from_before.extend(folders);
    save(&file, &answers)
}

#[cfg(test)]
pub(crate) mod tests;
