//! Still pictures of the figures a stored webpage's scripts draw.
//!
//! The converter leaves a link to the page where such a figure was. The native
//! app photographs the figures in a hidden web view and hands the pictures
//! here, where one is added above each link. Nothing else in the text changes,
//! a text that holds anything of the writer's is left alone, and with no
//! picture to add nothing is written.

use super::bundle::{build_in_scratch, swap_in_bundle};
use super::bundle_assets::validate_paper_bundle;
use super::web_bundle::{write_assets, WEB_CONVERTER};
use super::web_fetch::{fetch_public_html, require_public, Download, DownloadError};
use super::web_page::{self, DrawnFigure, DRAWN_FIGURE};
use super::web_update::{copy_files, is_untouched, stored};
use crate::project;
use crate::util::{err, sha256_hex};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// The text each stored page had when its figures were last photographed, so a
/// figure that cannot be is not tried again until the text changes. A cache:
/// deleting it only means trying again.
const TRIED: &str = ".research/cache/web-stills.json";

/// A long page must not hold the hidden web view for minutes.
const MOST_FIGURES: usize = 24;

/// A picture larger than this is not kept: the bundle lives in the project's
/// Git history.
const LARGEST_PICTURE: usize = 4 * 1024 * 1024;

/// How the web view finds one figure on the live page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FigureAt {
    /// The element's id, percent-encoded as the link writes it.
    Id(String),
    /// The `index`th of the page's `total` `figure` elements.
    Nth { index: usize, total: usize },
}

/// The figures of one stored page still to be photographed.
#[derive(Debug)]
pub struct StillPlan {
    id: String,
    replaces: String,
    /// The page to open.
    pub url: String,
    /// Each figure, with the place of its link among the text's links.
    pub figures: Vec<(usize, FigureAt)>,
}

impl StillPlan {
    /// The project-relative path `apply_web_stills` rewrites.
    pub fn paper_path(&self) -> String {
        format!(".research/papers/{}/paper.md", self.id)
    }
}

/// A line that links a script-drawn figure.
struct Link<'a> {
    line: usize,
    /// The quote marks and indent the line sits in.
    prefix: &'a str,
    url: &'a str,
    pictured: bool,
}

fn prefix_of(line: &str) -> (&str, &str) {
    line.split_at(line.len() - line.trim_start_matches([' ', '>']).len())
}

fn links(markdown: &str) -> Vec<Link<'_>> {
    let mut found = Vec::new();
    let mut before = "";
    for (line, text) in markdown.split('\n').enumerate() {
        let (prefix, rest) = prefix_of(text);
        let url = rest
            .strip_prefix('[')
            .and_then(|rest| rest.strip_prefix(DRAWN_FIGURE))
            .and_then(|rest| rest.strip_prefix("]("))
            .and_then(|rest| rest.strip_suffix(')'))
            .filter(|url| !url.contains([' ', ')']));
        if let Some(url) = url {
            let pictured = before.starts_with("![") && before.contains("](paper_assets/still-");
            found.push(Link { line, prefix, url, pictured });
        }
        if !rest.is_empty() {
            before = rest;
        }
    }
    found
}

/// `markdown` with each picture's line, and the blank line after it, set above
/// its link.
fn with_pictures(markdown: &str, pictures: &BTreeMap<usize, String>) -> String {
    let links = links(markdown);
    let mut lines: Vec<String> = markdown.split('\n').map(str::to_string).collect();
    for (index, name) in pictures.iter().rev() {
        let Some(link) = links.get(*index).filter(|link| !link.pictured) else {
            continue;
        };
        let picture = format!("{}![Figure from the web page]({name})", link.prefix);
        let blank = link.prefix.trim_end().to_string();
        lines.splice(link.line..link.line, [picture, blank]);
    }
    lines.join("\n")
}

