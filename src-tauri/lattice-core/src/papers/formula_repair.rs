//! Repairing stored arXiv papers whose section titles, Contents, abstract and
//! title line an earlier arxiv2md wrote with each formula twice (`text`).
//! Nothing is downloaded.
//!
//! The rules are `web_update`'s: a text is repaired on its own only while it
//! is as it was saved with no annotation on it, and each paper is tried once.
//! Asking for it repairs an edited or annotated text too. The old text is kept
//! beside it either way.
//!
//! A repair is prepared and then committed, so the reading can run off a
//! window's thread: the commit writes only if what was read is still on disk,
//! each file whole or not at all, and no other file of the bundle.

mod text;

use super::bundle::PaperMetadata;
use super::ids::validate_paper_key;
use super::library::paper_cache_directories;
use super::markdown::{heading_slug, parse_title};
use super::web_update::{attempts, is_untouched, record_attempt};
use crate::commands::ARXIV2MD;
use crate::project::{self, EditorComment};
use crate::project_fs::ProjectDir;
use crate::util::{err, sha256_hex};
use serde::Serialize;
use std::fs;
use std::io::Write as _;
use std::ops::Range;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Which repair each paper was last offered. A cache: deleting it only means
/// trying again.
const TRIED: &str = ".research/cache/formula-repair.json";
/// Raised when more formulas than before can be told apart.
const REPAIR: &str = "1";

/// A bundle an earlier arxiv2md wrote.
struct Stored {
    dir: PathBuf,
    metadata: PaperMetadata,
    /// `metadata.json` as it reads, to see whether it is rewritten.
    raw: String,
}

/// `None` also where the text or its record is a link: nothing is read or
/// written through one.
fn stored(root: &Path, id: &str) -> Option<Stored> {
    validate_paper_key(id).ok()?;
    let file = |name: &str| {
        let path = project::safe_path(root, &format!(".research/papers/{id}/{name}")).ok()?;
        path.is_file().then_some(path)
    };
    let (text, record) = (file("paper.md")?, file("metadata.json")?);
    let raw = fs::read_to_string(record).ok()?;
    let metadata: PaperMetadata = serde_json::from_str(&raw).ok()?;
    let earlier = metadata.converter.starts_with("arxiv2markdown")
        && metadata.converter != ARXIV2MD.requirement;
    let dir = text.parent()?.to_path_buf();
    earlier.then_some(Stored { dir, metadata, raw })
}

/// Every bundle's key; links are not followed.
fn bundle_keys(root: &Path) -> Vec<String> {
    let Ok(papers) = project::safe_path(root, ".research/papers") else {
        return Vec::new();
    };
    let mut keys: Vec<String> = paper_cache_directories(&papers)
        .unwrap_or_default()
        .iter()
        .filter_map(|dir| {
            let parts = dir.strip_prefix(&papers).ok()?.iter().map(|part| part.to_str());
            Some(parts.collect::<Option<Vec<_>>>()?.join("/"))
        })
        .collect();
    keys.sort();
    keys
}

/// Whether `id` is to be repaired without being asked: not yet tried, and
/// holding nothing of the writer's.
fn awaits(root: &Path, id: &str, stored: &Stored) -> bool {
    attempts(root, TRIED).get(id).is_none_or(|repair| repair != REPAIR)
        && is_untouched(root, id, &stored.dir, &stored.metadata)
}

/// The papers to repair without being asked.
pub fn papers_awaiting_formula_repair(root: &Path) -> Vec<String> {
    bundle_keys(root)
        .into_iter()
        .filter(|id| stored(root, id).is_some_and(|stored| awaits(root, id, &stored)))
        .collect()
}

/// A repair worked out and not yet written.
#[derive(Debug)]
pub struct FormulaRepair {
    id: String,
    /// The writer asked for it.
    asked: bool,
    old: String,
    metadata: String,
    edits: Vec<text::Edit>,
}

