//! Review mode in the source editor (`src/history/review-mode-extension.ts`):
//! the writer's changes since the base drawn as Overleaf's suggestions are
//! (`lattice_editor::tracked`), with the same hover card to accept or reject
//! one, and the commands the review bar runs.
//!
//! The editor holds the file's base, so accepting a change is an undo step
//! like rejecting one (which edits the text): ⌘Z takes back either, in the
//! order they were made, and the changes are worked out again from the base
//! and the text, so they never disagree with what is on screen. Every base
//! the editor moves to is written back to the store (`history::review_mode`),
//! which saves it.
//!
//! A file changed on disk, by the Agent or anything else, is told to the
//! store before the buffer takes it, so it is signed as theirs and not as
//! the writer's typing.
//!
//! Zed's undo history holds the text's transactions alone, so an accept
//! remembers which transaction was on top of it when it was made: ⌘Z takes
//! the accept back while that transaction is still on top (nothing typed or
//! undone since), and hands the key to the editor otherwise.
//!
//! A co-author's edit that Overleaf's live editing puts in is not the
//! writer's change: the base moves with it (`diff::advanced_base`), and when
//! it lands in text the writer had changed, the bar says so.

use std::{cell::RefCell, ops::Range, rc::Rc};

use editor::{SelectionEffects, ToOffset as _, scroll::Autoscroll};
use gpui::{
    App, Context, Focusable as _, IntoElement, ParentElement as _, SharedString, WeakEntity, Window,
};
use language::{BufferSnapshot, TransactionId};
use lattice_core::project::{self as core_project, Author, Untracked};
use lattice_editor::{
    hover::{HoverProvider, HoverTarget},
    tracked,
};
use lattice_i18n::{t, tc};
use lattice_ui::ActiveLattice as _;

use super::{
    EditorPanel, EditorPanelEvent,
    change_card::{self, ChangeEntry},
};
use crate::history::review_mode::{
    diff::{self, Hunk},
    store::{self, Change, Kept, Source},
};

const LAYER: &str = "review-mode";

/// An accept, as an undo step: the base before and after it, and the
/// text's transaction on top of the undo history when it was made.
#[derive(Clone)]
struct Step {
    before: String,
    after: String,
    top: Option<TransactionId>,
    /// Other files a Reject all in the project wrote, as they were; such a
    /// step leaves the base alone.
    files: Kept,
    /// The same Reject all edited this file too, so the key also undoes that.
    own: bool,
}

/// The hunks' hover cards: each one's range in the buffer as it was when they
/// were drawn (a deletion covers the character after its point), its index,
/// the words it took out and put in, and who did it.
type Cards = Rc<RefCell<Vec<(Range<usize>, usize, (String, String), SharedString)>>>;

#[derive(Default)]
pub(super) struct ReviewMarks {
    /// None while review mode is off for this file.
    base: Option<String>,
    /// The text the hunks were worked out against.
    text: String,
    hunks: Vec<Hunk>,
    /// The change the caret was on when they were last drawn.
    current: Option<usize>,
    /// The review mode the base belongs to.
    session: Option<SharedString>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    cards: Cards,
    provider: bool,
    attached: bool,
    /// Who made each hunk, as the cards name them.
    names: Vec<SharedString>,
    /// The bar lists the project's changed files.
    pub(super) listing: bool,
    /// Why this file is not tracked, read when tracking came on for it.
    pub(super) untracked: Option<Untracked>,
}

/// What the review bar shows for one editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BarState {
    pub count: usize,
    /// The change at the caret, if the caret is on one.
    pub index: Option<usize>,
    /// This file was made since tracking came on.
    pub new: bool,
    /// Files of the project with changes waiting.
    pub files: usize,
}

impl EditorPanel {
    /// Follow the project's review mode: read it, and take its base for this
    /// file whenever it changes (review mode turned on or off).
    pub(super) fn attach_review_marks(&mut self, cx: &mut Context<Self>) {
        if self.review_marks.attached {
            return;
        }
        self.review_marks.attached = true;
        let store = store::store(cx);
        let root = self.project_root(cx);
        store.update(cx, |store, cx| store.ensure(&root, cx));
        let this = cx.weak_entity();
        store.update(cx, |store, _| store.register(this));
        cx.observe(&store, |this, _, cx| this.sync_review_base(cx))
            .detach();
        self.sync_review_base(cx);
    }

