//! Full-text bundles under `.research/papers/<key>/`: `paper.md`, an optional
//! `blog.md` (the alphaXiv overview), `paper_assets/` with its manifest, and
//! `metadata.json`, which is what makes a bundle a reusable cache entry.

use super::bundle_assets::{reset_asset_manifest, validate_paper_bundle};
use super::convert::{convert_paper, download_pdf_bytes, download_pdf_text, serves_pdf};
use super::ids::{arxiv_base_id, parse_arxiv_id, validate_arxiv_id};
use super::markdown::{
    localize_arxiv_fragment_links, markdown_has_body, normalize_imported_markdown, parse_title,
    prefixed_line, with_title,
};
use super::pdf_text::{pdf_text, TextGap};
use super::web_bundle::{capture, Had, Web, EARLIER_WEB_CONVERTERS, WEB_CONVERTER};
use super::web_update::record_tried;
use super::{check_cancelled, is_web_url, official_arxiv_title};
use crate::util::err;
use crate::util::{sha256_hex, swap_in_dir, DirSwapError};
use crate::{alphaxiv, commands, project};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use uuid::Uuid;

/// Bump whenever import-time normalization (`markdown::normalize_imported_markdown`)
/// or the converters' output shape changes: a bundle from an older schema is
/// rebuilt on its next fetch rather than kept with the old artifacts.
pub(super) const PAPER_SCHEMA_VERSION: u32 = 8;
pub(super) const ASSET_MANIFEST_SCHEMA_VERSION: u32 = 1;
pub(super) const EMPTY_ASSET_MANIFEST: &str = "{\"schema_version\":1,\"assets\":[]}\n";
/// The converter recorded on bundles built from the PDF text layer. Like the
/// arxiv2md requirement in `commands`, this string is part of cache identity:
/// bump it with either parser dependency so old bundles rebuild.
pub(super) const PDF_CONVERTER: &str = "pdf-inspector@1.17.0";
/// Bundles the previous converter built stay readable.
const ANYDOC_CONVERTER: &str = "anydoc@0.1.9/pdf-inspector@1.17.0";
/// The converter recorded on webpage captures (see firecrawl.rs). Versioned
/// by API generation, not by crate: the scrape output changes when the
/// service's endpoint does.
pub(super) const FIRECRAWL_CONVERTER: &str = "firecrawl-v2";
pub(super) const KNOWN_CONVERTERS: [&str; 8] = [
    commands::ARXIV2MD.requirement,
    commands::ARXIV_SOURCE2MD.requirement,
    PDF_CONVERTER,
    ANYDOC_CONVERTER,
    FIRECRAWL_CONVERTER,
    EARLIER_WEB_CONVERTERS[0],
    EARLIER_WEB_CONVERTERS[1],
    WEB_CONVERTER,
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PaperMetadata {
    pub(super) arxiv_id: String,
    pub(super) requested_arxiv_id: String,
    #[serde(default)]
    pub(super) title: String,
    pub(super) schema_version: u32,
    pub(super) complete: bool,
    #[serde(default)]
    pub(super) converter: String,
    /// What the markdown was derived from: `arxiv-html` for a LaTeXML
    /// rendering, `arxiv-source` for the TeX parser, `arxiv-pdf` for the
    /// text-layer fallback, `pdf-text-layer` for a direct PDF URL, or `web`
    /// for a scraped page. Empty on older, HTML-derived bundles.
    #[serde(default)]
    pub(super) source: String,
    /// The page a `web` bundle captured. This is the join key back to the
    /// bibliography: a webpage citation has no arXiv id, so `list_papers`
    /// matches its `url` field against this.
    #[serde(default)]
    pub(super) source_url: String,
    /// The citation the text was fetched or attached for. The entry may name
    /// the bundle no other way: a local PDF from Zotero has no arXiv id or
    /// URL, and the citation format drops both from published entries.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(super) citation_key: String,
    /// The PDF was added from a file and no public record of the paper was
    /// found: the library says so beside its row.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) local_only: bool,
    /// The pages of the source PDF the text lacks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) text_gap: Option<TextGap>,
    #[serde(default)]
    pub(super) paper_sha256: String,
    #[serde(default)]
    pub(super) asset_manifest_schema_version: u32,
}

impl PaperMetadata {
    /// Metadata for a complete bundle whose `paper.md` holds `markdown`.
    pub(super) fn new(
        key: &str, requested: &str, title: String, converter: &str, source: &str, source_url: &str,
        markdown: &str,
    ) -> Self {
        Self {
            arxiv_id: key.to_string(),
            requested_arxiv_id: requested.to_string(),
            title,
            schema_version: PAPER_SCHEMA_VERSION,
            complete: true,
            converter: converter.to_string(),
            source: source.to_string(),
            source_url: source_url.to_string(),
            citation_key: String::new(),
            local_only: false,
            text_gap: None,
            paper_sha256: sha256_hex(markdown),
            asset_manifest_schema_version: ASSET_MANIFEST_SCHEMA_VERSION,
        }
    }

    pub(super) fn read(dir: &Path) -> Option<Self> {
        serde_json::from_str(&fs::read_to_string(dir.join("metadata.json")).ok()?).ok()
    }

    pub(super) fn write(&self, dir: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self).map_err(err)?;
        fs::write(dir.join("metadata.json"), format!("{json}\n")).map_err(err)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FetchResult {
    pub arxiv_id: String,
    pub paper_path: String,
    pub blog_path: Option<String>,
    pub reused: bool,
    /// The pages of the source PDF the text lacks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_gap: Option<TextGap>,
}

/// Record on the bundle `key` that its text is `citation_key`'s. Best effort:
/// the text is in place either way, and the library has other ways to join it.
pub(super) fn record_citation(root: &Path, key: &str, citation_key: &str) {
    let Ok(dir) = project::safe_path(root, &format!(".research/papers/{key}")) else {
        return;
    };
    let mut metadata = match PaperMetadata::read(&dir) {
        Some(metadata) => metadata,
        // An overview cached alone has no metadata yet. Left incomplete, so a
        // later fetch still tries for the full text.
        None if !dir.join("metadata.json").exists() && dir.is_dir() => {
            PaperMetadata { arxiv_id: key.to_string(), ..Default::default() }
        }
        None => return,
    };
    if metadata.citation_key == citation_key {
        return;
    }
    metadata.citation_key = citation_key.to_string();
    if let Err(error) = metadata.write(&dir) {
        log::warn!("Could not record which citation a paper's text belongs to: {error}");
    }
}

/// Cache a complete, unfiltered arxiv2md conversion without touching the
/// bibliography. `progress` receives "fulltext" and "overview" as the fetch
/// enters each network-bound step; setting `cancel` stops it with nothing
/// written.
pub fn fetch_paper(
    root: &Path, requested: &str, progress: &dyn Fn(&str), cancel: &AtomicBool,
) -> Result<FetchResult, String> {
    fetch_arxiv_bundle(root, requested, progress, cancel)
}

pub(super) fn fetch_arxiv_bundle(
    root: &Path, requested: &str, progress: &dyn Fn(&str), cancel: &AtomicBool,
) -> Result<FetchResult, String> {
    check_cancelled(cancel)?;
    let requested =
        parse_arxiv_id(requested).ok_or_else(|| "Enter a valid arXiv id or URL.".to_string())?;
    validate_arxiv_id(&requested)?;
    let base = arxiv_base_id(&requested).to_string();
    // creation_path rather than safe_path: a legacy id (`cs/9901002`) nests
    // its bundle one level deeper, and safe_path refuses to look through an
    // intermediate directory that does not exist yet.
    let dir = project::creation_path(root, &format!(".research/papers/{base}"))?;
    let cached = PaperMetadata::read(&dir);
    let reusable = cached.as_ref().is_some_and(|m| {
        m.schema_version == PAPER_SCHEMA_VERSION
            && m.complete
            && m.arxiv_id.eq_ignore_ascii_case(&base)
            && file_has_body(&dir.join("paper.md"))
            && (requested == base || m.requested_arxiv_id.eq_ignore_ascii_case(&requested))
            && validate_paper_bundle(&dir, m).is_ok()
    });
    if reusable {
        return Ok(bundle_result(&base, &dir, true));
    }
    progress("fulltext");
    check_cancelled(cancel)?;
    build_in_scratch(root, |output_dir| {
        // The overview is independent of the conversion and an order of
        // magnitude cheaper; fetching it concurrently hides its latency
        // entirely behind arxiv2md's download-and-convert work.
        let overview = std::thread::spawn({
            let base = base.clone();
            move || alphaxiv::fetch_overview(&base)
        });
        let listed_title = std::thread::spawn({
            let requested = requested.clone();
            move || official_arxiv_title(&requested)
        });
        let output_path = output_dir.join("paper.md");
        let conversion = convert_paper(&requested, &base, output_dir, &output_path, cancel);
        let blog = overview.join().ok().and_then(Result::ok).flatten();
        check_cancelled(cancel)?;
        let conversion = match conversion {
            Ok(conversion) => conversion,
            // A useful overview must survive failure of every full-text
            // converter. Do not replace an existing (possibly edited) bundle,
            // and leave it incomplete so a later fetch can retry.
            Err(error) => return cache_overview_without_full_text(&dir, blog.as_deref(), &error),
        };
        let markdown = localize_arxiv_fragment_links(
            &normalize_imported_markdown(&conversion.markdown),
            &base,
        );
        let (markdown, title) = match listed_title.join().ok().flatten() {
            Some(title) => (with_title(&markdown, &title), title),
            None => {
                let title = parse_title(&markdown).unwrap_or_else(|| format!("arXiv {base}"));
                (markdown, title)
            }
        };
        fs::write(&output_path, &markdown).map_err(err)?;
        let metadata = PaperMetadata {
            citation_key: cached.as_ref().map(|m| m.citation_key.clone()).unwrap_or_default(),
            ..PaperMetadata::new(
                &base,
                &requested,
                title,
                conversion.converter,
                conversion.source,
                "",
                &markdown,
            )
        };
        validate_paper_bundle(output_dir, &metadata)?;
        metadata.write(output_dir)?;
        progress("overview");
        if let Some(blog) = blog {
            fs::write(output_dir.join("blog.md"), blog).map_err(err)?;
        } else if dir.join("blog.md").is_file() {
            fs::copy(dir.join("blog.md"), output_dir.join("blog.md")).map_err(err)?;
        }
        keep_manual_versions(&dir, output_dir, cached.as_ref())?;
        // The last moment a Cancel can land: past the swap the paper is in.
        check_cancelled(cancel)?;
        swap_in_bundle(output_dir, &dir)
    })?;
    Ok(bundle_result(&base, &dir, false))
}

/// Atomic replacement must not erase earlier manual-version backups
/// (`paper.legacy*.md`). If the current paper was edited since it was built,
/// keep that version too, under a fresh name rather than replacing an older
/// backup.
fn keep_manual_versions(
    dir: &Path, output_dir: &Path, cached: Option<&PaperMetadata>,
) -> Result<(), String> {
    if dir.is_dir() {
        for entry in fs::read_dir(dir).map_err(err)? {
            let entry = entry.map_err(err)?;
            let file_name = entry.file_name();
            let Some(file_name) = file_name.to_str() else {
                continue;
            };
            if entry.file_type().map_err(err)?.is_file()
                && file_name.starts_with("paper.legacy")
                && file_name.ends_with(".md")
            {
                fs::copy(entry.path(), output_dir.join(file_name)).map_err(err)?;
            }
        }
    }
    let current = dir.join("paper.md");
    let edited = |metadata: &PaperMetadata| {
        metadata.paper_sha256.is_empty()
            || fs::read(&current)
                .ok()
                .is_none_or(|bytes| sha256_hex(&bytes) != metadata.paper_sha256)
    };
    if current.is_file() && cached.is_none_or(edited) {
        let default_legacy = output_dir.join("paper.legacy.md");
        let legacy_path = if default_legacy.exists() {
            output_dir.join(format!("paper.legacy.{}.md", Uuid::new_v4()))
        } else {
            default_legacy
        };
        fs::copy(&current, legacy_path).map_err(err)?;
    }
    Ok(())
}

pub(super) fn cache_overview_without_full_text(
    dir: &Path, blog: Option<&str>, error: &str,
) -> Result<(), String> {
    if file_has_body(&dir.join("blog.md")) {
        return Ok(());
    }
    let blog = blog.filter(|blog| markdown_has_body(blog)).ok_or_else(|| error.to_string())?;
    fs::create_dir_all(dir).map_err(err)?;
    fs::write(dir.join("blog.md"), blog).map_err(err)
}

/// The bundle directory name for a captured webpage: a stable digest of the
/// URL, in a shape `validate_paper_key` can recognize. Everything downstream
/// (tabs, read_paper, library paths) already keys bundles by this string, so a
/// webpage rides the same rails as an arXiv id.
pub(super) fn web_reference_id(url: &str) -> String {
    format!("web-{}", &sha256_hex(url.trim())[..16])
}

/// A direct link to a PDF outside arXiv; arXiv PDFs keep their
/// identifier-based citation and semantic conversion.
pub(super) fn is_pdf_url(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.path().to_ascii_lowercase().ends_with(".pdf")
            && !matches!(url.host_str(), Some("arxiv.org" | "www.arxiv.org" | "export.arxiv.org"))
    })
}

