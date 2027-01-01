//! Repairing stored arXiv papers whose section titles, Contents, abstract and
//! title line an earlier arxiv2md wrote with each formula twice (`text`).
//! Nothing is downloaded.
//!
//! The rules are `web_update`'s: a text is repaired on its own only while it
//! is as it was saved with no annotation on it, each paper is tried once, and
//! nothing is touched until the new text is whole. Asking for it repairs an
//! edited or annotated text too. The old text is kept beside it either way.

mod text;

use super::bundle::{build_in_scratch, swap_in_bundle, PaperMetadata};
use super::ids::validate_paper_key;
use super::markdown::{heading_slug, parse_title};
use super::web_update::{attempts, copy_files, is_untouched, keep_old_text, record_attempt};
use crate::commands::ARXIV2MD;
use crate::project::{self, EditorComment};
use crate::util::{err, sha256_hex};
use serde::Serialize;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Which repair each paper was last offered. A cache: deleting it only means
/// trying again.
const TRIED: &str = ".research/cache/formula-repair.json";
/// Raised when more formulas than before can be told apart.
const REPAIR: &str = "1";

/// A bundle an earlier arxiv2md wrote.
fn stored(root: &Path, id: &str) -> Option<(PathBuf, PaperMetadata)> {
    validate_paper_key(id).ok()?;
    let dir = project::safe_path(root, &format!(".research/papers/{id}")).ok()?;
    let metadata = PaperMetadata::read(&dir)?;
    let earlier = metadata.converter.starts_with("arxiv2markdown")
        && metadata.converter != ARXIV2MD.requirement;
    (earlier && dir.join("paper.md").is_file()).then_some((dir, metadata))
}

/// Every bundle's key; an old-style arXiv id (`cs/9901002`) nests one deeper.
fn bundle_keys(root: &Path) -> Vec<String> {
    let Ok(papers) = project::safe_path(root, ".research/papers") else {
        return Vec::new();
    };
    let names = |dir: &Path| -> Vec<String> {
        fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .collect()
    };
    let mut keys = Vec::new();
    for name in names(&papers) {
        let dir = papers.join(&name);
        if dir.join("metadata.json").is_file() {
            keys.push(name);
        } else {
            keys.extend(names(&dir).into_iter().map(|inner| format!("{name}/{inner}")));
        }
    }
    keys.sort();
    keys
}

/// The papers to repair without being asked: not yet tried, and holding
/// nothing of the writer's.
pub fn papers_awaiting_formula_repair(root: &Path) -> Vec<String> {
    let tried = attempts(root, TRIED);
    bundle_keys(root)
        .into_iter()
        .filter(|id| {
            tried.get(id).is_none_or(|repair| repair != REPAIR)
                && stored(root, id)
                    .is_some_and(|(dir, metadata)| is_untouched(root, id, &dir, &metadata))
        })
        .collect()
}

/// Repairs `id` without being asked, if it still holds nothing of the
/// writer's; whether it changed. The caller holds off while the file has
/// unsaved edits.
pub fn repair_formulas_unasked(root: &Path, id: &str) -> Result<bool, String> {
    let Some((dir, metadata)) = stored(root, id) else {
        return Ok(false);
    };
    if attempts(root, TRIED).get(id).is_some_and(|repair| repair == REPAIR)
        || !is_untouched(root, id, &dir, &metadata)
    {
        return Ok(false);
    }
    record_attempt(root, TRIED, id, REPAIR);
    let old = fs::read_to_string(dir.join("paper.md")).map_err(err)?;
    let edits = text::repairs(&old, heading_slug);
    if edits.is_empty() {
        return Ok(false);
    }
    write(root, &dir, metadata, &old, &text::apply(&old, &edits))?;
    Ok(true)
}

/// Whether asking to fix `id`'s formulas would change its text.
pub fn can_fix_formulas(root: &Path, id: &str) -> bool {
    stored(root, id).is_some_and(|(dir, _)| {
        fs::read_to_string(dir.join("paper.md"))
            .is_ok_and(|old| !text::repairs(&old, heading_slug).is_empty())
    })
}

/// An annotation's anchor in the repaired text, in UTF-16 units.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormulaAnchor {
    pub id: String,
    pub from: u32,
    pub to: u32,
    pub quote: String,
    pub prefix: String,
    pub suffix: String,
}