    /// Take the store's base for this file when it is a new review mode's,
    /// or another editor of the file moved it.
    fn sync_review_base(&mut self, cx: &mut Context<Self>) {
        let Some(store) = store::try_store(cx) else {
            return;
        };
        let root = self.project_root(cx);
        let (base, session) = {
            let store = store.read(cx);
            (store.base_for(&root, &self.relative), store.session(&root))
        };
        if session != self.review_marks.session {
            self.review_marks.session = session;
            self.review_marks.undo.clear();
            self.review_marks.redo.clear();
            self.review_marks.untracked = None;
            if self.review_marks.session.is_some() {
                self.review_marks.untracked = core_project::untracked_reason(&root, &self.relative);
                // Edits made before this editor saw tracking.
                self.review_seen(&self.review_text(cx), Source::Disk, cx);
            }
        } else if base == self.review_marks.base && self.review_names(cx) == self.review_marks.names
        {
            cx.notify();
            return;
        }
        self.review_marks.base = base;
        self.recompute_review(cx);
    }

    /// Tell the store what this file is now seen to hold.
    pub(super) fn review_seen(&mut self, text: &str, source: Source, cx: &mut Context<Self>) {
        let Some(store) = store::try_store(cx) else {
            return;
        };
        let root = self.project_root(cx);
        store.update(cx, |store, cx| {
            store.observe(&root, &self.relative, text, source, cx)
        });
    }

    /// Who made each of the hunks now drawn.
    fn review_names(&self, cx: &App) -> Vec<SharedString> {
        let Some(store) = store::try_store(cx) else {
            return Vec::new();
        };
        let root = self.project_root(cx);
        let store = store.read(cx);
        self.review_marks
            .hunks
            .iter()
            .map(|hunk| names(&store.authors(&root, &self.relative, hunk.from, hunk.to)))
            .collect()
    }

    /// The buffer changed: the changes are worked out again.
    pub(super) fn review_edited(&mut self, cx: &mut Context<Self>) {
        if self.review_marks.session.is_none() {
            return;
        }
        let source = if self.structured.is_some() {
            Source::Page
        } else {
            Source::Typed
        };
        self.review_seen(&self.review_text(cx), source, cx);
        if self.review_marks.base.is_some() {
            self.recompute_review(cx);
        }
    }

    /// Overleaf's live editing replaced `before` with the buffer's text: the
    /// base moves with the co-author's edit.
    pub(super) fn review_coauthor_edited(&mut self, before: &str, cx: &mut Context<Self>) {
        let Some(base) = self.review_marks.base.clone() else {
            return;
        };
        let after = self.buffer.read(cx).text();
        self.review_seen(&after, Source::Coauthor, cx);
        let (advanced, touched) = diff::base_after(&base, before, &after);
        if advanced != base {
            // A co-author's edit is no undo step of the writer's.
            self.review_marks.undo.clear();
            self.review_marks.redo.clear();
            self.store_review_base(advanced, cx);
        }
        if touched {
            let root = self.project_root(cx);
            store::store(cx).update(cx, |store, cx| {
                store.set_notice(
                    &root,
                    Some(t!("A co-author edited text you changed. Both versions are kept.").into()),
                    cx,
                )
            });
        }
        self.recompute_review(cx);
    }

    fn store_review_base(&mut self, base: String, cx: &mut Context<Self>) {
        self.review_marks.base = Some(base.clone());
        let root = self.project_root(cx);
        let path = self.relative.clone();
        store::store(cx).update(cx, |store, cx| store.set_base(&root, &path, base, cx));
    }

