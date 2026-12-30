//! ⌘C and ⇧⌘C on a selection of the pages. Formulas are looked for as soon
//! as a selection ends, so that a copy has them; a copy that comes first
//! puts the text on the clipboard at once and the LaTeX when it is known.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use futures::{
    FutureExt as _,
    future::{Either, join_all, select},
};
use lattice_ui::components::ToastLevel;
use serde::{Deserialize, Serialize};

use super::pointer::SelectedParts;
use super::*;
use crate::notices::{self, Notice, NoticeAction, NoticeStack};
use crate::pdf::copied::Copied;
use crate::pdf::latex::{self, AuthorText, PAGE_TIMEOUT, PageFormulas, Reading, Replacements};

gpui::actions!(
    lattice_pdf,
    [
        /// Copy the selected text with its formulas as the page's own
        /// characters.
        CopyWithoutLatex
    ]
);

/// Pages of one selection whose formulas are looked for.
const MOST_PAGES: usize = 30;
/// Long enough to read the count and press the button.
const NOTICE_FOR: Duration = Duration::from_secs(8);
const NOTICE: &str = "pdf-copy-latex";

/// How many copies of a PDF's text were asked for, in any view: only the
/// last may still write.
static COPIES: AtomicU64 = AtomicU64::new(0);

/// What the clipboard carries beside a copy from a PDF, for a paste into
/// LaTeX source (`editor_panel.rs`).
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct PdfCopy {
    /// Where in the copied text a paste into LaTeX puts a backslash.
    pub pdf_escapes: Vec<usize>,
}

/// One request to copy, and the clipboard as it left it.
struct Request {
    number: u64,
    change: Option<i64>,
    /// What it held, only where the system counts no changes: reading it
    /// loads whatever is there, a screenshot's pixels too.
    held: Option<ClipboardItem>,
}

impl Request {
    fn new(cx: &App) -> Self {
        let number = COPIES.fetch_add(1, Ordering::Relaxed) + 1;
        let (change, held) = Self::clipboard(cx);
        Self {
            number,
            change,
            held,
        }
    }

    fn clipboard(cx: &App) -> (Option<i64>, Option<ClipboardItem>) {
        let change = crate::native::clipboard_change_count();
        let held = change.is_none().then(|| cx.read_from_clipboard()).flatten();
        (change, held)
    }

    /// Writes `copied`, unless a later copy was asked for or something else,
    /// the same words even, has reached the clipboard since.
    fn write(&mut self, copied: &Copied, cx: &mut App) -> bool {
        if COPIES.load(Ordering::Relaxed) != self.number
            || Self::clipboard(cx) != (self.change, self.held.clone())
        {
            return false;
        }
        cx.write_to_clipboard(ClipboardItem::new_string_with_json_metadata(
            copied.text.clone(),
            PdfCopy {
                pdf_escapes: copied.escapes.clone(),
            },
        ));
        (self.change, self.held) = Self::clipboard(cx);
        true
    }
}

/// The formulas of the document shown.
#[derive(Default)]
pub(super) struct Formulas {
    document: Option<Arc<latex::Document>>,
    /// Each page's reading, and when it must be in.
    pages: HashMap<usize, (Instant, Reading)>,
    /// The saved full text of the paper shown, whose formulas a copy
    /// prefers to the ones read off its pages.
    full_text: Option<PathBuf>,
    /// Where a copy made here says so, in a window of the PDF's own.
    notices: Option<Entity<NoticeStack>>,
    /// The unrecognized formulas of a copy while its notice shows.
    missed: Option<Missed>,
}

struct Missed {
    /// The request whose notice these belong to.
    number: u64,
    document: Arc<latex::Document>,
    /// By page.
    boxes: Vec<(usize, [f32; 4])>,
}

impl PdfView {
    fn latex_document(&self) -> Option<Arc<latex::Document>> {
        let document = latex::Document {
            path: self.source.clone()?,
            digest: self.shown_digest.clone()?,
        };
        Some(Arc::new(document))
    }

