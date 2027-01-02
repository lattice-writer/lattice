//! How a linked project's files travel to and from Overleaf: its web API, or
//! its git bridge (`overleaf::git_sync`). The choice is stored with the
//! link, beside the REST sync's own table, which a git sync leaves alone.

use super::{load_state, save_state};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub(super) const GIT_SYNC_NO_LIVE: &str =
    "This project syncs through git, which has no live editing. Switch back to Overleaf sync in Settings → Overleaf to edit live.";

/// How a linked project's files travel to and from Overleaf.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncVia {
    /// Overleaf's web API: the sync that diffs, merges and uploads, with
    /// live editing.
    #[default]
    Rest,
    /// Overleaf's git bridge: the project's own repository is fetched,
    /// merged and pushed, and every commit is the writer's.
    Git,
}

impl SyncVia {
    pub(super) fn is_rest(&self) -> bool {
        *self == SyncVia::Rest
    }
}

/// How this project's files travel. A folder with no link is `Rest`: there is
/// nothing for git to sync it with.
pub fn sync_via(root: &Path) -> SyncVia {
    load_state(root).map_or(SyncVia::Rest, |state| state.sync_via)
}

/// Switch how this project's files travel, keeping the link and everything
/// the REST sync recorded either way.
pub fn set_sync_via(root: &Path, via: SyncVia) -> Result<(), String> {
    super::with_state_lock(root, || {
        let mut state = load_state(root)?;
        if via == SyncVia::Git && state.sync_track_changes {
            return Err("Turn off Overleaf Review sync before switching to git sync.".to_string());
        }
        if state.sync_via == via {
            return Ok(());
        }
        state.sync_via = via;
        save_state(root, &state)?;
        if via == SyncVia::Rest {
            // What a git sync fetched no longer describes this project's history.
            crate::git::bridge::forget(root);
        }
        Ok(())
    })
}
