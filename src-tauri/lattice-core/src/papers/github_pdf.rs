//! A PDF that lives in a GitHub repository, added to the library.
//!
//! GitHub's `blob` page for a file is HTML, so the link is turned into the
//! address that serves the bytes (`raw.githubusercontent.com`; a release
//! attachment is already one). The paper's citation is the repository's own:
//! a technical report in a repository is cited the way its authors say, in
//! `CITATION.cff` or a BibTeX block of the README, written as they wrote it.
//! Only a repository with nothing to say about the PDF gets an entry built
//! from the PDF's own text.
//!
//! The PDF is kept beside its text as the bundle's `original.pdf`, keyed by
//! the citation (see `attach`), so adding the same PDF through the file link,
//! the raw link or the repository replaces one bundle and adds no entry.

use super::attach::attach_converted_pdf;
use super::bibliography::{commit_merged, HistoryMode, Merged, ScratchBibliography};
use super::citation::normalized_paper_title;
use super::citation_report::{CitationReport, Sources};
use super::convert::download_pdf_bytes;
use super::github_citation::{self, cff_bibtex, readme_bibtex_entries, Endpoints, Repository};
use super::import::{cancelled, entry_text, import_report};
use super::markdown::prefixed_line;
use super::page_reading::{join, Bibcite, Reading};
use super::pdf_byline::first_page_byline;
use super::pdf_text::pdf_text;
use super::web_citation::{complete_entry, merge_supplied_bibtex, pdf_citation_bibtex};
use crate::papers::ImportResult;
use crate::project;
use crate::util::err;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// A GitHub link to a PDF file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GithubPdf {
    pub(super) repository: Repository,
    /// `<ref>/<path>` for a file in the tree, `releases/download/<tag>/<file>`
    /// for a release attachment; percent-encoding is kept as the link had it.
    location: String,
}