    /// Work the changes out from the base and the text, and draw them.
    fn recompute_review(&mut self, cx: &mut Context<Self>) {
        let text = self.buffer.read(cx).text();
        let hunks = match &self.review_marks.base {
            Some(base) => diff::hunks(base, &text),
            None => Vec::new(),
        };
        self.review_marks.hunks = hunks;
        let authors = self.review_names(cx);
        let hunks = std::mem::take(&mut self.review_marks.hunks);
        let mut cards = Vec::new();
        if let Some(base) = &self.review_marks.base {
            for (index, hunk) in hunks.iter().enumerate() {
                // A deletion's card sits over the character its text stands
                // before; an insertion's (or a replacement's) over its text.
                let end = if hunk.to > hunk.from {
                    hunk.to
                } else {
                    hunk.from + text[hunk.from..].chars().next().map_or(1, char::len_utf8)
                };
                cards.push((
                    hunk.from..end,
                    index,
                    change,
                    authors.get(index).cloned().unwrap_or_default(),
                ));
            }
        }
        *self.review_marks.cards.borrow_mut() = cards;
        if !self.review_marks.provider && self.review_marks.base.is_some() {
            self.review_marks.provider = true;
            let provider = ReviewCards {
                cards: self.review_marks.cards.clone(),
                panel: cx.weak_entity(),
            };
            self.lattice.update(cx, |lattice, _| {
                lattice.add_hover_provider(Rc::new(provider))
            });
        }
        self.review_marks.text = text;
        self.review_marks.hunks = hunks;
        self.review_marks.names = authors;
        self.draw_review(cx);
        cx.notify();
    }

    /// Draw the changes, the one at the caret stronger.
    fn draw_review(&mut self, cx: &mut Context<Self>) {
        let current = diff::hunk_at(&self.review_marks.hunks, self.review_caret(cx), false);
        self.review_marks.current = current;
        let marks = &self.review_marks;
        let changes = marks.base.iter().flat_map(|base| {
            marks
                .hunks
                .iter()
                .enumerate()
                .map(move |(index, hunk)| tracked::Change {
                    range: hunk.from..hunk.to,
                    removed: hunk.removed(base),
                    current: current == Some(index),
                })
        });
        let (bands, inline) = tracked::changes(changes, cx.palette());
        self.lattice.update(cx, |lattice, cx| {
            lattice.set_bands(LAYER, bands, cx);
            lattice.set_inline_texts(LAYER, inline, cx);
        });
    }

    /// The caret moved: draw again when it is on another change.
    pub(super) fn review_caret_moved(&mut self, cx: &mut Context<Self>) {
        if self.review_marks.base.is_none() {
            return;
        }
        let head = self.review_caret(cx);
        if diff::hunk_at(&self.review_marks.hunks, head, false) != self.review_marks.current {
            self.draw_review(cx);
        }
    }

    /// The review bar's count and the change at the caret, while review mode
    /// is on for this file.
    pub(crate) fn review_bar_state(&self, cx: &App) -> Option<BarState> {
        self.review_marks.session.as_ref()?;
        let store = store::try_store(cx)?;
        let root = self.project_root(cx);
        let store = store.read(cx);
        let files = store.changes(&root).len();
        // On for the Agent's changes alone, the bar shows when some wait.
        if store.automatic(&root) && files == 0 {
            return None;
        }
        let head = self.review_caret(cx);
        Some(BarState {
            count: self.review_marks.hunks.len(),
            index: diff::hunk_at(&self.review_marks.hunks, head, false),
            new: store.change(&root, &self.relative) == Some(Change::New),
            files,
        })
    }

    /// The buffer's text, unsaved edits included: what the writer sees.
    pub(crate) fn review_text(&self, cx: &App) -> String {
        self.buffer.read(cx).text()
    }

    fn review_caret(&self, cx: &App) -> usize {
        self.selection_offsets(cx).1
    }

    /// The newest selection's tail and head, as byte offsets.
    pub(super) fn selection_offsets(&self, cx: &App) -> (usize, usize) {
        let editor = self.editor.read(cx);
        let snapshot = editor.buffer().read(cx).snapshot(cx);
        let selection = editor.selections.newest_anchor();
        (
            selection.tail().to_offset(&snapshot).0,
            selection.head().to_offset(&snapshot).0,
        )
    }

    /// Put the caret at the start of `hunk` and scroll it to the middle,
    /// selecting nothing, so the selection toolbar stays away.
    fn goto_hunk(&mut self, hunk: Hunk, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.buffer.read(cx).offset_to_point(hunk.from);
        self.editor.update(cx, |editor, cx| {
            editor.change_selections(
                SelectionEffects::scroll(Autoscroll::center()),
                window,
                cx,
                |selections| selections.select_ranges([at..at]),
            );
        });
    }

