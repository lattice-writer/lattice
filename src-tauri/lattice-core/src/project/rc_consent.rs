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

/// What one latexmk run does about the project's rc file, decided from one
/// read of its bytes, so that the command, the engine choice and the messages
/// of that run cannot disagree.
pub(crate) enum ProjectRc {
    Absent,
    /// The allowed bytes, copied outside every project: what latexmk reads,
    /// so that a write between the check and the run changes nothing.
    Run(Snapshot),
    LeftOut(Refusal),
    /// Allowed, and the copy could not be made.
    Uncopied {
        file: &'static str,
        error: String,
    },
}

/// One run's own copy, `latexmkrc-approved/<run>/<name>` (`latex::rc_failure`
/// reads that shape). It goes when this is dropped, so this is kept until
/// latexmk has ended.
pub(crate) struct Snapshot(PathBuf);

impl std::ops::Deref for Snapshot {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        if let Some(run) = self.0.parent() {
            let _ = fs::remove_dir(run);
        }
    }
}

impl ProjectRc {
    pub fn runs(&self) -> bool {
        matches!(self, Self::Run(_))
    }
}

/// The rc file a run in `folder` may read, `root` being the project's folder.
/// `folder` is `root` or a copy of it, whose rc runs only where its bytes are
/// the ones allowed for the project.
pub(crate) fn project_rc(root: &Path, folder: &Path) -> ProjectRc {
    let Some(found) = found_in(folder) else { return ProjectRc::Absent };
    let answered = read_manifest_as_written(root)
        .ok()
        .and_then(|manifest| answer(root, &manifest.project_id))
        .filter(|(_, version)| *version == found.version);
    let Some((true, _)) = answered else {
        let unanswered = answered.is_none();
        return ProjectRc::LeftOut(Refusal {
            file: found.name,
            version: found.version,
            unanswered,
        });
    };
    let Some(file) = answers_file() else { return ProjectRc::Absent };
    let run = file.with_file_name(SNAPSHOTS).join(uuid::Uuid::new_v4().to_string());
    let snapshot = Snapshot(run.join(found.name));
    match fs::create_dir_all(&run).and_then(|()| fs::write(&*snapshot, &found.bytes)) {
        Ok(()) => ProjectRc::Run(snapshot),
        Err(error) => ProjectRc::Uncopied { file: found.name, error: error.to_string() },
    }
}

/// A project rc file that a build leaves out.
pub(crate) struct Refusal {
    pub file: &'static str,
    /// Names these bytes to [`answer_latexmkrc`].
    pub version: String,
    /// Nobody has answered about these bytes on this computer.
    pub unanswered: bool,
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
    let (result, follow) = save_typed(root, path, content, base_content)?;
    if let Some(follow) = follow {
        if let Err(error) = follow.apply(root) {
            log::warn!("could not keep the latexmkrc answer across a save: {error}");
        }
    }
    Ok(result)
}

/// A save of the rc file whose answer, if there is one, is to move from the
/// bytes it replaced to the bytes it wrote.
struct Follow {
    project_id: String,
    before: String,
    after: String,
}

impl Follow {
    /// Compared and replaced under one lock: an answer given since the save
    /// was written is about other bytes, or stands.
    fn apply(self, root: &Path) -> Result<(), String> {
        let Some(file) = answers_file() else { return Ok(()) };
        shell_escape::follow_content(&file, root, &self.project_id, &self.before, self.after)
    }
}

/// The writing half of [`apply_writer_save`].
fn save_typed(
    root: &Path, path: String, content: String, base_content: Option<String>,
) -> Result<(EditorWriteResult, Option<Follow>), String> {
    // Unmerged, the transaction replaces exactly `base_content`, in its own
    // line breaks or the file's CRLF ones.
    let replaced = base_content.as_deref().filter(|_| NAMES.contains(&path.as_str()));
    let replaced = replaced.and_then(|base| {
        let found = found_in(root).filter(|found| found.name == path)?;
        let same =
            found.bytes == base.as_bytes() || found.bytes == base.replace('\n', "\r\n").as_bytes();
        let project_id = read_manifest_as_written(root).ok()?.project_id;
        same.then_some((project_id, found.version))
    });
    let result = apply_editor_transaction(root, path, content, base_content, None)?;
    let follow =
        replaced.filter(|_| !result.external_changes_merged).map(|(project_id, before)| Follow {
            project_id,
            before,
            after: sha256_hex(&result.content),
        });
    Ok((result, follow))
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
