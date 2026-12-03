//! Word counts, as the Tauri app's status bar gives them
//! (`src/canvas/editor-status-bar.tsx`): the footer names the scope of the
//! one count it shows, the selection while there is one, else the
//! manuscript, else this file; its popover lays every count out by scope.
//! The manuscript count is lattice-core's (`texcount::count_project`: TeXcount
//! on the root document and what it includes, or an estimate without
//! TeXcount), refreshed when the project opens, after each save and after
//! each outside edit of a source (the watcher's report, an editor's
//! reload), the requests of one moment counted once; the file
//! and selection counts follow the buffer.
//!
//! A manuscript with an abstract shows its body and abstract apart
//! ("Body 4,812 · Abstract 247"), as journals cap the abstract's length; the
//! popover adds the split under the total. lattice-core makes both with the
//! same counter, so they add up to the total. The Tauri app has no split.

use std::{path::PathBuf, sync::LazyLock, time::Duration};

use gpui::{App, AppContext as _, Context, Entity, Global, Task};
use lattice_core::texcount::{self, WordCount};
use lattice_i18n::{join_phrases, space_mixed_script, t};
use regex::Regex;

/// The Tauri app's word: letters and digits, joined by an apostrophe or a
/// hyphen (`latex-edits.ts`'s `WORD`). Commands count too, as there.
static WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9]+(?:['’-][A-Za-z0-9]+)*").expect("valid pattern"));

pub fn count_words(text: &str) -> usize {
    WORD.find_iter(text).count()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextStats {
    pub words: usize,
    pub chars: usize,
    pub lines: usize,
}

pub fn text_stats(text: &str) -> TextStats {
    if text.is_empty() {
        return TextStats::default();
    }
    TextStats {
        words: count_words(text),
        chars: text.encode_utf16().count(),
        lines: text.split('\n').count(),
    }
}

/// `120400` → `120,400`, and in Chinese from 10,000 on in 万 and 亿
/// (`formatCount`).
pub fn format_count(count: usize) -> String {
    lattice_i18n::format_count(count as i64)
}

// A count over 10,000 reads in 万 in Chinese ("12.04 万词"); see format_count.
fn words(count: usize) -> String {
    let count_text = format_count(count);
    space_mixed_script(&if count == 1 {
        t!("{count} word", count = count_text)
    } else {
        t!("{count} words", count = count_text)
    })
}

fn characters(count: usize) -> String {
    let count_text = format_count(count);
    space_mixed_script(&if count == 1 {
        t!("{count} character", count = count_text)
    } else {
        t!("{count} characters", count = count_text)
    })
}

fn lines(count: usize) -> String {
    let count_text = format_count(count);
    space_mixed_script(&if count == 1 {
        t!("{count} line", count = count_text)
    } else {
        t!("{count} lines", count = count_text)
    })
}

/// What the footer and its popover say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordCountLabels {
    pub scope: &'static str,
    pub count: String,
    pub manuscript: Option<String>,
    pub manuscript_note: Option<&'static str>,
    pub manuscript_breakdown: Option<String>,
    /// The footer's body and abstract counts, in place of `count`, while the
    /// manuscript, with an abstract, is the scope.
    pub split: Option<(String, String)>,
    /// The popover's note on the total: its body and abstract.
    pub manuscript_split: Option<String>,
    pub file: String,
    pub file_note: String,
    pub selection: Option<String>,
    pub selection_note: String,
}

/// `file_words` and `file_chars` count the open file, which its editor
/// keeps counted; `selected` is the selection's text.
pub fn labels(
    manuscript: Option<&WordCount>,
    file_words: usize,
    file_chars: usize,
    selected: &str,
) -> WordCountLabels {
    let selection = text_stats(selected);
    let estimated = manuscript.is_some_and(|count| count.source != "texcount");
    // An estimate reads as one in the footer too, not only in the details.
    let manuscript_words = |count: usize| {
        if estimated {
            format!("≈{}", words(count))
        } else {
            words(count)
        }
    };
    let manuscript_number = |count: u32| {
        let count = format_count(count as usize);
        if estimated {
            format!("≈{count}")
        } else {
            count
        }
    };
    let split = manuscript.and_then(|count| {
        let abstract_words = count.abstract_words?;
        Some((count.total.saturating_sub(abstract_words), abstract_words))
    });
    let (scope, count) = if !selected.is_empty() {
        (t!("Selection"), words(selection.words))
    } else if let Some(manuscript) = manuscript {
        (
            t!("Manuscript"),
            manuscript_words(manuscript.total as usize),
        )
    } else {
        (t!("This file"), words(file_words))
    };
    WordCountLabels {
        scope,
        count,
        manuscript: manuscript.map(|count| manuscript_words(count.total as usize)),
        // The ≈ marks an estimate; only a missing count needs a note.
        manuscript_note: manuscript
            .is_none()
            .then(|| t!("Needs a root document to count from")),
        manuscript_breakdown: manuscript.filter(|_| !estimated).map(|count| {
            space_mixed_script(&t!(
                "Text {text}, headings {headers}, captions {captions}",
                text = format_count(count.text as usize),
                headers = format_count(count.headers as usize),
                captions = format_count(count.captions as usize)
            ))
        }),
        split: split
            .filter(|_| selected.is_empty())
            .map(|(body, abstract_words)| {
                (manuscript_number(body), manuscript_number(abstract_words))
            }),
        manuscript_split: split.map(|(body, abstract_words)| {
            space_mixed_script(&t!(
                "Body {body}, abstract {abstract_words}",
                body = manuscript_number(body),
                abstract_words = manuscript_number(abstract_words)
            ))
        }),
        file: words(file_words),
        file_note: characters(file_chars),
        selection: (!selected.is_empty()).then(|| words(selection.words)),
        selection_note: join_phrases(&[characters(selection.chars), lines(selection.lines)]),
    }
}

/// Longer than the watcher's own pause (`fs_watch`, 300 ms), so a save and
/// the watcher's report of it are one count.
const COALESCE: Duration = Duration::from_millis(500);

/// The open project's manuscript count. One per app: the status bars of
/// every editor read it for the project they belong to.
pub struct ManuscriptWords {
    root: Option<PathBuf>,
    count: Option<WordCount>,
    generation: u64,
    _task: Option<Task<()>>,
}

struct ManuscriptWordsGlobal(Entity<ManuscriptWords>);

impl Global for ManuscriptWordsGlobal {}

pub fn manuscript_words(cx: &mut App) -> Entity<ManuscriptWords> {
    if let Some(global) = cx.try_global::<ManuscriptWordsGlobal>() {
        return global.0.clone();
    }
    let entity = cx.new(|_| ManuscriptWords {
        root: None,
        count: None,
        generation: 0,
        _task: None,
    });
    cx.set_global(ManuscriptWordsGlobal(entity.clone()));
    entity
}

/// The count for the project at `root`, when one has been made.
pub fn manuscript_count(root: &std::path::Path, cx: &App) -> Option<WordCount> {
    let words = cx.try_global::<ManuscriptWordsGlobal>()?.0.read(cx);
    words
        .root
        .as_deref()
        .filter(|counted| *counted == root)
        .and(words.count.clone())
}

impl ManuscriptWords {
    /// Count `root`'s manuscript again in the background; `None` forgets
    /// the count of the project that closed. A count of the project open
    /// before never lands on this one.
    ///
    /// One write reaches here up to three times (a save, the watcher's
    /// report of it, an editor's reload), and each count runs TeXcount
    /// twice, which a dropped task does not stop once started: the count
    /// waits for the requests to pause (`COALESCE`), and the newest one
    /// runs it.
    ///
    /// The status bar's annotation and TODO counts are read again at the
    /// same moments (`status_counters`).
    pub fn refresh(&mut self, root: Option<PathBuf>, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        if self.root != root {
            self.count = None;
        }
        self.root = root.clone();
        let Some(root) = root else {
            self._task = None;
            cx.notify();
            return;
        };
        self._task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COALESCE).await;
            let read = root.clone();
            this.update(cx, |_, cx| crate::status_counters::refresh(read, cx))
                .ok();
            let counted = cx
                .background_spawn(async move { texcount::count_project(&root).ok() })
                .await;
            this.update(cx, |this, cx| {
                if this.generation == generation {
                    this.count = counted;
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn count(&self) -> Option<&WordCount> {
        self.count.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted(total: u32, source: &str) -> WordCount {
        WordCount {
            text: total.saturating_sub(3),
            headers: 2,
            captions: 1,
            total,
            abstract_words: None,
            source: source.into(),
        }
    }

    #[test]
    fn words_are_runs_of_letters_and_digits_joined_by_apostrophes_or_hyphens() {
        assert_eq!(count_words("It's a well-known fact, 2 times."), 6);
        assert_eq!(count_words("\\section{Intro} text"), 3);
        assert_eq!(count_words(""), 0);
    }

    #[test]
    fn the_footer_names_its_scope() {
        let manuscript = counted(120_400, "texcount");
        let with_manuscript = labels(Some(&manuscript), 2, 7, "");
        assert_eq!(
            (with_manuscript.scope, with_manuscript.count.as_str()),
            ("Manuscript", "120,400 words")
        );
        assert_eq!(
            with_manuscript.manuscript_breakdown.as_deref(),
            Some("Text 120,397, headings 2, captions 1")
        );
        let file_only = labels(None, 2, 7, "");
        assert_eq!(
            (file_only.scope, file_only.count.as_str()),
            ("This file", "2 words")
        );
        assert_eq!(
            file_only.manuscript_note,
            Some("Needs a root document to count from")
        );
        let selection = labels(Some(&manuscript), 2, 7, "one\ntwo three");
        assert_eq!(
            (selection.scope, selection.count.as_str()),
            ("Selection", "3 words")
        );
        assert_eq!(selection.selection_note, "13 characters, 2 lines");
    }

    #[test]
    fn a_manuscript_with_an_abstract_shows_body_and_abstract_apart() {
        let manuscript = WordCount {
            abstract_words: Some(247),
            ..counted(5_059, "texcount")
        };
        let shown = labels(Some(&manuscript), 2, 7, "");
        assert_eq!(shown.scope, "Manuscript");
        assert_eq!(shown.split, Some(("4,812".to_string(), "247".to_string())));
        assert_eq!(shown.manuscript.as_deref(), Some("5,059 words"));
        assert_eq!(
            shown.manuscript_split.as_deref(),
            Some("Body 4,812, abstract 247")
        );
        // A selection is the scope then, counted whole.
        let selection = labels(Some(&manuscript), 2, 7, "one two");
        assert_eq!(
            (selection.scope, selection.count.as_str(), selection.split),
            ("Selection", "2 words", None)
        );
        assert!(selection.manuscript_split.is_some());
        // Without an abstract, one total as before.
        let plain = labels(Some(&counted(5_059, "texcount")), 2, 7, "");
        assert_eq!((plain.split, plain.manuscript_split), (None, None));
        assert_eq!(plain.count, "5,059 words");
        // An estimate's split reads as one too.
        let estimate = WordCount {
            abstract_words: Some(40),
            ..counted(100, "estimate")
        };
        assert_eq!(
            labels(Some(&estimate), 0, 0, "").split,
            Some(("≈60".to_string(), "≈40".to_string()))
        );
    }

    #[test]
    fn an_estimate_reads_as_one() {
        let estimate = counted(1, "estimate");
        let shown = labels(Some(&estimate), 0, 0, "");
        assert_eq!(shown.count, "≈1 word");
        assert_eq!(shown.manuscript_breakdown, None);
    }

    #[test]
    fn counts_are_grouped_in_thousands() {
        assert_eq!(format_count(120_400), "120,400");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1_000_000), "1,000,000");
    }
}
