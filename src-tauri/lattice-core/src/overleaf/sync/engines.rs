//! What a sync's renames and deletions mean for the engine kept for a main
//! document (`project::document_engine`). A choice moves only along a rename
//! Overleaf's history shows, goes with a confirmed removal, and is otherwise
//! set aside for the writer to relink: neither equal text nor a name differing
//! in case says two files are one.

use super::renames::{fate, Fate, Renames};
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
        let mut steps = BTreeMap::new();
        for (to, from) in &renames.carried {
            if project::document_engine(root, from)?.is_none() {
                continue;
            }
            // Only a name differing in case was carried without the history.
            let proven = to.to_lowercase() != from.to_lowercase()
                || matches!(fate(remote, client, theirs, from), Fate::Renamed(there) if &there == to);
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
                Fate::Unknown => Step::Detach,
            };
            steps.insert(from.clone(), step);
        }
        Ok(Self(steps))
    }

    /// Run `change`, which moves or deletes `path`, with its choice: both
    /// happen or neither does.
    pub(super) fn with(
        &self, root: &Path, path: &str, change: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let Some(step) = self.0.get(path) else { return change() };
        let mut engines: EngineHold = project::hold_document_engines(root)?;
        match step {
            Step::Move(to) => engines.relocate(path, to)?,
            Step::Forget => engines.forget(path)?,
            Step::Detach => engines.detach(path)?,
        }
        change().inspect_err(|_| {
            if let Err(error) = engines.restore() {
                log::warn!("could not put the engine choices back: {error}");
            }
        })
    }
}
