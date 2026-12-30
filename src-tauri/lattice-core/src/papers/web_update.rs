//! Bringing a stored webpage up to the current reading of it.
//!
//! A stored `paper.md` is the writer's once they have edited or annotated it,
//! so it is replaced on its own only while neither has happened and the page
//! still says what was stored. Asking for it by hand replaces it regardless,
//! keeping the old text beside it. Nothing is touched until the new text is
//! whole.

use super::bundle::{
    build_in_scratch, bundle_result, fetch_web_bundle, swap_in_bundle, web_reference_id,
    FetchResult, PaperMetadata,
};
use super::bundle_assets::validate_paper_bundle;
use super::web_bundle::{capture, Capture, Had, Web, WEB_CONVERTER};
use super::web_drift::same_article;
use super::{check_cancelled, is_web_url};
use crate::project;
use crate::util::{err, sha256_hex};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use uuid::Uuid;

/// Which converter each stored page was last offered, so a page that cannot
/// be updated on its own is not downloaded at every project open. It is a
/// cache: deleting it only means trying again.
const TRIED: &str = ".research/cache/web-refresh.json";

/// `None` when `id` is not a webpage bundle's.
fn bundle_dir(root: &Path, id: &str) -> Option<PathBuf> {
    if !id.strip_prefix("web-").is_some_and(|d| d.chars().all(|c| c.is_ascii_hexdigit())) {
        return None;
    }
    project::safe_path(root, &format!(".research/papers/{id}")).ok()
}

fn stored(root: &Path, id: &str) -> Option<(PathBuf, PaperMetadata)> {
    let dir = bundle_dir(root, id)?;
    let metadata = PaperMetadata::read(&dir)?;
    let page = metadata.source == "web" && is_web_url(&metadata.source_url);
    (page && dir.join("paper.md").is_file()).then_some((dir, metadata))
}

fn tried(root: &Path) -> BTreeMap<String, String> {
    project::safe_path(root, TRIED)
        .ok()
        .and_then(|path| fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Best effort: losing the record costs one more download.
pub(super) fn record_tried(root: &Path, id: &str) {
    let mut record = tried(root);
    record.insert(id.to_string(), WEB_CONVERTER.to_string());
    write_tried(root, &record);
}

fn forget_tried(root: &Path, id: &str) {
    let mut record = tried(root);
    record.remove(id);
    write_tried(root, &record);
}

fn write_tried(root: &Path, record: &BTreeMap<String, String>) {
    let written = project::creation_path(root, TRIED).and_then(|path| {
        fs::create_dir_all(path.parent().unwrap_or(root)).map_err(err)?;
        fs::write(path, serde_json::to_vec_pretty(record).map_err(err)?).map_err(err)
    });
    if let Err(error) = written {
        log::warn!("Could not record a webpage update attempt: {error}");
    }
}

/// Whether nothing of the writer's is in the stored text: it is as it was
/// saved and no annotation is on it. Anything unreadable counts as theirs.
fn is_untouched(root: &Path, id: &str, dir: &Path, metadata: &PaperMetadata) -> bool {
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

/// Stored webpages an earlier conversion wrote that may be updated on their
/// own and have not been tried yet.
pub fn web_papers_to_update(root: &Path) -> Vec<String> {
    let Ok(papers) = project::safe_path(root, ".research/papers") else {
        return Vec::new();
    };
    let tried = tried(root);
    let mut ids: Vec<String> = fs::read_dir(papers)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|id| tried.get(id).is_none_or(|converter| converter != WEB_CONVERTER))
        .filter(|id| {
            stored(root, id).is_some_and(|(dir, metadata)| {
                metadata.converter != WEB_CONVERTER && is_untouched(root, id, &dir, &metadata)
            })
        })
        .collect();
    ids.sort();
    ids
}

/// A new text ready to take the stored one's place.
pub struct WebUpdate {
    id: String,
    capture: Capture,
    replaces: String,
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
        replace(root, &self.id, &dir, &metadata, &self.capture)?;
        record_tried(root, &self.id);
        Ok(true)
    }
}

/// The update an untouched stored page would get without being asked for;
/// `None` when it should be left as it is. Changes nothing but the record of
/// the attempt, which stands only where there is nothing more to try.
pub fn prepare_web_update(
    root: &Path, id: &str, cancel: &AtomicBool,
) -> Result<Option<WebUpdate>, String> {
    prepare_with(&Web::unasked(), root, id, Had::default(), cancel)
}

pub(super) fn prepare_with(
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
    let watched = Web { download: web.download, linked: &linked, render: &render };
    let had = Had { download: Some(direct), rendered: had.rendered };
    let captured =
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
    let update =
        WebUpdate { id: id.to_string(), capture: captured, replaces: metadata.paper_sha256 };
    Ok(Some(update))
}

/// Writes `capture` over the stored text, keeping that text as
/// `paper.legacy.md` and every other file of the bundle.
fn replace(
    root: &Path, id: &str, dir: &Path, old: &PaperMetadata, capture: &Capture,
) -> Result<(), String> {
    build_in_scratch(root, |output| {
        copy_files(dir, output)?;
        let first = output.join("paper.legacy.md");
        let legacy = match first.exists() {
            true => output.join(format!("paper.legacy.{}.md", Uuid::new_v4())),
            false => first,
        };
        fs::copy(dir.join("paper.md"), legacy).map_err(err)?;
        let mut metadata = capture.write(output, id, &old.source_url)?;
        metadata.citation_key = old.citation_key.clone();
        validate_paper_bundle(output, &metadata)?;
        metadata.write(output)?;
        swap_in_bundle(output, dir)
    })
}

fn copy_files(from: &Path, to: &Path) -> Result<(), String> {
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
    let captured = capture(web, &metadata.source_url, Had::default(), title, cancel)?;
    check_cancelled(cancel)?;
    replace(root, id, &dir, &metadata, &captured)?;
    record_tried(root, id);
    Ok(bundle_result(id, &dir, false))
}

/// The bundle of a webpage being added: a page stored before is brought up to
/// date where that loses nothing, and otherwise kept as it is.
pub(super) fn add_web_page(
    web: &Web, root: &Path, url: &str, had: Had, cancel: &AtomicBool,
) -> Result<FetchResult, String> {
    let id = web_reference_id(url);
    if stored(root, &id).is_none_or(|(_, m)| m.converter == WEB_CONVERTER) {
        return fetch_web_bundle(root, url, had, cancel);
    }
    let updated = prepare_with(web, root, &id, had, cancel)
        .and_then(|update| update.map_or(Ok(false), |update| update.apply(root)));
    if let Err(error) = updated {
        log::warn!("Could not update a stored webpage: {error}");
    }
    check_cancelled(cancel)?;
    fetch_web_bundle(root, url, Had::default(), cancel)
}

#[cfg(test)]
mod tests;
