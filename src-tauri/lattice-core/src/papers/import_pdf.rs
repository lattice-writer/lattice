//! Importing a PDF link directly: the report itself becomes the full text,
//! and its citation is built from what the PDF and its metadata supply rather
//! than by treating a binary URL as an HTML webpage.

use super::attach::ORIGINAL_PDF;
use super::bibliography::{commit_merged, HistoryMode};
use super::bundle::{fetch_pdf_bundle, record_citation, PaperMetadata};
use super::citation_report::CitationReport;
use super::import::{already_cited, cancelled, entry_text, import_report};
use super::local_pdf::pdf_info;
use super::page_reading::{join, Bibcite, Reading};
use super::pdf_byline::first_page_byline;
use super::sources::Source;
use super::web_citation::{merge_supplied_bibtex, pdf_citation_bibtex};
use crate::papers::ImportResult;
use crate::project;
use crate::util::err;
use crate::web_metadata::bib_url;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Import the report itself, enriching its citation from explicitly supplied
/// metadata rather than treating a binary URL as an HTML webpage.
pub(super) fn import_pdf_citation(
    root: &Path, bibliography: &str, url: &str, history: HistoryMode, progress: &dyn Fn(&str),
    cancel: &AtomicBool,
) -> Result<ImportResult, String> {
    progress("fulltext");
    let url = bib_url(url);
    let fetched = match fetch_pdf_bundle(root, &url, cancel) {
        Ok(fetched) => fetched,
        Err(_) if cancel.load(Ordering::Acquire) => return Ok(cancelled(&url)),
        Err(error) => return Err(error),
    };
    let metadata_path =
        project::safe_path(root, &format!(".research/papers/{}/metadata.json", fetched.arxiv_id))?;
    let metadata: PaperMetadata =
        serde_json::from_slice(&fs::read(metadata_path).map_err(err)?).map_err(err)?;
    // A scan has no text file to read.
    let markdown = if fetched.paper_path.is_empty() {
        String::new()
    } else {
        fs::read_to_string(project::safe_path(root, &fetched.paper_path)?).map_err(err)?
    };
    progress("resolving");
    // The PDF's own information dictionary, when it states a title and
    // authors, beats the text for the fallback citation; the first page
    // supplies what it leaves out.
    let original =
        project::safe_path(root, &format!(".research/papers/{}/{ORIGINAL_PDF}", fetched.arxiv_id))?;
    let bytes = fs::read(&original).unwrap_or_default();
    // A bundle captured before PDFs were kept has no file to hand over.
    let copy = (!bytes.is_empty()).then_some(original.as_path());
    let (info_title, info_author) = pdf_info(&bytes);
    let title = info_title.as_deref().unwrap_or(&metadata.title);
    let byline = first_page_byline(&bytes, &[title, &metadata.title]);
    let own = pdf_citation_bibtex(&markdown, title, info_author.as_deref(), &url, &byline);
    let Reading { bibtex, sources } = join(Some(&own), &Bibcite::read(&url, copy, cancel), &url)
        .unwrap_or_else(|| Reading { bibtex: own.bibtex, ..Default::default() });
    let captured = ImportResult {
        arxiv_id: fetched.arxiv_id,
        paper_path: fetched.paper_path,
        text_gap: fetched.text_gap,
        ..cancelled(&metadata.title)
    };
    if cancel.load(Ordering::Acquire) {
        return Ok(captured);
    }
    // The download can take a minute, and the bibliography is the writer's
    // meanwhile: merge into the file as it is now, never as it was when the
    // import began (`commit_merged`).
    let merged = commit_merged(root, bibliography, history, &|base| {
        merge_supplied_bibtex(root, base, &bibtex)
    })?;
    let (key, already_imported) = (merged.key, merged.existed);
    let before = entry_text(&merged.before, &key).filter(|_| already_imported);
    let entry = entry_text(&merged.after, &key).unwrap_or_default();
    let report = CitationReport::new(before, entry, &bibtex, &sources);
    let note =
        before.map(|before| already_cited(&key, before, entry, Some(&bibtex), report.as_ref()));
    record_citation(root, &captured.arxiv_id, &key);
    let written = project::parse_bibliography(&merged.after);
    if let Some(entry) = written.into_iter().find(|entry| entry.key == key) {
        let source = Source { title: entry.title, arxiv_id: entry.arxiv_id, url: Some(url) };
        super::sources::remember(root, vec![(key.clone(), source)]);
    }
    Ok(ImportResult {
        citation_output: import_report(
            &key,
            "pdf",
            if already_imported { "already-present" } else { "added" },
        ),
        citation_key: Some(key),
        already_imported,
        cancelled: false,
        note,
        report,
        ..captured
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::papers::import::{import_reference, FullText};
    #[cfg(unix)]
    use crate::papers::library::list_papers;
    use crate::papers::library::read_paper;
    use crate::papers::test_support::{serve_once, TestProject};
    #[cfg(unix)]
    use crate::{
        commands,
        papers::test_support::{
            fake_raw_bibcite, one_page_pdf, pdf_lines, refused_bibcite, tool_lock, ToolOverride,
        },
    };

    fn import(root: &Path, input: &str) -> Result<ImportResult, String> {
        import_reference(
            root,
            input,
            HistoryMode::Record,
            FullText::Save,
            &|_| {},
            &AtomicBool::new(false),
        )
    }

    #[cfg(unix)]
    #[test]
    fn direct_pdf_import_creates_readable_citation_and_reuses_it_offline() {
        let _lock = tool_lock();
        let (url, server) = serve_once(one_page_pdf());
        // A key collision must preserve the unrelated citation verbatim.
        let key = "anonymousXXXXdirect";
        let before = format!("@article{{{key}, title={{Keep me}}, doi={{10.1234/existing}}}}\n");
        let project = TestProject::new(&before);
        let _bibcite = ToolOverride::set(&commands::BIBCITE, &fake_raw_bibcite(&project.parent));
        let imported = import(&project.root, &url).unwrap();
        server.join().unwrap();
        assert!(!imported.already_imported);
        assert_eq!(imported.citation_key.as_deref(), Some(format!("{key}-2").as_str()));
        let markdown = read_paper(&project.root, &imported.arxiv_id).unwrap();
        assert!(markdown.contains("Evidence from the imported report remains readable."));
        assert!(markdown.contains("pdf-text-layer"));
        let bibliography = project.bibliography();
        assert!(bibliography.starts_with(&before));
        let entries = project::parse_bibliography(&bibliography);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].url.as_deref(), Some(url.as_str()));
        // Seen adding real sources, 2026-12: a web PDF's link is recorded like a web page's,
        // so it outlives a citation format that drops it.
        let mut stripped = entries.clone();
        stripped[1].url = None;
        crate::papers::sources::restore(&project.root, &mut stripped);
        assert_eq!(stripped[1].url.as_deref(), Some(url.as_str()));
        let listed = list_papers(&project.root).unwrap();
        assert!(listed.iter().any(|paper| paper.arxiv_id == imported.arxiv_id
            && paper.has_full_text
            && !paper.has_blog));
        let again = import(&project.root, &url).unwrap();
        assert!(again.already_imported);
        assert_eq!(again.citation_key, imported.citation_key);
        assert_eq!(project.bibliography(), bibliography);
        // Only arXiv bundles may be joined by title. A generic PDF must not
        // get attached to a different citation just because titles coincide.
        project.write(
            "references.bib",
            &format!("@misc{{decoy, title={{{}}}}}\n{bibliography}", imported.title),
        );
        let listed = list_papers(&project.root).unwrap();
        let full_text = |key: Option<&str>| {
            listed.iter().find(|paper| paper.citation_key.as_deref() == key).unwrap().has_full_text
        };
        assert!(!full_text(Some("decoy")));
        assert!(full_text(imported.citation_key.as_deref()));
    }

    /// A PDF whose information dictionary is empty states its authors and date
    /// on the first page, which is where the entry takes them from.
    #[cfg(unix)]
    #[test]
    fn direct_pdf_import_reads_authors_and_date_from_the_first_page() {
        let _lock = tool_lock();
        let prose = "Evidence from the imported report remains readable in this body line.";
        let mut lines = vec![
            "Ada Lovelace and Alan Turing",
            "Department of Computing, Example University",
            "December 8, 2026",
            "Abstract",
        ];
        lines.extend([prose; 6]);
        let (url, server) = serve_once(pdf_lines("Direct PDF Study", &lines));
        let project = TestProject::new("");
        let _bibcite = ToolOverride::set(&commands::BIBCITE, &fake_raw_bibcite(&project.parent));
        let imported = import(&project.root, &url).unwrap();
        server.join().unwrap();
        assert_eq!(imported.citation_key.as_deref(), Some("lovelace2026direct"));
        let entry = project::parse_bibliography(&project.bibliography()).remove(0);
        assert_eq!(entry.authors, "Ada Lovelace and Alan Turing");
        assert_eq!(entry.year, "2026");
    }

    /// Requested 2026-12: the PDF Lattice downloaded is handed to bibcite, so a
    /// site that refuses bibcite's own download costs no author or year.
    #[cfg(unix)]
    #[test]
    fn a_site_that_refuses_bibcite_still_gives_the_pdfs_author_and_year() {
        let _lock = tool_lock();
        let (url, server) = serve_once(one_page_pdf());
        let project = TestProject::new("");
        let bibcite = refused_bibcite(&project, &url, &one_page_pdf());
        let _bibcite = ToolOverride::set(&commands::BIBCITE, &bibcite);
        let imported = import(&project.root, &url).unwrap();
        server.join().unwrap();
        let entry = project::parse_bibliography(&project.bibliography()).remove(0);
        assert!(entry.authors.contains("The Microsoft AI Team"), "{}", entry.authors);
        assert_eq!(entry.year, "2026");
        assert_eq!(imported.report.unwrap().missing, Vec::<String>::new());
    }

    /// The download can take a minute; an entry the writer, Overleaf or the
    /// agent adds meanwhile must survive the import's commit rather than be
    /// reverted to the text read when the import began (audit S2).
    #[cfg(unix)]
    #[test]
    fn direct_pdf_import_keeps_entries_added_during_the_download() {
        let _lock = tool_lock();
        let (url, server) = serve_once(one_page_pdf());
        let project = TestProject::new("@misc{first, title={First}}\n");
        let _bibcite = ToolOverride::set(&commands::BIBCITE, &fake_raw_bibcite(&project.parent));
        let during =
            "@misc{first, title={First}}\n@misc{during, title={Added during the download}}\n";
        let imported = import_reference(
            &project.root,
            &url,
            HistoryMode::Record,
            FullText::Save,
            &|stage| {
                if stage == "resolving" {
                    project.write("references.bib", during);
                }
            },
            &AtomicBool::new(false),
        )
        .unwrap();
        server.join().unwrap();
        let bibliography = project.bibliography();
        assert!(bibliography.starts_with(during), "{bibliography}");
        let key = imported.citation_key.unwrap();
        let keys: Vec<_> =
            project::parse_bibliography(&bibliography).into_iter().map(|entry| entry.key).collect();
        assert_eq!(keys, ["first", "during", key.as_str()]);
    }

    /// Adding a link whose address ends in nothing PDF-like (a download
    /// endpoint, `/papers/report`) must still give a PDF paper: the server's
    /// `Content-Type` says so, or, labelled `application/octet-stream`, the
    /// file's `%PDF-` signature does. The PDF is kept beside its text.
    #[cfg(unix)]
    #[test]
    fn a_link_that_serves_a_pdf_without_a_pdf_address_is_added_as_a_pdf() {
        let _lock = tool_lock();
        for content_type in ["application/pdf", "application/octet-stream"] {
            // Sniff, download, then the sniff of the repeated import.
            let (url, server) =
                crate::papers::test_support::serve_file_times(one_page_pdf(), content_type, 3);
            let project = TestProject::new("");
            let _bibcite =
                ToolOverride::set(&commands::BIBCITE, &fake_raw_bibcite(&project.parent));
            let imported = import(&project.root, &url).unwrap();
            assert!(
                imported.citation_output.contains(r#""source":"pdf""#),
                "{content_type}: {}",
                imported.citation_output
            );
            let markdown = read_paper(&project.root, &imported.arxiv_id).unwrap();
            assert!(markdown.contains("pdf-text-layer"), "{content_type}");
            let kept = std::fs::read(
                project.root.join(format!(".research/papers/{}/original.pdf", imported.arxiv_id)),
            )
            .unwrap();
            assert!(kept.starts_with(b"%PDF-"), "{content_type}");
            let entries = project::parse_bibliography(&project.bibliography());
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].url.as_deref(), Some(url.as_str()));
            let listed = list_papers(&project.root).unwrap();
            assert!(listed.iter().any(|paper| paper.arxiv_id == imported.arxiv_id
                && paper.has_full_text
                && paper.has_local_pdf));
            assert!(import(&project.root, &url).unwrap().already_imported);
            server.join().unwrap();
        }
    }

    #[test]
    fn direct_pdf_import_rejects_html_without_writing_a_citation() {
        let (url, server) = serve_once(b"<html><title>Not a PDF</title></html>".to_vec());
        let project = TestProject::new("");
        let error = import(&project.root, &url).unwrap_err();
        server.join().unwrap();
        assert!(error.contains("did not return a PDF"), "{error}");
        assert_eq!(project.bibliography(), "");
    }

    #[test]
    #[ignore = "requires network access"]
    fn direct_pdf_import_live_s_space() {
        let project = TestProject::new("");
        let url = "https://mirros.ai/report/s-space.pdf";
        let result = import(&project.root, url).unwrap();
        let markdown = read_paper(&project.root, &result.arxiv_id).unwrap();
        assert!(markdown.contains("S-Space"), "expected the actual report text");
        assert!(markdown.len() > 10_000);
        assert!(result.citation_key.is_some());
        assert!(result.fetch_error.is_none());
        let bib = project.bibliography();
        let entry = project::parse_bibliography(&bib)
            .into_iter()
            .find(|entry| Some(&entry.key) == result.citation_key.as_ref())
            .unwrap();
        assert_eq!(entry.authors, "MirroS Team");
        assert_eq!(entry.year, "2026");
        assert_eq!(entry.url.as_deref(), Some(url));
        assert!(!bib.contains("needs review"));
        assert!(!bib.contains("Blog post"));
        eprintln!("Imported title: {}; {} bytes of Markdown", result.title, markdown.len());
    }
}