    /// Go to the next (or previous) change, wrapping round at the end.
    pub(super) fn review_step(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (tail, head) = self.selection_offsets(cx);
        let (from, to) = (tail.min(head), tail.max(head));
        let hunks = &self.review_marks.hunks;
        let here = diff::hunk_at(hunks, head, false)
            .map_or(from..to, |index| hunks[index].from..hunks[index].to);
        let next = diff::step_from(hunks, from..to, head, forward).map(|index| hunks[index]);
        // Past the last change (or with none here), on to the next file.
        let wrapped = next.is_none_or(|hunk| {
            (hunk.from..hunk.to) == here
                || (forward && hunk.from < here.start)
                || (!forward && hunk.from > here.start)
        });
        if wrapped && let Some(path) = self.review_neighbour(forward, cx) {
            cx.emit(EditorPanelEvent::OpenFile { path });
            return;
        }
        let Some(hunk) = next else {
            return;
        };
        self.goto_hunk(hunk, window, cx);
        window.focus(&self.editor.focus_handle(cx), cx);
    }

    /// The changed file after (or before) this one that can be opened.
    fn review_neighbour(&self, forward: bool, cx: &App) -> Option<String> {
        let store = store::try_store(cx)?;
        let paths: Vec<String> = store
            .read(cx)
            .changes(&self.project_root(cx))
            .into_iter()
            .filter(|(path, change)| *change != Change::Deleted && *path != self.relative)
            .map(|(path, _)| path)
            .collect();
        let after = |path: &&String| path.as_str() > self.relative.as_str();
        if forward {
            paths.iter().find(after).or_else(|| paths.first())
        } else {
            paths
                .iter()
                .rev()
                .find(|path| !after(path))
                .or_else(|| paths.last())
        }
        .cloned()
    }

    /// Accept or reject all that waits in `paths`, whole files: an open one
    /// in its editor, the rest on disk.
    pub(super) fn review_files(
        &mut self,
        paths: Vec<String>,
        accept: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = store::try_store(cx) else {
            return;
        };
        let root = self.project_root(cx);
        let open = store.read(cx).editors_in(&root, Some(cx.entity_id()), cx);
        let mut here = false;
        let mut closed = Vec::new();
        for path in paths {
            if path == self.relative {
                here = true;
                continue;
            }
            match open.iter().find(|(open, _)| *open == path) {
                Some((_, editor)) if store.read(cx).base_for(&root, &path).is_some() => {
                    editor.update(cx, |editor, cx| {
                        if accept {
                            editor.review_accept_all(cx);
                        } else {
                            editor.review_reject_all(cx);
                        }
                    });
                }
                _ => closed.push(path),
            }
        }
        if accept {
            if here {
                self.review_accept_file(cx);
            }
            store.update(cx, |store, cx| store.accept(&root, &closed, cx));
            return;
        }
        let own = here && !self.review_marks.hunks.is_empty();
        if here {
            self.review_reject_file(window, cx);
        }
        if closed.is_empty() {
            return;
        }
        let rejected = store.update(cx, |store, cx| store.reject(&root, &closed, cx));
        cx.spawn(async move |this, cx| {
            let files = rejected.await;
            this.update(cx, |this, cx| {
                // ⌘Z here takes the files back, with this file's own
                // rejection if it made one.
                let top = this.undo_top(cx);
                this.review_marks.undo.push(Step {
                    before: String::new(),
                    after: String::new(),
                    top,
                    files,
                    own,
                });
                this.review_marks.redo.clear();
            })
            .ok();
        })
        .detach();
    }

    /// Accept this file as it is, a new one included.
    pub(super) fn review_accept_file(&mut self, cx: &mut Context<Self>) {
        if self.review_marks.base.is_some() {
            self.review_accept_all(cx);
            return;
        }
        let Some(store) = store::try_store(cx) else {
            return;
        };
        let root = self.project_root(cx);
        let text = self.review_text(cx);
        store.update(cx, |store, cx| {
            store.set_base(&root, &self.relative, text, cx)
        });
        self.sync_review_base(cx);
    }

