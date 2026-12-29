//! The citation cards over PDFs' citation links: the project index's
//! entries, the library's paper that a reference list's entry names, and
//! what a card's title opens. A key opens as the source editor's citation
//! card opens it: the paper in its reader when Papers has its text or
//! overview, else its source on the web (the entry's own address, its DOI's
//! resolver, or arXiv's PDF). A paper found by its entry opens as its row in
//! Papers does.
//!
//! And the key cards over chemnum compound numbers: once a build writes a
//! PDF, what chemnum numbered in it (its `.aux` files) goes to the live PDF
//! (`compiledCompoundNumbers` in `compound-project.ts`).
//!
//! A cited paper Papers can fetch but has not is fetched first and opened
//! when it arrives, as a Papers row does (`fetchAndOpenPaper`); when the
//! download fails, its source opens after the error.

use gpui::{App, AppContext as _, Context, Entity, EventEmitter, Window};
use lattice_core::{papers::PaperSummary, pdf_citation::cited_paper};
use lattice_editor::{index::Citation, latex::cards::source_label};

use super::Shell;
use crate::{
    papers::{PapersPanel, model as paper_model},
    pdf::{CitationLookup, CitedWork, OpensWork, PdfPanel},
};

/// A download Papers started has come back (`fetchAndOpenPaper`'s answer):
/// `key` is the paper's `paper_key`.
pub(crate) struct PaperFetched {
    pub(crate) key: String,
    pub(crate) failed: bool,
}

impl EventEmitter<PaperFetched> for PapersPanel {}

impl Shell {
    /// How a PDF of this project reads its citations; `None` without a
    /// project. `compiled`: the project built it, so its `cite.KEY` names are
    /// the project's keys; any other PDF's are its authors' own.
    pub(super) fn citation_lookup(&self, compiled: bool, cx: &App) -> Option<CitationLookup> {
        let index = self.project.as_ref()?.read(cx).index().downgrade();
        let papers = self.papers.downgrade();
        let (key_index, key_papers) = (index.clone(), papers.clone());
        Some(CitationLookup {
            by_key: std::rc::Rc::new(move |key, cx| {
                if !compiled {
                    return None;
                }
                let citation = key_index.upgrade()?.read(cx).citation(key)?.clone();
                let library = key_papers.upgrade()?;
                let library = &library.read(cx).papers;
                Some(keyed_work(citation, library))
            }),
            by_entry: std::rc::Rc::new(move |entry, cx| {
                let library = papers.upgrade()?;
                let library = &library.read(cx).papers;
                let paper = &library[cited_paper(entry, library)?];
                let index = index.upgrade();
                let citation = paper
                    .citation_key
                    .as_deref()
                    .and_then(|key| index.as_ref()?.read(cx).citation(key));
                Some(library_work(paper, citation))
            }),
        })
    }

    /// Give `panel`, which shows a PDF the project built, its citations.
    pub(super) fn give_citations(&self, panel: &Entity<PdfPanel>, cx: &mut Context<Self>) {
        let lookup = self.citation_lookup(true, cx);
        panel.update(cx, |panel, cx| panel.set_citations(lookup, cx));
    }

    /// A citation card's title, for a paper found by its entry: what its row
    /// in Papers does.
    pub(super) fn open_cited_paper(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let papers = self.papers.clone();
        papers.update(cx, |papers, cx| {
            let found = papers
                .papers
                .iter()
                .find(|paper| paper_model::paper_key(paper) == key)
                .cloned();
            if let Some(paper) = found {
                papers.activate(&paper, None, window, cx);
            }
        });
    }

    /// A citation card's Add to Papers: the sheet, in the window it belongs
    /// to, which comes forward when the card was on a PDF in its own window.
    pub(super) fn add_cited_paper(
        &mut self,
        seed: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.activate_window();
        self.open_add_papers(seed.to_string(), window, cx);
    }

