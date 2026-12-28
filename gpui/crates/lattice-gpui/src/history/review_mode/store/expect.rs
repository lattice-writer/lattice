//! Which writes were an MCP client's: one that names its text is recognised
//! as it lands on disk, and a page tool's is whatever changed while it
//! succeeded.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui::Context;
use lattice_core::project::{Author, Authorship};

use super::{ReviewModes, Source, editor_text};
use crate::history::review_mode::diff;

/// How long a write an MCP client announced is waited for.
const EXPECTED_FOR: Duration = Duration::from_secs(10);
/// How long after a page tool answered its edit is still on its way.
const PAGE_TAIL: Duration = Duration::from_secs(1);
/// How long a page tool may take to answer (`shell/mcp_host/documents.rs`).
const PAGE_CALL: Duration = Duration::from_secs(60);

/// What an edit took out and put in, wherever in the text it was.
type Delta = Vec<(String, String)>;

fn delta(before: &str, after: &str) -> Delta {
    diff::edits_between(before, after)
        .into_iter()
        .map(|edit| (before[edit.range].to_string(), edit.insert))
        .collect()
}

/// A write an MCP client is about to make.
pub(super) struct Expected {
    token: u64,
    root: PathBuf,
    path: String,
    what: Write,
    by: String,
    until: Instant,
}

enum Write {
    /// The client named the text.
    Text(String, Delta),
    /// A page tool that has not answered, with what was known of the file
    /// when it was called: the client gets what changed since, if it succeeds.
    Call(Option<Authorship>),
    /// It succeeded before its edit arrived.
    Answered,
}

impl Expected {
    pub(super) fn is_in(&self, root: &Path) -> bool {
        self.root == root
    }

    /// Whether what `source` saw, `seen` made `text`, is this write. What the
    /// writer typed is never anyone else's.
    fn covers(&self, seen: &str, text: &str, source: Source) -> bool {
        match (&self.what, source) {
            (Write::Answered, Source::Page | Source::Disk) => true,
            // Merged with unsaved typing, the text differs but the edit does
            // not.
            (Write::Text(after, edit), Source::Disk) => after == text || *edit == delta(seen, text),
            _ => false,
        }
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
    /// An MCP client named `by` is about to write `path`, as `text` if it
    /// says. The number names the announcement, for [`Self::expect_ended`].
    pub fn expect(&mut self, root: &Path, path: &str, text: Option<&str>, by: &str) -> u64 {
        let now = Instant::now();
        self.expected.retain(|expected| expected.until > now);
        self.sequence += 1;
        let seen = self
            .on(root)
            .and_then(|review| {
                let known = review.authors.get(path).map(|authors| &authors.seen);
                known.or_else(|| review.bases.get(path))
            })
            .map_or("", String::as_str);
        let (what, lasts) = match text.map(editor_text) {
            Some(text) => {
                let edit = delta(seen, &text);
                // A write that changes nothing is nobody's.
                if edit.is_empty() {
                    return self.sequence;
                }
                (Write::Text(text, edit), EXPECTED_FOR)
            }
            None => (Write::Call(self.authorship(root, path).cloned()), PAGE_CALL),
        };
        self.expected.push(Expected {
            token: self.sequence,
            root: root.to_path_buf(),
            path: path.to_string(),
            what,
            by: by.to_string(),
            until: now + lasts,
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
        let authorship = credited(before, &base, &now, Author::Client(by));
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

    pub(super) fn announced(
        &mut self,
        root: &Path,
        path: &str,
        seen: &str,
        text: &str,
        source: Source,
    ) -> Option<Author> {
        let at = self.expected.iter().position(|expected| {
            expected.until > Instant::now()
                && expected.root == root
                && expected.path == path
                && expected.covers(seen, text, source)
        })?;
        Some(Author::Client(self.expected.remove(at).by))
    }
}
