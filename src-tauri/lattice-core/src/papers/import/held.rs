//! The entry that already cites a link's work, beside the record the link is
//! cited by. A page report says this of a web page or PDF; a record an
//! identifier names (a publisher's page cited by its DOI) has none, so it is
//! read off the two entries here, for the writer's notice. The Agent's answer
//! is `ImportResult`, which this leaves as it was.

use super::super::citation_report::CitationReport;
use super::super::ids::same_arxiv_work;
use super::entry_text;
use crate::models::CitationInfo;
use crate::project;
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub struct HeldEntry {
    pub key: String,
    /// What the entry lacks, and where the record states it differently.
    pub report: CitationReport,
}

/// The entry under `key` in `bibliography`, beside `record`.
pub(super) fn held(bibliography: &str, key: &str, record: &str) -> Option<HeldEntry> {
    let report = CitationReport::of_entry(entry_text(bibliography, key)?, record, None)?;
    Some(HeldEntry { key: key.into(), report })
}

/// For a record the bibliography at `path` refused: the one entry that has its
/// identifier, if one does.
pub(super) fn refused(path: &Path, record: &str) -> Option<HeldEntry> {
    let bibliography = std::fs::read_to_string(path).ok()?;
    let incoming = project::parse_bibliography(record).into_iter().next()?;
    let mut same = project::parse_bibliography(&bibliography)
        .into_iter()
        .filter(|entry| same_identifier(entry, &incoming));
    let entry = same.next().filter(|_| same.next().is_none())?;
    held(&bibliography, &entry.key, record)
}

/// Whether two entries name one arXiv work or one DOI (a DOI URL counts).
pub(super) fn same_identifier(a: &CitationInfo, b: &CitationInfo) -> bool {
    let doi = |entry: &CitationInfo| {
        entry.doi.clone().or_else(|| entry.url.as_deref().and_then(project::normalize_doi))
    };
    a.arxiv_id.as_deref().zip(b.arxiv_id.as_deref()).is_some_and(|(a, b)| same_arxiv_work(a, b))
        || doi(a).zip(doi(b)).is_some_and(|(a, b)| a == b)
}
