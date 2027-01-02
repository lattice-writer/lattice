//! A webpage's text for its bundle: read from the page's own HTML, from the
//! scraping service's rendering of it when that is too little, and as the
//! service's Markdown when neither holds an article.

use super::bundle::{PaperMetadata, ASSET_MANIFEST_SCHEMA_VERSION, FIRECRAWL_CONVERTER};
use super::bundle_assets::read_asset_manifest;
use super::markdown::{markdown_has_body, normalize_imported_markdown};
use super::web_fetch::{
    fetch_public_html, fetch_public_picture, fetch_web_html, require_public, Download,
    DownloadError,
};
use super::{check_cancelled, web_page, web_pictures};
use crate::firecrawl::ScrapedPage;
use crate::util::{err, sha256_hex};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;

/// Part of a web bundle's identity, apart from `PAPER_SCHEMA_VERSION` so that
/// changing how webpages are read does not rebuild arXiv papers.
pub(super) const WEB_CONVERTER: &str = "lattice-web@3";
/// Its earlier versions: those bundles stay readable and are offered the update.
pub(super) const EARLIER_WEB_CONVERTERS: [&str; 2] = ["lattice-web@1", "lattice-web@2"];

/// A picture's address, the referrer and the most bytes wanted; `None` for one
/// larger than that.
pub(super) type FetchPicture<'a> =
    dyn Fn(&str, &str, usize) -> Result<Option<Vec<u8>>, DownloadError> + 'a;

/// The network as a capture uses it.
pub(super) struct Web<'a> {
    pub(super) download: &'a dyn Fn(&str) -> Result<Download, DownloadError>,
    /// For an address the page itself chose.
    pub(super) linked: &'a dyn Fn(&str) -> Result<Download, DownloadError>,
    pub(super) picture: &'a FetchPicture<'a>,
    /// The page as a browser renders it, and the service's Markdown of it.
    pub(super) render: &'a dyn Fn(&str) -> Result<ScrapedPage, String>,
}

impl Web<'static> {
    pub(super) fn live() -> Self {
        Web {
            download: &fetch_web_html,
            linked: &fetch_public_html,
            picture: &fetch_public_picture,
            render: &crate::firecrawl::scrape,
        }
    }

    /// For an update nobody asked for: the address comes from the project's
    /// files, which may be someone else's.
    pub(super) fn unasked() -> Self {
        Web {
            download: &fetch_public_html,
            linked: &fetch_public_html,
            picture: &fetch_public_picture,
            render: &|url| {
                require_public(url)?;
                crate::firecrawl::scrape(url)
            },
        }
    }
}

/// What resolving the citation already got, so no page is asked for twice.
#[derive(Default)]
pub(super) struct Had {
    pub(super) download: Option<Result<Download, DownloadError>>,
    pub(super) rendered: Option<ScrapedPage>,
}

pub(super) struct Capture {
    pub(super) title: String,
    pub(super) markdown: String,
    pub(super) converter: &'static str,
    assets: Vec<web_page::Asset>,
}

/// Adds `assets` to the bundle in `dir` and rewrites its manifest. Pictures
/// already there stay: a kept `paper.legacy.md` still shows them.
pub(super) fn write_assets(dir: &Path, added: &[web_page::Asset]) -> Result<(), String> {
    fs::create_dir_all(dir.join("paper_assets")).map_err(err)?;
    let mut assets: Vec<serde_json::Value> = read_asset_manifest(dir)
        .map(|manifest| manifest.assets)
        .unwrap_or_default()
        .iter()
        .filter(|kept| added.iter().all(|asset| asset.name != kept.path))
        // One changed since it was recorded stays on disk, unlisted: a
        // listed file that does not match fails the whole bundle.
        .filter(|kept| fs::read(dir.join(&kept.path)).is_ok_and(|b| sha256_hex(&b) == kept.sha256))
        .map(|kept| serde_json::json!(kept))
        .collect();
    let mut listed = HashSet::new();
    for asset in added.iter().filter(|asset| listed.insert(&asset.name)) {
        fs::write(dir.join(&asset.name), &asset.bytes).map_err(err)?;
        let mut entry = serde_json::json!({
            "path": asset.name,
            "sha256": sha256_hex(&asset.bytes),
            "size": asset.bytes.len(),
            "type": asset.mime,
        });
        if let Some(source) = &asset.source {
            entry["source"] = source.as_str().into();
        }
        assets.push(entry);
    }
    let manifest = serde_json::json!({
        "schema_version": ASSET_MANIFEST_SCHEMA_VERSION,
        "assets": assets,
    });
    fs::write(dir.join("paper_assets/manifest.json"), format!("{manifest}\n")).map_err(err)
}