    /// Reject this whole file: a tracked one goes back to its base, a new one
    /// to the Trash.
    pub(super) fn review_reject_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(base) = self.review_marks.base.clone() else {
            let Some(store) = store::try_store(cx) else {
                return;
            };
            let root = self.project_root(cx);
            let paths = [self.relative.clone()];
            // What is typed is saved first, so the Trash holds it too.
            let save = self.save(cx);
            cx.spawn(async move |this, cx| {
                if !save.await.unwrap_or(false) {
                    return;
                }
                let rejected = this.update(cx, |_, cx| {
                    store.update(cx, |store, cx| store.reject(&root, &paths, cx))
                });
                if let Ok(rejected) = rejected {
                    rejected.await;
                }
            })
            .detach();
            return;
        };
        let Some(document) = self.structured.clone() else {
            self.review_reject_all(cx);
            return;
        };
        // A page merges an outside text into its own, which would keep what
        // is being rejected: it is given the base to show instead.
        document.update(cx, |document, cx| document.replace_source(base.clone(), cx));
        self.buffer.update(cx, |buffer, cx| {
            buffer.set_text(base, cx);
        });
        window.focus(&self.editor.focus_handle(cx), cx);
        self.recompute_review(cx);
    }

    /// Accept (or reject) the change at the caret, then go to the next.
    pub(crate) fn review_decide_at_caret(
        &mut self,
        accept: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let head = self.review_caret(cx);
        if let Some(index) = diff::hunk_at(&self.review_marks.hunks, head, false) {
            self.review_decide(index, accept, Some(window), cx);
        }
    }

    /// Accept (or reject) a whole hunk, its deletion and insertion together,
    /// then, given the window, go to the next one, as Word's Accept and Move
    /// to Next does.
    pub(super) fn review_decide(
        &mut self,
        index: usize,
        accept: bool,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let Some(base) = self.review_marks.base.clone() else {
            return;
        };
        let Some(hunk) = self.review_marks.hunks.get(index).copied() else {
            return;
        };
        let text = self.review_marks.text.clone();
        // A reject rewrites written text, which a timed draft holds still.
        if !accept && self.drafting(cx) {
            return;
        }
        if accept {
            self.accept_review_base(diff::accepted_base(&base, &text, &hunk), cx);
        } else {
            let edit = diff::reject_edit(&base, &hunk);
            self.buffer.update(cx, |buffer, cx| {
                buffer.edit([(edit.range, edit.insert)], None, cx);
            });
            self.recompute_review(cx);
        }
        let Some(window) = window else {
            return;
        };
        let at = if accept {
            hunk.to
        } else {
            hunk.from + (hunk.base_to - hunk.base_from)
        };
        let hunks = &self.review_marks.hunks;
        if !hunks.is_empty() {
            let next = hunks[diff::hunk_at(hunks, at, true).unwrap_or(0)];
            self.goto_hunk(next, window, cx);
        }
    }

    /// Accept every change: the base becomes the text. One undo step.
    pub(super) fn review_accept_all(&mut self, cx: &mut Context<Self>) {
        if self.review_marks.hunks.is_empty() {
            return;
        }
        let text = self.review_marks.text.clone();
        self.accept_review_base(text, cx);
    }

    /// Reject every change: the text goes back to the base. One undo step.
    pub(crate) fn review_reject_all(&mut self, cx: &mut Context<Self>) {
        if self.drafting(cx) {
            return;
        }
        let Some(base) = self.review_marks.base.clone() else {
            return;
        };
        if self.review_marks.hunks.is_empty() {
            return;
        }
        let edits = diff::reject_all_edits(&base, &self.review_marks.hunks);
        self.buffer.update(cx, |buffer, cx| {
            buffer.edit(
                edits.into_iter().map(|edit| (edit.range, edit.insert)),
                None,
                cx,
            );
        });
        self.recompute_review(cx);
    }

    /// The writer's accept: the base becomes `base`, one undo step.
    fn accept_review_base(&mut self, base: String, cx: &mut Context<Self>) {
        let Some(before) = self.review_marks.base.clone() else {
            return;
        };
        if before == base {
            return;
        }
        let top = self.undo_top(cx);
        self.review_marks.undo.push(Step {
            before,
            after: base.clone(),
            top,
            files: Kept::new(),
            own: false,
        });
        self.review_marks.redo.clear();
        self.store_review_base(base, cx);
        self.recompute_review(cx);
    }

    fn undo_top(&self, cx: &App) -> Option<TransactionId> {
        self.buffer
            .read(cx)
            .peek_undo_stack()
            .map(|entry| entry.transaction_id())
    }

    /// ⌘Z: take back the last accept, while nothing was typed or undone
    /// since it. False hands the key to the editor.
    pub(super) fn review_undo(&mut self, cx: &mut Context<Self>) -> bool {
        let top = self.undo_top(cx);
        let Some(step) = self.review_marks.undo.last().cloned() else {
            return false;
        };
        let moved =
            step.files.is_empty() && self.review_marks.base.as_deref() != Some(step.after.as_str());
        if step.top != top || moved {
            return false;
        }
        self.review_marks.undo.pop();
        if !step.files.is_empty() {
            let root = self.project_root(cx);
            store::store(cx).update(cx, |store, cx| store.restore(&root, step.files, cx));
            // With no rejection of this file's own to undo, the key is used.
            return !step.own;
        }
        self.review_marks.redo.push(step.clone());
        self.store_review_base(step.before, cx);
        self.recompute_review(cx);
        true
    }

    /// ⇧⌘Z: make the accept taken back again, while the text is as it was.
    pub(super) fn review_redo(&mut self, cx: &mut Context<Self>) -> bool {
        let top = self.undo_top(cx);
        let Some(step) = self.review_marks.redo.last().cloned() else {
            return false;
        };
        if step.top != top || self.review_marks.base.as_deref() != Some(step.before.as_str()) {
            return false;
        }
        self.review_marks.redo.pop();
        self.review_marks.undo.push(step.clone());
        self.store_review_base(step.after, cx);
        self.recompute_review(cx);
        true
    }
}

