//! Bringing a stored webpage up to the current reading of it.
//!
//! A stored `paper.md` is the writer's once they have edited or annotated it,
//! so it is replaced on its own only while neither has happened and the page
//! still says what was stored. Asking for it by hand replaces it regardless,
//! keeping the old text beside it. Nothing is touched until the new text is
//! whole. A text whose pictures are still web links gets them kept in the
//! bundle under the same rule, with only those addresses changed.

use super::bundle::{
    build_in_scratch, bundle_result, fetch_web_bundle, swap_in_bundle, web_reference_id,
    FetchResult, PaperMetadata,
};
use super::bundle_assets::validate_paper_bundle;
use super::web_bundle::{capture, write_assets, Capture, Had, Web, WEB_CONVERTER};
use super::web_drift::same_article;
use super::web_pictures::{self, has_web_pictures, Kept};
use super::web_stills::forget_web_stills;
use super::{check_cancelled, is_web_url};
use crate::project;
use crate::util::{err, sha256_hex};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use uuid::Uuid;

/// Which converter each stored page was last offered, and whether its pictures
/// were asked for, so that what cannot be done on its own is not downloaded at
/// every project open. It is a cache: deleting it only means trying again.
const TRIED: &str = ".research/cache/web-refresh.json";
/// Raised when more pictures than before could be kept.
const PICTURES: &str = "1";

fn pictures_key(id: &str) -> String {
    format!("{id}/pictures")
}

/// `None` when `id` is not a webpage bundle's.
fn bundle_dir(root: &Path, id: &str) -> Option<PathBuf> {
    if !id.strip_prefix("web-").is_some_and(|d| d.chars().all(|c| c.is_ascii_hexdigit())) {
        return None;
    }
    project::safe_path(root, &format!(".research/papers/{id}")).ok()
}

pub(super) fn stored(root: &Path, id: &str) -> Option<(PathBuf, PaperMetadata)> {
    let dir = bundle_dir(root, id)?;
    let metadata = PaperMetadata::read(&dir)?;
    let page = metadata.source == "web" && is_web_url(&metadata.source_url);
    (page && dir.join("paper.md").is_file()).then_some((dir, metadata))
}

