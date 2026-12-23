use super::library::list_papers;
use super::test_support::{tool_lock, write_test_tool, TestProject, ToolOverride};
use super::{import_reference, FullText, HistoryMode};
use crate::citation_format::tests::{with_format, FakeTidy, OMIT_SCRIPT};
use crate::citation_format::{apply_file, preview_file, CitationFormat};
use std::sync::atomic::AtomicBool;

const PUBLISHED: &str = "@inproceedings{chen2024study,\n  title = {A Published Study},\n  booktitle = {Proceedings of Testing},\n  year = {2024},\n  doi = {10.1234/published},\n  eprint = {2401.99999},\n  url = {https://proceedings.example.org/study},\n}\n";

fn source_of(project: &TestProject) -> (String, Option<String>) {
    let paper = list_papers(&project.root).unwrap().remove(0);
    (paper.arxiv_id, paper.url)
}

fn published_source() -> (String, Option<String>) {
    ("2401.99999".into(), Some("https://proceedings.example.org/study".into()))
}

/// The default "Common" fields drop the arXiv id and URL of a published
/// entry. Added without saving its text, the paper must still say where the
/// text can be downloaded from.
#[test]
fn a_published_paper_added_without_text_can_still_be_downloaded() {
    let _lock = tool_lock();
    let project = TestProject::new("");
    let bibcite = project.parent.join("bibcite-published");
    write_test_tool(
        &bibcite,
        &format!(
            "#!/bin/sh\nset -eu\ncat >> \"$3\" <<'BIB'\n{PUBLISHED}BIB\necho '{{\"key\":\"chen2024study\",\"source\":\"doi\"}}'\n"
        ),
    );
    let _bibcite = ToolOverride::set(&crate::commands::BIBCITE, &bibcite);
    let _tidy = FakeTidy::new(OMIT_SCRIPT);
    with_format(CitationFormat::default(), || {
        import_reference(
            &project.root,
            "10.1234/published",
            HistoryMode::Record,
            FullText::Skip,
            &|_| {},
            &AtomicBool::new(false),
        )
        .unwrap();
    });
    let bibliography = project.bibliography();
    assert!(!bibliography.contains("eprint") && !bibliography.contains("url"), "{bibliography}");
    assert_eq!(source_of(&project), published_source());

    // The key given to another work must not download the old one.
    project.write(
        "references.bib",
        &bibliography.replace("A Published Study", "Something Else Entirely"),
    );
    assert_eq!(source_of(&project), (String::new(), None));
}

#[test]
fn format_bib_keeps_where_a_paper_can_be_downloaded_from() {
    let project = TestProject::new(PUBLISHED);
    let _tidy = FakeTidy::new(OMIT_SCRIPT);
    let format = CitationFormat::default();
    let preview = preview_file(&project.root, "references.bib", &format).unwrap();
    apply_file(&project.root, "references.bib", &format, &preview.changes).unwrap();
    assert!(!project.bibliography().contains("eprint"));
    assert_eq!(source_of(&project), published_source());
}