    /// Asks for the formulas of the selection's pages not yet read.
    pub(super) fn recognize_selection(&mut self) -> Vec<(usize, Instant, Reading)> {
        let Some(selection) = self.selection.filter(|selection| !selection.is_empty()) else {
            return Vec::new();
        };
        let Some(document) = self.latex_document() else {
            return Vec::new();
        };
        if self.formulas.document.as_ref() != Some(&document) {
            self.formulas.document = Some(document.clone());
            self.formulas.pages.clear();
        }
        let ((from, _), (to, _)) = selection.ordered();
        let pages = from..(to + 1).min(from + MOST_PAGES);
        // Readings still queued for pages no longer selected are not wanted.
        self.formulas.pages.retain(|page, (_, reading)| {
            pages.contains(page) || reading.clone().now_or_never().is_some()
        });
        pages
            .map(|page| {
                // One that failed, a slow page on a busy machine say, is
                // tried again.
                let failed = self.formulas.pages.get(&page).is_some_and(|(_, reading)| {
                    matches!(reading.clone().now_or_never(), Some(None))
                });
                if failed {
                    self.formulas.pages.remove(&page);
                }
                let (deadline, reading) = self.formulas.pages.entry(page).or_insert_with(|| {
                    let deadline = Instant::now() + PAGE_TIMEOUT;
                    let reading = latex::recognize(document.clone(), page, deadline);
                    (deadline, reading)
                });
                (page, *deadline, reading.clone())
            })
            .collect()
    }

    /// Puts the selection's paragraphs (`copy_text`) on the clipboard, once
    /// the pages it takes its words from have been read: its formulas as
    /// LaTeX, or with `plain` as the page's own characters.
    pub fn copy_selection(&mut self, plain: bool, cx: &mut Context<Self>) {
        let Some(parts) = self.selected_parts_task(cx) else {
            return;
        };
        let document = self.word_pages_task(cx);
        let readings = if plain {
            Vec::new()
        } else {
            self.recognize_selection()
        };
        let mut request = Request::new(cx);
        // The notice and its dashed lines are an earlier copy's.
        notices::dismiss(NOTICE, cx);
        if let Some(stack) = &self.formulas.notices {
            notices::dismiss_in(stack, NOTICE, cx);
        }
        let shown = self.latex_document();
        // A page has a second from when it was asked for, its turn in the
        // queue included; one that is later keeps its characters.
        let ready: Vec<_> = readings
            .iter()
            .map(|(page, _, reading)| (*page, reading.clone().now_or_never()))
            .collect();
        let pending = ready.iter().filter(|(_, found)| found.is_none()).count();
        // Read for each copy: a paper fetched again has a new text.
        let author = self.formulas.full_text.clone().filter(|_| !plain);
        let executor = cx.background_executor().clone();
        let author = executor
            .spawn(async move {
                let markdown = std::fs::read_to_string(author?).ok()?;
                AuthorText::new(&markdown).map(Arc::new)
            })
            .shared();
        let in_time = join_all(readings.iter().map(|(page, deadline, reading)| {
            let left = deadline.saturating_duration_since(Instant::now());
            let (page, reading) = (*page, reading.clone());
            let done = reading.clone().now_or_never();
            let late = executor.timer(left);
            async move {
                let found = match done {
                    Some(found) => Some(found),
                    None => match select(reading, late).await {
                        Either::Left((found, _)) => Some(found),
                        Either::Right(_) => None,
                    },
                };
                (page, found)
            }
        }));
        // Now, so that the deadlines hold while the words are read.
        let in_time = executor.spawn(in_time);
        cx.spawn(async move |this, cx| {
            let (parts, document) = (Arc::new(parts.await), Arc::new(document.await));
            let author = author.await;
            let executor = cx.background_executor().clone();
            let compose = |found: Vec<(usize, Option<Option<Arc<PageFormulas>>>)>| {
                let (parts, document) = (parts.clone(), document.clone());
                let author = author.clone();
                let found: Vec<_> = found
                    .into_iter()
                    .map(|(page, found)| (page, found.flatten()))
                    .collect();
                executor.spawn(async move { compose(&parts, &document, &found, author.as_deref()) })
            };
            let first = compose(if pending > 0 { Vec::new() } else { ready }).await;
            // A formula alone may have no characters of its own to show
            // until it is read.
            let nothing = first.copied.text.is_empty();
            if nothing && pending == 0
                || !nothing && !cx.update(|cx| request.write(&first.copied, cx))
            {
                return;
            }
            let last = if pending > 0 {
                let found = in_time.await;
                this.update(cx, |this, _| {
                    // Only this copy's own readings: the page may be another
                    // document's by now.
                    for ((page, _, waited), (_, found)) in readings.iter().zip(&found) {
                        let held = this.formulas.pages.get(page);
                        if found.is_none() && held.is_some_and(|(_, held)| held.ptr_eq(waited)) {
                            this.formulas.pages.remove(page);
                        }
                    }
                })
                .ok();
                let last = compose(found).await;
                if last.copied.text.is_empty() || !cx.update(|cx| request.write(&last.copied, cx)) {
                    return;
                }
                last
            } else {
                first
            };
            if plain {
                return;
            }
            this.update(cx, |this, cx| {
                this.formulas.missed =
                    shown
                        .filter(|_| !last.missed.is_empty())
                        .map(|document| Missed {
                            number: request.number,
                            document,
                            boxes: last.missed,
                        });
                cx.notify();
                let (count, missed) = (last.formulas, last.missed_count);
                this.say_copied(&parts, &document, request.number, count, missed, cx);
            })
            .ok();
        })
        .detach();
    }