fn tried(root: &Path) -> BTreeMap<String, String> {
    project::safe_path(root, TRIED)
        .ok()
        .and_then(|path| fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write_tried(root: &Path, record: &BTreeMap<String, String>) {
    let written = project::creation_path(root, TRIED).and_then(|path| {
        fs::create_dir_all(path.parent().unwrap_or(root)).map_err(err)?;
        fs::write(path, serde_json::to_vec_pretty(record).map_err(err)?).map_err(err)
    });
    if let Err(error) = written {
        log::warn!("Could not record a figure capture: {error}");
    }
}

fn record(root: &Path, id: &str, text: &str) {
    let mut record = tried(root);
    record.insert(id.to_string(), text.to_string());
    write_tried(root, &record);
}

/// Forgets an attempt, for a page the writer asked to have fetched again.
pub(super) fn forget_web_stills(root: &Path, id: &str) {
    let mut record = tried(root);
    if record.remove(id).is_some() {
        write_tried(root, &record);
    }
}

/// Records that the page was opened and these were all the pictures it gave.
pub fn record_web_stills_tried(root: &Path, plan: &StillPlan) {
    record(root, &plan.id, &plan.replaces);
}

/// Stored webpages with a linked figure that has no picture yet, that may be
/// changed without being asked and have not been tried, each with what names
/// its text now.
pub fn web_papers_needing_stills(root: &Path) -> Vec<(String, String)> {
    let Ok(papers) = project::safe_path(root, ".research/papers") else {
        return Vec::new();
    };
    let tried = tried(root);
    let mut ids: Vec<(String, String)> = fs::read_dir(papers)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter_map(|id| {
            let (dir, metadata) = stored(root, &id)?;
            let wanted = metadata.converter == WEB_CONVERTER
                && tried.get(&id) != Some(&metadata.paper_sha256)
                && fs::read_to_string(dir.join("paper.md"))
                    .is_ok_and(|text| links(&text).iter().any(|link| !link.pictured))
                && is_untouched(root, &id, &dir, &metadata);
            wanted.then_some((id, metadata.paper_sha256))
        })
        .collect();
    ids.sort();
    ids
}

/// What to photograph for one stored page; `None` when there is nothing to.
/// The page is downloaded only to place figures that have no id.
pub fn plan_web_stills(root: &Path, id: &str) -> Result<Option<StillPlan>, String> {
    plan_with(&fetch_public_html, root, id)
}

pub(super) fn plan_with(
    download: &dyn Fn(&str) -> Result<Download, DownloadError>, root: &Path, id: &str,
) -> Result<Option<StillPlan>, String> {
    let Some((dir, metadata)) = stored(root, id) else {
        return Ok(None);
    };
    if metadata.converter != WEB_CONVERTER || !is_untouched(root, id, &dir, &metadata) {
        return Ok(None);
    }
    // The address comes from the project's files, which may be someone else's.
    require_public(&metadata.source_url)?;
    let text = fs::read_to_string(dir.join("paper.md")).map_err(err)?;
    let links = links(&text);
    let named = |url: &str| url.split_once('#').map(|(_, id)| id.to_string());
    let nameless = links.iter().filter(|link| named(link.url).is_none()).count();
    let mut places = Vec::new();
    if links.iter().any(|link| !link.pictured && named(link.url).is_none()) {
        let page = download(&metadata.source_url).map_err(|error| error.message)?;
        let drawn = web_page::convert(&page.html, &page.url, None)
            .map(|page| page.figures)
            .unwrap_or_default();
        places = drawn.into_iter().filter(|f: &DrawnFigure| named(&f.url).is_none()).collect();
        // A page that has changed its figures gives no way to tell them apart.
        if places.len() != nameless {
            places.clear();
        }
    }
    let mut places = places.into_iter();
    let mut figures = Vec::new();
    for (index, link) in links.iter().enumerate() {
        let at = match named(link.url) {
            Some(id) => Some(FigureAt::Id(id)),
            None => places
                .next()
                .and_then(|place| place.nth)
                .map(|(index, total)| FigureAt::Nth { index, total }),
        };
        if let Some(at) = at.filter(|_| !link.pictured && figures.len() < MOST_FIGURES) {
            figures.push((index, at));
        }
    }
    let plan = StillPlan {
        id: id.to_string(),
        replaces: metadata.paper_sha256,
        url: metadata.source_url,
        figures,
    };
    if plan.figures.is_empty() {
        record_web_stills_tried(root, &plan);
        return Ok(None);
    }
    Ok(Some(plan))
}

/// Adds the PNG `pictures`, each given with the place of its link, to the
/// stored text, if it is still the writer's to lose nothing by. The caller
/// holds off while the file has unsaved edits.
pub fn apply_web_stills(
    root: &Path, plan: &StillPlan, pictures: Vec<(usize, Vec<u8>)>,
) -> Result<bool, String> {
    let Some((dir, mut metadata)) = stored(root, &plan.id) else {
        return Ok(false);
    };
    if metadata.paper_sha256 != plan.replaces || !is_untouched(root, &plan.id, &dir, &metadata) {
        return Ok(false);
    }
    let mut names = BTreeMap::new();
    let mut assets = Vec::new();
    for (index, bytes) in pictures {
        if bytes.len() > LARGEST_PICTURE || !bytes.starts_with(b"\x89PNG") {
            continue;
        }
        let name = format!("paper_assets/still-{}.png", &sha256_hex(&bytes)[..16]);
        names.insert(index, name.clone());
        assets.push(web_page::Asset { name, mime: "image/png", bytes, source: None });
    }
    let old = fs::read_to_string(dir.join("paper.md")).map_err(err)?;
    let text = with_pictures(&old, &names);
    if text == old {
        record_web_stills_tried(root, plan);
        return Ok(false);
    }
    metadata.paper_sha256 = sha256_hex(&text);
    build_in_scratch(root, |output| {
        copy_files(&dir, output)?;
        write_assets(output, &assets)?;
        fs::write(output.join("paper.md"), &text).map_err(err)?;
        validate_paper_bundle(output, &metadata)?;
        metadata.write(output)?;
        swap_in_bundle(output, &dir)
    })?;
    record(root, &plan.id, &metadata.paper_sha256);
    Ok(true)
}

#[cfg(test)]
mod tests;
