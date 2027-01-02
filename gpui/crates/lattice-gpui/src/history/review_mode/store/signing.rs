//! Whose each part of a file read from disk is, by the signed writes of it.

use lattice_core::{
    project::Author,
    signed_writes::{self, Signed},
};

use super::editor_text;
use crate::history::review_mode::diff;

/// The texts `seen` went through to become `text`, each with who made it so,
/// or none where no signed write accounts for it.
///
/// A write that follows on from what was seen is taken whole. Where another
/// program wrote first, or unsaved typing is merged in, the write's own edits
/// are carried over by where they are, never by what they say: what it changed
/// inside someone else's difference is left to nobody.
pub(super) fn steps(seen: &str, text: &str, writes: &[Signed]) -> Vec<(String, Option<Author>)> {
    let held = |side: &Option<String>| {
        side.as_deref()
            .map_or_else(String::new, |s| editor_text(s).into_owned())
    };
    let mut cursor = seen.to_string();
    let mut steps = Vec::new();
    for write in writes {
        let (before, after) = (held(&write.before), held(&write.after));
        let next = if before == cursor {
            after
        } else if cursor == text {
            break;
        } else {
            let ahead = diff::hunks(&cursor, &before);
            let own: Vec<_> = diff::edits_between(&before, &after)
                .into_iter()
                .filter(|edit| {
                    !ahead
                        .iter()
                        .any(|hunk| edit.range.start <= hunk.to && edit.range.end >= hunk.from)
                })
                .collect();
            diff::advanced_base(&cursor, &ahead, &own).0
        };
        if next != cursor {
            cursor = next;
            steps.push((cursor.clone(), Some(write.by.clone())));
        }
    }
    if cursor != text {
        steps.push((text.to_string(), None));
    }
    steps
}

/// The signed writes of `path` in `root` that a read begun at `mark` saw, or
/// that left it holding `text`.
pub(super) fn taken(root: &std::path::Path, path: &str, text: &str, mark: u64) -> Vec<Signed> {
    signed_writes::take(&root.join(path), mark, |write| {
        write.after.as_deref().map(editor_text).as_deref() == Some(text)
    })
}