/// Who made a change, every name it has.
fn names(authors: &[Author]) -> SharedString {
    authors
        .iter()
        .map(|author| match author {
            Author::You => tc!("the writer, as the author of a tracked change", "You").to_string(),
            Author::Agent => t!("Agent").to_string(),
            Author::Client(name) => name.clone(),
            Author::Outside => t!("Outside Lattice").to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ")
        .into()
}

/// The hover card over one of the writer's changes.
struct ReviewCards {
    cards: Cards,
    panel: WeakEntity<EditorPanel>,
}

impl HoverProvider for ReviewCards {
    fn target(&self, _: &BufferSnapshot, offset: usize, _: &App) -> Option<HoverTarget> {
        let cards = self.cards.borrow();
        // One card per hunk: a replacement's two halves are accepted together.
        let (range, index, change, author) = cards
            .iter()
            .find(|(range, ..)| range.start <= offset && offset < range.end)?
            .clone();
        let panel = self.panel.clone();
        Some(HoverTarget {
            range,
            id: "review-change",
            card: Rc::new(move |_, _, cx| {
                review_card(index, &change, author.clone(), &panel, cx).into_any_element()
            }),
        })
    }
}

/// The writer's change, with Accept and Reject for it alone.
fn review_card(
    index: usize,
    (removed, added): &(String, String),
    author: SharedString,
    panel: &WeakEntity<EditorPanel>,
    cx: &App,
) -> impl IntoElement {
    let decide = |accept: bool| {
        let panel = panel.clone();
        move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            panel
                .update(cx, |panel, cx| panel.review_decide(index, accept, None, cx))
                .ok();
        }
    };
    let (accept, reject) = change_card::actions("review-change-accept", "review-change-reject");
    let change = ChangeEntry {
        dot: cx.palette().accent,
        author,
        age: None,
        removed: removed.clone(),
        added: added.clone(),
    };
    let drafting = panel
        .upgrade()
        .is_some_and(|panel| panel.read(cx).drafting(cx));
    change_card::card("review-change-card", cx).child(change_card::entry(
        change,
        (
            accept.on_click(decide(true)),
            reject.disabled(drafting).on_click(decide(false)),
        ),
        cx,
    ))
}
