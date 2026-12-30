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
use super::web_pictures::{shown_size, LARGEST_PICTURES};
use super::web_update::{
    attempts, copy_files, forget_attempt, is_untouched, record_attempt, stored,
};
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
    /// The page to open: the stored one, or the frame its article is in.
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

/// Forgets an attempt, for a page the writer asked to have fetched again.
pub(super) fn forget_web_stills(root: &Path, id: &str) {
    forget_attempt(root, TRIED, id);
}

/// Records that the page was opened and these were all the pictures it gave.
pub fn record_web_stills_tried(root: &Path, plan: &StillPlan) {
    record_attempt(root, TRIED, &plan.id, &plan.replaces);
}

/// Stored webpages with a linked figure that has no picture yet, that may be
/// changed without being asked and have not been tried, each with what names
/// its text now.
pub fn web_papers_needing_stills(root: &Path) -> Vec<(String, String)> {
    let Ok(papers) = project::safe_path(root, ".research/papers") else {
        return Vec::new();
    };
    let tried = attempts(root, TRIED);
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

/// Addresses on this computer or its network, as WebKit content-rule filters
/// for the web view that photographs a page. They judge the address as
/// written: a name that resolves to such an address passes. WebKit's filters
/// have no alternation, so each range is a rule of its own.
pub const LOCAL_ADDRESS_FILTERS: [&str; 18] = [
    r"^[a-z]+://[^/]*@",
    r"^[a-z]+://localhost\.?[:/]",
    r"^[a-z]+://[^/:]*\.localhost\.?[:/]",
    r"^[a-z]+://[^/:]*\.local\.?[:/]",
    r"^[a-z]+://[^/.:\[]+\.?[:/]",
    r"^[a-z]+://\[",
    r"^[a-z]+://0\.[0-9.]+[:/]",
    r"^[a-z]+://10\.[0-9.]+[:/]",
    r"^[a-z]+://100\.6[4-9]\.[0-9.]+[:/]",
    r"^[a-z]+://100\.[7-9][0-9]\.[0-9.]+[:/]",
    r"^[a-z]+://100\.1[01][0-9]\.[0-9.]+[:/]",
    r"^[a-z]+://100\.12[0-7]\.[0-9.]+[:/]",
    r"^[a-z]+://127\.[0-9.]+[:/]",
    r"^[a-z]+://169\.254\.[0-9.]+[:/]",
    r"^[a-z]+://192\.168\.[0-9.]+[:/]",
    r"^[a-z]+://172\.1[6-9]\.[0-9.]+[:/]",
    r"^[a-z]+://172\.2[0-9]\.[0-9.]+[:/]",
    r"^[a-z]+://172\.3[01]\.[0-9.]+[:/]",
];

/// The script-drawn figures of the page at `url`, and the address of the frame
/// they are in when the page is only the window around one, by the rule its
/// text was read by.
fn drawn_on(
    download: &dyn Fn(&str) -> Result<Download, DownloadError>, url: &str,
) -> Result<(Vec<DrawnFigure>, Option<String>), DownloadError> {
    let article = |page: &Download| web_page::convert(&page.html, &page.url, None);
    let page = download(url)?;
    let own = article(&page);
    if !own.as_ref().is_some_and(web_page::WebPage::has_enough_text) {
        if let Some(address) = web_page::framed_url(&page.html, &page.url) {
            let frame = download(&address)?;
            if let Some(framed) = article(&frame).filter(web_page::WebPage::has_enough_text) {
                return Ok((framed.figures, Some(frame.url)));
            }
        }
    }
    Ok((own.map(|page| page.figures).unwrap_or_default(), None))
}

/// What to photograph for one stored page; `None` when there is nothing to.
/// The page is downloaded only to place figures its links do not.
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
    // An id that several figures share names only the first of them, so those,
    // like figures without one, are told apart by their place on the page.
    let by_place =
        |url: &str| named(url).is_none() || links.iter().filter(|link| link.url == url).count() > 1;
    let to_place = links.iter().filter(|link| by_place(link.url)).count();
    // A link that its id does not place, or one on another page than the stored
    // one (the frame the article was read from), needs the page read again.
    let unplaced = |url: &str| {
        by_place(url) || url.split_once('#').is_some_and(|(page, _)| page != metadata.source_url)
    };
    let mut open = metadata.source_url.clone();
    let mut places = Vec::new();
    if links.iter().any(|link| !link.pictured && unplaced(link.url)) {
        // A site that refuses the download still shows its page to the web
        // view, so only the figures that need the download keep their links.
        // Offline, the whole page waits.
        match drawn_on(download, &metadata.source_url) {
            Ok((drawn, frame)) => {
                places = drawn.into_iter().filter(|f: &DrawnFigure| by_place(&f.url)).collect();
                open = frame.unwrap_or(open);
            }
            Err(error) if error.offline => return Err(error.message),
            Err(_) => {}
        }
        // A page that has changed its figures gives no way to tell them apart.
        if places.len() != to_place {
            places.clear();
        }
    }
    let mut places = places.into_iter();
    let mut figures = Vec::new();
    for (index, link) in links.iter().enumerate() {
        let at = if by_place(link.url) {
            let place = places.next().and_then(|place| place.nth);
            place.map(|(index, total)| FigureAt::Nth { index, total })
        } else {
            named(link.url).map(FigureAt::Id)
        };
        if let Some(at) = at.filter(|_| !link.pictured && figures.len() < MOST_FIGURES) {
            figures.push((index, at));
        }
    }
    let plan =
        StillPlan { id: id.to_string(), replaces: metadata.paper_sha256, url: open, figures };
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
    let old = fs::read_to_string(dir.join("paper.md")).map_err(err)?;
    // Stills and the page's own pictures share the paper's size budget.
    let mut used = shown_size(&old, &dir);
    for (index, bytes) in pictures {
        let fits = bytes.len() <= LARGEST_PICTURE && used + bytes.len() <= LARGEST_PICTURES;
        if !fits || !bytes.starts_with(b"\x89PNG") {
            continue;
        }
        used += bytes.len();
        let name = format!("paper_assets/still-{}.png", &sha256_hex(&bytes)[..16]);
        names.insert(index, name.clone());
        assets.push(web_page::Asset { name, mime: "image/png", bytes, source: None });
    }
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
    record_attempt(root, TRIED, &plan.id, &metadata.paper_sha256);
    Ok(true)
}

#[cfg(test)]
mod tests;