/// Whether the server is worth asking what `url` serves: an http(s) link
/// whose address does not already settle it. arXiv's own pages keep their
/// identifier-based citation.
pub(super) fn may_serve_pdf(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && !matches!(url.host_str(), Some("arxiv.org" | "www.arxiv.org" | "export.arxiv.org"))
    })
}

/// Capture a webpage or direct PDF as a bundle under `.research/papers/web-…`.
///
/// AlphaXiv URLs use its native overview API and optional PDF rather than a
/// generic webpage scrape. Both resources can succeed independently.
pub fn fetch_web_reference(
    root: &Path, url: &str, cancel: &AtomicBool,
) -> Result<FetchResult, String> {
    fetch_web_bundle(root, url, Had::default(), cancel)
}

/// `had` is what the citation resolver already got, so the page is not asked
/// for twice.
pub(super) fn fetch_web_bundle(
    root: &Path, url: &str, had: Had, cancel: &AtomicBool,
) -> Result<FetchResult, String> {
    fetch_bundle(root, url, had, None, cancel)
}

/// A bundle for a link already known to serve a PDF, whatever its address
/// says, so the server is not asked again what it serves.
pub(super) fn fetch_pdf_bundle(
    root: &Path, url: &str, cancel: &AtomicBool,
) -> Result<FetchResult, String> {
    fetch_bundle(root, url, Had::default(), Some(true), cancel)
}

