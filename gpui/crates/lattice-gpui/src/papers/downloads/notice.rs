//! What an import says when it lands.

use std::path::PathBuf;

use gpui::Context;
use lattice_core::papers as core_papers;
use lattice_i18n::{join_list, t};

use crate::notices::NoticeAction;
use crate::papers::add_sheet::facts::{Page, its_differs_words};
use crate::papers::{PapersEvent, PapersPanel};

/// Compare, on a notice about a link Papers holds: Add papers lists it with
/// the page's values beside the entry's.
pub(super) fn compare_action(
    root: PathBuf,
    url: String,
    key: String,
    page: Page,
    cx: &mut Context<PapersPanel>,
) -> NoticeAction {
    let view = cx.entity().downgrade();
    NoticeAction::new(t!("Compare"), move |_, cx| {
        view.update(cx, |_, cx| {
            cx.emit(PapersEvent::Compare {
                root: root.clone(),
                url: url.clone(),
                key: key.clone(),
                page: page.clone(),
            })
        })
        .ok();
    })
}

/// Why an import refused a record, and what the entry it met says differently.
/// Each on its own line: the notice stack words the host's English a line at
/// a time, and one it has no words for never runs into the sentence after it.
pub(super) fn refused_notice(error: &str, differs: &[&str]) -> String {
    format!("{error}\n{}", its_differs_words(differs))
}

/// What an import says when it lands (`ImportNotices`): Discover
/// literature's says everything; the box's and a reviewed title's settle as
/// a "Just added" row, so only what that row cannot say is said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Notices {
    All,
    Problems,
}

/// What an import came to (`use-reference-import.ts`). The box's own adds
/// settle as a "Just added" row with the key to copy, so with
/// `Notices::Problems` only a cancellation, a duplicate or a missing full
/// text still needs saying.
pub(super) fn import_notice(
    imported: &core_papers::ImportResult,
    notices: Notices,
    differs: &[&str],
) -> Option<String> {
    let quiet = notices == Notices::Problems
        && !imported.cancelled
        && !imported.already_imported
        && imported.fetch_error.is_none()
        && imported.text_gap.is_none();
    if quiet {
        return None;
    }
    let command = imported
        .citation_key
        .as_deref()
        .map(|key| format!("\\cite{{{key}}}"));
    let title = &imported.title;
    let full_text = !imported.paper_path.is_empty();
    let said = match (imported.cancelled, imported.already_imported, command) {
        (true, _, Some(command)) if full_text => t!(
            "Cancellation arrived after “{0}” was added — cite it with {citationCommand}; its full text had already finished importing.",
            title
        )
        .replace("{citationCommand}", &command),
        (true, _, Some(command)) => t!(
            "Import cancelled. “{0}” remains in the bibliography — cite it with {citationCommand}; full-text enrichment stopped.",
            title
        )
        .replace("{citationCommand}", &command),
        (true, _, None) if full_text => t!(
            "Paper import cancelled before changing the bibliography; the downloaded full text remains available."
        )
        .to_string(),
        (true, _, None) => t!("Paper import cancelled before making changes.").to_string(),
        (false, true, Some(command)) => t!(
            "“{title}” is already in Papers — cite it with {citationCommand}.",
            title = title,
            citationCommand = command
        ),
        (false, true, None) => t!("“{title}” is already in Papers.", title = title),
        (false, false, command) => added_notice(imported, command),
    };
    let said = if differs.is_empty() {
        said
    } else {
        join_sentences(&said, &its_differs_words(differs))
    };
    Some(match imported.text_gap.as_ref().map(text_gap_sentence) {
        Some(gap) => join_sentences(&said, &gap),
        None => said,
    })
}

/// `next` after `said`: Chinese takes no space after its full stop.
fn join_sentences(said: &str, next: &str) -> String {
    let space = if said.ends_with('。') { "" } else { " " };
    format!("{said}{space}{next}")
}

/// What an added PDF's text lacks.
pub(crate) fn text_gap_sentence(gap: &core_papers::TextGap) -> String {
    if gap.no_text {
        t!("It has no full text: the PDF has no readable text, so only the PDF is kept.").into()
    } else {
        t!(
            "Its full text is incomplete: pages {pages} of {count} could not be fully read.",
            pages = join_list(&gap.page_ranges().split(", ").collect::<Vec<_>>()),
            count = gap.page_count
        )
    }
}