fn front_matter(title: &str, url: &str) -> Result<String, String> {
    Ok(format!(
        "---\ntitle: {}\nurl: {}\nsource: \"web\"\n---\n\n",
        serde_json::to_string(title).map_err(err)?,
        serde_json::to_string(url).map_err(err)?,
    ))
}

/// The article in `html`, or in the frame it is only the window around.
fn read_page(web: &Web, html: &str, url: &str) -> Option<web_page::WebPage> {
    read_html(web, html, url).or_else(|| {
        let frame = (web.linked)(&web_page::framed_url(html, url)?).ok()?;
        read_html(web, &frame.html, &frame.url)
    })
}

fn read_html(web: &Web, html: &str, url: &str) -> Option<web_page::WebPage> {
    let bibliography = web_page::bibliography_url(html, url)
        .and_then(|address| (web.linked)(&address).ok())
        .map(|file| file.html);
    web_page::convert(html, url, bibliography.as_deref()).filter(|page| page.has_enough_text())
}

fn own(
    page: web_page::WebPage, title: Option<String>, url: &str,
) -> Result<Capture, DownloadError> {
    let title = title.or(page.title).unwrap_or_else(|| url.to_string());
    let header = front_matter(&title, url).map_err(refused)?;
    let markdown = format!("{header}{}", page.body);
    Ok(Capture { title, markdown, converter: WEB_CONVERTER, assets: page.assets })
}

fn refused(message: String) -> DownloadError {
    DownloadError { message, offline: false }
}

/// `title` is one already known for the page, such as its citation's.
pub(super) fn capture(
    web: &Web, url: &str, had: Had, title: Option<String>, cancel: &AtomicBool,
) -> Result<Capture, DownloadError> {
    let named = |title: Option<String>| title.filter(|title| !title.trim().is_empty());
    let title =
        named(title).or_else(|| named(had.rendered.as_ref().and_then(|page| page.title.clone())));
    let direct = had.download.unwrap_or_else(|| (web.download)(url));
    if let Ok(download) = &direct {
        if let Some(page) = read_page(web, &download.html, &download.url) {
            return own(page, title, url);
        }
    }
    check_cancelled(cancel).map_err(refused)?;
    let rendered = match had.rendered {
        Some(page) => Ok(page),
        None => (web.render)(url),
    };
    let rendered = rendered.map_err(|error| {
        let (first, offline) = match &direct {
            Ok(_) => ("Lattice found no article text on this page.".to_string(), false),
            Err(direct) => (direct.message.clone(), direct.offline),
        };
        let rendering = format!("Browser-rendered extraction failed: {error}");
        let message = format!("{first}\n{rendering}");
        DownloadError { message, offline }
    })?;
    let title = title.or_else(|| named(rendered.title.clone()));
    if let Some(page) = read_page(web, &rendered.html, url) {
        return own(page, title, url);
    }
    if !markdown_has_body(&rendered.markdown) {
        return Err(refused("The webpage has no readable text.".to_string()));
    }
    let title = title.unwrap_or_else(|| url.to_string());
    let header = front_matter(&title, url).map_err(refused)?;
    let markdown = normalize_imported_markdown(&format!("{header}{}", rendered.markdown));
    Ok(Capture { title, markdown, converter: FIRECRAWL_CONVERTER, assets: Vec::new() })
}

impl Capture {
    /// Brings the pictures the text links to into the capture. `before` is the
    /// page's bundle if it has one.
    pub(super) fn keep_pictures(
        &mut self, web: &Web, url: &str, before: Option<&Path>, cancel: &AtomicBool,
    ) -> Result<(), String> {
        let kept = web_pictures::keep(web, &self.markdown, url, before, cancel)?;
        self.markdown = kept.markdown;
        self.assets.extend(kept.assets);
        Ok(())
    }

    /// Writes `paper.md`, its images and their manifest into `dir`, and says
    /// what the metadata should record of them.
    pub(super) fn write(&self, dir: &Path, id: &str, url: &str) -> Result<PaperMetadata, String> {
        fs::write(dir.join("paper.md"), &self.markdown).map_err(err)?;
        write_assets(dir, &self.assets)?;
        Ok(PaperMetadata::new(
            id,
            id,
            self.title.clone(),
            self.converter,
            "web",
            url,
            &self.markdown,
        ))
    }
}