/// `known_pdf` is `None` when the address alone has to say, then the server.
fn fetch_bundle(
    root: &Path, url: &str, had: Had, known_pdf: Option<bool>, cancel: &AtomicBool,
) -> Result<FetchResult, String> {
    check_cancelled(cancel)?;
    let canonical_url = alphaxiv::paper_id_from_url(url.trim())
        .map(|id| format!("https://www.alphaxiv.org/abs/{}", arxiv_base_id(&id)));
    let url = canonical_url.as_deref().unwrap_or(url.trim());
    if !is_web_url(url) {
        return Err("Enter an http(s) URL.".to_string());
    }
    let id = web_reference_id(url);
    let dir = project::creation_path(root, &format!(".research/papers/{id}"))?;
    // A page can change under its URL, but a citation wants the text that was
    // cited: reuse any complete capture. A fresh one is taken by deleting the
    // bundle or, for a webpage, by "Fetch web page again".
    let cached = PaperMetadata::read(&dir);
    let reusable = cached.as_ref().is_some_and(|m| {
        m.schema_version == PAPER_SCHEMA_VERSION
            && m.complete
            && m.source_url == url
            && (file_has_body(&dir.join("paper.md"))
                || file_has_body(&dir.join("blog.md"))
                // A scan's bundle has no text to have.
                || (m.text_gap.is_some() && dir.join(super::attach::ORIGINAL_PDF).is_file()))
            && validate_paper_bundle(&dir, m).is_ok()
    });
    // A stored webpage is the writer's, edited or not; only `web_update`
    // replaces its text.
    let stored_page = cached.as_ref().is_some_and(|m| {
        m.source == "web" && m.source_url == url && file_has_body(&dir.join("paper.md"))
    });
    if reusable || stored_page {
        return Ok(bundle_result(&id, &dir, true));
    }
    let alphaxiv_id = alphaxiv::paper_id_from_url(url);
    let is_pdf = alphaxiv_id.is_none()
        && known_pdf.unwrap_or_else(|| {
            let unread = had.rendered.is_none() && !matches!(had.download, Some(Ok(_)));
            is_pdf_url(url) || (unread && may_serve_pdf(url) && serves_pdf(url))
        });
    if alphaxiv_id.is_none() && !is_pdf {
        return fetch_page(root, &id, &dir, url, had, cached, cancel);
    }
    build_in_scratch(root, |output_dir| {
        let mut blog = None;
        let mut original_pdf = None;
        // Direct PDFs have no HTML title and must not go through the webpage
        // scraper. Reuse its URL-keyed bundle so readers and bibliography joins
        // keep the same contract, without pretending the PDF is an arXiv work.
        let mut gap = None;
        let (title, body) = if let Some(paper_id) = &alphaxiv_id {
            let paper = alphaxiv::resolve_paper(paper_id)?
                .ok_or_else(|| "The alphaXiv paper was not found.".to_string())?;
            blog = fs::read_to_string(dir.join("blog.md"))
                .ok()
                .filter(|blog| markdown_has_body(blog))
                .or_else(|| {
                    alphaxiv::fetch_paper_overview(&paper).unwrap_or_else(|error| {
                        log::debug!("alphaXiv overview unavailable: {error}");
                        None
                    })
                });
            check_cancelled(cancel)?;
            let pdf_url = format!("https://www.alphaxiv.org/abs/{}.pdf", paper.universal_id);
            let body = match download_pdf_text(&pdf_url) {
                Ok(text) if markdown_has_body(&text.body) => {
                    let body = text.marked_body();
                    gap = text.gap;
                    body
                }
                result if blog.is_some() => {
                    log::debug!("alphaXiv PDF unavailable; keeping overview: {:?}", result.err());
                    String::new()
                }
                Err(error) => return Err(error),
                Ok(_) => return Err("The alphaXiv PDF has no readable text.".into()),
            };
            (paper.title, body)
        } else {
            let bytes = download_pdf_bytes(url)?;
            let text = pdf_text(&bytes)?;
            original_pdf = Some(bytes);
            let file_name = || {
                let path = url.split(['?', '#']).next().unwrap_or(url);
                path.rsplit('/').next().unwrap_or(url).to_string()
            };
            let title = prefixed_line(&text.body, "# ").unwrap_or_else(file_name);
            let body = text.marked_body();
            gap = text.gap;
            (title, body)
        };
        check_cancelled(cancel)?;
        let markdown = normalize_imported_markdown(&format!(
            "---\ntitle: {}\nurl: {}\nsource: \"pdf-text-layer\"\n{}---\n\n{body}",
            serde_json::to_string(&title).map_err(err)?,
            serde_json::to_string(url).map_err(err)?,
            pdf_fidelity(gap.as_ref()),
        ));
        fs::write(output_dir.join("paper.md"), &markdown).map_err(err)?;
        if let Some(blog) = blog {
            fs::write(output_dir.join("blog.md"), blog).map_err(err)?;
        }
        // The reader shows the very PDF the text came from, as for a PDF
        // attached from disk.
        if let Some(bytes) = original_pdf {
            fs::write(output_dir.join(super::attach::ORIGINAL_PDF), bytes).map_err(err)?;
        }
        reset_asset_manifest(output_dir)?;
        let metadata = PaperMetadata {
            complete: markdown_has_body(&body) || gap.is_some(),
            text_gap: gap,
            citation_key: cached.as_ref().map(|m| m.citation_key.clone()).unwrap_or_default(),
            ..PaperMetadata::new(&id, &id, title, PDF_CONVERTER, "pdf-text-layer", url, &markdown)
        };
        keep_manual_versions(&dir, output_dir, cached.as_ref())?;
        validate_paper_bundle(output_dir, &metadata)?;
        metadata.write(output_dir)?;
        check_cancelled(cancel)?;
        swap_in_bundle(output_dir, &dir)
    })?;
    Ok(bundle_result(&id, &dir, false))
}