fn prepare(root: &Path, id: &str, asked: bool) -> Result<Option<FormulaRepair>, String> {
    let Some(stored) = stored(root, id) else {
        return Ok(None);
    };
    if !asked && !awaits(root, id, &stored) {
        return Ok(None);
    }
    let old = fs::read_to_string(stored.dir.join("paper.md")).map_err(err)?;
    let edits = text::repairs(&old, heading_slug);
    if edits.is_empty() {
        if !asked {
            record_attempt(root, TRIED, id, REPAIR);
        }
        return Ok(None);
    }
    Ok(Some(FormulaRepair { id: id.to_string(), asked, old, metadata: stored.raw, edits }))
}

/// Works out the repair of `id` without being asked, if it is due one.
pub fn prepare_formula_repair(root: &Path, id: &str) -> Result<Option<FormulaRepair>, String> {
    prepare(root, id, false)
}

/// Works out the repair the writer asked for, edits and annotations or not.
pub fn prepare_formula_fix(root: &Path, id: &str) -> Result<Option<FormulaRepair>, String> {
    prepare(root, id, true)
}

/// Writes `repair` and moves the stored annotations with it, answering where
/// they went so a caller holding them in memory follows. `None` where the
/// paper is no longer as it was read, or an unasked repair is no longer due:
/// nothing is written then. The caller holds off while the file has edits or
/// annotations not yet on disk.
pub fn commit_formula_repair(
    root: &Path, repair: &FormulaRepair,
) -> Result<Option<Vec<FormulaAnchor>>, String> {
    let FormulaRepair { id, asked, old, edits, .. } = repair;
    let Some(stored) = stored(root, id) else {
        return Ok(None);
    };
    // Everything slow is done before the saves are held off.
    let new = text::apply(old, edits);
    let mut metadata = stored.metadata;
    metadata.paper_sha256 = sha256_hex(&new);
    // A bibliography entry finds an older download with no key by its title
    // (`library_join`), so that title stays.
    if !metadata.citation_key.is_empty()
        && parse_title(old).is_some_and(|title| records(&metadata.title, &title))
    {
        metadata.title = parse_title(&new).unwrap_or(metadata.title);
    }
    let record = serde_json::to_string_pretty(&metadata).map_err(err)?;
    let kept = keep_old_text(&stored.dir, old).inspect_err(|_| {
        if !asked {
            record_attempt(root, TRIED, id, REPAIR);
        }
    })?;
    let written = write_repair(root, repair, &new, &format!("{record}\n"));
    // The copy is only wanted where the text it holds was replaced.
    let replaced = matches!(written, Ok(Some(_)))
        || (written.is_err()
            && fs::read_to_string(stored.dir.join("paper.md")).is_ok_and(|now| now != *old));
    if !replaced {
        let _ = fs::remove_file(kept);
    }
    written
}