    /// A build of `root_document` wrote the live PDF: its compounds, read
    /// off the main thread, go to it.
    pub(super) fn read_compounds(
        &self,
        root_document: String,
        aux_folder: String,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.root(cx) else {
            return;
        };
        let read = cx.background_spawn({
            let root = root.clone();
            async move {
                crate::pdf::compounds::read_compound_numbers(&root, &root_document, &aux_folder)
            }
        });
        cx.spawn(async move |this, cx| {
            let numbers = read.await;
            this.update(cx, |this, cx| {
                if this.root(cx).as_deref() != Some(root.as_path()) {
                    return;
                }
                let source = crate::pdf::CompoundSource {
                    root,
                    numbers: std::sync::Arc::new(numbers),
                };
                let pdf = this.pdf.clone();
                pdf.update(cx, |pdf, cx| pdf.set_compounds(Some(source), cx));
            })
            .ok();
        })
        .detach();
    }

    /// A citation card's title: the paper in its reader, fetched first when
    /// Papers can fetch it, else its source.
    pub(super) fn open_citation(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let paper = paper_cited(&self.papers.read(cx).papers, key).cloned();
        if let Some(paper) = paper {
            if paper.has_full_text || paper.has_blog {
                self.open_reader(paper, window, cx);
            } else {
                // Fetched, then opened in its reader (`activate`); a failed
                // download opens the source instead.
                let papers = self.papers.clone();
                let fetching = paper_model::paper_key(&paper);
                let source = self.citation_source(key, cx);
                self.citation_fetch = Some(cx.subscribe(
                    &papers,
                    move |this, _, fetched: &PaperFetched, cx| {
                        if fetched.key != fetching {
                            return;
                        }
                        this.citation_fetch = None;
                        if let Some(url) = source.as_deref().filter(|_| fetched.failed) {
                            super::browser_flow::open_link(url, cx).ok();
                        }
                    },
                ));
                papers.update(cx, |papers, cx| papers.activate(&paper, None, window, cx));
            }
            return;
        }
        if let Some(url) = self.citation_source(key, cx) {
            super::browser_flow::open_link(&url, cx).ok();
        }
    }

    /// The web source of the project's entry under `key`.
    fn citation_source(&self, key: &str, cx: &App) -> Option<String> {
        let project = self.project.as_ref()?.read(cx);
        source_url(project.index().read(cx).citation(key)?)
    }
}

/// The bibliography's entry, with what the library has of it.
fn keyed_work(citation: Citation, library: &[PaperSummary]) -> CitedWork {
    let listed = library.iter().find(|paper| {
        paper
            .citation_key
            .as_deref()
            .is_some_and(|cited| cited.eq_ignore_ascii_case(&citation.key))
    });
    let opens = (paper_cited(library, &citation.key).is_some() || source_url(&citation).is_some())
        .then(|| OpensWork::Citation(citation.key.clone()));
    let source = source_label(&citation);
    CitedWork {
        full_text: listed.map(|paper| paper.has_full_text),
        opens,
        key: Some(citation.key),
        title: citation.title,
        authors: citation.authors,
        source,
        health: listed.and_then(paper_model::health_fact),
        venue: citation.venue,
        year: citation.year,
    }
}

/// The library's paper, its words as the bibliography sets them when it has
/// an entry there.
fn library_work(paper: &PaperSummary, citation: Option<&Citation>) -> CitedWork {
    let entry = citation.filter(|citation| !citation.title.is_empty());
    let opens = (paper_model::readable(paper)
        || paper_model::can_download(paper)
        || paper_model::link_url(paper).is_some())
    .then(|| OpensWork::Paper(paper_model::paper_key(paper)));
    CitedWork {
        key: None,
        title: entry.map_or_else(|| paper.title.clone(), |entry| entry.title.clone()),
        authors: paper.authors.clone(),
        venue: citation
            .map(|citation| citation.venue.clone())
            .unwrap_or_default(),
        year: paper.year.clone().unwrap_or_default(),
        source: citation.and_then(source_label).or_else(|| {
            source_label(&Citation {
                arxiv_id: paper_model::is_arxiv_id(&paper.arxiv_id).then(|| paper.arxiv_id.clone()),
                doi: paper.doi.clone(),
                url: paper.url.clone(),
                ..Citation::default()
            })
        }),
        health: paper_model::health_fact(paper),
        full_text: Some(paper.has_full_text),
        opens,
    }
}

/// The library's paper cited under `key` that opens (`paperCited`): its
/// text or overview is saved, or Papers can fetch it by its arXiv id or DOI.
fn paper_cited<'a>(papers: &'a [PaperSummary], key: &str) -> Option<&'a PaperSummary> {
    papers.iter().find(|paper| {
        let identified =
            !paper.arxiv_id.is_empty() || paper.doi.as_deref().is_some_and(|doi| !doi.is_empty());
        paper
            .citation_key
            .as_deref()
            .is_some_and(|cited| cited.eq_ignore_ascii_case(key))
            && (paper.has_full_text
                || paper.has_blog
                || (identified && paper_model::can_download(paper)))
    })
}

