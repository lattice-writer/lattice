//! The pictures a stored webpage links to, kept in its `paper_assets/` so they
//! still show offline and after the page is gone. Only the addresses in the
//! text change: a picture that cannot be kept stays a web link.

use super::bundle_assets::{is_bundle_asset_path, read_asset_manifest};
use super::check_cancelled;
use super::web_bundle::Web;
use super::web_page::Asset;
use crate::util::sha256_hex;
use pulldown_cmark::{Event, Options, Parser, Tag};
use std::collections::HashMap;
use std::fs;
use std::ops::Range;
use std::path::Path;
use std::sync::atomic::AtomicBool;

/// The bundle goes into the project's history, so both sizes are bounded.
pub(super) const LARGEST_PICTURE: usize = 8 * 1024 * 1024;
pub(super) const LARGEST_PICTURES: usize = 32 * 1024 * 1024;
/// A server that has not answered this often is not waited on again.
const MOST_UNANSWERED: usize = 2;

pub(super) struct Kept {
    pub(super) markdown: String,
    pub(super) assets: Vec<Asset>,
    /// A server did not answer, so a later try may keep more.
    pub(super) unanswered: bool,
}

/// Each picture of `markdown`: where its address is written, and the address.
fn pictures(markdown: &str) -> Vec<(Range<usize>, String)> {
    let options = Options::ENABLE_FOOTNOTES
        | Options::ENABLE_TABLES
        | Options::ENABLE_MATH
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    Parser::new_ext(markdown, options)
        .into_offset_iter()
        .filter_map(|(event, range)| {
            let Event::Start(Tag::Image { dest_url, .. }) = event else {
                return None;
            };
            let written = &markdown[range.clone()];
            let after = written.rfind("](")? + 2;
            // An address written with character references is not found, and
            // stays as it is.
            let start = range.start + after + written[after..].find(&*dest_url)?;
            Some((start..start + dest_url.len(), dest_url.to_string()))
        })
        .collect()
}

/// The size of the pictures `markdown` shows from the bundle in `dir`, which
/// count towards `LARGEST_PICTURES`.
pub(super) fn shown_size(markdown: &str, dir: &Path) -> usize {
    pictures(markdown)
        .iter()
        .filter(|(_, address)| is_bundle_asset_path(Path::new(address)))
        .filter_map(|(_, address)| fs::metadata(dir.join(address)).ok())
        .map(|file| file.len() as usize)
        .sum()
}

pub(super) fn has_web_pictures(markdown: &str) -> bool {
    pictures(markdown).iter().any(|(_, address)| super::is_web_url(address))
}

/// The type the bytes themselves show, among those a bundle may hold.
fn picture_type(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(("png", "image/png"));
    }
    if bytes.starts_with(b"\xff\xd8\xff") {
        return Some(("jpg", "image/jpeg"));
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(("gif", "image/gif"));
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        return Some(("webp", "image/webp"));
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_ascii_lowercase();
    let head = head.trim_start_matches('\u{feff}').trim_start();
    let drawing = ["<svg", "<?xml", "<!--", "<!doctype svg"].iter().any(|s| head.starts_with(s))
        && head.contains("<svg")
        && !head.contains("<html");
    drawing.then_some(("svg", "image/svg+xml"))
}

fn asset(bytes: Vec<u8>, address: &str) -> Option<Asset> {
    let (extension, mime) = picture_type(&bytes)?;
    // Named by its bytes, so a picture kept for an older text is never
    // overwritten by a different one.
    let name = format!("paper_assets/figure-{}.{extension}", &sha256_hex(&bytes)[..16]);
    Some(Asset { name, mime, bytes, source: Some(address.to_string()) })
}

/// The copy an earlier capture of this page kept of `address`.
fn saved(before: Option<&Path>, address: &str) -> Option<Asset> {
    let dir = before?;
    let entry = read_asset_manifest(dir)
        .ok()?
        .assets
        .into_iter()
        .find(|entry| entry.source.as_deref() == Some(address))?;
    if !is_bundle_asset_path(Path::new(&entry.path)) {
        return None;
    }
    let bytes = fs::read(dir.join(&entry.path)).ok()?;
    if sha256_hex(&bytes) != entry.sha256 {
        return None;
    }
    asset(bytes, address)
}

/// `markdown` with every picture it can keep pointing into `paper_assets/`.
/// `page` is where the text came from, and `before` its bundle if it has one.
pub(super) fn keep(
    web: &Web, markdown: &str, page: &str, before: Option<&Path>, cancel: &AtomicBool,
) -> Result<Kept, String> {
    let found = pictures(markdown);
    let mut used = before.map_or(0, |dir| shown_size(markdown, dir));
    let referrer = reqwest::Url::parse(page)
        .map(|url| format!("{}/", url.origin().ascii_serialization()))
        .unwrap_or_default();
    let mut assets: Vec<Asset> = Vec::new();
    let mut names: HashMap<&str, Option<String>> = HashMap::new();
    let mut silent: HashMap<String, usize> = HashMap::new();
    let mut unanswered = false;
    for (_, address) in found.iter().filter(|(_, address)| super::is_web_url(address)) {
        if names.contains_key(address.as_str()) {
            continue;
        }
        check_cancelled(cancel)?;
        let room = LARGEST_PICTURE.min(LARGEST_PICTURES.saturating_sub(used));
        let host = reqwest::Url::parse(address)
            .ok()
            .and_then(|url| url.host_str().map(str::to_string))
            .unwrap_or_default();
        let fetched = if room == 0 {
            None
        } else if silent.get(&host).is_some_and(|times| *times >= MOST_UNANSWERED) {
            saved(before, address)
        } else {
            match (web.picture)(address, &referrer, room) {
                // Too large now, or an error page in its place: the copy from
                // before still serves.
                Ok(bytes) => {
                    bytes.and_then(|bytes| asset(bytes, address)).or_else(|| saved(before, address))
                }
                Err(error) => {
                    if error.offline {
                        unanswered = true;
                        *silent.entry(host).or_default() += 1;
                    }
                    saved(before, address)
                }
            }
        };
        let fetched = fetched.filter(|asset| asset.bytes.len() <= room);
        names.insert(address, fetched.as_ref().map(|asset| asset.name.clone()));
        if let Some(asset) = fetched {
            if assets.iter().all(|kept| kept.name != asset.name) {
                used += asset.bytes.len();
                assets.push(asset);
            }
        }
    }
    let mut text = markdown.to_string();
    for (range, address) in found.iter().rev() {
        if let Some(Some(name)) = names.get(address.as_str()) {
            text.replace_range(range.clone(), name);
        }
    }
    Ok(Kept { markdown: text, assets, unanswered })
}

#[cfg(test)]
mod tests;
