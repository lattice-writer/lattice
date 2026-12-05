//! The writer's `.overleafignore` in this window (LATA-171): what the tree's
//! Don't sync to Overleaf writes, what keeps a document off the live
//! channel, and what is said once it changes. lattice-core keeps every
//! excluded path out of both sides of a sync (`overleafignore.rs`); here
//! the rules are read again whenever the file changes, from the menu, the
//! agent or by hand, and:
//!
//! - the tree is told, to badge what no longer syncs;
//! - a document the rules now leave out leaves the live channel;
//! - a pattern that leaves out a file the build reads is warned about,
//!   since Overleaf's compile would quietly break without it;
//! - after a sync, what was just left out but is still on Overleaf is named
//!   with an explicit Remove from Overleaf, which lattice-core refuses for a
//!   file a co-author changed (`remove_ignored`). Nothing is ever removed
//!   there on its own.

use std::path::{Path, PathBuf};

use gpui::{AppContext as _, Context};
use lattice_core::overleaf::{self, OverleafIgnore, RemoteDelete};
use lattice_i18n::t;
use lattice_ui::components::ToastLevel;

use super::{OverleafBridge, OverleafBridgeEvent};
use crate::notices::{self, Notice, NoticeAction};
use crate::overleaf::{outcome::summarize_paths, sync};

impl OverleafBridge {
    /// The project's `.overleafignore` while it is linked; `None` when it
    /// isn't, where the rules mean nothing.
    pub fn overleaf_ignore(&self) -> Option<&OverleafIgnore> {
        self.any_link().map(|_| &self.ignore)
    }

    /// Read the rules again; when they changed, tell the tree, let a
    /// document they leave out go from the live channel, and check them
    /// against the files the build reads.
    pub(super) fn read_rules(&mut self, cx: &mut Context<Self>) {
        let ignore = self
            .root
            .as_deref()
            .map(OverleafIgnore::of)
            .unwrap_or_default();
        if ignore == self.ignore {
            return;
        }
        self.ignore = ignore;
        cx.emit(OverleafBridgeEvent::RulesChanged);
        self.reconsider_live(cx);
        self.check_build_files(cx);
    }

    /// Warn when the rules leave out a file Overleaf's build reads (its main
    /// document, an \input, a figure, the bibliography). Said once for each
    /// set of such files, not on every change to the rules nor on every
    /// open: the set last warned about is kept with the link's state, and
    /// only a different set, or the same one after it cleared, is said
    /// again. Also checked once the link is read, since an unlinked project
    /// has nothing to warn about.
    pub(super) fn check_build_files(&mut self, cx: &mut Context<Self>) {
        let (Some(root), Some(_)) = (self.root.clone(), self.any_link()) else {
            return;
        };
        let (ignore, checked) = (self.ignore.clone(), self.ignore.clone());
        let read_root = root.clone();
        let task = cx.background_spawn(async move {
            let left_out = overleaf::build_files_left_out(&read_root, &ignore);
            (left_out, overleaf::warned_build_files(&read_root))
        });
        cx.spawn(async move |this, cx| {
            let (left_out, warned) = task.await;
            this.update(cx, |this, cx| {
                // Rules read again since are the newer check's to report.
                if !this.is_current(&root) || this.ignore != checked {
                    return;
                }
                let said = left_out == this.warned_build_files || left_out == warned;
                this.warned_build_files = left_out.clone();
                if left_out != warned {
                    let record = (root.clone(), left_out.clone());
                    cx.background_spawn(async move {
                        if let Err(error) = overleaf::record_warned_build_files(&record.0, &record.1)
                        {
                            log::warn!("could not record the build files warned about: {error}");
                        }
                    })
                    .detach();
                }
                if said || left_out.is_empty() {
                    return;
                }
                let files = summarize_paths(&left_out);
                let message = t!(
                    "{files} is used to build the paper, but .overleafignore keeps it off Overleaf, so Overleaf's compile won't find it.",
                    files = &files
                );
                notices::show(Notice::new(ToastLevel::Warning, message), cx);
            })
            .ok();
        })
        .detach();
    }

    /// Don't sync `path` (a folder with `folder`) to Overleaf, or with
    /// `sync` sync it again: the tree's menu. Writes `.overleafignore`; the
    /// next sync, which live mode starts on its own, does the rest.
    pub fn set_synced(&mut self, path: &str, folder: bool, sync: bool, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let written = if sync {
            overleaf::include_in_overleaf(&root, path, folder)
        } else {
            overleaf::exclude_from_overleaf(&root, path, folder)
        };
        match written {
            Ok(()) => self.read_rules(cx),
            Err(error) => notices::error(t!("Could not update .overleafignore"), error, cx),
        }
    }