/// A record of unasked attempts at stored pages, kept at `file` under `root`.
pub(super) fn attempts(root: &Path, file: &str) -> BTreeMap<String, String> {
    project::safe_path(root, file)
        .ok()
        .and_then(|path| fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub(super) fn record_tried(root: &Path, id: &str) {
    record_attempt(root, TRIED, id, WEB_CONVERTER);
}

fn forget_tried(root: &Path, id: &str) {
    forget_attempt(root, TRIED, id);
}

/// Best effort: losing the record costs one more download.
pub(super) fn record_attempt(root: &Path, file: &str, id: &str, value: &str) {
    let mut record = attempts(root, file);
    record.insert(id.to_string(), value.to_string());
    write_attempts(root, file, &record);
}

pub(super) fn forget_attempt(root: &Path, file: &str, id: &str) {
    let mut record = attempts(root, file);
    if record.remove(id).is_some() {
        write_attempts(root, file, &record);
    }
}

fn write_attempts(root: &Path, file: &str, record: &BTreeMap<String, String>) {
    let written = project::creation_path(root, file).and_then(|path| {
        fs::create_dir_all(path.parent().unwrap_or(root)).map_err(err)?;
        fs::write(path, serde_json::to_vec_pretty(record).map_err(err)?).map_err(err)
    });
    if let Err(error) = written {
        log::warn!("Could not record a webpage update attempt: {error}");
    }
}

/// Whether nothing of the writer's is in the stored text: it is as it was
/// saved and no annotation is on it. Anything unreadable counts as theirs.
pub(super) fn is_untouched(root: &Path, id: &str, dir: &Path, metadata: &PaperMetadata) -> bool {
    let unedited = !metadata.paper_sha256.is_empty()
        && fs::read(dir.join("paper.md"))
            .is_ok_and(|bytes| sha256_hex(bytes) == metadata.paper_sha256);
    let path = format!(".research/papers/{id}/paper.md");
    let unannotated = project::read_annotations(root).is_ok_and(|all| {
        all.annotations.iter().all(|a| !a.path.trim_start_matches("./").eq_ignore_ascii_case(&path))
    });
    unedited && unannotated
}

/// Whether this paper is a webpage whose text can be fetched again.
pub fn can_refetch_web_page(root: &Path, id: &str) -> bool {
    stored(root, id).is_some()
}

fn awaits_conversion(tried: &BTreeMap<String, String>, id: &str, metadata: &PaperMetadata) -> bool {
    metadata.converter != WEB_CONVERTER
        && tried.get(id).is_none_or(|converter| converter != WEB_CONVERTER)
}

fn awaits_pictures(tried: &BTreeMap<String, String>, id: &str, dir: &Path) -> bool {
    tried.get(&pictures_key(id)).is_none_or(|asked| asked != PICTURES)
        && fs::read_to_string(dir.join("paper.md")).is_ok_and(|text| has_web_pictures(&text))
}

/// Stored webpages that may be updated on their own: an earlier conversion
/// wrote them, or their pictures are still web links, and that has not been
/// tried yet.
pub fn web_papers_to_update(root: &Path) -> Vec<String> {
    let Ok(papers) = project::safe_path(root, ".research/papers") else {
        return Vec::new();
    };
    let tried = attempts(root, TRIED);
    let mut ids: Vec<String> = fs::read_dir(papers)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|id| {
            stored(root, id).is_some_and(|(dir, metadata)| {
                (awaits_conversion(&tried, id, &metadata) || awaits_pictures(&tried, id, &dir))
                    && is_untouched(root, id, &dir, &metadata)
            })
        })
        .collect();
    ids.sort();
    ids
}

/// A new text ready to take the stored one's place.
pub struct WebUpdate {
    id: String,
    change: Change,
    replaces: String,
}

enum Change {
    /// The page read anew.
    Page(Box<Capture>),
    /// The stored text with its pictures kept.
    Pictures(Kept),
}

impl WebUpdate {
    /// The project-relative path this update rewrites.
    pub fn paper_path(&self) -> String {
        format!(".research/papers/{}/paper.md", self.id)
    }

    /// Replaces the stored text if it is still the writer's to lose nothing
    /// by. The caller holds off while the file has unsaved edits.
    pub fn apply(self, root: &Path) -> Result<bool, String> {
        let Some((dir, metadata)) = stored(root, &self.id) else {
            return Ok(false);
        };
        if metadata.paper_sha256 != self.replaces || !is_untouched(root, &self.id, &dir, &metadata)
        {
            return Ok(false);
        }
        match self.change {
            Change::Page(capture) => {
                replace(root, &self.id, &dir, &metadata, &capture)?;
                record_tried(root, &self.id);
            }
            Change::Pictures(kept) => {
                write_pictures(root, &dir, metadata, &kept)?;
                if !kept.unanswered {
                    record_attempt(root, TRIED, &pictures_key(&self.id), PICTURES);
                }
            }
        }
        Ok(true)
    }
}

/// The update an untouched stored page would get without being asked for;
/// `None` when it should be left as it is. Changes nothing but the record of
/// the attempt, which stands only where there is nothing more to try.
pub fn prepare_web_update(
    root: &Path, id: &str, cancel: &AtomicBool,
) -> Result<Option<WebUpdate>, String> {
    prepare_unasked(&Web::unasked(), root, id, cancel)
}

pub(super) fn prepare_unasked(
    web: &Web, root: &Path, id: &str, cancel: &AtomicBool,
) -> Result<Option<WebUpdate>, String> {
    let Some((dir, metadata)) = stored(root, id) else {
        return Ok(None);
    };
    let tried = attempts(root, TRIED);
    let converted = match awaits_conversion(&tried, id, &metadata) {
        true => prepare_with(web, root, id, Had::default(), cancel),
        false => Ok(None),
    };
    if matches!(converted, Ok(Some(_))) || !awaits_pictures(&tried, id, &dir) {
        return converted;
    }
    // A page that is gone or has changed may still serve its pictures.
    let pictures = prepare_pictures(web, root, id, cancel)?;
    match pictures {
        Some(update) => Ok(Some(update)),
        None => converted,
    }
}

/// The stored text with its pictures kept; `None` when there is none to keep.
fn prepare_pictures(
    web: &Web, root: &Path, id: &str, cancel: &AtomicBool,
) -> Result<Option<WebUpdate>, String> {
    let Some((dir, metadata)) = stored(root, id) else {
        return Ok(None);
    };
    if !is_untouched(root, id, &dir, &metadata) {
        return Ok(None);
    }
    let old = fs::read_to_string(dir.join("paper.md")).map_err(err)?;
    if !has_web_pictures(&old) {
        return Ok(None);
    }
    let kept = web_pictures::keep(web, &old, &metadata.source_url, Some(&dir), cancel)?;
    if kept.assets.is_empty() {
        if !kept.unanswered {
            record_attempt(root, TRIED, &pictures_key(id), PICTURES);
        }
        return Ok(None);
    }
    let change = Change::Pictures(kept);
    Ok(Some(WebUpdate { id: id.to_string(), change, replaces: metadata.paper_sha256 }))
}

/// The page read anew, when it still says what was stored.
fn prepare_with(
    web: &Web, root: &Path, id: &str, had: Had, cancel: &AtomicBool,
) -> Result<Option<WebUpdate>, String> {
    let Some((dir, metadata)) = stored(root, id) else {
        return Ok(None);
    };
    if metadata.converter == WEB_CONVERTER || !is_untouched(root, id, &dir, &metadata) {
        return Ok(None);
    }
    let old = fs::read_to_string(dir.join("paper.md")).map_err(err)?;
    let title = Some(metadata.title.clone());
    let direct = had.download.unwrap_or_else(|| (web.download)(&metadata.source_url));
    check_cancelled(cancel)?;
    // Recorded before the page is read, so one that brings the app down is not
    // read again at the next project open; taken back while waiting on the
    // network, where quitting says nothing about the page.
    record_tried(root, id);
    let render = |url: &str| {
        forget_tried(root, id);
        let rendered = (web.render)(url);
        record_tried(root, id);
        rendered
    };
    // A bibliography that could not be reached would leave bare keys in place
    // of the references.
    let unreached = Cell::new(false);
    let linked = |url: &str| {
        forget_tried(root, id);
        let file = (web.linked)(url);
        record_tried(root, id);
        unreached.set(unreached.get() || file.as_ref().is_err_and(|error| error.offline));
        file
    };
    let watched =
        Web { download: web.download, linked: &linked, picture: web.picture, render: &render };
    let had = Had { download: Some(direct), rendered: had.rendered };
    let mut captured =
        capture(&watched, &metadata.source_url, had, title, cancel).map_err(|error| {
            if error.offline {
                forget_tried(root, id);
            }
            error.message
        })?;
    check_cancelled(cancel).inspect_err(|_| forget_tried(root, id))?;
    if unreached.get() {
        forget_tried(root, id);
        return Ok(None);
    }
    // The service's own Markdown is what the stored text already is.
    if captured.converter != WEB_CONVERTER || !same_article(&old, &captured.markdown) {
        return Ok(None);
    }
    // Written or not is for `apply` to record: the window may close first.
    forget_tried(root, id);
    captured.keep_pictures(web, &metadata.source_url, Some(&dir), cancel)?;
    let change = Change::Page(Box::new(captured));
    Ok(Some(WebUpdate { id: id.to_string(), change, replaces: metadata.paper_sha256 }))
}

/// Writes `capture` over the stored text, keeping that text as
/// `paper.legacy.md` and every other file of the bundle.
fn replace(
    root: &Path, id: &str, dir: &Path, old: &PaperMetadata, capture: &Capture,
) -> Result<(), String> {
    build_in_scratch(root, |output| {
        copy_files(dir, output)?;
        keep_old_text(dir, output)?;
        let mut metadata = capture.write(output, id, &old.source_url)?;
        metadata.citation_key = old.citation_key.clone();
        validate_paper_bundle(output, &metadata)?;
        metadata.write(output)?;
        swap_in_bundle(output, dir)
    })
}

/// Copies the stored text into the bundle being built, beside any kept before.
pub(super) fn keep_old_text(dir: &Path, output: &Path) -> Result<(), String> {
    let first = output.join("paper.legacy.md");
    let legacy = match first.exists() {
        true => output.join(format!("paper.legacy.{}.md", Uuid::new_v4())),
        false => first,
    };
    fs::copy(dir.join("paper.md"), legacy).map(drop).map_err(err)
}

/// Writes the kept pictures and the text that shows them. Only addresses
/// differ from the stored text, so no copy of it is kept.
fn write_pictures(
    root: &Path, dir: &Path, mut metadata: PaperMetadata, kept: &Kept,
) -> Result<(), String> {
    build_in_scratch(root, |output| {
        copy_files(dir, output)?;
        write_assets(output, &kept.assets)?;
        fs::write(output.join("paper.md"), &kept.markdown).map_err(err)?;
        metadata.paper_sha256 = sha256_hex(&kept.markdown);
        validate_paper_bundle(output, &metadata)?;
        metadata.write(output)?;
        swap_in_bundle(output, dir)
    })
}

pub(super) fn copy_files(from: &Path, to: &Path) -> Result<(), String> {
    for entry in fs::read_dir(from).map_err(err)? {
        let entry = entry.map_err(err)?;
        let kind = entry.file_type().map_err(err)?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            fs::create_dir_all(&target).map_err(err)?;
            copy_files(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), target).map_err(err)?;
        }
    }
    Ok(())
}

