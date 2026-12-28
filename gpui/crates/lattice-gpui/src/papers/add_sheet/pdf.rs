//! PDF files in Add papers: the card a file becomes, and the ways a file
//! gets in (the tools row's picker, a drop from Finder, a pasted path).
//! A card's record is found as `lattice_core::papers::inspect_local_pdf`
//! says; nothing is written until the writer adds.

use std::path::PathBuf;

use gpui::{Context, Window};
use lattice_core::papers::{LocalPdfFound, LocalPdfProbe, PaperSummary};
use lattice_i18n::t;

use super::{AddPapers, Row, RowState};
use crate::papers::model::{self, PastedReference};

/// Whether `path` names a PDF by its extension.
pub fn is_pdf(path: &std::path::Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
}

/// How a PDF's record was found, as its card says it.
pub fn found_by(probe: &LocalPdfProbe) -> String {
    match &probe.found {
        LocalPdfFound::Arxiv(_) => t!("Found by the arXiv number in the PDF").to_string(),
        LocalPdfFound::Doi(_) => t!("Found by the DOI in the PDF").to_string(),
        LocalPdfFound::Github { repository, origin } => t!(
            "Cited as {repository} cites it in its {origin}",
            repository = repository,
            origin = origin
        ),
        LocalPdfFound::Title => t!("Found by the PDF’s title").to_string(),
        LocalPdfFound::OwnInfo => t!("Local only · no public record").to_string(),
    }
}

/// The line under a PDF card's title: its authors and year, how its record
/// was found, and what is missing or could not be checked.
fn byline(probe: &LocalPdfProbe) -> String {
    let who = lattice_core::bib_document::short_authors(&probe.authors)
        .map(|short| lattice_core::bib_document::bib_text_to_plain(&model::worded_authors(&short)))
        .unwrap_or_default();
    let missing = probe.local_only() && (who.is_empty() || probe.year.is_empty());
    model::byline_of([
        who.as_str(),
        probe.year.as_str(),
        found_by(probe).as_str(),
        if missing {
            t!("Incomplete details")
        } else {
            ""
        },
        if probe.local_only() && probe.lookup_error.is_some() {
            t!("The paper services could not be reached")
        } else {
            ""
        },
        if probe.scanned {
            t!("No text layer, so only the PDF is kept")
        } else {
            ""
        },
    ])
}

impl AddPapers {
    /// A PDF's card from what looking at it found.
    pub(super) fn pdf_row(
        &self,
        reference: &PastedReference,
        probe: &LocalPdfProbe,
        library: &[PaperSummary],
    ) -> Row {
        let held = |key: &str| {
            library
                .iter()
                .find(|paper| paper.citation_key.as_deref() == Some(key))
        };
        let row = |state, title: String, byline: String| Row {
            reference: reference.clone(),
            state,
            title,
            byline,
            existing_key: None,
            candidates: Vec::new(),
            import_input: None,
            error: None,
            pdf: None,
        };
        let duplicate = |paper: &PaperSummary| Row {
            existing_key: paper.citation_key.clone(),
            ..row(
                RowState::Duplicate,
                paper.title.clone(),
                model::byline_of([
                    model::short_authors(paper).as_deref().unwrap_or(""),
                    paper.year.as_deref().unwrap_or(""),
                ]),
            )
        };
        if probe.same_file
            && let Some(paper) = probe.existing_key.as_deref().and_then(held)
        {
            return duplicate(paper);
        }
        let picked = self
            .chosen
            .get(&reference.id)
            .and_then(|at| probe.candidates.get(*at));
        if !probe.candidates.is_empty() && picked.is_none() {
            let byline = if probe.candidates.len() == 1 {
                t!("One record matches").to_string()
            } else {
                t!("{0} records match", probe.candidates.len())
            };
            return Row {
                candidates: probe.candidates.clone(),
                ..row(RowState::Choose, probe.title.clone(), byline)
            };
        }
        let original = probe.candidates.clone();
        let probe = match picked {
            Some(candidate) => probe.choosing(candidate),
            None => probe.clone(),
        };
        // The paper's record is in Papers already, with a PDF of its own:
        // there is nothing to add. Without one, the PDF joins it.
        let in_papers = probe.existing_key.as_deref().and_then(held);
        if let Some(paper) = in_papers.filter(|paper| paper.has_local_pdf) {
            return duplicate(paper);
        }
        let mut byline = byline(&probe);
        if in_papers.is_some() {
            byline = model::byline_of([byline.as_str(), t!("Adds its PDF to the paper in Papers")]);
        }
        Row {
            candidates: original,
            import_input: Some(reference.input.clone()),
            pdf: Some(probe.clone()),
            ..row(RowState::New, probe.title.clone(), byline)
        }
    }

    /// The tools row's From PDF file…: files picked go in the box as lines.
    pub(super) fn choose_pdf_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t!("Add PDFs").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                this.add_pdf_paths(&paths, window, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Put the PDFs among `paths` in the box, one line each, to be looked at
    /// as a paste is; says so when none of them is a PDF.
    pub fn add_pdf_paths(
        &mut self,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pdfs: Vec<String> = paths
            .iter()
            .filter(|path| is_pdf(path))
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        if pdfs.is_empty() {
            crate::notices::error(t!("Only PDF files can be added"), "", cx);
            return;
        }
        let held = self.text.read(cx).value().trim_end().to_string();
        let lines = pdfs.join("\n");
        let text = if held.is_empty() {
            lines
        } else {
            format!("{held}\n{lines}")
        };
        self._settle = None;
        self.text
            .update(cx, |state, cx| state.set_value(text.clone(), window, cx));
        self.settle(text, cx);
    }
}
