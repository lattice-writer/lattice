//! Which cached bundle holds a citation's text.

use super::citation::paper_titles_match;
use super::ids::{arxiv_base_id, same_arxiv_work};
use crate::alphaxiv;
use std::fs;
use std::path::Path;

/// A bundle directory that holds full text and/or an overview.
pub(super) struct CachedBundle {
    pub(super) key: String,
    /// The title of the text, empty without metadata.
    pub(super) title: String,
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

/// Each of `citations`' bundle, taken out of `bundles`, in their order.
///
/// Explicit identities claim first. What is left may be a download from before
/// bundles recorded their citation key, whose entry a field format then
/// stripped of the arXiv id or URL that named it: only the title is left. It
/// joins when the entry records no identity that could disagree and the title
/// names exactly one unclaimed bundle and one such entry.
pub(super) fn take_bundles(
    root: &Path, bundles: &mut Vec<CachedBundle>, citations: &[crate::models::CitationInfo],
) -> Vec<Option<CachedBundle>> {
    let mut matches: Vec<_> =
        citations.iter().map(|citation| take_bundle(bundles, citation)).collect();
    let orphans: Vec<usize> = (0..citations.len())
        .filter(|&index| matches[index].is_none() && citations[index].arxiv_id.is_none())
        .collect();
    if orphans.is_empty() {
        return matches;
    }
    let titles: Vec<Vec<String>> =
        bundles.iter().map(|bundle| bundle_titles(root, bundle)).collect();
    let fits: Vec<(usize, Vec<usize>)> = orphans
        .into_iter()
        .map(|index| {
            let citation = &citations[index];
            let fitting =
                bundles.iter().zip(&titles).enumerate().filter(|(_, (bundle, titles))| {
                    // A webpage capture is named by its URL, so an entry citing
                    // another URL is another work whatever it is called.
                    (bundle.source_url.is_empty() || citation.url.is_none())
                        && titles
                            .iter()
                            .any(|title| paper_titles_match(citation.written_title(), title))
                });
            (index, fitting.map(|(position, _)| position).collect())
        })
        .collect();
    let mut claimed: Vec<(usize, usize)> = fits
        .iter()
        .filter_map(|(index, fitting)| match fitting[..] {
            [only] if fits.iter().filter(|(_, other)| other.contains(&only)).count() == 1 => {
                Some((only, *index))
            }
            _ => None,
        })
        .collect();
    // Removing from the back keeps the earlier positions true.
    claimed.sort_unstable_by(|a, b| b.cmp(a));
    for (position, index) in claimed {
        matches[index] = Some(bundles.remove(position));
    }
    matches
}

/// What an entry made from `bundle` may be titled: the bundle's own title, and
/// for a PDF link the title the PDF declares, which its citation preferred.
fn bundle_titles(root: &Path, bundle: &CachedBundle) -> Vec<String> {
    let declared = (!bundle.source_url.is_empty() && bundle.has_local_pdf)
        .then(|| {
            let dir = root.join(".research/papers").join(&bundle.key);
            fs::read(dir.join(super::attach::ORIGINAL_PDF)).ok()
        })
        .flatten()
        .and_then(|bytes| super::local_pdf::pdf_info(&bytes).0);
    std::iter::once(bundle.title.clone()).chain(declared).collect()
}

/// The cached bundle that an explicit identity says holds `citation`'s text,
/// taken out of `bundles`.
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

#[cfg(all(test, unix))]
mod tests {
    use crate::papers::bundle::{web_reference_id, PaperMetadata};
    use crate::papers::library::list_papers;
    use crate::papers::test_support::TestProject;

    /// A downloaded paper stays findable after the citation format drops the
    /// arXiv id or URL its bundle is named by (user report: `@` in the Agent
    /// found neither the title nor the key). A new import records the key,
    /// which holds even where the published title differs from the preprint's;
    /// an older download joins by its title when that names it alone.
    #[test]
    fn an_entry_stripped_of_its_identifiers_keeps_its_downloaded_text() {
        let gan = "Generative Adversarial Networks";
        let resnet = "Deep Residual Learning for Image Recognition";
        let bert =
            "BERT: Pre-training of Deep Bidirectional Transformers for Language Understanding";
        let adam = "Adam: A Method for Stochastic Optimization";
        let project = TestProject::new(&format!(
            "@article{{goodfellow2014generative, title={{{gan}}}, eprint={{1406.2661}}}}\n"
        ));
        let markdown = format!("# {gan}\n\nText.\n");
        project.write_bundle(
            &markdown,
            &PaperMetadata::new(
                "1406.2661",
                "1406.2661",
                gan.into(),
                crate::commands::ARXIV2MD.requirement,
                "arxiv-html",
                "",
                &markdown,
            ),
        );
        crate::papers::import_reference(
            &project.root,
            "1406.2661",
            crate::papers::HistoryMode::Record,
            crate::papers::FullText::Save,
            &|_| {},
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();

        // Older downloads, whose bundles record no citation key.
        let older = |key: &str, title: &str, url: &str| {
            let markdown = format!("# {title}\n\nText.\n");
            let metadata = PaperMetadata::new(key, key, title.into(), "", "", url, &markdown);
            project.write_bundle(&markdown, &metadata);
        };
        older("1512.03385", resnet, "");
        older("1412.6980", adam, "");
        // A PDF link whose text has no heading is titled by its file name; the
        // citation took the title the PDF declares.
        let url = "https://aclanthology.org/N19-1423.pdf";
        let link = web_reference_id(url);
        older(&link, "N19-1423.pdf", url);
        let pdf = String::from_utf8(crate::papers::test_support::one_page_pdf())
            .unwrap()
            .replace("/Root 1 0 R >>", &format!("/Root 1 0 R /Info << /Title ({bert}) >> >>"));
        project.write(&format!(".research/papers/{link}/original.pdf"), &pdf);

        // As the "Common" field format writes published entries.
        project.write(
            "references.bib",
            &format!(
                "@inproceedings{{goodfellow2014generative, title={{Generative Adversarial Nets}}, year={{2014}}}}\n\
                 @inproceedings{{he2016deep, title={{{resnet}}}, year={{2016}}}}\n\
                 @inproceedings{{devlin2019bert, title={{{bert}}}, year={{2019}}}}\n\
                 @article{{kingma2014adam, title={{{adam}}}}}\n\
                 @inproceedings{{kingma2015adam, title={{{adam}}}}}\n"
            ),
        );
        let papers = list_papers(&project.root).unwrap();
        for (key, bundle) in [
            ("goodfellow2014generative", "1406.2661"),
            ("he2016deep", "1512.03385"),
            ("devlin2019bert", link.as_str()),
            // Two entries share the title, so neither can claim the text.
            ("kingma2014adam", ""),
            ("kingma2015adam", ""),
        ] {
            let paper =
                papers.iter().find(|paper| paper.citation_key.as_deref() == Some(key)).expect(key);
            assert_eq!(
                (paper.arxiv_id.as_str(), paper.has_full_text),
                (bundle, !bundle.is_empty()),
                "{key}"
            );
        }
    }
}