/// Where the entry lives on the web (`citationSourceUrl`): its own http(s)
/// address without credentials, else its DOI's resolver, else arXiv's PDF.
/// Bibliography fields are untrusted, so nothing else opens.
fn source_url(citation: &Citation) -> Option<String> {
    paper_model::web_link(citation.url.as_deref())
        .or_else(|| paper_model::doi_url(citation.doi.as_deref()))
        .or_else(|| {
            let id = citation.arxiv_id.as_deref()?.trim();
            paper_model::is_arxiv_id(id).then(|| format!("https://arxiv.org/pdf/{id}"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn citation(url: Option<&str>, doi: Option<&str>, arxiv: Option<&str>) -> Citation {
        Citation {
            key: "k".into(),
            url: url.map(str::to_string),
            doi: doi.map(str::to_string),
            arxiv_id: arxiv.map(str::to_string),
            ..Default::default()
        }
    }

    /// The asked-for one card everywhere: the PDF's has the same badge and
    /// library line as the editors'.
    #[test]
    fn a_cards_paper_has_its_arxiv_badge_and_library_line() {
        use crate::papers::model::test_support::{paper, with};
        let listed = vec![with(paper("p"), |p| {
            p.citation_key = Some("k".into());
            p.arxiv_id = "1706.03762".into();
            p.has_full_text = true;
        })];
        let keyed = keyed_work(citation(None, None, Some("1706.03762")), &listed);
        assert_eq!(keyed.source.as_deref(), Some("arXiv 1706.03762"));
        assert_eq!(keyed.full_text, Some(true));
        let found = library_work(&listed[0], None);
        assert_eq!(found.source.as_deref(), Some("arXiv 1706.03762"));
        let unlisted = keyed_work(citation(None, Some("10.1000/x"), None), &[]);
        assert_eq!(unlisted.source.as_deref(), Some("DOI 10.1000/x"));
        assert_eq!(unlisted.full_text, None);
    }

    #[test]
    fn a_cited_paper_opens_when_papers_has_it_or_can_fetch_it() {
        use crate::papers::model::test_support::{paper, with};
        // `paperCited` in `use-document-surfaces.tsx`.
        let cited = |key: &str| with(paper(key), |p| p.citation_key = Some(key.into()));
        let papers = vec![
            with(cited("read"), |p| p.has_full_text = true),
            with(cited("arxiv"), |p| p.arxiv_id = "1706.03762".into()),
            with(cited("doi-only"), |p| p.doi = Some("10.1000/x".into())),
            cited("bare"),
        ];
        assert!(
            paper_cited(&papers, "READ").is_some(),
            "keys match without case"
        );
        assert!(
            paper_cited(&papers, "arxiv").is_some(),
            "Papers can fetch it"
        );
        // A DOI identifies a work, not a downloadable text (`canDownloadPaper`).
        assert!(paper_cited(&papers, "doi-only").is_none());
        assert!(paper_cited(&papers, "bare").is_none());
        assert!(paper_cited(&papers, "absent").is_none());
    }

    #[test]
    fn a_citation_opens_its_own_address_then_its_doi_then_arxiv() {
        // `citationSourceUrl` in `src/papers/paper-source.ts`.
        assert_eq!(
            source_url(&citation(
                Some("https://example.org/a"),
                Some("10.1000/x"),
                None
            ))
            .as_deref(),
            Some("https://example.org/a")
        );
        assert_eq!(
            source_url(&citation(
                Some("https://user:pw@example.org/a"),
                Some("10.1000/x#1"),
                None
            ))
            .as_deref(),
            Some("https://doi.org/10.1000/x%231")
        );
        assert_eq!(
            source_url(&citation(
                Some("file:///etc/passwd"),
                None,
                Some("1706.03762")
            ))
            .as_deref(),
            Some("https://arxiv.org/pdf/1706.03762")
        );
        assert_eq!(
            source_url(&citation(None, Some("not a doi"), Some("nonsense"))),
            None
        );
    }
}
