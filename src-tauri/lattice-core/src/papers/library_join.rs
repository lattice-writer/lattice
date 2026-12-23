//! Which cached bundle holds a citation's text.

use super::ids::{arxiv_base_id, same_arxiv_work};
use crate::alphaxiv;

/// A bundle directory that holds full text and/or an overview.
pub(super) struct CachedBundle {
    pub(super) key: String,
    /// The URL a webpage capture snapshotted; empty for arXiv bundles.
    pub(super) source_url: String,
    /// The citation a local PDF's bundle was attached to.
    pub(super) citation_key: String,
    pub(super) has_full_text: bool,
    pub(super) has_blog: bool,
    /// The bundle keeps the PDF it was converted from (attach.rs).
    pub(super) has_local_pdf: bool,
    /// No public record of the paper was found when its PDF was added.
    pub(super) local_only: bool,
    pub(super) asset_paths: Vec<String>,
}

impl CachedBundle {
    /// A webpage citation has no arXiv id; its captured bundle remembers
    /// which URL it snapshotted instead.
    fn captured(&self, cited: &str) -> bool {
        let alphaxiv_work =
            |url: &str| alphaxiv::paper_id_from_url(url).map(|id| arxiv_base_id(&id).to_string());
        !self.source_url.is_empty()
            && (self.source_url == cited.trim()
                || alphaxiv_work(&self.source_url)
                    .is_some_and(|work| Some(work) == alphaxiv_work(cited)))
    }
}

/// The cached bundle holding `citation`'s text, taken out of `bundles`. Cache
/// attachment requires an explicit identity: titles alone cannot prove that
/// the downloaded text belongs to this citation.
pub(super) fn take_bundle(
    bundles: &mut Vec<CachedBundle>, citation: &crate::models::CitationInfo,
) -> Option<CachedBundle> {
    let by_arxiv = bundles.iter().position(|bundle| {
        citation.arxiv_id.as_deref().is_some_and(|cited| same_arxiv_work(cited, &bundle.key))
    });
    let by_url = bundles
        .iter()
        .position(|bundle| citation.url.as_deref().is_some_and(|cited| bundle.captured(cited)));
    let by_key = || {
        bundles.iter().position(|bundle| {
            !bundle.citation_key.is_empty()
                && bundle.citation_key.eq_ignore_ascii_case(&citation.key)
        })
    };
    by_arxiv.or(by_url).or_else(by_key).map(|index| bundles.remove(index))
}
