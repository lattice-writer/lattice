//! Review mode in the source editor (`src/history/review-mode-extension.ts`):
//! the writer's changes since the base drawn as Overleaf's suggestions are
//! (`lattice_editor::tracked`), with the same hover card to accept or reject
//! one, and the commands the review bar runs.
//!
//! The editor holds the file's base, so accepting a change is an undo step
//! like rejecting one (`decide.rs`), and the changes are worked out again
//! from the base and the text, so they never disagree with what is on screen.
//! Every base the editor moves to is written back to the store
//! (`history::review_mode`), which saves it. A board, sheet or deck is
//! decided whole.
//!
//! A file changed on disk, by the Agent or anything else, is told to the
//! store before the buffer takes it, so it is signed by whoever wrote the
//! file and not as typing.
//!
//! A co-author's edit that Overleaf's live editing puts in is not the
//! writer's change: the base moves with it (`diff::advanced_base`), and when
//! it lands in text the writer had changed, the bar says so.
//!
//! A Markdown file's visual editor draws the same changes (`page.rs`).

use language::Buffer;
use lattice_editor::write;
use std::{cell::RefCell, ops::Range, rc::Rc, sync::Arc};

use editor::{SelectionEffects, ToOffset as _, scroll::Autoscroll};
use gpui::{
    App, Context, Focusable as _, IntoElement, ParentElement as _, SharedString, Styled as _,
    WeakEntity, Window, div, px,
};
use language::BufferSnapshot;
use lattice_core::project::{self as core_project, Author, Untracked};
use lattice_editor::{
    hover::{HoverProvider, HoverTarget},
    tracked,
};
use lattice_i18n::{join_list, t, tc};
use lattice_ui::ActiveLattice as _;

use super::{
    EditorPanel, EditorPanelEvent,
    change_card::{self, ChangeEntry},
};
use crate::history::review_mode::{
    diff::{self, Hunk},
    store::{self, Change, Source},
};

mod decide;
mod page;

const LAYER: &str = "review-mode";

/// The hunks' hover cards: each one's range in the buffer as it was when they
/// were drawn (a deletion covers the character after its point), its index,
/// the version of the file it was drawn from, and who did it. The changed
/// words themselves are sliced lazily only when a card opens.
type Cards = Rc<RefCell<Vec<(Range<usize>, usize, u64, SharedString)>>>;