/// The GitHub PDF a link names: a file page (`/blob/…`), its raw page
/// (`/raw/…`, also `?raw=true` on a file page), `raw.githubusercontent.com`,
/// or a release attachment.
pub(super) fn parse(url: &str) -> Option<GithubPdf> {
    let parsed = reqwest::Url::parse(url.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let segments: Vec<&str> =
        parsed.path_segments()?.filter(|segment| !segment.is_empty()).collect();
    let (owner, name, rest): (&str, &str, Vec<&str>) = match parsed.host_str()? {
        "github.com" | "www.github.com" => match segments.as_slice() {
            [owner, name, "blob" | "raw", rest @ ..] if rest.len() >= 2 => {
                (owner, name, rest.to_vec())
            }
            [owner, name, "releases", "download", rest @ ..] if rest.len() >= 2 => (
                owner,
                name,
                ["releases", "download"].into_iter().chain(rest.iter().copied()).collect(),
            ),
            _ => return None,
        },
        "raw.githubusercontent.com" => match segments.as_slice() {
            [owner, name, rest @ ..] if rest.len() >= 2 => (owner, name, rest.to_vec()),
            _ => return None,
        },
        _ => return None,
    };
    if !rest.last()?.to_ascii_lowercase().ends_with(".pdf") {
        return None;
    }
    let repository =
        github_citation::repository_from_url(&format!("https://github.com/{owner}/{name}"))?;
    Some(GithubPdf { repository, location: rest.join("/") })
}

impl GithubPdf {
    fn is_release(&self) -> bool {
        self.location.starts_with("releases/download/")
    }

    /// The address that serves the file's bytes.
    pub(super) fn download_url(&self, endpoints: &Endpoints) -> String {
        let Repository { owner, name } = &self.repository;
        if self.is_release() {
            format!("{}/{owner}/{name}/{}", endpoints.github, self.location)
        } else {
            format!("{}/{owner}/{name}/{}", endpoints.raw, self.location)
        }
    }

    /// The address Git LFS files are served from when the raw address answers
    /// with the pointer file.
    fn media_url(&self, endpoints: &Endpoints) -> Option<String> {
        let Repository { owner, name } = &self.repository;
        (!self.is_release())
            .then(|| format!("{}/{owner}/{name}/{}", endpoints.media, self.location))
    }

    /// The file's page: the link a citation without a record of its own gives.
    fn page_url(&self) -> String {
        let Repository { owner, name } = &self.repository;
        if self.is_release() {
            format!("https://github.com/{owner}/{name}/{}", self.location)
        } else {
            format!("https://github.com/{owner}/{name}/blob/{}", self.location)
        }
    }

    fn file_stem(&self) -> Option<String> {
        let file = self.location.rsplit('/').next()?;
        Some(file.get(..file.len().checked_sub(4)?)?.to_string())
    }
}

/// Whether two titles name the same paper: equal, or one reads as the other's
/// beginning once the PDF's first heading is only part of the title.
pub(super) fn same_title(left: &str, right: &str) -> bool {
    let (left, right) = (normalized_paper_title(left), normalized_paper_title(right));
    if left.is_empty() || right.is_empty() {
        return false;
    }
    let (short, long) = if left.len() <= right.len() { (&left, &right) } else { (&right, &left) };
    short == long || (short.split(' ').count() >= 4 && long.contains(short.as_str()))
}

/// The repository's citation for the PDF titled `title`, and where it was
/// found: an entry with the PDF's title, else the `preferred-citation` of
/// `CITATION.cff`, else the README's first entry.
pub(super) fn pick_citation(
    title: &str, cff: Option<&str>, readme: Option<&str>, repository: &Repository,
) -> Option<(String, &'static str)> {
    let from_cff = cff.and_then(|cff| cff_bibtex(cff, repository));
    let entries = readme.map(readme_bibtex_entries).unwrap_or_default();
    let titled = |raw: &str| {
        project::parse_bibliography(raw)
            .first()
            .is_some_and(|entry| same_title(entry.written_title(), title))
    };
    if let Some(raw) = from_cff.as_ref().filter(|raw| titled(raw)) {
        return Some((raw.clone(), "CITATION.cff"));
    }
    if let Some(raw) = entries.iter().find(|raw| titled(raw)) {
        return Some((raw.clone(), "README"));
    }
    if let Some(raw) =
        from_cff.filter(|_| cff.is_some_and(|cff| cff.contains("preferred-citation")))
    {
        return Some((raw, "CITATION.cff"));
    }
    entries.into_iter().next().map(|raw| (raw, "README"))
}

/// Commit the repository's entry `raw`. The authors' entry may carry no url
/// to recognise it by, so the paper already cited (through the repository
/// link, this link before, or the PDF itself) is found by its title. Only the
/// author or year it lacks is filled in.
pub(super) fn commit_by_title(
    root: &Path, bibliography: &str, history: HistoryMode, raw: &str,
) -> Result<Merged, String> {
    let wanted =
        project::parse_bibliography(raw).first().map(|entry| entry.written_title().to_string());
    commit_merged(root, bibliography, history, &|base| {
        let existing = wanted.as_deref().and_then(|wanted| {
            project::parse_bibliography(base)
                .into_iter()
                .find(|entry| same_title(entry.written_title(), wanted))
        });
        match existing {
            Some(entry) => Ok((complete_entry(base, &entry.key, raw, true), entry.key, true)),
            None => merge_supplied_bibtex(root, base, raw),
        }
    })
}

/// The repository's citation whose title is the PDF's: the `CITATION.cff`
/// entry, else a README entry. Unlike `pick_citation`, a citation of
/// something else (the repository, another paper) is never taken.
pub(super) fn pick_titled_citation(
    title: &str, cff: Option<&str>, readme: Option<&str>, repository: &Repository,
) -> Option<(String, &'static str)> {
    let titled = |raw: &str| {
        project::parse_bibliography(raw)
            .first()
            .is_some_and(|entry| same_title(entry.written_title(), title))
    };
    if let Some(raw) = cff.and_then(|cff| cff_bibtex(cff, repository)).filter(|raw| titled(raw)) {
        return Some((raw, "CITATION.cff"));
    }
    readme
        .map(readme_bibtex_entries)
        .unwrap_or_default()
        .into_iter()
        .find(|raw| titled(raw))
        .map(|raw| (raw, "README"))
}

fn not_found() -> String {
    "GitHub could not find this file, or it is in a private repository. Check the link; private repositories are not supported.".to_string()
}

fn download(pdf: &GithubPdf, endpoints: &Endpoints) -> Result<Vec<u8>, String> {
    let fetch = |url: &str| {
        download_pdf_bytes(url).map_err(|error| {
            if error.contains("HTTP 404") {
                not_found()
            } else if error.contains("HTTP 403") || error.contains("HTTP 429") {
                "GitHub refused the download (its limit for unauthenticated requests is spent). Retry later.".to_string()
            } else {
                error
            }
        })
    };
    match fetch(&pdf.download_url(endpoints)) {
        // A Git LFS file answers with its pointer where the raw address is
        // not redirected to the stored object.
        Err(error) if error.contains("did not return a PDF") => match pdf.media_url(endpoints) {
            Some(media) => fetch(&media).map_err(|_| error),
            None => Err(error),
        },
        result => result,
    }
}

/// Add the PDF at a GitHub link: download it, cite it as its repository does,
/// and keep it as the paper's text and original.
pub(super) fn import_github_pdf(
    root: &Path, bibliography: &str, pdf: &GithubPdf, endpoints: &Endpoints, history: HistoryMode,
    progress: &dyn Fn(&str), cancel: &AtomicBool,
) -> Result<ImportResult, String> {
    let page = pdf.page_url();
    progress("fulltext");
    let bytes = download(pdf, endpoints)?;
    if cancel.load(Ordering::Acquire) {
        return Ok(cancelled(&page));
    }
    let text = pdf_text(&bytes)?;
    let title =
        prefixed_line(&text.body, "# ").or_else(|| pdf.file_stem()).unwrap_or_else(|| page.clone());
    progress("resolving");
    let material = github_citation::material(&pdf.repository, endpoints)?;
    let mut sources = Sources::new();
    let (raw, note) = match pick_citation(
        &title,
        material.cff.as_deref(),
        material.readme.as_deref(),
        &pdf.repository,
    ) {
        Some((raw, origin)) => {
            let Repository { owner, name } = &pdf.repository;
            let source = format!("the repository's {origin}");
            sources = Reading::supplied(raw.clone(), "original", &source, &page).sources;
            (raw, format!("The citation is the one {owner}/{name} gives in its {origin}."))
        }
        None => {
            let byline = first_page_byline(&bytes, &[&title]);
            let own = pdf_citation_bibtex(&text.body, &title, None, &page, &byline);
            // The PDF is attached only once it is cited, so bibcite gets its own file.
            let scratch = ScratchBibliography::new("lattice-github-pdf", None)?;
            let copy = scratch.dir.join("paper.pdf");
            std::fs::write(&copy, &bytes).map_err(err)?;
            let bibcite = Bibcite::read(&pdf.download_url(endpoints), Some(&copy), cancel);
            let raw = match join(Some(&own), &bibcite, &page) {
                Some(reading) => {
                    sources = reading.sources;
                    reading.bibtex
                }
                None => own.bibtex,
            };
            let note = format!(
                "{}/{} gives no citation for this PDF, so the entry was written from the PDF itself.",
                pdf.repository.owner, pdf.repository.name
            );
            (raw, note)
        }
    };
    if cancel.load(Ordering::Acquire) {
        return Ok(cancelled(&title));
    }
    let merged = commit_by_title(root, bibliography, history, &raw)?;
    let before = entry_text(&merged.before, &merged.key).filter(|_| merged.existed);
    let report = entry_text(&merged.after, &merged.key)
        .and_then(|entry| CitationReport::new(before, entry, &raw, &sources));
    let entry_title = project::parse_bibliography(&merged.after)
        .into_iter()
        .find(|entry| entry.key.eq_ignore_ascii_case(&merged.key))
        .map(|entry| entry.title)
        .filter(|title| !title.trim().is_empty())
        .unwrap_or(title);
    let fetched = attach_converted_pdf(root, &merged.key, &bytes, &text, pdf.file_stem())?;
    Ok(ImportResult {
        arxiv_id: fetched.arxiv_id,
        paper_path: fetched.paper_path,
        text_gap: fetched.text_gap,
        citation_output: import_report(
            &merged.key,
            "github-pdf",
            if merged.existed { "already-present" } else { "added" },
        ),
        citation_key: Some(merged.key),
        already_imported: merged.existed,
        note: Some(note),
        report,
        cancelled: false,
        ..cancelled(&entry_title)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use crate::{
        commands,
        papers::library::list_papers,
        papers::test_support::{
            fake_raw_bibcite, one_page_pdf, refused_bibcite, serve_routes, tool_lock, TestProject,
            ToolOverride,
        },
    };

    fn repository(owner: &str, name: &str) -> Repository {
        Repository { owner: owner.into(), name: name.into() }
    }

    /// Every way the captain named of linking a PDF in a repository.
    #[test]
    fn every_github_link_to_a_pdf_is_recognised_and_served_from_the_raw_host() {
        let public = Endpoints::public();
        let raw = "https://raw.githubusercontent.com/QwenLM/Qwen-SVG/main/Qwen-SVG-tech-report.pdf";
        for url in [
            "https://github.com/QwenLM/Qwen-SVG/blob/main/Qwen-SVG-tech-report.pdf",
            "https://github.com/QwenLM/Qwen-SVG/blob/main/Qwen-SVG-tech-report.pdf?raw=true",
            "https://github.com/QwenLM/Qwen-SVG/raw/main/Qwen-SVG-tech-report.pdf",
            "https://www.github.com/QwenLM/Qwen-SVG/blob/main/Qwen-SVG-tech-report.pdf#page=3",
            raw,
        ] {
            let pdf = parse(url).unwrap_or_else(|| panic!("{url}"));
            assert_eq!(pdf.repository, repository("QwenLM", "Qwen-SVG"), "{url}");
            assert_eq!(pdf.download_url(&public), raw, "{url}");
        }
        let release = parse("https://github.com/o/r/releases/download/v1.0/report.PDF").unwrap();
        assert_eq!(
            release.download_url(&public),
            "https://github.com/o/r/releases/download/v1.0/report.PDF"
        );
        for url in [
            "https://github.com/QwenLM/Qwen-SVG",
            "https://github.com/QwenLM/Qwen-SVG/blob/main/README.md",
            "https://github.com/QwenLM/Qwen-SVG/blob/main",
            "https://github.com/topics/blob/main/x.pdf",
            "https://gitlab.com/o/r/blob/main/x.pdf",
            "https://example.com/o/r/raw/main/x.pdf",
        ] {
            assert_eq!(parse(url), None, "{url}");
        }
    }

    /// Formal verification rule: turning a link into its raw address keeps
    /// the owner, repository, branch and file path exactly.
    #[test]
    fn raw_address_keeps_owner_repository_branch_and_path() {
        let public = Endpoints::public();
        let owners = ["QwenLM", "a-b", "x.y_z"];
        let refs = ["main", "v1.2.3", "feature%2Fx", "0123abc"];
        let paths = ["a.pdf", "docs/tech report/a.pdf", "d%20x/Ünï.PDF", "a/b/c/d.pdf"];
        for owner in owners {
            for reference in refs {
                for path in paths {
                    for kind in ["blob", "raw"] {
                        let url =
                            format!("https://github.com/{owner}/repo/{kind}/{reference}/{path}");
                        let pdf = parse(&url).unwrap_or_else(|| panic!("{url}"));
                        let expected = format!(
                            "https://raw.githubusercontent.com/{owner}/repo/{reference}/{}",
                            reqwest::Url::parse(&url)
                                .unwrap()
                                .path()
                                .splitn(6, '/')
                                .nth(5)
                                .unwrap()
                        );
                        assert_eq!(pdf.download_url(&public), expected, "{url}");
                        assert!(expected.contains(&format!("/{reference}/")));
                    }
                }
            }
        }
    }

    const QWEN_TITLE: &str =
        "Qwen-SVG: Unified Vision-Language-Audio Generation via Pure Code Representation";

    #[cfg(unix)]
    fn readme() -> String {
        format!(
            "# Qwen-SVG\n\n```bibtex\n@misc{{QwenSVG,\n  title = {{{QWEN_TITLE}}},\n  author = {{Zhang, Ada and Li, Bo}},\n  year = {{2026}},\n  month = dec\n}}\n```\n"
        )
    }

    #[test]
    fn the_entry_with_the_pdfs_title_wins_then_preferred_citation_then_first_readme_entry() {
        let repo = repository("o", "r");
        let readme = format!(
            "@misc{{software, title={{Qwen-SVG}}, author={{Team}}, year={{2026}}}}\n\n@misc{{paper, title={{{QWEN_TITLE}}}, author={{Zhang, Ada}}, year={{2026}}}}\n"
        );
        let (raw, origin) = pick_citation(QWEN_TITLE, None, Some(&readme), &repo).unwrap();
        assert!(raw.starts_with("@misc{paper,"), "{raw}");
        assert_eq!(origin, "README");
        // The PDF's first heading is often only the start of the title.
        let (raw, _) = pick_citation(
            "Qwen-SVG: Unified Vision-Language-Audio Generation",
            None,
            Some(&readme),
            &repo,
        )
        .unwrap();
        assert!(raw.starts_with("@misc{paper,"));
        let cff = "cff-version: 1.2.0\ntitle: tool\nauthors:\n  - family-names: Doe\n    given-names: J\npreferred-citation:\n  type: article\n  title: Another Paper\n  year: 2025\n  authors:\n    - family-names: Doe\n      given-names: J\n";
        let (raw, origin) =
            pick_citation("Unrelated heading text", Some(cff), Some(&readme), &repo).unwrap();
        assert!(raw.contains("Another Paper"), "{raw}");
        assert_eq!(origin, "CITATION.cff");
        let (raw, origin) =
            pick_citation("Unrelated heading text", None, Some(&readme), &repo).unwrap();
        assert!(raw.starts_with("@misc{software,"));
        assert_eq!(origin, "README");
        assert_eq!(pick_citation("T", None, None, &repo), None);
    }

    #[cfg(unix)]
    fn setup(readme_text: Option<String>, pdf: Vec<u8>) -> (Endpoints, TestProject) {
        let mut routes = vec![
            ("/QwenLM/Qwen-SVG/main/report.pdf".to_string(), 200, pdf),
            ("/repos/QwenLM/Qwen-SVG".to_string(), 200, br#"{"default_branch":"main"}"#.to_vec()),
        ];
        if let Some(text) = readme_text {
            routes.push(("/repos/QwenLM/Qwen-SVG/readme".to_string(), 200, text.into_bytes()));
        }
        let base = serve_routes(routes);
        let endpoints =
            Endpoints { github: base.clone(), api: base.clone(), raw: base.clone(), media: base };
        (endpoints, TestProject::new("@misc{other, title={Keep me}}\n"))
    }

    #[cfg(unix)]
    fn add(project: &TestProject, endpoints: &Endpoints) -> Result<ImportResult, String> {
        let pdf = parse("https://github.com/QwenLM/Qwen-SVG/blob/main/report.pdf").unwrap();
        import_github_pdf(
            &project.root,
            "references.bib",
            &pdf,
            endpoints,
            HistoryMode::Record,
            &|_| {},
            &AtomicBool::new(false),
        )
    }

    /// The captain's example: the README's entry goes in as written, with no
    /// url and no local path; the PDF becomes the library row's original.
    #[cfg(unix)]
    #[test]
    fn adding_a_github_pdf_cites_it_as_its_readme_does_and_keeps_the_pdf() {
        let _lock = tool_lock();
        let (endpoints, project) = setup(Some(readme()), one_page_pdf());
        let _bibcite = ToolOverride::set(&commands::BIBCITE, &fake_raw_bibcite(&project.parent));
        let added = add(&project, &endpoints).unwrap();
        assert!(!added.already_imported);
        // The key is the one every supplied citation gets (author, year, title).
        let key = added.citation_key.clone().unwrap();
        assert_eq!(key, "zhang2026qwensvg");
        assert_eq!(added.title, QWEN_TITLE);
        assert_eq!(
            added.note.as_deref(),
            Some("The citation is the one QwenLM/Qwen-SVG gives in its README.")
        );
        let bibliography = project.bibliography();
        let entries = project::parse_bibliography(&bibliography);
        let entry = entries.iter().find(|entry| entry.key == key).unwrap();
        assert_eq!(entry.url, None);
        assert_eq!(entry.year, "2026");
        for local in ["/Users", "file:", project.root.to_str().unwrap()] {
            assert!(!bibliography.contains(local), "{bibliography}");
        }
        let pdf = project.root.join(format!(".research/papers/{}/original.pdf", added.arxiv_id));
        assert_eq!(std::fs::read(pdf).unwrap(), one_page_pdf());
        let listed = list_papers(&project.root).unwrap();
        let row = listed.iter().find(|paper| paper.citation_key.as_deref() == Some(key.as_str()));
        let row = row.expect("the library lists the paper");
        assert!(row.has_full_text && row.has_local_pdf);
        // The same link again, or the repository's own entry already there,
        // adds no entry: the PDF is attached to the one that exists.
        let again = add(&project, &endpoints).unwrap();
        assert!(again.already_imported);
        assert_eq!(again.citation_key, added.citation_key);
        assert_eq!(again.arxiv_id, added.arxiv_id);
        assert_eq!(project.bibliography(), bibliography);
    }

    #[cfg(unix)]
    #[test]
    fn a_repository_that_is_not_cited_the_pdf_is_cited_from_itself_with_its_github_link() {
        let _lock = tool_lock();
        let (endpoints, project) = setup(None, one_page_pdf());
        let _bibcite = ToolOverride::set(&commands::BIBCITE, &fake_raw_bibcite(&project.parent));
        let added = add(&project, &endpoints).unwrap();
        let bibliography = project.bibliography();
        let entry = project::parse_bibliography(&bibliography)
            .into_iter()
            .find(|entry| Some(&entry.key) == added.citation_key.as_ref())
            .unwrap();
        assert_eq!(
            entry.url.as_deref(),
            Some("https://github.com/QwenLM/Qwen-SVG/blob/main/report.pdf")
        );
        assert!(added.note.unwrap().contains("written from the PDF itself"));
    }

    /// Requested 2026-12: a repository PDF with no citation of its own is read
    /// by bibcite from the bytes already downloaded.
    #[cfg(unix)]
    #[test]
    fn bibcite_reads_the_downloaded_copy_of_a_repository_pdf() {
        let _lock = tool_lock();
        let (endpoints, project) = setup(None, one_page_pdf());
        let raw = format!("{}/QwenLM/Qwen-SVG/main/report.pdf", endpoints.raw);
        let bibcite = refused_bibcite(&project, &raw, &one_page_pdf());
        let _bibcite = ToolOverride::set(&commands::BIBCITE, &bibcite);
        let added = add(&project, &endpoints).unwrap();
        let entry = project::parse_bibliography(&project.bibliography())
            .into_iter()
            .find(|entry| Some(&entry.key) == added.citation_key.as_ref())
            .unwrap();
        assert!(entry.authors.contains("The Microsoft AI Team"), "{}", entry.authors);
        assert_eq!(entry.year, "2026");
    }

    #[cfg(unix)]
    #[test]
    fn a_missing_or_private_file_says_so_and_writes_nothing() {
        let _lock = tool_lock();
        let (endpoints, project) = setup(None, Vec::new());
        let pdf = parse("https://github.com/QwenLM/Qwen-SVG/blob/main/missing.pdf").unwrap();
        let error = import_github_pdf(
            &project.root,
            "references.bib",
            &pdf,
            &endpoints,
            HistoryMode::Record,
            &|_| {},
            &AtomicBool::new(false),
        )
        .unwrap_err();
        assert!(error.contains("private repository"), "{error}");
        assert_eq!(project.bibliography(), "@misc{other, title={Keep me}}\n");
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "requires network access"]
    fn live_qwen_svg_report_is_cited_from_its_readme() {
        let _lock = tool_lock();
        let project = TestProject::new("");
        let _bibcite = ToolOverride::set(&commands::BIBCITE, &fake_raw_bibcite(&project.parent));
        let result = crate::papers::import_reference(
            &project.root,
            "https://github.com/QwenLM/Qwen-SVG/blob/main/Qwen-SVG-tech-report.pdf",
            HistoryMode::Record,
            crate::papers::FullText::Save,
            &|_| {},
            &AtomicBool::new(false),
        )
        .unwrap();
        eprintln!("{} | {:?} | {:?}", result.title, result.citation_key, result.note);
        eprintln!("{}", project.bibliography());
        assert!(project
            .root
            .join(format!(".research/papers/{}/original.pdf", result.arxiv_id))
            .is_file());
    }
}
