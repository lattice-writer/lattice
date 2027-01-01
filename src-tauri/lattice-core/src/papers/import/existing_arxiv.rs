//! Citing again an arXiv work the bibliography already has: its recorded arXiv
//! number identifies it, so nothing is resolved and its entry stays.

use super::super::bundle::{fetch_arxiv_bundle, record_citation};
use super::super::ids::{arxiv_base_id, explicit_arxiv_id, same_arxiv_work};
use super::{already_cited, cancelled, entry_text, import_report, FullText};
use crate::papers::ImportResult;
use crate::project;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// An explicit arXiv import can be joined to an existing citation without
/// asking bibcite to resolve it again. Match only the bibliography's recorded
/// arXiv identity: titles are intentionally excluded because this path must
/// never guess that two works are the same.
pub(super) fn existing_explicit_arxiv_citation(
    bibliography: &str, query: &str,
) -> Option<(String, String, String)> {
    let requested = explicit_arxiv_id(query)?;
    let base = arxiv_base_id(&requested);
    project::parse_bibliography(bibliography)
        .into_iter()
        .find(|entry| entry.arxiv_id.as_deref().is_some_and(|cited| same_arxiv_work(cited, base)))
        .map(|entry| (base.to_string(), entry.key, entry.title))
}

pub(super) fn import_existing_arxiv_citation(
    root: &Path, bibliography: &str, query: &str, full_text: FullText, progress: &dyn Fn(&str),
    cancel: &AtomicBool,
) -> Option<ImportResult> {
    let (arxiv_id, citation_key, entry_title) =
        existing_explicit_arxiv_citation(bibliography, query)?;
    let citation_output = import_report(&citation_key, "arxiv", "already-present");
    let note = entry_text(bibliography, &citation_key)
        .map(|existing| already_cited(&citation_key, existing, existing, None, None));
    let title = crate::papers::title_or_key(entry_title, &citation_key);
    if full_text == FullText::Skip {
        return Some(ImportResult {
            arxiv_id,
            citation_key: Some(citation_key),
            citation_output,
            already_imported: true,
            cancelled: false,
            note,
            ..cancelled(&title)
        });
    }
    // Ask for the canonical id so any complete bundle for another version is
    // reusable. If the bundle is absent or incomplete, the normal fetch path
    // repairs it without allowing bibcite to rewrite the existing entry.
    let fetched = fetch_arxiv_bundle(root, &arxiv_id, progress, cancel);
    if let Ok(fetched) = &fetched {
        record_citation(root, &fetched.arxiv_id, &citation_key);
    }
    Some(ImportResult {
        arxiv_id,
        title,
        paper_path: fetched.as_ref().map(|item| item.paper_path.clone()).unwrap_or_default(),
        citation_key: Some(citation_key),
        citation_output,
        already_imported: true,
        fetch_error: fetched.err(),
        cancelled: cancel.load(Ordering::Acquire),
        note,
        report: None,
        text_gap: None,
    })
}
