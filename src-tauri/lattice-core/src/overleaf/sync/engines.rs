//! What a sync's renames and deletions mean for the engine kept for a main
//! document (`project::document_engine`). A choice moves only along a rename
//! Overleaf's history shows, goes with a confirmed removal, and is otherwise
//! set aside for the writer to relink: neither equal text nor a name differing
//! in case says two files are one. A choice made after these steps were read
//! is set aside too, since nothing here says what became of its file.

use super::renames::{fate, still_renamed, Fate, Renames};
use crate::overleaf::api::Remote;
use crate::project::{self, EngineHold};
use reqwest::blocking::Client;
use std::collections::BTreeMap;
use std::path::Path;

enum Step {
    Move(String),
    Forget,
    Detach,
}

/// What to do with the choice of each path this sync is about to move or
/// delete, by that path.
pub(super) struct Steps(BTreeMap<String, Step>);

impl Steps {
    pub(super) fn read(
        remote: &Remote, client: &Client, root: &Path, theirs: &BTreeMap<String, Vec<u8>>,
        renames: &Renames, deleted: &[String],
    ) -> Result<Self, String> {
        // Weighed at every sync, so no version in between goes unread.
        project::drop_document_renames(root, |from, to| {
            theirs.contains_key(from)
                || !theirs.contains_key(to)
                || !still_renamed(remote, client, from, to)
        })?;
        let mut steps = BTreeMap::new();
        for (to, from) in &renames.carried {
            // Only a name differing in case was carried without the history.
            let proven = to.to_lowercase() != from.to_lowercase()
                || (project::document_engine(root, from)?.is_some()
                    && matches!(fate(remote, client, theirs, from), Fate::Renamed(there) if &there == to));
            steps.insert(from.clone(), if proven { Step::Move(to.clone()) } else { Step::Detach });
        }
        for from in deleted {
            if project::document_engine(root, from)?.is_none() {
                continue;
            }
            // The new name may have arrived in an earlier sync than this.
            let step = match fate(remote, client, theirs, from) {
                Fate::Renamed(to) => Step::Move(to),
                Fate::Removed => Step::Forget,
                // An earlier sync may have seen the rename and left the file.
                Fate::Unknown => match project::noted_document_rename(root, from) {
                    Some(to) => Step::Move(to),
                    None => Step::Detach,
                },
            };
            steps.insert(from.clone(), step);
        }
        Ok(Self(steps))
    }

    /// Run `change`, which moves or deletes `path`, with its choice following
    /// what it did to the file.
    pub(super) fn with(
        &self, root: &Path, path: &str, change: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let mut engines: EngineHold = project::hold_document_engines(root)?;
        match self.0.get(path).unwrap_or(&Step::Detach) {
            Step::Move(to) => engines.relocate(path, to)?,
            Step::Forget => engines.forget(path)?,
            Step::Detach => engines.detach(path)?,
        }
        if let Err(error) = change() {
            if let Err(undo) = engines.restore() {
                log::warn!("could not put the engine choices back: {undo}");
            }
            return Err(error);
        }
        engines.commit();
        Ok(())
    }

    /// The sync leaves `path` here, edited since it was read: keep the rename
    /// Overleaf showed for the sync that does delete it.
    pub(super) fn defer(&self, root: &Path, path: &str) -> Result<(), String> {
        match self.0.get(path) {
            Some(Step::Move(to)) => project::note_document_rename(root, path, to),
            _ => Ok(()),
        }
    }
}
