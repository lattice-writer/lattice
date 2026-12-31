//! Whose each part of a file read from disk is, by the signed writes of it.

use lattice_core::{
    project::Author,
    signed_writes::{self, Signed},
};

use super::editor_text;
use crate::history::review_mode::diff;

/// What an edit took out and put in, wherever in the text it was.
fn delta(before: &str, after: &str) -> Vec<(String, String)> {
    diff::edits_between(before, after)
        .into_iter()
        .map(|edit| (before[edit.range].to_string(), edit.insert))
        .collect()
}

/// The texts `seen` went through to become `text`, each with who made it so,
/// or none where no signed write accounts for it.
///
/// Writes that follow one another from `seen` are taken whole. Where another
/// program wrote in between, or `seen` holds unsaved typing, a write gets the
/// edits that are its own.
pub(super) fn steps(seen: &str, text: &str, writes: &[Signed]) -> Vec<(String, Option<Author>)> {
    let held = |side: &Option<String>| side.as_deref().map_or_else(String::new, editor_text);
    let writes: Vec<(String, String, &Author)> = writes
        .iter()
        .map(|write| (held(&write.before), held(&write.after), &write.by))
        .collect();
    let mut cursor = seen.to_string();
    let mut chained = 0;
    while writes
        .get(chained)
        .is_some_and(|(before, ..)| *before == cursor)
    {
        cursor = writes[chained].1.clone();
        chained += 1;
    }
    // A write made after the file was read does not carry it past `text`.
    if let Some(last) = writes[..chained]
        .iter()
        .rposition(|(_, after, _)| after == text)
    {
        chained = last + 1;
    }
    let mut steps: Vec<(String, Option<Author>)> = writes[..chained]
        .iter()
        .map(|(_, after, by)| (after.clone(), Some((*by).clone())))
        .collect();
    cursor = steps
        .last()
        .map_or_else(|| seen.to_string(), |(after, _)| after.clone());
    for (before, after, by) in &writes[chained..] {
        if cursor == text {
            break;
        }
        let mut own = delta(before, after);
        let made: Vec<_> = diff::edits_between(&cursor, text)
            .into_iter()
            .filter(|edit| {
                let found = own.iter().position(|(removed, inserted)| {
                    *removed == cursor[edit.range.clone()] && *inserted == edit.insert
                });
                found.map(|at| own.swap_remove(at)).is_some()
            })
            .collect();
        if made.is_empty() {
            continue;
        }
        for edit in made.into_iter().rev() {
            cursor.replace_range(edit.range, &edit.insert);
        }
        steps.push((cursor.clone(), Some((*by).clone())));
    }
    if steps.last().map_or(seen, |(last, _)| last) != text {
        steps.push((text.to_string(), None));
    }
    steps
}

/// The signed writes of `path` in `root` that a read begun at `mark` saw, or
/// that left it holding `text`.
pub(super) fn taken(root: &std::path::Path, path: &str, text: &str, mark: u64) -> Vec<Signed> {
    signed_writes::take(&root.join(path), false, |write| {
        write.at <= mark || write.after.as_deref().map(editor_text).as_deref() == Some(text)
    })
}
