//! What a sync's renames and deletions mean for the engine kept for a main
//! document (`project::document_engine`). A choice moves only along a proven
//! rename, goes with a confirmed removal, and is otherwise set aside for the
//! writer to relink: the sync's own carrying of a file says where this copy
//! put it, not that Overleaf renamed it.

use super::renames::{fate, Fate, Renames};
use crate::overleaf::api::Remote;
use crate::project;
use crate::wide_event;
use reqwest::blocking::Client;
use std::collections::BTreeMap;
use std::path::Path;

/// `moved` and `deleted` are old paths this sync moved and removed here,
/// `pulled` the paths it wrote.
pub(super) fn follow(
    remote: &Remote, client: &Client, root: &Path, theirs: &BTreeMap<String, Vec<u8>>,
    renames: &Renames, moved: &[String], deleted: &[String], pulled: &[String],
) {
    let kept = |path: &str| matches!(project::document_engine(root, path), Ok(Some(_)));
    let relocate =
        |from: &str, to: &str| project::relocate_document_engines(root, from, to).map(|_| ());
    // Best effort: the files have moved, and the next build or menu says which
    // choice has no document.
    let note = |result: Result<(), String>| {
        if let Err(error) = result {
            wide_event::record("engine_relocation_error", error);
        }
    };
    for (to, from) in renames.carried.iter().filter(|(_, from)| moved.contains(*from)) {
        if !kept(from) {
            continue;
        }
        let proven = !renames.unconfirmed.contains(to)
            || matches!(fate(remote, client, theirs, from), Fate::Renamed(there) if &there == to);
        note(if proven { relocate(from, to) } else { project::detach_document_engine(root, from) });
    }
    for from in deleted.iter().filter(|from| kept(from)) {
        note(match fate(remote, client, theirs, from) {
            Fate::Renamed(to) if pulled.contains(&to) => relocate(from, &to),
            Fate::Removed => project::forget_document_engines(root, from),
            _ => project::detach_document_engine(root, from),
        });
    }
}
