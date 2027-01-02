//! Repairing stored arXiv papers whose section titles, Contents, abstract and
//! title line an earlier arxiv2md wrote with each formula twice (`text`).
//! Nothing is downloaded.
//!
//! The rules are `web_update`'s: a text is repaired only while it is as it was
//! saved with no annotation on it, and each paper is tried once.
//!
//! A repair is prepared and then committed, so the reading can run off a
//! window's thread: the commit writes only if what was read is still on disk,
//! each file whole or not at all, and no other file of the bundle.

mod text;

use super::bundle::PaperMetadata;
use super::ids::validate_paper_key;
use super::library::paper_cache_directories;
use super::markdown::{heading_slug, parse_title, with_title};
use super::web_update::{attempts, is_untouched, record_attempt};
use crate::commands::ARXIV2MD;
use crate::project;
use crate::project_fs::ProjectDir;
use crate::util::{err, sha256_hex};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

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

/// Whether `id` is to be repaired: not yet tried, and holding nothing of the
/// writer's.
fn awaits(root: &Path, id: &str, stored: &Stored) -> bool {
    attempts(root, TRIED).get(id).is_none_or(|repair| repair != REPAIR)
        && is_untouched(root, id, &stored.dir, &stored.metadata)
}

/// The papers to repair.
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
    old: String,
    metadata: String,
    edits: Vec<text::Edit>,
}

/// Works out the repair of `id`, if it is due one.
pub fn prepare_formula_repair(root: &Path, id: &str) -> Result<Option<FormulaRepair>, String> {
    let Some(stored) = stored(root, id).filter(|stored| awaits(root, id, stored)) else {
        return Ok(None);
    };
    let old = fs::read_to_string(stored.dir.join("paper.md")).map_err(err)?;
    let edits = text::repairs(&old, heading_slug);
    if edits.is_empty() {
        record_attempt(root, TRIED, id, REPAIR);
        return Ok(None);
    }
    Ok(Some(FormulaRepair { id: id.to_string(), old, metadata: stored.raw, edits }))
}

/// Writes `repair`; whether the paper changed. Nothing is written where the
/// paper is no longer as it was read or no longer due: edited or annotated in
/// between. The caller holds off while the file has edits or annotations not
/// yet on disk.
pub fn commit_formula_repair(root: &Path, repair: &FormulaRepair) -> Result<bool, String> {
    let FormulaRepair { id, old, metadata: read, edits } = repair;
    let Some(Stored { mut metadata, .. }) = stored(root, id) else {
        return Ok(false);
    };
    // Everything slow is done before the project's saves are held off.
    let new = text::apply(old, edits);
    metadata.paper_sha256 = sha256_hex(&new);
    // A bibliography entry finds an older download with no key by its title
    // (`library_join`), so that title stays.
    if !metadata.citation_key.is_empty()
        && parse_title(old).is_some_and(|title| records(&metadata.title, &title))
    {
        metadata.title = parse_title(&new).unwrap_or(metadata.title);
    }
    let record = format!("{}\n", serde_json::to_string_pretty(&metadata).map_err(err)?);

    let saves = project::saves_lock(root);
    let _saving = saves.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(stored) = stored(root, id) else {
        return Ok(false);
    };
    let now = fs::read_to_string(stored.dir.join("paper.md")).map_err(err)?;
    if now != *old || stored.raw != *read || !awaits(root, id, &stored) {
        return Ok(false);
    }
    // A paper is tried once, whether or not the writes then succeed.
    record_attempt(root, TRIED, id, REPAIR);
    let files = ProjectDir::open(root)?;
    let write = |name: &str, text: &str| {
        #[cfg(test)]
        if FAILING.with(|failing| failing.get() == Some(name)) {
            return Err(format!("{name} could not be written"));
        }
        files.atomic_write(&format!(".research/papers/{id}/{name}"), text.as_bytes())
    };
    write("paper.md", &new)?;
    if let Err(error) = write("metadata.json", &record) {
        write("paper.md", old)
            .map_err(|back| format!("{error}; paper.md could not be put back either: {back}"))?;
        return Err(error);
    }
    Ok(true)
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

/// A just converted paper and the title to record for it: arXiv's listed
/// title, or else the converter's, whose formulas it can write twice.
pub(super) fn titled(markdown: String, listed: Option<String>, base: &str) -> (String, String) {
    match listed {
        Some(title) => (with_title(&markdown, &title), title),
        None => {
            let markdown = text::apply(&markdown, &text::repairs(&markdown, heading_slug));
            let title = parse_title(&markdown).unwrap_or_else(|| format!("arXiv {base}"));
            (markdown, title)
        }
    }
}

/// Prepares and commits a repair at once; whether the paper changed.
pub fn repair_formulas_unasked(root: &Path, id: &str) -> Result<bool, String> {
    let Some(repair) = prepare_formula_repair(root, id)? else {
        return Ok(false);
    };
    commit_formula_repair(root, &repair)
}

#[cfg(test)]
mod tests;
