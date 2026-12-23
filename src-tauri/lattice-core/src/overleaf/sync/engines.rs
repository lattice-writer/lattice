//! What a sync's renames and deletions mean for the engine kept for a main
//! document (`project::document_engine`). A choice moves only along a rename
//! Overleaf's history shows, goes with a confirmed removal, and is otherwise
//! set aside for the writer to relink: neither equal text nor a name differing
//! in case says two files are one. A choice made after these steps were read
//! is set aside too, since nothing here says what became of its file.

use super::renames::{fate, stale_renames, Fate, Renames};
use crate::overleaf::api::Remote;
use crate::project::{self, EngineHold};
use crate::util::sha256_hex;
use reqwest::blocking::Client;
use std::collections::BTreeMap;
use std::path::Path;

enum Step {
    /// The choice follows its file to `to`. `copy` is set when this change
    /// does not itself move the file there: the digest it must have, and the
    /// note on the choice naming `to` must still stand, for one deleted here
    /// and created again is not that file, even with the same text.
    Move {
        to: String,
        copy: Option<String>,
    },
    Forget,
    Detach,
}

/// What to do with the choice of each path this sync is about to move or
/// delete, by that path.
pub(super) struct Steps(BTreeMap<String, Step>);

impl Steps {
    pub(super) fn read(
        remote: &Remote, client: &Client, root: &Path, theirs: &BTreeMap<String, Vec<u8>>,
        renames: &Renames, deleted: &[String], known: Option<i64>,
    ) -> Result<Self, String> {
        // Weighed at every sync, so no version in between goes unread. The
        // history is read between the two locks, not under one.
        let noted = project::noted_document_renames(root)?;
        if !noted.is_empty() {
            let stale = stale_renames(remote, client, theirs, noted, known);
            project::drop_document_renames(root, &stale)?;
        }
        let mut steps = BTreeMap::new();
        for (to, from) in &renames.carried {
            // Only a name differing in case was carried without the history.
            let proven = to.to_lowercase() != from.to_lowercase()
                || (project::document_engine(root, from)?.is_some()
                    && matches!(fate(remote, client, theirs, from, known), Fate::Renamed(there) if &there == to));
            let moved = Step::Move { to: to.clone(), copy: None };
            steps.insert(from.clone(), if proven { moved } else { Step::Detach });
        }
        for from in deleted {
            if project::document_engine(root, from)?.is_none() {
                continue;
            }
            // The new name may have arrived in an earlier sync than this.
            let step = match fate(remote, client, theirs, from, known) {
                Fate::Renamed(to) => elsewhere(root, theirs, from, to)?,
                Fate::Removed => Step::Forget,
                // An earlier sync may have seen the rename and left the file.
                Fate::Unknown => match project::noted_document_rename(root, from) {
                    Some(to) => elsewhere(root, theirs, from, to)?,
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
            Step::Move { to, copy }
                if copy.as_ref().is_none_or(|copy| {
                    engines.noted(path).as_deref() == Some(to) && holds(root, to, copy)
                }) =>
            {
                engines.relocate(path, to)?
            }
            Step::Forget => engines.forget(path)?,
            Step::Move { .. } | Step::Detach => engines.detach(path)?,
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
}

/// The step for `from`, which Overleaf has at `to` and this sync deletes
/// here. Noted on the choice as it is read: moving or deleting `to` in the app
/// meanwhile voids the note, and a sync that leaves `from`, edited since it was
/// read, finds it next time.
fn elsewhere(
    root: &Path, theirs: &BTreeMap<String, Vec<u8>>, from: &str, to: String,
) -> Result<Step, String> {
    let Some(copy) = theirs.get(&to).map(sha256_hex) else { return Ok(Step::Detach) };
    project::note_document_rename(root, from, &to)?;
    Ok(Step::Move { to, copy: Some(copy) })
}

fn holds(root: &Path, path: &str, digest: &str) -> bool {
    project::safe_path(root, path)
        .is_ok_and(|path| std::fs::read(path).is_ok_and(|bytes| sha256_hex(bytes) == digest))
}

#[cfg(test)]
mod tests {
    use super::{elsewhere, Steps};
    use crate::project::{self, document_engine, set_document_engine};
    use crate::test_support::TempDir;
    use std::collections::BTreeMap;

    /// The approved engine plan: a choice follows only a rename that can be
    /// confirmed, and another file at the new name is not the renamed one.
    #[test]
    fn a_choice_follows_only_to_the_copy_overleaf_holds() {
        const COPY: &str = "\\documentclass{article}\n";
        for (there, moves) in [(COPY, true), ("\\documentclass{book}\n", false)] {
            let root = TempDir::new("engine-rename-copy");
            project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
            root.write("old.tex", COPY);
            root.write("new.tex", there);
            set_document_engine(&root, "old.tex", Some("xelatex")).unwrap();
            let theirs = BTreeMap::from([("new.tex".to_string(), COPY.as_bytes().to_vec())]);
            let step = elsewhere(&root, &theirs, "old.tex", "new.tex".into()).unwrap();
            let steps = Steps(BTreeMap::from([("old.tex".to_string(), step)]));
            let delete = || std::fs::remove_file(root.join("old.tex")).map_err(|e| e.to_string());
            steps.with(&root, "old.tex", delete).unwrap();
            let chosen = document_engine(&root, "new.tex").unwrap();
            assert_eq!(chosen.as_deref(), moves.then_some("xelatex"), "{there}");
        }
    }

    /// The approved engine plan never guesses by content, so a file made
    /// again at the new name, between the sync reading its steps and deleting
    /// the old one, is not the renamed one.
    #[test]
    fn a_replacement_made_after_the_steps_were_read_gets_no_choice() {
        const COPY: &str = "\\documentclass{article}\n";
        let root = TempDir::new("engine-rename-replaced");
        project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
        root.write("old.tex", COPY);
        root.write("new.tex", COPY);
        set_document_engine(&root, "old.tex", Some("xelatex")).unwrap();
        let theirs = BTreeMap::from([("new.tex".to_string(), COPY.as_bytes().to_vec())]);
        let step = elsewhere(&root, &theirs, "old.tex", "new.tex".into()).unwrap();
        let steps = Steps(BTreeMap::from([("old.tex".to_string(), step)]));
        project::delete_entry(&root, "new.tex").unwrap();
        root.write("new.tex", COPY);
        let delete = || std::fs::remove_file(root.join("old.tex")).map_err(|e| e.to_string());
        steps.with(&root, "old.tex", delete).unwrap();
        assert_eq!(document_engine(&root, "new.tex").unwrap(), None);
        let kept = project::unmatched_document_engines(&root).unwrap();
        assert_eq!(kept.iter().map(|kept| &kept.document).collect::<Vec<_>>(), ["old.tex"]);
    }

    /// The approved engine plan never guesses by content: once the renamed
    /// copy is deleted or moved here, a file made at its path is not it.
    #[test]
    fn a_noted_rename_ends_with_the_copy_it_named() {
        const COPY: &str = "\\documentclass{article}\n";
        for gone in ["delete", "move"] {
            let root = TempDir::new("engine-rename-note");
            project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
            root.write("old.tex", COPY);
            root.write("new.tex", COPY);
            set_document_engine(&root, "old.tex", Some("xelatex")).unwrap();
            project::note_document_rename(&root, "old.tex", "new.tex").unwrap();
            match gone {
                "delete" => project::delete_entry(&root, "new.tex").unwrap(),
                _ => {
                    project::rename_entry(&root, "new.tex", "kept.tex").unwrap();
                }
            }
            root.write("new.tex", COPY);
            assert_eq!(project::noted_document_rename(&root, "old.tex"), None, "{gone}");
        }
    }
}
