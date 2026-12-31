//! Which projects' latexmkrc may run on this computer.
//!
//! A project's `.latexmkrc` or `latexmkrc` is Perl that latexmk runs before
//! anything else, shell escape on or off, and both apps build a project as it
//! opens. So latexmk is always told `-norc` (`commands::command`), and a
//! project's rc runs only from here: the bytes the writer allowed on this
//! computer. The answers are kept as `shell_escape` keeps its own, with the
//! hash of those bytes, so a change from anywhere but the writer's own saves
//! in the editor asks again.

use super::history::{apply_editor_transaction, EditorWriteResult};
use super::manifest_file::read_manifest_as_written;
use super::shell_escape::{self, Folder};
use crate::util::sha256_hex;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) const ANSWERS: &str = "latexmkrc.json";

/// Where the allowed bytes are written for latexmk to read.
const SNAPSHOTS: &str = "latexmkrc-approved";

/// latexmk reads the first of these in the folder it starts in.
const NAMES: [&str; 2] = [".latexmkrc", "latexmkrc"];

/// The rc file latexmk would read in a folder.
struct Found {
    name: &'static str,
    bytes: Vec<u8>,
    version: String,
}

fn found_in(folder: &Path) -> Option<Found> {
    let name = NAMES.into_iter().find(|name| folder.join(name).is_file())?;
    let bytes = fs::read(folder.join(name)).ok()?;
    let version = sha256_hex(&bytes);
    Some(Found { name, bytes, version })
}

fn answers_file() -> Option<PathBuf> {
    shell_escape::file().map(|file| file.with_file_name(ANSWERS))
}

/// The answer for the project in `root`: whether it allowed, and the version
/// it was about.
fn answer(root: &Path, project_id: &str) -> Option<(bool, String)> {
    let answer = shell_escape::answered(&answers_file()?, root, project_id).ok()??;
    Some((answer.allowed, answer.content?))
}

fn allowed(root: &Path, found: &Found) -> bool {
    read_manifest_as_written(root).is_ok_and(|manifest| {
        answer(root, &manifest.project_id)
            .is_some_and(|(allow, version)| allow && version == found.version)
    })
}

/// Whether the latexmkrc in `root` runs when this project builds. Every
/// decision that depends on what an rc may do, such as which engine builds,
/// asks this: one that does not run is as if there were none.
pub fn runs_latexmkrc(root: &Path) -> bool {
    found_in(root).is_some_and(|found| allowed(root, &found))
}

/// An allowed rc file, as latexmk is to read it.
pub(crate) struct ProjectRc {
    /// The file in the run folder.
    pub source: PathBuf,
    /// A copy of the allowed bytes outside every project: what latexmk reads,
    /// so that a write between the check and the run changes nothing.
    pub snapshot: PathBuf,
}

/// The rc file a run in `folder` may read, `root` being the project's folder.
/// `folder` is `root` or a copy of it, whose rc runs only where its bytes are
/// the ones allowed for the project.
pub(crate) fn approved_latexmkrc(root: &Path, folder: &Path) -> Option<ProjectRc> {
    let found = found_in(folder)?;
    if !allowed(root, &found) {
        return None;
    }
    let directory = answers_file()?.with_file_name(SNAPSHOTS).join(&found.version);
    let snapshot = directory.join(found.name);
    if let Err(error) = write_snapshot(&snapshot, &found.bytes) {
        log::warn!("could not copy the allowed latexmkrc: {error}");
        return None;
    }
    Some(ProjectRc { source: folder.join(found.name), snapshot })
}

/// Written each time, so a copy changed on disk is never what runs.
fn write_snapshot(snapshot: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(directory) = snapshot.parent() {
        fs::create_dir_all(directory)?;
    }
    let temporary =
        snapshot.with_file_name(crate::util::atomic_write_temporary(snapshot.as_os_str()));
    fs::write(&temporary, bytes)?;
    fs::rename(&temporary, snapshot)
}