fn fetch_page(
    root: &Path, id: &str, dir: &Path, url: &str, had: Had, cached: Option<PaperMetadata>,
    cancel: &AtomicBool,
) -> Result<FetchResult, String> {
    let web = Web::live();
    let mut captured = capture(&web, url, had, None, cancel)?;
    captured.keep_pictures(&web, url, Some(dir), cancel)?;
    check_cancelled(cancel)?;
    build_in_scratch(root, |output_dir| {
        let mut metadata = captured.write(output_dir, id, url)?;
        metadata.citation_key = cached.as_ref().map(|m| m.citation_key.clone()).unwrap_or_default();
        validate_paper_bundle(output_dir, &metadata)?;
        metadata.write(output_dir)?;
        keep_manual_versions(dir, output_dir, cached.as_ref())?;
        check_cancelled(cancel)?;
        swap_in_bundle(output_dir, dir)
    })?;
    // The service's Markdown was the best there was; the update on project
    // open need not ask again.
    if captured.converter != WEB_CONVERTER {
        record_tried(root, id);
    }
    Ok(bundle_result(id, dir, false))
}

/// The frontmatter line saying what a PDF's text can be trusted for.
fn pdf_fidelity(gap: Option<&TextGap>) -> String {
    let said = match gap {
        Some(gap) if gap.no_text => gap.note(),
        _ => "Converted from the PDF text layer. Figures are absent and equations may be garbled; verify against the PDF before quoting.".to_string(),
    };
    format!("fidelity: \"{said}\"\n")
}

