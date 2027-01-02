use super::*;

#[derive(Default)]
pub(in crate::overleaf) struct WholeFiles {
    /// Shown in the window's editor now.
    pub(super) editing: BTreeSet<String>,
    /// Shown, with an edit the page has not committed yet (a deck's
    /// pending inspector change): held even from a flush.
    pub(super) drafts: BTreeSet<String>,
    /// Saved since they last went up.
    pub(super) deferred: BTreeSet<String>,
    /// Held ones the running sync carries up, as they read when it began.
    pub(super) carrying: BTreeSet<String>,
    /// Left: flushed once their writes settle.
    pub(super) boundary: BTreeSet<String>,
    /// Every held one goes with the next flush (⌘S, the window's blur).
    pub(super) flush_all: bool,
    pub(super) boundary_task: Option<Task<()>>,
    /// The probe before a push.
    pub(super) probe_task: Option<Task<()>>,
    /// The held files that probe is out for, unless saved again meanwhile.
    pub(super) probing: BTreeSet<String>,
    pub(super) idle_task: Option<Task<()>>,
}

impl WholeFiles {
    pub(in crate::overleaf::bridge) fn stop_timers(&mut self) {
        self.boundary_task = None;
        self.probe_task = None;
        self.probing.clear();
        self.idle_task = None;
        self.boundary.clear();
        self.flush_all = false;
    }

    pub(in crate::overleaf::bridge) fn has_boundary(&self) -> bool {
        !self.boundary.is_empty()
    }

    pub(in crate::overleaf::bridge) fn boundary_armed(&self) -> bool {
        self.boundary_task.is_some()
    }

    /// A sync starts without `live`: the held files it carries.
    pub(in crate::overleaf::bridge) fn sync_started(&mut self, live: &BTreeSet<String>) {
        self.carrying = self.deferred.difference(live).cloned().collect();
    }

    /// The sync ended: when it went through, what it carried is up, unless
    /// saved again meanwhile.
    pub(in crate::overleaf::bridge) fn synced(&mut self, succeeded: bool) {
        let carried = std::mem::take(&mut self.carrying);
        if succeeded {
            self.deferred.retain(|path| !carried.contains(path));
        }
    }

    /// The probe answered: when it found nothing to send, what it was out
    /// for is up, unless saved again meanwhile.
    pub(super) fn probe_ended(&mut self, unchanged: bool) {
        let probed = std::mem::take(&mut self.probing);
        if unchanged {
            self.deferred.retain(|path| !probed.contains(path));
        }
    }

    /// `path` was saved: it waits to go up.
    pub(super) fn saved(&mut self, path: &str) {
        self.carrying.remove(path);
        self.probing.remove(path);
        self.deferred.insert(path.to_string());
    }
}