    /// After a sync: name the files it just left out that Overleaf still
    /// has, with Remove from Overleaf.
    pub(super) fn report_left_on_overleaf(
        &mut self,
        root: &Path,
        left: &[String],
        cx: &mut Context<Self>,
    ) {
        if left.is_empty() {
            return;
        }
        let names = summarize_paths(left);
        let message = t!(
            "{names} no longer syncs. Overleaf still has a copy.",
            names = &names
        );
        let this = cx.entity().downgrade();
        let (root, left) = (root.to_path_buf(), left.to_vec());
        let action = NoticeAction::new(t!("Remove from Overleaf"), move |_, cx| {
            this.update(cx, |this, cx| this.remove_left(root.clone(), &left, cx))
                .ok();
        });
        notices::show(Notice::new(ToastLevel::Info, message).action(action), cx);
    }

    /// What to remove for `left`: each file, or the outermost folder above
    /// it the rules leave out as a whole, when Overleaf has that folder.
    fn removal_targets(&self, left: &[String]) -> Vec<String> {
        let mut targets: Vec<String> = left
            .iter()
            .map(|path| {
                let mut folders = Vec::new();
                let mut at = path.as_str();
                while let Some((folder, _)) = at.rsplit_once('/') {
                    folders.push(folder);
                    at = folder;
                }
                (folders.into_iter().rev())
                    .find(|folder| {
                        self.ignore.matches(folder, true)
                            && self.entities.contains_key(*folder)
                            && self.all_left_out_under(folder)
                    })
                    .unwrap_or(path)
                    .to_string()
            })
            .collect();
        targets.sort();
        targets.dedup();
        targets
    }

    /// Whether every file Overleaf has under `folder` is one the rules
    /// leave out: a `!` pattern may bring one back, which removing the
    /// folder there would take too.
    fn all_left_out_under(&self, folder: &str) -> bool {
        let prefix = format!("{folder}/");
        self.entities
            .iter()
            .filter(|(path, (_, kind))| path.starts_with(&prefix) && kind != "folder")
            .all(|(path, _)| self.ignore.is_ignored(path))
    }

    /// Remove from Overleaf what a sync left there after the rules left it
    /// out. lattice-core reads Overleaf's history first and keeps anything
    /// a co-author touched since the last agreed copy.
    pub fn remove_left(&mut self, root: PathBuf, left: &[String], cx: &mut Context<Self>) {
        if !self.is_current(&root) {
            return;
        }
        let mut known = Vec::new();
        let mut unknown = Vec::new();
        for target in self.removal_targets(left) {
            match self.entity(&target) {
                Some((id, kind)) => known.push((target, id.clone(), kind.clone())),
                None => unknown.push(target),
            }
        }
        if !unknown.is_empty() {
            let names = summarize_paths(&unknown);
            notices::show(
                Notice::new(
                    ToastLevel::Info,
                    t!(
                        "Lattice needs its live connection to Overleaf to remove {names}. Try again once it's connected.",
                        names = &names
                    ),
                ),
                cx,
            );
        }
        if known.is_empty() {
            return;
        }
        let run_root = root.clone();
        let task = cx.background_spawn(async move {
            let mut outcomes = Vec::new();
            for (path, id, kind) in known {
                let (outcome, expired) = sync::remove_ignored(&run_root, &path, &kind, &id);
                let failed = outcome.is_err();
                outcomes.push((path, outcome, expired));
                if failed {
                    break;
                }
            }
            outcomes
        });
        cx.spawn(async move |this, cx| {
            let outcomes = task.await;
            this.update(cx, |this, cx| {
                if !this.is_current(&root) {
                    return;
                }
                let (mut removed, mut kept) = (Vec::new(), Vec::new());
                for (path, outcome, expired) in outcomes {
                    if expired {
                        crate::overleaf::session_changed(cx);
                    }
                    match outcome {
                        Ok(RemoteDelete::Deleted) => removed.push(path),
                        Ok(_) => kept.push(path),
                        Err(error) => notices::error(
                            t!("Could not remove {0} from Overleaf", &path),
                            error,
                            cx,
                        ),
                    }
                }
                if !kept.is_empty() {
                    let names = summarize_paths(&kept);
                    let message = t!(
                        "{names} changed on Overleaf since it was last synced here, so it stays there. Only a copy this Mac last agreed on is removed.",
                        names = &names
                    );
                    notices::show(Notice::new(ToastLevel::Warning, message), cx);
                }
                if !removed.is_empty() {
                    let names = summarize_paths(&removed);
                    let message = t!(
                        "Removed {names} from Overleaf. The copy here stays.",
                        names = &names
                    );
                    notices::show(Notice::new(ToastLevel::Success, message), cx);
                }
            })
            .ok();
        })
        .detach();
    }
}