/// Build a bundle in a scratch directory beside the library. Everything up to
/// the final swap happens there, and a failure on any path must not strand a
/// `.fetch-*` directory in the project.
pub(super) fn build_in_scratch(
    root: &Path, build: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let papers_root = project::safe_path(root, ".research/papers")?;
    let temp_root = papers_root.join(format!(".fetch-{}", Uuid::new_v4()));
    let output_dir = temp_root.join("output");
    fs::create_dir_all(&output_dir).map_err(err)?;
    let built = build(&output_dir);
    let _ = fs::remove_dir_all(&temp_root);
    built
}

/// Replace `dir` with the finished bundle, restoring the old one if the move
/// fails. A backup that cannot be deleted is left behind rather than failing
/// a fetch whose bundle is already in place.
pub(super) fn swap_in_bundle(output_dir: &Path, dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir.parent().unwrap()).map_err(err)?;
    match swap_in_dir(output_dir, dir, &format!("old-{}", Uuid::new_v4())) {
        Ok(()) | Err(DirSwapError::RemoveBackup(_)) => Ok(()),
        Err(DirSwapError::Inspect(error) | DirSwapError::Backup(error)) => Err(err(error)),
        Err(DirSwapError::Activate { error, .. }) => Err(err(error)),
    }
}

