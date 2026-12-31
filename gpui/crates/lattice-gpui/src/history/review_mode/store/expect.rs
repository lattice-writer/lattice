//! Which page edits were an agent's: whatever changed while its page tool
//! succeeded.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui::Context;
use lattice_core::project::{Author, Authorship};

use super::{ReviewModes, Source};
use crate::history::review_mode::diff;

/// How long after a page tool answered its edit is still on its way.
const PAGE_TAIL: Duration = Duration::from_secs(1);
/// How long a page tool may take to answer (`shell/mcp_host/documents.rs`).
const PAGE_CALL: Duration = Duration::from_secs(60);

/// A page tool call on a file.
pub(super) struct Expected {
    token: u64,
    root: PathBuf,
    path: String,
    what: Write,
    by: Author,
    until: Instant,
}

enum Write {
    /// A page tool that has not answered, with what was known of the file
    /// when it was called: the caller gets what changed since, if it succeeds.
    Call(Option<Authorship>),
    /// It succeeded before its edit arrived.
    Answered,
}

impl Expected {
    pub(super) fn is_in(&self, root: &Path) -> bool {
        self.root == root
    }

    /// Whether what `source` saw is this call's edit. What the writer typed
    /// is never anyone else's.
    fn covers(&self, source: Source) -> bool {
        matches!(self.what, Write::Answered) && matches!(source, Source::Page | Source::Disk)
    }
}

/// `before`, gone on to `now` by `by`'s writing.
fn credited(before: Option<Authorship>, base: &str, now: &str, by: Author) -> Authorship {
    let new = before.is_none() && base.is_empty();
    let mut authorship = before.unwrap_or_else(|| Authorship::new(base));
    let mut edits: Vec<_> = diff::edits_between(&authorship.seen, now)
        .into_iter()
        .map(|edit| (edit.range, edit.insert))
        .collect();
    // An empty new file is still someone's.
    if new && edits.is_empty() {
        edits.push((0..0, String::new()));
    }
    authorship.deleted = None;
    authorship.record(&edits, Some(&by), false);
    authorship
}

impl ReviewModes {
    /// `by`'s page tool is about to work on `path`. The number names the
    /// call, for [`Self::expect_ended`].
    pub fn expect(&mut self, root: &Path, path: &str, by: Author) -> u64 {
        let now = Instant::now();
        self.expected.retain(|expected| expected.until > now);
        self.sequence += 1;
        self.expected.push(Expected {
            token: self.sequence,
            root: root.to_path_buf(),
            path: path.to_string(),
            what: Write::Call(self.authorship(root, path).cloned()),
            by,
            until: now + PAGE_CALL,
        });
        self.sequence
    }

    /// The call announced as `token` answered: a failed one wrote nothing.
    pub fn expect_ended(&mut self, token: u64, wrote: bool, cx: &mut Context<Self>) {
        let Some(at) = self
            .expected
            .iter()
            .position(|expected| expected.token == token)
        else {
            return;
        };
        if !wrote {
            self.expected.remove(at);
            return;
        }
        let call = &mut self.expected[at];
        let Write::Call(before) = &mut call.what else {
            return;
        };
        let before = before.take();
        let (root, path, by) = (call.root.clone(), call.path.clone(), call.by.clone());
        let known = self.on(&root).map(|review| {
            (
                review.authors.get(&path).map(|now| now.seen.clone()),
                review.bases.get(&path).cloned().unwrap_or_default(),
            )
        });
        let Some((Some(now), base)) = known else {
            self.expected[at].what = Write::Answered;
            self.expected[at].until = Instant::now() + PAGE_TAIL;
            return;
        };
        if before.as_ref().map_or(&base, |before| &before.seen) == &now {
            self.expected[at].what = Write::Answered;
            self.expected[at].until = Instant::now() + PAGE_TAIL;
            return;
        }
        self.expected.remove(at);
        let authorship = credited(before, &base, &now, by);
        self.set_authorship(&root, &path, Some(authorship), cx);
        self.refresh(&root, &path, None, cx);
    }

    /// A page tool is at work on `path`: what appears there may be its own,
    /// so none of it is accepted as the writer's typing.
    pub(super) fn page_call(&self, root: &Path, path: &str) -> bool {
        self.expected.iter().any(|expected| {
            matches!(expected.what, Write::Call(_))
                && expected.until > Instant::now()
                && expected.root == root
                && expected.path == path
        })
    }

    pub(super) fn announced(&mut self, root: &Path, path: &str, source: Source) -> Option<Author> {
        let at = self.expected.iter().position(|expected| {
            expected.until > Instant::now()
                && expected.root == root
                && expected.path == path
                && expected.covers(source)
        })?;
        Some(self.expected.remove(at).by)
    }
}