/// The last look and the writes, with every save held off between them.
fn write_repair(
    root: &Path, repair: &FormulaRepair, new: &str, record: &str,
) -> Result<Option<Vec<FormulaAnchor>>, String> {
    let FormulaRepair { id, asked, old, metadata: read, edits } = repair;
    let saves = project::hold_saves();
    let Some(stored) = stored(root, id) else {
        return Ok(None);
    };
    let now = fs::read_to_string(stored.dir.join("paper.md")).map_err(err)?;
    if now != *old || stored.raw != *read || (!asked && !awaits(root, id, &stored)) {
        return Ok(None);
    }
    // Unasked, a paper is tried once, whether or not the writes then succeed.
    if !asked {
        record_attempt(root, TRIED, id, REPAIR);
    }
    let files = ProjectDir::open(root)?;
    let write = |name: &str, text: &str| {
        #[cfg(test)]
        if FAILING.with(|failing| failing.get() == Some(name)) {
            return Err(format!("{name} could not be written"));
        }
        files.atomic_write(&format!(".research/papers/{id}/{name}"), text.as_bytes())
    };
    // The annotations go first: should the text then fail to be written they
    // are put back, and should they fail nothing has changed.
    let (mut was, mut moved) = (Vec::new(), Vec::new());
    if *asked {
        let path = format!(".research/papers/{id}/paper.md");
        project::rewrite_annotations(&saves, root, |comments| {
            let on_paper = comments
                .iter_mut()
                .filter(|c| c.path.trim_start_matches("./").eq_ignore_ascii_case(&path));
            for comment in on_paper {
                if let Some(next) = moved_anchor(comment, old, new, edits) {
                    was.push(anchor(comment));
                    place(comment, &next);
                    moved.push(next);
                }
            }
            !moved.is_empty()
        })?;
    }
    let mut failed = write("paper.md", new).err();
    if failed.is_none() {
        if let Err(error) = write("metadata.json", record) {
            if let Err(back) = write("paper.md", old) {
                // The repaired text stays, and the annotations with it.
                return Err(format!("{error}; paper.md could not be put back either: {back}"));
            }
            failed = Some(error);
        }
    }
    if let Some(error) = failed {
        if !was.is_empty() {
            project::rewrite_annotations(&saves, root, |comments| {
                for comment in comments.iter_mut() {
                    if let Some(before) = was.iter().find(|before| before.id == comment.id) {
                        place(comment, before);
                    }
                }
                true
            })
            .map_err(|back| format!("{error}; the annotations could not be put back: {back}"))?;
        }
        return Err(error);
    }
    if *asked {
        record_attempt(root, TRIED, id, REPAIR);
    }
    Ok(Some(moved))
}

#[cfg(test)]
thread_local! {
    /// The file of a bundle whose writes a test makes fail.
    static FAILING: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// Whether `recorded` is `title` as `metadata.json` may hold it: an earlier
/// version recorded the front matter's escapes.
fn records(recorded: &str, title: &str) -> bool {
    recorded == title || recorded == title.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Keeps `old` beside the text, over no file kept before.
fn keep_old_text(dir: &Path, old: &str) -> Result<PathBuf, String> {
    let create = |name: String| {
        let path = dir.join(name);
        fs::File::options().write(true).create_new(true).open(&path).map(|file| (path, file))
    };
    let (path, mut file) = create("paper.legacy.md".into())
        .or_else(|_| create(format!("paper.legacy.{}.md", Uuid::new_v4())))
        .map_err(err)?;
    if let Err(error) = file.write_all(old.as_bytes()).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(&path);
        return Err(err(error));
    }
    Ok(path)
}

/// Prepares and commits an unasked repair at once; whether the paper changed.
pub fn repair_formulas_unasked(root: &Path, id: &str) -> Result<bool, String> {
    let Some(repair) = prepare_formula_repair(root, id)? else {
        return Ok(false);
    };
    Ok(commit_formula_repair(root, &repair)?.is_some())
}

/// Prepares and commits an asked-for repair at once.
pub fn fix_formulas(root: &Path, id: &str) -> Result<Vec<FormulaAnchor>, String> {
    let Some(repair) = prepare_formula_fix(root, id)? else {
        return Ok(Vec::new());
    };
    Ok(commit_formula_repair(root, &repair)?.unwrap_or_default())
}

/// Whether asking to fix `id`'s formulas would change its text.
pub fn can_fix_formulas(root: &Path, id: &str) -> bool {
    stored(root, id).is_some_and(|stored| {
        fs::read_to_string(stored.dir.join("paper.md"))
            .is_ok_and(|old| !text::repairs(&old, heading_slug).is_empty())
    })
}

fn anchor(comment: &EditorComment) -> FormulaAnchor {
    FormulaAnchor {
        id: comment.id.clone(),
        from: comment.from,
        to: comment.to,
        quote: comment.quote.clone(),
        prefix: comment.prefix.clone(),
        suffix: comment.suffix.clone(),
    }
}

/// The note itself did not change, so neither does its `updated_at`.
fn place(comment: &mut EditorComment, at: &FormulaAnchor) {
    comment.from = at.from;
    comment.to = at.to;
    comment.quote.clone_from(&at.quote);
    comment.prefix.clone_from(&at.prefix);
    comment.suffix.clone_from(&at.suffix);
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