/// Repairs `id` because the writer asked, edits and annotations or not, and
/// says where each of `comments` on it now belongs, for the caller to store.
pub fn fix_formulas(
    root: &Path, id: &str, comments: &[EditorComment],
) -> Result<Vec<FormulaAnchor>, String> {
    let Some((dir, metadata)) = stored(root, id) else {
        return Ok(Vec::new());
    };
    let old = fs::read_to_string(dir.join("paper.md")).map_err(err)?;
    let edits = text::repairs(&old, heading_slug);
    if edits.is_empty() {
        return Ok(Vec::new());
    }
    let new = text::apply(&old, &edits);
    let path = format!(".research/papers/{id}/paper.md");
    let moved = comments
        .iter()
        .filter(|c| c.path.trim_start_matches("./").eq_ignore_ascii_case(&path))
        .filter_map(|comment| moved_anchor(comment, &old, &new, &edits))
        .collect();
    write(root, &dir, metadata, &old, &new)?;
    record_attempt(root, TRIED, id, REPAIR);
    Ok(moved)
}

fn write(
    root: &Path, dir: &Path, mut metadata: PaperMetadata, old: &str, new: &str,
) -> Result<(), String> {
    build_in_scratch(root, |output| {
        copy_files(dir, output)?;
        keep_old_text(dir, output)?;
        fs::write(output.join("paper.md"), new).map_err(err)?;
        metadata.paper_sha256 = sha256_hex(new);
        if parse_title(old).is_some_and(|title| title == metadata.title) {
            // The front matter's escapes (`\\pi`) are not part of the title shown.
            metadata.title = parse_title(new)
                .map(|title| serde_json::from_str(&format!("\"{title}\"")).unwrap_or(title))
                .unwrap_or(metadata.title);
        }
        metadata.write(output)?;
        swap_in_bundle(output, dir)
    })
}

/// Characters of context kept on either side of a quote.
const CONTEXT: usize = 32;

/// Where `comment`'s passage is in `old`, as bytes: at its offsets, else by
/// its quote and context, else by its quote, each only where it is the one.
fn passage(old: &str, comment: &EditorComment) -> Option<Range<usize>> {
    let byte = |units: u32| {
        let mut counted = 0;
        for (at, ch) in old.char_indices() {
            if counted >= units as usize {
                return (counted == units as usize).then_some(at);
            }
            counted += ch.len_utf16();
        }
        (counted == units as usize).then_some(old.len())
    };
    let quote = comment.quote.as_str();
    if quote.is_empty() {
        return None;
    }
    if let (Some(from), Some(to)) = (byte(comment.from), byte(comment.to)) {
        if old.get(from..to) == Some(quote) {
            return Some(from..to);
        }
    }
    let only = |needle: &str| {
        let mut found = old.match_indices(needle).map(|(at, _)| at);
        let first = found.next()?;
        found.next().is_none().then_some(first)
    };
    let context = format!("{}{quote}{}", comment.prefix, comment.suffix);
    let from = only(&context).map(|at| at + comment.prefix.len()).or_else(|| only(quote))?;
    Some(from..from + quote.len())
}

/// The anchor of the same passage in `new`: one that starts or ends inside a
/// repaired formula takes in the whole of it. `None` where the passage was
/// already lost, or nothing about the anchor changes.
fn moved_anchor(
    comment: &EditorComment, old: &str, new: &str, edits: &[text::Edit],
) -> Option<FormulaAnchor> {
    let was = passage(old, comment)?;
    let place = |at: usize, end: bool| {
        let mut shift = 0isize;
        for edit in edits {
            let Range { start, end: stop } = edit.range;
            if at >= stop {
                shift += edit.text.len() as isize - (stop - start) as isize;
            } else if at > start {
                let from = (start as isize + shift) as usize;
                return if end { from + edit.text.len() } else { from };
            } else {
                break;
            }
        }
        (at as isize + shift) as usize
    };
    let now = place(was.start, false)..place(was.end, true);
    let units = |text: &str| text.encode_utf16().count();
    let from = units(&new[..now.start]) as u32;
    let mut size = 0;
    let prefix_at = new[..now.start]
        .char_indices()
        .rev()
        .take_while(|(_, ch)| {
            size += ch.len_utf16();
            size <= CONTEXT
        })
        .last()
        .map_or(now.start, |(at, _)| at);
    let mut size = 0;
    let suffix: String = new[now.end..]
        .chars()
        .take_while(|ch| {
            size += ch.len_utf16();
            size <= CONTEXT
        })
        .collect();
    let moved = FormulaAnchor {
        id: comment.id.clone(),
        from,
        to: from + units(&new[now.clone()]) as u32,
        quote: new[now.clone()].to_string(),
        prefix: new[prefix_at..now.start].to_string(),
        suffix,
    };
    let same = (moved.from, moved.to) == (comment.from, comment.to)
        && moved.quote == comment.quote
        && moved.prefix == comment.prefix
        && moved.suffix == comment.suffix;
    (!same).then_some(moved)
}

#[cfg(test)]
mod tests;