/// Fetches a stored webpage again because the writer asked, edits and
/// annotations or not. A failure leaves every file as it was.
pub fn refetch_web_paper(
    root: &Path, id: &str, cancel: &AtomicBool,
) -> Result<FetchResult, String> {
    refetch_with(&Web::live(), root, id, cancel)
}

pub(super) fn refetch_with(
    web: &Web, root: &Path, id: &str, cancel: &AtomicBool,
) -> Result<FetchResult, String> {
    let (dir, metadata) = stored(root, id).ok_or("This webpage has no stored text.")?;
    let title = Some(metadata.title.clone());
    let mut captured = capture(web, &metadata.source_url, Had::default(), title, cancel)?;
    captured.keep_pictures(web, &metadata.source_url, Some(&dir), cancel)?;
    check_cancelled(cancel)?;
    replace(root, id, &dir, &metadata, &captured)?;
    record_tried(root, id);
    forget_web_stills(root, id);
    Ok(bundle_result(id, &dir, false))
}

/// The bundle of a webpage being added: a page stored before is brought up to
/// date where that loses nothing, and otherwise kept as it is.
pub(super) fn add_web_page(
    web: &Web, root: &Path, url: &str, had: Had, cancel: &AtomicBool,
) -> Result<FetchResult, String> {
    let id = web_reference_id(url);
    let Some((_, metadata)) = stored(root, &id) else {
        return fetch_web_bundle(root, url, had, cancel);
    };
    let apply = |update: Option<WebUpdate>| update.map_or(Ok(false), |update| update.apply(root));
    let mut updated = Ok(false);
    if metadata.converter != WEB_CONVERTER {
        updated = prepare_with(web, root, &id, had, cancel).and_then(apply);
    }
    if !matches!(updated, Ok(true)) {
        let pictured = prepare_pictures(web, root, &id, cancel).and_then(apply);
        updated = updated.and(pictured);
    }
    if let Err(error) = updated {
        log::warn!("Could not update a stored webpage: {error}");
    }
    check_cancelled(cancel)?;
    fetch_web_bundle(root, url, Had::default(), cancel)
}

#[cfg(test)]
mod tests;