    fn say_copied(
        &mut self,
        parts: &Arc<SelectedParts>,
        document: &Arc<Vec<Arc<PageText>>>,
        number: u64,
        formulas: usize,
        missed: usize,
        cx: &mut Context<Self>,
    ) {
        let title = match (formulas, missed) {
            (0, 0) => return,
            (_, 0) => t!("Copied. Formulas as LaTeX: {0}", formulas),
            (0, _) => t!("Copied as text. Formulas not recognized: {0}", missed),
            _ => t!(
                "Copied. Formulas as LaTeX: {0}, not recognized: {1}",
                formulas,
                missed
            ),
        };
        let view = cx.entity().downgrade();
        let mut notice = Notice::new(ToastLevel::Info, title)
            .source(t!("Clipboard"))
            .key(NOTICE)
            .timeout(NOTICE_FOR)
            .on_leave({
                let view = view.clone();
                move |cx| {
                    view.update(cx, |this, cx| this.clear_missed(number, cx))
                        .ok();
                }
            });
        if formulas > 0 {
            // The words this copy was read with: the selection may have
            // moved on.
            let (parts, document) = (parts.clone(), document.clone());
            notice = notice.action(NoticeAction::new(t!("Copy text only"), move |_, cx| {
                let mut request = Request::new(cx);
                let (parts, document) = (parts.clone(), document.clone());
                cx.spawn(async move |cx| {
                    let plain = cx
                        .background_spawn(async move { compose(&parts, &document, &[], None) })
                        .await;
                    cx.update(|cx| request.write(&plain.copied, cx));
                })
                .detach();
            }));
        }
        match &self.formulas.notices {
            Some(stack) => notices::show_in(stack, notice, cx),
            None => notices::show(notice, cx),
        }
    }

    /// The pages shown are of the paper whose full text is at `path`: a copy
    /// writes its author's formulas where they can be placed.
    pub fn set_full_text(&mut self, path: Option<PathBuf>) {
        self.formulas.full_text = path;
    }

    /// Says what is copied here in `stack`, the view's own window's.
    pub(in crate::pdf) fn show_copies_in(&mut self, stack: Entity<NoticeStack>) {
        self.formulas.notices = Some(stack);
    }

    fn clear_missed(&mut self, number: u64, cx: &mut Context<Self>) {
        if self
            .formulas
            .missed
            .take_if(|missed| missed.number == number)
            .is_some()
        {
            cx.notify();
        }
    }

    /// The boxes of page `ix`'s unrecognized formulas, in points.
    pub(in crate::pdf) fn missed_formulas(&self, ix: usize) -> Vec<[f32; 4]> {
        match &self.formulas.missed {
            Some(Missed {
                document, boxes, ..
            }) if self.latex_document().as_ref() == Some(document) => boxes
                .iter()
                .filter(|(page, _)| *page == ix)
                .map(|&(_, rect)| rect)
                .collect(),
            _ => Vec::new(),
        }
    }
}

struct Composed {
    copied: Copied,
    formulas: usize,
    missed_count: usize,
    /// One box for each line of each formula not recognized.
    missed: Vec<(usize, [f32; 4])>,
}

fn compose(
    parts: &SelectedParts,
    document: &[Arc<PageText>],
    found: &[(usize, Option<Arc<PageFormulas>>)],
    author: Option<&AuthorText>,
) -> Composed {
    let replacements: Vec<Replacements> = parts
        .iter()
        .map(|(at, text, range)| {
            let found = found
                .iter()
                .find(|(page, _)| page == at)
                .and_then(|(_, found)| found.as_deref());
            // The author's formulas need no page read for formulas.
            let none = PageFormulas::default();
            match found.is_some() || author.is_some() {
                true => latex::replacements(text, range, found.unwrap_or(&none), author),
                false => Replacements::default(),
            }
        })
        .collect();
    let ranges: Vec<_> = parts
        .iter()
        .map(|(_, text, range)| (text.clone(), range.clone()))
        .collect();
    let missed = parts
        .iter()
        .zip(&replacements)
        .flat_map(|((at, text, _), replacements)| {
            replacements.missed.iter().flat_map(|range| {
                let boxes = text.highlight(range.clone());
                boxes.into_iter().map(|rect| (*at, rect))
            })
        })
        .collect();
    Composed {
        copied: copy_text(&ranges, document, &replacements),
        formulas: replacements.iter().map(|found| found.count).sum(),
        missed_count: replacements.iter().map(|found| found.missed.len()).sum(),
        missed,
    }
}