/// A project rc file that a build leaves out.
pub(crate) struct Refusal {
    pub file: &'static str,
    /// Names these bytes to [`answer_latexmkrc`].
    pub version: String,
    /// Nobody has answered about these bytes on this computer.
    pub unanswered: bool,
}

pub(crate) fn latexmkrc_refusal(root: &Path) -> Option<Refusal> {
    let found = found_in(root)?;
    if allowed(root, &found) {
        return None;
    }
    let answered = read_manifest_as_written(root)
        .ok()
        .and_then(|manifest| answer(root, &manifest.project_id))
        .is_some_and(|(_, version)| version == found.version);
    Some(Refusal { file: found.name, version: found.version, unanswered: !answered })
}

/// The writer's answer about the rc file they were told of: the project whose
/// id they were shown, and the `version` of its bytes.
pub fn answer_latexmkrc(
    root: &Path, shown_project: &str, version: &str, allow: bool,
) -> Result<(), String> {
    shell_escape::still_shown(&read_manifest_as_written(root)?, shown_project)?;
    if found_in(root).is_none_or(|found| found.version != version) {
        return Err("The latexmkrc file changed. Build again to see it.".to_string());
    }
    let file = answers_file().ok_or("Lattice can't find its Application Support folder.")?;
    shell_escape::record_in(&file, root, shown_project, allow, Some(version.to_string()))
}

/// [`apply_editor_transaction`] for a save of the writer's own typing: saved
/// over the version an answer is about, the latexmkrc keeps that answer. Text
/// that arrived from elsewhere (a co-author, an agent, a merge with a change on
/// disk) is not the writer's, and must be saved with
/// [`apply_editor_transaction`] instead.
pub fn apply_writer_save(
    root: &Path, path: String, content: String, base_content: Option<String>,
) -> Result<EditorWriteResult, String> {
    let before = found_in(root).filter(|found| found.name == path && base_content.is_some());
    let result = apply_editor_transaction(root, path, content, base_content, None)?;
    if let Some(before) = before.filter(|_| !result.external_changes_merged) {
        if let Err(error) = follow_save(root, &before.version, &result.content) {
            log::warn!("could not keep the latexmkrc answer across a save: {error}");
        }
    }
    Ok(result)
}

fn follow_save(root: &Path, before: &str, saved: &str) -> Result<(), String> {
    let Some(file) = answers_file() else { return Ok(()) };
    // Another writer may have replaced the file since this save.
    let Some(after) = found_in(root).filter(|found| found.bytes == saved.as_bytes()) else {
        return Ok(());
    };
    let project_id = read_manifest_as_written(root)?.project_id;
    match answer(root, &project_id) {
        Some((allow, version)) if version == before => {
            shell_escape::record_in(&file, root, &project_id, allow, Some(after.version))
        }
        _ => Ok(()),
    }
}

/// The recent projects from before these answers: their rc file has been
/// running, so it stays allowed. The caller holds the lock on `file`.
pub(super) fn hand_over(file: &Path, roots: &[PathBuf]) -> Result<(), String> {
    let mut answers = shell_escape::load(file)?;
    for root in roots {
        let (Ok(manifest), Some(found)) = (read_manifest_as_written(root), found_in(root)) else {
            continue;
        };
        let folder = Folder::at(root);
        if answers.find(&folder, &manifest.project_id).is_none() {
            answers.record(&folder, &manifest.project_id, true, Some(found.version));
        }
    }
    shell_escape::save(file, &answers)
}

/// Allow the rc file now in `root`, as the writer's Allow would.
#[cfg(test)]
pub(crate) fn allow_latexmkrc(root: &Path) {
    let manifest = read_manifest_as_written(root).unwrap();
    let version = found_in(root).unwrap().version;
    answer_latexmkrc(root, &manifest.project_id, &version, true).unwrap();
}

#[cfg(test)]
mod tests;