/// A plain add, said in full: whether its full text came, and why not.
fn added_notice(imported: &core_papers::ImportResult, command: Option<String>) -> String {
    let title = &imported.title;
    let note = imported
        .fetch_error
        .as_deref()
        .and_then(super::super::batch::failure_line)
        .map(|line| crate::host_errors::text(&line));
    let said = match (imported.arxiv_id.is_empty(), note, &command) {
        (false, Some(note), Some(_)) => t!(
            "Added “{title}” to the bibliography — cite it with {citationCommand}. The full text could not be downloaded: {fetchNote}"
        )
        .replace("{fetchNote}", &note),
        (false, Some(note), None) => t!(
            "Added “{title}” to the bibliography. The full text could not be downloaded: {fetchNote}"
        )
        .replace("{fetchNote}", &note),
        (false, None, Some(_)) => t!("Imported “{title}” — cite it with {citationCommand}.").into(),
        (false, None, None) => t!("Imported “{title}”.").into(),
        (true, _, Some(_)) => t!(
            "Added “{title}” to the bibliography — cite it with {citationCommand}. No full text to open."
        )
        .into(),
        (true, _, None) => t!("Added “{title}” to the bibliography. No full text to open.").into(),
    };
    said.replace("{title}", title)
        .replace("{citationCommand}", command.as_deref().unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(edit: impl FnOnce(&mut core_papers::ImportResult)) -> core_papers::ImportResult {
        let mut result = core_papers::ImportResult {
            arxiv_id: String::new(),
            title: "Attention".into(),
            paper_path: String::new(),
            citation_key: Some("vaswani2017".into()),
            citation_output: String::new(),
            already_imported: false,
            fetch_error: None,
            cancelled: false,
            note: None,
            report: None,
            text_gap: None,
        };
        edit(&mut result);
        result
    }

    #[test]
    fn an_add_names_the_pages_its_text_lacks_even_when_its_row_says_the_rest() {
        let gap = |no_text| {
            result(|r| {
                r.text_gap = Some(core_papers::TextGap {
                    pages: vec![3, 4, 9],
                    page_count: 12,
                    no_text,
                })
            })
        };
        let said = |no_text| import_notice(&gap(no_text), Notices::Problems, &[]).unwrap();
        assert!(
            said(false).ends_with(
                "Its full text is incomplete: pages 3–4, 9 of 12 could not be fully read."
            )
        );
        assert!(said(true).ends_with("so only the PDF is kept."));
    }

    #[test]
    fn a_held_or_cancelled_import_says_so_and_a_plain_add_leaves_it_to_its_row() {
        let notice =
            |result: &core_papers::ImportResult| import_notice(result, Notices::Problems, &[]);
        assert_eq!(notice(&result(|_| {})), None);
        assert_eq!(
            notice(&result(|r| r.already_imported = true)).as_deref(),
            Some("“Attention” is already in Papers — cite it with \\cite{vaswani2017}.")
        );
        assert_eq!(
            notice(&result(|r| {
                r.cancelled = true;
                r.citation_key = None;
            }))
            .as_deref(),
            Some("Paper import cancelled before making changes.")
        );
        assert_eq!(
            notice(&result(|r| r.cancelled = true)).as_deref(),
            Some(
                "Import cancelled. “Attention” remains in the bibliography — cite it with \\cite{vaswani2017}; full-text enrichment stopped."
            )
        );
    }

    #[test]
    fn chinese_sentences_end_in_a_full_stop_and_join_without_a_space() {
        let zh = |msgid| lattice_i18n::chinese(None, msgid).unwrap();
        let held = zh("“{title}” is already in Papers — cite it with {citationCommand}.");
        let differs = zh("Its {fields} differs from the page.");
        assert_eq!(
            join_sentences(held, differs),
            "“{title}”已在论文库，用 {citationCommand} 引用。它的{fields}与网页不同。"
        );
    }

    #[test]
    fn a_refused_record_keeps_the_hosts_error_off_the_differs_sentence() {
        assert_eq!(
            refused_notice("bibcite broke", &["year"]),
            "bibcite broke\nIts year differs from the page."
        );
    }

    #[test]
    fn a_held_paper_that_differs_from_its_page_says_in_what() {
        let held = result(|r| r.already_imported = true);
        assert_eq!(
            import_notice(&held, Notices::Problems, &["author", "year"]).as_deref(),
            Some(
                "“Attention” is already in Papers — cite it with \\cite{vaswani2017}. Its author and year differ from the page."
            )
        );
    }

    /// Discover literature's adds say everything (`notices: "all"`), worded
    /// as `importReference` words them.
    #[test]
    fn a_discover_add_says_what_it_added_and_whether_its_text_came() {
        let all = |result: &core_papers::ImportResult| import_notice(result, Notices::All, &[]);
        let arxiv = |r: &mut core_papers::ImportResult| r.arxiv_id = "1706.03762".into();
        assert_eq!(
            all(&result(arxiv)).as_deref(),
            Some("Imported “Attention” — cite it with \\cite{vaswani2017}.")
        );
        assert_eq!(
            all(&result(|r| {
                arxiv(r);
                r.fetch_error = Some("Traceback\nError: network unreachable\n".into());
            }))
            .as_deref(),
            Some(
                "Added “Attention” to the bibliography — cite it with \\cite{vaswani2017}. The full text could not be downloaded: network unreachable"
            )
        );
        assert_eq!(
            all(&result(|r| r.citation_key = None)).as_deref(),
            Some("Added “Attention” to the bibliography. No full text to open.")
        );
        // A held paper says so whichever the notices.
        assert_eq!(
            all(&result(|r| r.already_imported = true)).as_deref(),
            Some("“Attention” is already in Papers — cite it with \\cite{vaswani2017}.")
        );
    }
}
