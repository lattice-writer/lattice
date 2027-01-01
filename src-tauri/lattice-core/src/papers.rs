//! Reference import and the paper library.
//!
//! A reference is an entry in the project's primary bibliography plus, when a
//! full text can be fetched, a bundle under `.research/papers/<key>/`, keyed by
//! arXiv id or, for a captured webpage or PDF, by a digest of its URL.
//!
//! - `import` turns what the user typed (arXiv id, DOI, URL, title, BibTeX)
//!   into a citation and attaches full text; `citation` resolves and checks the
//!   records it commits; `ids` is the arXiv identifier grammar.
//! - `web_citation` and `import_pdf` cite a page or PDF: `page_reading` joins
//!   what bibcite and Lattice read of it, `entry_fill` completes the entry it
//!   already has without changing a value, and `citation_report` says what is
//!   missing, what differs and where each value was read.
//! - `bundle` builds, validates and reuses bundles; `convert` turns an arXiv
//!   paper into markdown; `markdown` cleans the converters' output.
//! - `library` lists and reads what the bibliography cites, `library_join`
//!   says which bundle holds each work's text; `library_search`
//!   searches it through `search_index`, the full-text index of its cached
//!   text; `bibliography` runs bibcite and removes entries; `upgrade` applies
//!   bibcite's preprint upgrades entry by entry.
//! - `github_pdf` adds a PDF linked on GitHub, cited as its repository cites it.
//! - `local_pdf` adds a PDF file from this Mac, found a citation in four steps.
//! - `attach` makes a PDF on this Mac (a Zotero attachment) a citation's text.

use reqwest::blocking::{RequestBuilder, Response};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::process::Output;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

mod added;
mod agent_library;
mod attach;
mod bibliography;
mod bundle;
mod bundle_assets;
mod citation;
mod citation_report;
mod convert;
mod entry_fill;
mod formula_repair;
mod github_citation;
mod github_pdf;
mod ids;
mod import;
mod import_pdf;
mod library;
mod library_join;
mod library_search;
mod local_pdf;
mod markdown;
mod page_reading;
mod pdf_byline;
mod pdf_text;
mod reference_search;
mod search_index;
mod sources;
#[cfg(all(test, unix))]
mod sources_tests;
#[cfg(test)]
mod test_support;
mod upgrade;
mod web_bundle;
mod web_citation;
mod web_drift;
mod web_fetch;
mod web_page;
mod web_pictures;
mod web_stills;
mod web_update;

pub use agent_library::list_library;
pub use attach::attach_pdf_file;
#[cfg(test)]
pub(crate) use bibliography::commit_merged;
pub(crate) use bibliography::ScratchBibliography;
pub use bibliography::{remove_reference, CitationRemovalMode, HistoryMode, RemoveResult};
pub use bundle::{fetch_paper, fetch_web_reference, FetchResult};
use citation::official_arxiv_title;
pub(crate) use citation::{
    official_arxiv_citation, validate_resolved_identity, verify_title_citation, with_own_key,
};
pub use citation_report::{Checked, CitationReport, Conflict, FieldSource};
pub use entry_fill::with_values;
pub use formula_repair::{
    can_fix_formulas, commit_formula_repair, fix_formulas, papers_awaiting_formula_repair,
    prepare_formula_fix, prepare_formula_repair, repair_formulas_unasked, FormulaAnchor,
    FormulaRepair,
};
pub(crate) use ids::{arxiv_base_id, explicit_arxiv_id};
pub use import::{import_reference, import_reference_with_held, FullText, HeldEntry};
pub use library::{
    list_bibliography_downloads, list_papers, read_paper, read_paper_blog_local,
    refresh_citation_health,
};
pub use library_search::{refresh_search_index, search_library, search_library_text};
pub use local_pdf::{
    add_local_pdf, inspect_local_pdf, local_pdf_path, LocalPdfFound, LocalPdfProbe,
};
pub use pdf_text::TextGap;
pub use search_index::{LineHit, PaperTextMatch};
pub(crate) use sources::remember_rewrite;
pub(crate) use upgrade::is_preprint;
pub use upgrade::upgrade_bibliography;
pub(crate) use web_citation::alphaxiv_bibtex;
pub use web_stills::{
    apply_web_stills, plan_web_stills, record_web_stills_tried, web_papers_needing_stills,
    FigureAt, StillPlan, LOCAL_ADDRESS_FILTERS,
};
pub use web_update::{
    can_refetch_web_page, prepare_web_update, refetch_web_paper, web_papers_to_update, WebUpdate,
};

/// How Lattice identifies itself to arXiv, alphaXiv and cited webpages.
pub(crate) const LITERATURE_USER_AGENT: &str =
    "Lattice/0.1 (research writing; mailto:lattice@local)";

/// Without this, arxiv2md caches its source HTML relative to its working
/// directory, which is the bundle being built — every paper carried ~500 KB of
/// its own raw HTML into the project. (A `commands` test reads this file for
/// the variable's name.)
const ARXIV2MD_CACHE_ENV: &str = "ARXIV2MD_CACHE_PATH";

