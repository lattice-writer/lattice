//! What a sync records of the files `.overleafignore` leaves on Overleaf
//! (`SyncState::ignored_on_overleaf`), and what it tells the writer of them.
//!
//! Such a file is never pulled, pushed or deleted by a sync. Two things are
//! still worth saying: that a file just left out is still on Overleaf (the
//! writer may want it gone there, which only an explicit Remove from
//! Overleaf does, see `remove_ignored`), and that co-authors' files the
//! rules match are not coming down here.

use super::{OverleafSyncResult, SyncState};
use crate::overleaf::files::{disk_path, OverleafIgnore};
use crate::overleaf::review::HistoryFrom;
use std::collections::BTreeMap;
use std::path::Path;

/// Bring `state.ignored_on_overleaf` up to date, and name in `result` what
/// the writer should hear.
///
/// `agreed` is where this sync's copy of Overleaf stands in history (the
/// state's new agreed copy); `newly_ignored` the agreed table's entries the
/// rules dropped as this sync began, with their agreed hashes; `seen` the
/// files on Overleaf the rules left out of this sync's copy, when that copy
/// came from Overleaf's tree. A file just left out is vouched for from
/// `agreed` on only if Overleaf's copy was still the agreed one: a co-author's
/// edit made since the last sync was never pulled, and must keep it from
/// being removed there.
pub(super) fn record(
    root: &Path, state: &mut SyncState, result: &mut OverleafSyncResult, ignore: &OverleafIgnore,
    agreed: Option<HistoryFrom>, newly_ignored: &BTreeMap<String, String>,
    seen: Option<&BTreeMap<String, Option<String>>>,
) {
    let mut on_overleaf = std::mem::take(&mut state.ignored_on_overleaf);
    for (path, hash) in newly_ignored {
        let since = match seen.map(|seen| seen.get(path)) {
            // Gone from Overleaf already: nothing left there.
            Some(None) => continue,
            Some(Some(copy)) if copy.as_ref() == Some(hash) => agreed,
            _ => None,
        };
        on_overleaf.insert(path.clone(), since);
        result.left_on_overleaf.push(path.clone());
    }
    if let Some(seen) = seen {
        on_overleaf.retain(|path, _| seen.contains_key(path));
        for path in seen.keys() {
            on_overleaf.entry(path.clone()).or_insert(None);
        }
    }
    // A path the rules bring back rejoins sync and is no longer this list's.
    on_overleaf.retain(|path, _| ignore.is_ignored(path));
    result.left_on_overleaf.retain(|path| on_overleaf.contains_key(path));
    result.not_pulled = (on_overleaf.iter())
        .filter(|(path, since)| since.is_none() && !disk_path(root, path).exists())
        .map(|(path, _)| path.clone())
        .collect();
    state.ignored_on_overleaf = on_overleaf;
    state.ignore_rules = ignore.fingerprint().map(str::to_string);
}