#[derive(Default)]
pub(super) struct ReviewMarks {
    /// None while review mode is off for this file.
    base: Option<Arc<str>>,
    /// The text the hunks were worked out against.
    text: String,
    hunks: Arc<Vec<Hunk>>,
    /// The change the caret was on when they were last drawn.
    current: Option<usize>,
    /// The review mode the base belongs to.
    session: Option<SharedString>,
    undo: Vec<decide::Accepted>,
    redo: Vec<decide::Accepted>,
    cards: Cards,
    provider: bool,
    attached: bool,
    /// The store's version of the file the hunks were drawn from.
    version: u64,
    /// The buffer's version when its text was last told to the store.
    seen_at: Option<clock::Global>,
    /// The buffer's version right after a Visual page's edit.
    pub(super) page_edit: Option<clock::Global>,
    /// Who made each hunk, as the cards name them.
    names: Vec<SharedString>,
    /// The bar lists the project's changed files.
    pub(super) listing: bool,
    /// Why this file is not tracked, read when tracking came on for it.
    pub(super) untracked: Option<Untracked>,
    /// What the visual editor was last given (`page.rs`).
    pub(super) page: page::Shown,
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
        let (base, session, version) = {
            let store = store.read(cx);
            (
                store.base_arc(&root, &self.relative),
                store.session(&root),
                store.version(&root, &self.relative),
            )
        };
        if self.review_marks.untracked.is_some() {
            self.review_marks.untracked = core_project::untracked_reason(&root, &self.relative);
        }
        if session != self.review_marks.session {
            self.review_marks.session = session;
            self.review_marks.undo.clear();
            self.review_marks.redo.clear();
            self.review_marks.untracked = None;
            if self.review_marks.session.is_some() {
                self.review_marks.untracked = core_project::untracked_reason(&root, &self.relative);
                self.review_marks.seen_at = Some(self.buffer.read(cx).version());
                // Edits made before this editor saw tracking.
                self.review_seen(&self.review_text(cx), Source::Disk, cx);
            }
        } else {
            let same_base = match (&base, &self.review_marks.base) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a.as_ref() == b.as_ref(),
                (None, None) => true,
                _ => false,
            };
            if same_base && version == self.review_marks.version {
                let authors = self.review_names(cx);
                if authors != self.review_marks.names {
                    self.review_marks.names = authors;
                    self.rebuild_review_cards(cx);
                    self.draw_review(cx);
                    self.show_review_in_page(cx);
                }
                cx.notify();
                return;
            }
        }
        self.review_marks.base = base;
        self.recompute_review(cx);
    }

    /// `text` is what a read of the file, begun at `mark`, gave.
    pub(super) fn review_read(
        &mut self,
        text: &str,
        over: &str,
        mark: u64,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = store::try_store(cx) else {
            return;
        };
        let root = self.project_root(cx);
        store.update(cx, |store, cx| {
            store.observe_merge(&root, &self.relative, text, over, mark, cx)
        });
    }

    /// Tell the store what this file is now seen to hold.
    pub(super) fn review_seen(&mut self, text: &str, source: Source, cx: &mut Context<Self>) {
        self.review_tell(text, source, None, None, cx);
    }

    fn review_tell(
        &mut self,
        text: &str,
        source: Source,
        made: Option<Vec<diff::Edit>>,
        signed: Option<Author>,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = store::try_store(cx) else {
            return;
        };
        let root = self.project_root(cx);
        store.update(cx, |store, cx| {
            store.observe_edit(&root, &self.relative, text, source, made, signed, cx)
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

    /// Why this file cannot be reviewed, if it cannot.
    pub(super) fn review_unavailable(&self, cx: &App) -> Option<Untracked> {
        let root = self.project_root(cx);
        store::try_store(cx)
            .and_then(|store| store.read(cx).blocked(&root, &self.relative))
            .or(self.review_marks.untracked)
    }

    /// The buffer changed: the changes are worked out again.
    pub(super) fn review_edited(&mut self, cx: &mut Context<Self>) {
        self.review_changed(None, cx);
    }

    /// `review_edited`, where `signed` is known to have made the change.
    pub(super) fn review_changed(&mut self, signed: Option<Author>, cx: &mut Context<Self>) {
        if self.review_marks.session.is_none() {
            return;
        }
        let source = edit_source(self.structured.is_some(), self.buffer.read(cx));
        // A board's, sheet's or deck's page rewrites its whole source.
        let made = self.review_made(cx).filter(|_| source != Source::Page);
        self.review_tell(&self.review_text(cx), source, made, signed, cx);
        if self.review_marks.base.is_some() {
            self.recompute_review(cx);
        }
    }

    /// What the buffer did since its text was last told to the store. None
    /// after a Visual page's edit: that replaces one stretch worked out from
    /// two texts (`minimal_change`), so it says no more than they do.
    fn review_made(&mut self, cx: &App) -> Option<Vec<diff::Edit>> {
        let buffer = self.buffer.read(cx);
        let version = buffer.version();
        let since = self.review_marks.seen_at.replace(version.clone())?;
        if self.review_marks.page_edit.take() == Some(version) {
            return None;
        }
        Some(
            buffer
                .edits_since::<usize>(&since)
                .map(|edit| diff::Edit {
                    range: edit.old,
                    insert: buffer.text_for_range(edit.new).collect(),
                })
                .collect(),
        )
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
        if advanced != base.as_ref() {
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
        self.review_marks.base = Some(Arc::from(base.as_str()));
        let root = self.project_root(cx);
        let path = self.relative.clone();
        store::store(cx).update(cx, |store, cx| store.set_base(&root, &path, base, cx));
    }

    /// Work the changes out from the base and the text, reusing the store's
    /// cached hunks when they match the current version and length.
    fn recompute_review(&mut self, cx: &mut Context<Self>) {
        let text = self.buffer.read(cx).text();
        let root = self.project_root(cx);
        let (version, cached) = store::try_store(cx).map_or((0, None), |store| {
            let store = store.read(cx);
            let version = store.version(&root, &self.relative);
            let cached = self
                .review_marks
                .base
                .as_deref()
                .and_then(|base| store.cached_hunks(&root, &self.relative, base, &text));
            (version, cached)
        });
        let hunks = match &self.review_marks.base {
            Some(base) if self.structured.is_none() => {
                cached.unwrap_or_else(|| Arc::new(diff::hunks(base, &text)))
            }
            _ => Arc::default(),
        };
        self.review_marks.hunks = hunks;
        self.review_marks.version = version;
        let authors = self.review_names(cx);
        self.review_marks.text = text;
        self.review_marks.names = authors;
        self.rebuild_review_cards(cx);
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
        self.draw_review(cx);
        self.show_review_in_page(cx);
        cx.notify();
    }

    /// Rebuild `review_marks.cards` using the exact same Overleaf suppression
    /// rules as `draw_review` so hover cards never collide with Overleaf's.
    pub(super) fn rebuild_review_cards(&mut self, cx: &App) {
        let summary = self.overleaf_review.summary.as_ref();
        let overleaf_active = summary.is_some_and(|s| s.active);
        let auto_move = summary.is_some_and(|s| s.auto_move_agent_edits);
        let root = self.project_root(cx);
        let store = overleaf_active.then(|| store::try_store(cx)).flatten();
        let mut cards = Vec::new();
        if self.review_marks.base.is_some() && !(overleaf_active && auto_move) {
            let text = &self.review_marks.text;
            let version = self.review_marks.version;
            for (index, hunk) in self.review_marks.hunks.iter().enumerate() {
                if overleaf_active {
                    let is_agent = store.as_ref().is_some_and(|store| {
                        store
                            .read(cx)
                            .is_agent_hunk(&root, &self.relative, hunk.from, hunk.to)
                    });
                    if !is_agent {
                        continue;
                    }
                }
                let end = if hunk.to > hunk.from {
                    hunk.to
                } else {
                    hunk.from + text[hunk.from..].chars().next().map_or(1, char::len_utf8)
                };
                cards.push((
                    hunk.from..end,
                    index,
                    version,
                    self.review_marks
                        .names
                        .get(index)
                        .cloned()
                        .unwrap_or_default(),
                ));
            }
        }
        *self.review_marks.cards.borrow_mut() = cards;
    }

    /// Draw the changes, the one at the caret stronger. When Overleaf Review
    /// sync is active on this file, suppress local marks for non-Agent hunks
    /// (or all local marks if Agent edits auto-move) so Overleaf's marks stay
    /// the single source of truth with zero double-painting.
    pub(super) fn draw_review(&mut self, cx: &mut Context<Self>) {
        let current = diff::hunk_at(&self.review_marks.hunks, self.review_caret(cx), false);
        self.review_marks.current = current;
        let summary = self.overleaf_review.summary.as_ref();
        let overleaf_active = summary.is_some_and(|s| s.active);
        let auto_move = summary.is_some_and(|s| s.auto_move_agent_edits);
        let root = self.project_root(cx);
        let marks = &self.review_marks;
        let store = overleaf_active.then(|| store::try_store(cx)).flatten();
        let changes: Vec<tracked::Change<'_>> = if overleaf_active && auto_move {
            Vec::new()
        } else {
            marks
                .base
                .iter()
                .flat_map(|base| {
                    marks.hunks.iter().enumerate().filter_map(|(index, hunk)| {
                        if overleaf_active {
                            let is_agent = store.as_ref().is_some_and(|store| {
                                store.read(cx).is_agent_hunk(
                                    &root,
                                    &self.relative,
                                    hunk.from,
                                    hunk.to,
                                )
                            });
                            if !is_agent {
                                return None;
                            }
                        }
                        Some(tracked::Change {
                            range: hunk.from..hunk.to,
                            removed: hunk.removed(base),
                            current: current == Some(index),
                        })
                    })
                })
                .collect()
        };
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
        let change = store.change(&root, &self.relative);
        // On for the Agent's changes alone, the bar shows when some wait.
        if store.automatic(&root) && files == 0 {
            return None;
        }
        let head = self.review_caret(cx);
        Some(BarState {
            // A page's changes are one: the whole file.
            count: match self.structured {
                Some(_) => usize::from(change == Some(Change::Edited)),
                None => self.review_marks.hunks.len(),
            },
            index: diff::hunk_at(&self.review_marks.hunks, head, false),
            new: change == Some(Change::New),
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
    pub(crate) fn selection_offsets(&self, cx: &App) -> (usize, usize) {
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
        // Preview shows no source to scroll.
        if let Some(document) = self.jumps_in_preview() {
            let line = at.row + 1;
            document.update(cx, |document, cx| document.reveal_line(line, cx));
        }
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

    /// Accept (or reject) `hunks`, in the file's order, as one step. False
    /// where nothing may be decided.
    fn review_decide_hunks(
        &mut self,
        hunks: &[Hunk],
        accept: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(base) = self.review_marks.base.clone() else {
            return false;
        };
        let text = self.review_marks.text.clone();
        if accept {
            let root = self.project_root(cx);
            let was_agent = store::try_store(cx).is_some_and(|st| {
                let st = st.read(cx);
                hunks
                    .iter()
                    .any(|hunk| st.is_agent_hunk(&root, &self.relative, hunk.from, hunk.to))
            });
            self.accept_review_base(diff::accepted_base_of(&base, &text, hunks), was_agent, cx);
        } else {
            let Some(pass) = self.pass(cx) else {
                return false;
            };
            let edits: Vec<diff::Edit> = hunks
                .iter()
                .map(|hunk| diff::reject_edit(&base, hunk))
                .collect();
            let next = diff::apply(&text, &edits);
            let root = self.project_root(cx);
            store::store(cx).update(cx, |store, _| {
                store.decided(&root, &self.relative, &text, &next)
            });
            self.buffer.update(cx, |buffer, cx| {
                write::buffer::edit(
                    &pass,
                    buffer,
                    edits.into_iter().map(|edit| (edit.range, edit.insert)),
                    cx,
                );
            });
            self.recompute_review(cx);
        }
        true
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
        let Some(hunk) = self.review_marks.hunks.get(index).copied() else {
            return;
        };
        if !self.review_decide_hunks(&[hunk], accept, cx) {
            return;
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
}

/// Who made a change, every name it has.
pub(super) fn names(authors: &[Author]) -> SharedString {
    let names = authors
        .iter()
        .map(|author| match author {
            Author::You => tc!("the writer, as the author of a tracked change", "You").to_string(),
            Author::Agent => t!("Agent").to_string(),
            Author::Client(name) => name.clone(),
            Author::Outside => t!("Outside Lattice").to_string(),
        })
        .collect::<Vec<_>>();
    join_list(&names).into()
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
        let (range, index, version, author) = cards
            .iter()
            .find(|(range, ..)| range.start <= offset && offset < range.end)?
            .clone();
        let panel = self.panel.clone();
        Some(HoverTarget {
            range,
            id: "review-change",
            card: Rc::new(move |_, _, cx| {
                let shown = (index, version);
                review_card(shown, author.clone(), &panel, cx).into_any_element()
            }),
        })
    }
}

/// The writer's change, with Accept and Reject for it alone.
fn review_card(
    (index, version): (usize, u64),
    author: SharedString,
    panel: &WeakEntity<EditorPanel>,
    cx: &App,
) -> impl IntoElement {
    let (removed, added) = panel
        .upgrade()
        .and_then(|panel| {
            let marks = &panel.read(cx).review_marks;
            let base = marks.base.as_deref()?;
            let hunk = marks.hunks.get(index)?;
            Some((
                hunk.removed(base).to_string(),
                hunk.added(&marks.text).to_string(),
            ))
        })
        .unwrap_or_default();
    let decide = |accept: bool| {
        let panel = panel.clone();
        move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            panel
                .update(cx, |panel, cx| {
                    // A card left up over a text since changed decides nothing.
                    if panel.review_marks.version == version {
                        panel.review_decide(index, accept, None, cx)
                    }
                })
                .ok();
        }
    };
    let (accept, reject) = change_card::actions("review-change-accept", "review-change-reject");
    let change = ChangeEntry {
        dot: cx.palette().accent,
        author,
        age: None,
        removed,
        added,
    };
    let drafting = panel
        .upgrade()
        .is_some_and(|panel| panel.read(cx).draft_running());
    let can_move_to_overleaf = panel.upgrade().is_some_and(|panel| {
        panel
            .read(cx)
            .overleaf_review
            .summary
            .as_ref()
            .is_some_and(|s| {
                s.enabled && s.available && (!s.auto_move_agent_edits || s.unpromoted_file)
            })
    });
    let mut card = change_card::card("review-change-card", cx).child(change_card::entry(
        change,
        (
            accept.on_click(decide(true)),
            reject.disabled(drafting).on_click(decide(false)),
        ),
        cx,
    ));
    if can_move_to_overleaf {
        let panel = panel.clone();
        card = card.child(
            div().pt(px(4.)).flex().justify_end().child(
                lattice_ui::components::Button::new(
                    "review-change-move-overleaf",
                    t!("Move to Overleaf"),
                )
                .ghost()
                .compact()
                .disabled(drafting)
                .icon(lattice_ui::Icon::CLOUD)
                .on_click(move |_, _, cx| {
                    panel
                        .update(cx, |panel, cx| {
                            if panel.review_marks.version == version {
                                cx.emit(EditorPanelEvent::OverleafReview(
                                    super::ReviewAction::MoveHunkToOverleaf { hunk_index: index },
                                ));
                            }
                        })
                        .ok();
                }),
            ),
        );
    }
    card
}

/// What made the buffer's last change: its page, an undo, or typing.
pub(crate) fn edit_source(page: bool, buffer: &Buffer) -> Source {
    if page {
        Source::Page
    } else if buffer.peek_redo_stack().is_some() {
        // Typing empties the redo stack.
        Source::Undone
    } else {
        Source::Typed
    }
}