/// A blocking client for the literature services, identified as Lattice's
/// literature agent; callers differ only in the deadline.
pub(crate) fn http_client(timeout_secs: u64) -> reqwest::Result<reqwest::blocking::Client> {
    crate::http::blocking_as(LITERATURE_USER_AGENT, Duration::from_secs(timeout_secs)).build()
}

/// Send `request`, reporting a transport failure as `"{failed}: {error}"` and
/// a non-success status through `status_error`.
pub(crate) fn send_checked(
    request: RequestBuilder, failed: &str, status_error: impl FnOnce(u16) -> String,
) -> Result<Response, String> {
    let response = request.send().map_err(|error| format!("{failed}: {error}"))?;
    if !response.status().is_success() {
        return Err(status_error(response.status().as_u16()));
    }
    Ok(response)
}

/// A response body of at most `limit` bytes, or `None` when the server
/// declared or sent more.
fn read_capped(response: Response, limit: usize) -> std::io::Result<Option<Vec<u8>>> {
    if response.content_length().is_some_and(|length| length > limit as u64) {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    response.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    Ok((bytes.len() <= limit).then_some(bytes))
}

fn check_cancelled(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Paper import cancelled.".to_string());
    }
    Ok(())
}

fn is_web_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// A citation's title, or its key when the entry has none.
fn title_or_key(title: String, key: &str) -> String {
    if title.trim().is_empty() {
        key.to_string()
    } else {
        title
    }
}

fn ensure_success(name: &str, output: &Output) -> Result<(), String> {
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "{name} failed.\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    ))
}

/// Importing arXiv papers shells out to `uvx` for the pinned literature tools.
/// When uv isn't installed the raw spawn error ("No such file or directory") is
/// baffling, so point the user straight at the installer.
pub(crate) fn uv_tool_spawn_error(tool: &str, error: &std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        "Lattice's required `uv` tool is not available yet. \
Open Settings → TeX doctor → Install required tools, then try again."
            .to_string()
    } else {
        format!("Could not start {tool}: {error}")
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    /// The pages of the added PDF the library has no full text of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_gap: Option<TextGap>,
    pub arxiv_id: String,
    pub title: String,
    pub paper_path: String,
    pub citation_key: Option<String>,
    pub citation_output: String,
    pub already_imported: bool,
    /// Why the full text is absent although the work has an arXiv id. The
    /// citation itself succeeded; readers (UI notice, agent) decide whether
    /// to mention it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetch_error: Option<String>,
    /// The user stopped enrichment. A citation committed before cancellation
    /// remains valid and is deliberately never rolled back.
    #[serde(default)]
    pub cancelled: bool,
    /// For the Agent, in plain words: why the bibliography did not change
    /// (the work was already cited, and with what it would take to update
    /// it), that a published version found for a new entry was left out of
    /// it, or that lookups went around an exhausted shared service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// For a web page or PDF: the fields no source gave, those the entry has
    /// differently, and where each was read. Its fields stand beside the rest,
    /// as in bibcite's own report.
    #[serde(flatten)]
    pub report: Option<CitationReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperSummary {
    pub arxiv_id: String,
    /// Normalized DOI from the authoritative bibliography entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doi: Option<String>,
    /// The cited page for webpage references — how the row offers a download
    /// when there is no arXiv id to fetch by.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub title: String,
    /// The title's LaTeX, when `title` reads differently.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_latex: Option<String>,
    /// [`CitationInfo::title_source`](crate::models::CitationInfo).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_source: Option<String>,
    /// The BibTeX author field with its grouping braces, so the reader can
    /// tell a corporate author (`{Gemini Team}`) from a person.
    pub authors: String,
    /// The entry's `year` as written; absent when it records none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<String>,
    /// The entry's journal or proceedings; absent when it names none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub venue: Option<String>,
    pub citation_key: Option<String>,
    /// False for works that are only cited — the reader has nothing to open.
    pub has_full_text: bool,
    /// True only when an overview is already present in the local paper cache.
    pub has_blog: bool,
    /// The bundle keeps the PDF its text came from (a Zotero attachment), at
    /// `.research/papers/<arxiv_id>/original.pdf`, for the reader to show.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_local_pdf: bool,
    /// The PDF was added from a file on this Mac and no public record of the
    /// paper was found (`papers/local_pdf.rs`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub local_only: bool,
    /// Converter-owned files needed to render figures in the paper reader.
    #[serde(default)]
    pub asset_paths: Vec<String>,
    /// Crossref's DOI-exact update metadata. This is advisory: citations are
    /// never removed or blocked based on it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub citation_health: Option<crate::citation_health::CitationHealth>,
    /// When the library first listed the paper, in milliseconds since the Unix
    /// epoch (`papers/added.rs`); absent when it was there before Lattice
    /// recorded it, or for a row that is not the library's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_at: Option<i64>,
}