pub(super) fn bundle_result(key: &str, dir: &Path, reused: bool) -> FetchResult {
    let path = |file: &str| format!(".research/papers/{key}/{file}");
    FetchResult {
        arxiv_id: key.to_string(),
        paper_path: if file_has_body(&dir.join("paper.md")) {
            path("paper.md")
        } else {
            String::new()
        },
        blog_path: dir.join("blog.md").is_file().then(|| path("blog.md")),
        reused,
        text_gap: PaperMetadata::read(dir).and_then(|metadata| metadata.text_gap),
    }
}

pub(super) fn file_has_body(path: &Path) -> bool {
    fs::read_to_string(path).ok().is_some_and(|markdown| markdown_has_body(&markdown))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::papers::library::{list_papers, read_paper_blog_local};
    use crate::papers::test_support::TestProject;
    use crate::test_support::TempDir;

    #[test]
    fn failed_full_text_keeps_overview_without_inventing_a_paper_or_overwriting_edits() {
        let project = TestProject::new("@misc{report, title={Report}, eprint={2609.12345}}");
        let dir = project.root.join(".research/papers/2609.12345");
        assert_eq!(
            cache_overview_without_full_text(&dir, None, "PDF failed"),
            Err("PDF failed".into())
        );
        assert!(!dir.exists());
        let overview = "# Overview\n\nCited claim [p8](https://example.org/report.pdf#page=8).";
        cache_overview_without_full_text(&dir, Some(overview), "PDF failed").unwrap();
        let papers = list_papers(&project.root).unwrap();
        assert!(papers[0].has_blog);
        assert!(!papers[0].has_full_text);
        assert!(!dir.join("paper.md").exists());
        fs::write(dir.join("blog.md"), "My edited overview").unwrap();
        cache_overview_without_full_text(&dir, Some("Replacement"), "PDF failed").unwrap();
        assert_eq!(
            read_paper_blog_local(&project.root, "2609.12345").unwrap().as_deref(),
            Some("My edited overview")
        );
    }

    #[test]
    fn direct_pdf_urls_do_not_steal_arxiv_or_webpage_queries() {
        for (query, direct_pdf) in [
            ("https://mirros.ai/report/s-space.pdf", true),
            ("https://example.org/report.PDF?download=1#page=2", true),
            ("https://example.org/2609.01147.pdf", true),
            ("https://arxiv.org/pdf/2609.01147.pdf", false),
            ("https://export.arxiv.org/pdf/2609.01147.pdf", false),
            ("https://example.org/page?file=paper.pdf", false),
            ("file:///paper.pdf", false),
            ("A paper.pdf", false),
        ] {
            assert_eq!(is_pdf_url(query), direct_pdf, "{query}");
        }
    }

    /// Revalidation must accept every intact bundle a converter writes — a PDF
    /// text-layer bundle with an empty manifest, an inline SVG figure — or
    /// every reopen would refetch and reconvert. Missing, tampered, escaping
    /// or unknown-converter bundles are rebuilt instead.
    #[test]
    fn revalidates_bundles_and_rejects_missing_tampered_or_escaping_assets() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0h1v1z"/></svg>"#;
        let svg_manifest = format!(
            r#"{{"schema_version":1,"assets":[{{"path":"paper_assets/figure.svg","sha256":"{}","size":{},"type":"image/svg+xml"}}]}}"#,
            sha256_hex(svg),
            svg.len()
        );
        let tampered = r#"{"schema_version":1,"assets":[{"path":"paper_assets/figure.png","sha256":"00","size":3,"type":"image/png"}]}"#;
        let escaping = r#"{"schema_version":1,"assets":[{"path":"paper_assets/../outside.png","sha256":"00","size":0,"type":"image/png"}]}"#;
        let arxiv2md = commands::ARXIV2MD.requirement;
        for (converter, manifest, asset, valid) in [
            (PDF_CONVERTER, Some(EMPTY_ASSET_MANIFEST), None, true),
            (ANYDOC_CONVERTER, Some(EMPTY_ASSET_MANIFEST), None, true),
            ("anydoc@9.9.9", Some(EMPTY_ASSET_MANIFEST), None, false),
            (arxiv2md, None, None, false),
            (arxiv2md, Some(tampered), Some(("figure.png", "bad")), false),
            (arxiv2md, Some(svg_manifest.as_str()), Some(("figure.svg", svg)), true),
            (arxiv2md, Some(escaping), None, false),
        ] {
            let directory = TempDir::new("papers");
            let markdown =
                "---\ntitle: \"A Paper\"\n---\n\nBody with ![Figure](paper_assets/figure.png)\n";
            directory.write("paper.md", markdown);
            if let Some(manifest) = manifest {
                directory.write("paper_assets/manifest.json", manifest);
            }
            if let Some((name, contents)) = asset {
                directory.write(&format!("paper_assets/{name}"), contents);
            }
            let metadata = PaperMetadata::new(
                "2401.00001",
                "2401.00001",
                "A Paper".into(),
                converter,
                "",
                "",
                markdown,
            );
            assert_eq!(
                validate_paper_bundle(&directory, &metadata).is_ok(),
                valid,
                "{converter} {manifest:?}"
            );
        }
    }

    /// 2605.30170 has no arXiv HTML rendering and ar5iv serves a failed-
    /// conversion stub for it (HTTP 200, empty body), so arxiv2md "succeeds"
    /// with a bodyless document. The fetch must preserve its TeX formulas
    /// through the source route rather than flatten them through the PDF.
    #[test]
    #[ignore = "requires network access"]
    fn falls_back_to_tex_source_for_a_broken_ar5iv_rendering() {
        let project = TestProject::new("");
        let result =
            fetch_paper(&project.root, "2605.30170", &|_| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!(result.arxiv_id, "2605.30170");
        let markdown = fs::read_to_string(project.root.join(&result.paper_path)).unwrap();
        assert!(markdown.contains("source: \"arxiv-source\""));
        assert!(markdown.contains(r"N_H = \sum_{i=1}^{L} f_{\text{probe}}(z_i)."));
        assert!(!markdown.contains("Show PGFPlots source"));
        assert!(markdown_has_body(&markdown));
        // The stub conversion's leftovers are gone: the manifest is honestly
        // empty and revalidation accepts the bundle, so a refetch reuses it.
        assert!(
            fetch_paper(&project.root, "2605.30170", &|_| {}, &AtomicBool::new(false))
                .unwrap()
                .reused
        );
    }

    /// arXiv HTML represents some vector figures as `<object data="…svg">`
    /// instead of `<img>`. Figure 6 in 2609.01607 mixes both forms in one row;
    /// both panels must be local verified assets rather than an empty left cell.
    #[test]
    #[ignore = "requires network access"]
    fn imports_external_svg_figure_panels() {
        let project = TestProject::new("");
        let result =
            fetch_paper(&project.root, "2609.01607", &|_| {}, &AtomicBool::new(false)).unwrap();
        let markdown = fs::read_to_string(project.root.join(&result.paper_path)).unwrap();
        let figure = markdown
            .split_once("<PaperFigure id=\"S4.F6\">")
            .and_then(|(_, rest)| rest.split_once("</PaperFigure>"))
            .map(|(figure, _)| figure)
            .expect("Figure 6 should retain its structured panel layout");
        assert_eq!(figure.matches("![").count(), 2, "got: {figure}");
        assert!(figure.contains("paper_assets/"));
        assert!(figure.contains(".svg)"));
        let manifest = project.root.join(".research/papers/2609.01607/paper_assets/manifest.json");
        let manifest = fs::read_to_string(manifest).unwrap();
        assert!(manifest.contains("svg_vqa_accuracy.svg"));
        assert!(manifest.contains("image/svg+xml"));
    }
}
