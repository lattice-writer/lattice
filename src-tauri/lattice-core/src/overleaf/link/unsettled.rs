//! Why the agreed file table differs from Overleaf's copy at a path, and
//! reading the record older versions wrote.

use super::HistoryFrom;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Why the agreed table differs from Overleaf's copy at a path (see
/// `SyncState::unsettled`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::overleaf) enum Unsettled {
    /// A document the realtime channel held, kept on its earlier merge base,
    /// a file the sync sent, which the history then names, or a path left
    /// unpulled for a held file: fetched again.
    Fetch,
    /// An edited file held for a rename on Overleaf (see `sync::renames`),
    /// with where the agreed copy stood when the hold began (`None`: there
    /// was none), so the history from there on still shows the rename.
    Held(Option<HistoryFrom>),
    /// Anything else: only a download can tell.
    Download,
}

/// `SyncState::unsettled`, read also as the bare list of paths it was before
/// it said why each differs.
pub(super) fn read_unsettled<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<BTreeMap<String, Unsettled>>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Record {
        Paths(BTreeSet<String>),
        Why(BTreeMap<String, Unsettled>),
    }
    Ok(Option::<Record>::deserialize(deserializer)?.map(|record| match record {
        Record::Paths(paths) => paths.into_iter().map(|path| (path, Unsettled::Fetch)).collect(),
        Record::Why(why) => why,
    }))
}
