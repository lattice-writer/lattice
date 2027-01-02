use super::*;

impl OverleafBridge {
    /// May this account accept or reject suggestions, and comment?
    pub fn can_review(&self) -> bool {
        self.review.permission.is_some_and(Permission::can_write)
    }

    /// The role this window's channel named, if it has joined.
    pub(in crate::overleaf::bridge) fn joined_permission(&self) -> Option<Permission> {
        self.review.permission
    }

    fn can_suggest_live_doc(&self) -> bool {
        let cap = if self.review.capability
            != lattice_core::overleaf_rt::TrackChangesCapability::Unknown
        {
            self.review.capability
        } else {
            self.any_link()
                .and_then(|l| l.track_changes_capability.as_deref())
                .map(|s| lattice_core::overleaf_rt::TrackChangesCapability::parse(Some(s)))
                .unwrap_or(lattice_core::overleaf_rt::TrackChangesCapability::Unknown)
        };
        self.review.permission == Some(Permission::Review)
            && self.channel_live()
            && (self.review.track_changes
                || cap == lattice_core::overleaf_rt::TrackChangesCapability::Supported)
    }

    fn can_suggest_live_path(&self, path: &str, cx: &App) -> bool {
        self.can_suggest_live_doc()
            && !super::live::is_whole_file(path)
            && !self.is_unpromoted(path)
            && !self.is_agent_held(path, cx)
            && !self.documents.is_suspended(path)
            && !self.documents.is_held(path)
            && !self.documents.is_promoting(path)
            && !self.documents.shown_has_conflict_markers(path, cx)
            && !self.live_track_changes_blocked()
            && !self.ignore.is_ignored(path)
    }

    /// May the writer edit `path` here (`editorEditableForPath`)? Always,
    /// unlinked or syncing through git, which has no channel to name a role;
    /// linked, with a role that may write, or for a reviewer on live text
    /// documents when Overleaf supports Track Changes, or else for a file that
    /// is no document of the project's once Overleaf has named a role: an
    /// unknown role fails closed.
    pub fn may_edit(&self, path: &str, cx: &App) -> bool {
        if !self.collaborates() || self.can_review() {
            return true;
        }
        if self.can_suggest_live_path(path, cx) {
            return true;
        }
        self.review
            .permission
            .is_some_and(|permission| permission != Permission::Unknown)
            && self.doc_of_path(path).is_none()
    }

    /// What [`Self::may_edit`] holds back in the project at `root`.
    pub fn read_only(&self, root: &Path, cx: &App) -> ReadOnly {
        if !self.collaborates() || self.can_review() {
            return ReadOnly::No;
        }
        if self.can_suggest_live_doc() {
            let locked: Vec<PathBuf> = self
                .doc_paths()
                .filter(|(_, path)| !self.can_suggest_live_path(path, cx))
                .map(|(_, path)| root.join(path))
                .collect();
            return if locked.is_empty() {
                ReadOnly::No
            } else {
                ReadOnly::Files(locked)
            };
        }
        match self.review.permission {
            Some(permission) if permission != Permission::Unknown => {
                ReadOnly::Files(self.doc_paths().map(|(_, path)| root.join(path)).collect())
            }
            _ => ReadOnly::All,
        }
    }

    /// Typing goes out as suggestions (only tags this account's own edits
    /// with `meta.tc`; never mutates Overleaf's project-wide toggle).
    pub fn tracking(&self) -> bool {
        self.review.track_changes
            || self.review.permission == Some(Permission::Review)
            || self.sync_track_changes_active()
    }
}
