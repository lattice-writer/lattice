//! Overleaf's review in the source (`src/overleaf/overleaf-editor-extensions.ts`):
//! a comment thread's passage marked as a saved note is, the suggestions
//! drawn as the writer's own tracked changes are (`lattice_editor::tracked`),
//! and, over a suggestion, a card saying who suggested what with Accept and
//! Reject.
//!
//! Positions arrive in Overleaf's UTF-16 units of the text and are turned
//! into the buffer's bytes here, against the buffer as it is when they are
//! set; the adapter anchors them, so they ride along with typing until the
//! next set.

use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui::Focusable as _;
use gpui::{
    App, Context, Entity, Hsla, IntoElement, ParentElement as _, SharedString, Styled as _,
    WeakEntity, Window, prelude::FluentBuilder as _, px,
};
use language::BufferSnapshot;
use lattice_core::overleaf_rt::TrackedChange;
use lattice_editor::{
    decorations::{Band, BandShape},
    hover::{HoverProvider, HoverTarget},
    remote_cursors::hue_color,
    tracked,
};
use lattice_ui::ActiveLattice as _;

use super::{
    EditorPanel, EditorPanelEvent,
    change_card::{self, ChangeEntry},
};
use crate::structured::StructuredDocument;

const LAYER: &str = "overleaf-review";

/// A comment thread's passage, in UTF-16 units, with its messages for its
/// margin card.
#[derive(Clone, Debug, PartialEq)]
pub struct CommentMark {
    pub thread_id: String,
    pub from: i64,
    pub len: i64,
    pub color: Hsla,
    pub messages: Vec<MarginMessage>,
}

/// A message as a margin card shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct MarginMessage {
    pub author: SharedString,
    pub color: Hsla,
    /// Its age, as said ("5m ago").
    pub at: String,
    pub content: String,
}

/// A suggestion and what its card says.
#[derive(Clone, Debug, PartialEq)]
pub struct ChangeMark {
    pub change: TrackedChange,
    pub author: SharedString,
    /// This account may accept or reject it.
    pub can_act: bool,
}

impl ChangeMark {
    /// The suggestion as a change card says it, its author's colour on the dot.
    pub(super) fn entry(&self) -> ChangeEntry {
        let change = &self.change;
        let (removed, added) = if change.deletion {
            (change.text.clone(), String::new())
        } else {
            (String::new(), change.text.clone())
        };
        ChangeEntry {
            dot: hue_color(change.hue as f32),
            author: self.author.clone(),
            age: change
                .timestamp
                .as_deref()
                .map(|at| crate::overleaf::picker::relative_time(at).into()),
            removed,
            added,
        }
    }
}

/// Snapshot of Overleaf Review sync state pushed into each `EditorPanel` so
/// the Review Bar and hover cards stay in sync without holding a bridge ref.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverleafReviewSummary {
    pub linked: bool,
    pub enabled: bool,
    /// True when this file is actively live-synced with Overleaf Review.
    pub active: bool,
    /// True when Overleaf Review sync is active at the project level (even if
    /// this specific tab is held locally due to Agent edits or non-live file).
    pub project_sync_active: bool,
    pub available: bool,
    pub checking: bool,
    pub can_open_settings: bool,
    pub reason: Option<SharedString>,
    pub last_checked: Option<SharedString>,
    pub auto_move_agent_edits: bool,
    pub unpromoted_file: bool,
    pub unpromoted_paths: Vec<String>,
    pub remote_changes_count: usize,
    pub can_accept_remote: bool,
    pub remote_busy: bool,
    pub remote_error: Option<SharedString>,
}

/// What the writer asked of a suggestion on its card or in the Review Bar.
#[derive(Clone, Debug, PartialEq)]
pub enum ReviewAction {
    Accept(String),
    Reject(String),
    AcceptAll,
    RejectAll,
    StepRemote(bool),
    SetOverleafSync(bool),
    RefreshOverleafCapability,
    OpenOverleafSettings,
    MoveHunkToOverleaf {
        hunk_index: usize,
    },
    MoveFileToOverleaf {
        path: String,
    },
    MoveAllAgentEdits,
    /// Resolve a thread (a margin card).
    Resolve(String),
    DeleteThread(String),
    /// Reply to a thread: its composer in the collaboration panel.
    Reply(String),
    /// From a `.tex` file's Visual page, whose cards (the Tauri app's) write
    /// and confirm in place: reply `content` to a thread, reopen one, delete
    /// one the card has confirmed, edit or delete one message.
    ReplyWith {
        thread: String,
        content: String,
    },
    Reopen(String),
    DeleteConfirmed(String),
    EditMessage {
        thread: String,
        message: String,
        content: String,
    },
    DeleteMessage {
        thread: String,
        message: String,
    },
}

/// The suggestions shown, for the hover card, by byte range of the buffer
/// as it was when they were set (a deletion covers the character after its
/// point, which its struck text stands before).
type Cards = Rc<RefCell<Vec<(Range<usize>, ChangeMark)>>>;

#[derive(Default)]
struct Drawn {
    comments: Vec<Range<usize>>,
    /// Each suggestion's range (empty for a deletion) and removed text.
    changes: Vec<(Range<usize>, String)>,
    /// Suggestion ID corresponding to each entry in `changes`.
    change_ids: Vec<String>,
}

#[derive(Default)]
pub(super) struct ReviewLayer {
    cards: Cards,
    provider: bool,
    /// The comment passages and suggestions drawn, in the buffer's bytes as
    /// they were when set, and the suggestion the caret was on.
    drawn: Drawn,
    current: Option<usize>,
    /// What was last shown, and the buffer's version it was shown against.
    shown: Option<(clock::Global, Vec<CommentMark>, Vec<ChangeMark>)>,
    /// A Markdown file's suggestions as its visual editor takes them, kept
    /// for a visual editor made later.
    markdown: Option<serde_json::Value>,
    /// Latest Overleaf Review sync state for this editor's file.
    pub(super) summary: Option<OverleafReviewSummary>,
    /// Whether the Overleaf Review popover panel under the Review Bar is open.
    pub(super) overleaf_menu_open: bool,
}

/// The byte offset of each of `units` (UTF-16 positions) in `text`, in one
/// walk of it: clamped to its end and never inside a character.
fn bytes_at(text: &str, units: &[i64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..units.len()).collect();
    order.sort_by_key(|&at| units[at]);
    let mut bytes = vec![text.len(); units.len()];
    let mut characters = text.char_indices().peekable();
    let mut counted = 0i64;
    for at in order {
        while counted < units[at] {
            let Some((_, character)) = characters.next() else {
                break;
            };
            counted += character.len_utf16() as i64;
        }
        bytes[at] = characters.peek().map_or(text.len(), |&(byte, _)| byte);
    }
    bytes
}

impl EditorPanel {
    /// Show these comments and suggestions in the source.
    pub fn set_overleaf_review(
        &mut self,
        comments: Vec<CommentMark>,
        changes: Vec<ChangeMark>,
        cx: &mut Context<Self>,
    ) {
        let version = self.buffer.read(cx).version();
        if self.overleaf_review.shown.as_ref().is_some_and(
            |(shown, shown_comments, shown_changes)| {
                *shown == version && *shown_comments == comments && *shown_changes == changes
            },
        ) {
            return;
        }
        let text = self.buffer.read(cx).text();
        let units: Vec<i64> = comments
            .iter()
            .flat_map(|comment| [comment.from, comment.from + comment.len])
            .chain(changes.iter().flat_map(|mark| {
                let units = mark.change.text.encode_utf16().count() as i64;
                [mark.change.position, mark.change.position + units]
            }))
            .collect();
        let bytes = bytes_at(&text, &units);
        let (comment_bytes, change_bytes) = bytes.split_at(comments.len() * 2);
        let mut drawn = Drawn::default();
        let mut cards = Vec::new();
        let mut margin = Vec::new();
        for (comment, at) in comments.iter().zip(comment_bytes.chunks(2)) {
            let (from, to) = (at[0], at[1]);
            if from < to {
                drawn.comments.push(from..to);
            }
            margin.push(super::margin_review::MarginItem {
                key: format!("comment:{}", comment.thread_id),
                offset: from,
                kind: super::margin_review::ItemKind::Comment(comment.clone()),
            });
        }
        for (mark, at) in changes.iter().cloned().zip(change_bytes.chunks(2)) {
            let (from, to) = (at[0], at[1]);
            if mark.change.deletion {
                if mark.change.text.is_empty() {
                    continue;
                }
                drawn.changes.push((from..from, mark.change.text.clone()));
                drawn.change_ids.push(mark.change.id.clone());
                let next = text[from..].chars().next().map_or(0, char::len_utf8);
                margin.push(super::margin_review::MarginItem {
                    key: format!("change:{}", mark.change.id),
                    offset: from,
                    kind: super::margin_review::ItemKind::Change(mark.clone()),
                });
                cards.push((from..from + next.max(1), mark));
            } else {
                // A stale suggestion (its text no longer there) is skipped.
                if from >= to || text.get(from..to) != Some(mark.change.text.as_str()) {
                    continue;
                }
                drawn.changes.push((from..to, String::new()));
                drawn.change_ids.push(mark.change.id.clone());
                margin.push(super::margin_review::MarginItem {
                    key: format!("change:{}", mark.change.id),
                    offset: from,
                    kind: super::margin_review::ItemKind::Change(mark.clone()),
                });
                cards.push((from..to, mark));
            }
        }
        margin.sort_by(|a, b| (a.offset, &a.key).cmp(&(b.offset, &b.key)));
        self.margin.items = margin;
        *self.overleaf_review.cards.borrow_mut() = cards;
        if !self.overleaf_review.provider {
            self.overleaf_review.provider = true;
            let provider = ChangeCards {
                cards: self.overleaf_review.cards.clone(),
                panel: cx.weak_entity(),
            };
            self.lattice.update(cx, |lattice, _| {
                lattice.add_hover_provider(Rc::new(provider))
            });
        }
        self.overleaf_review.drawn = drawn;
        self.draw_overleaf_review(cx);
        self.overleaf_review.shown = Some((version, comments, changes));
    }

    /// Update the editor's Overleaf Review sync summary (triggers Review Bar /
    /// local mark deduplication updates only when changed).
    pub fn set_overleaf_review_summary(
        &mut self,
        summary: OverleafReviewSummary,
        cx: &mut Context<Self>,
    ) {
        if self.overleaf_review.summary.as_ref() == Some(&summary) {
            return;
        }
        let was_active = self
            .overleaf_review
            .summary
            .as_ref()
            .is_some_and(|s| s.active);
        let was_auto = self
            .overleaf_review
            .summary
            .as_ref()
            .is_some_and(|s| s.auto_move_agent_edits);
        let is_active = summary.active;
        let is_auto = summary.auto_move_agent_edits;
        self.overleaf_review.summary = Some(summary);
        if was_active != is_active || was_auto != is_auto {
            self.rebuild_review_cards(cx);
            self.draw_review(cx);
            self.show_review_in_page(cx);
        }
        cx.notify();
    }

    /// The suggestion at the caret, counting either end.
    pub(super) fn overleaf_current(&self, cx: &App) -> Option<usize> {
        let head = self.selection_offsets(cx).1;
        self.overleaf_review
            .drawn
            .changes
            .iter()
            .position(|(range, _)| range.start <= head && head <= range.end)
    }

    /// The Overleaf suggestion ID at the caret, if any.
    pub(super) fn overleaf_current_id(&self, cx: &App) -> Option<String> {
        let idx = self.overleaf_current(cx)?;
        self.overleaf_review.drawn.change_ids.get(idx).cloned()
    }

    /// Move the caret to the exact UTF-16 offset `utf16` and scroll it into view.
    pub(crate) fn goto_utf16_offset(
        &mut self,
        utf16: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use editor::{SelectionEffects, scroll::Autoscroll};
        let text = self.buffer.read(cx).text();
        let byte = bytes_at(&text, &[utf16])[0];
        let at = self.buffer.read(cx).offset_to_point(byte);
        self.editor.update(cx, |editor, cx| {
            editor.change_selections(
                SelectionEffects::scroll(Autoscroll::center()),
                window,
                cx,
                |selections| selections.select_ranges([at..at]),
            );
        });
        window.focus(&self.editor.focus_handle(cx), cx);
    }

    fn draw_overleaf_review(&mut self, cx: &mut Context<Self>) {
        let current = self.overleaf_current(cx);
        self.overleaf_review.current = current;
        let drawn = &self.overleaf_review.drawn;
        let palette = cx.palette().clone();
        let changes = drawn
            .changes
            .iter()
            .enumerate()
            .map(|(index, (range, removed))| tracked::Change {
                range: range.clone(),
                removed,
                current: current == Some(index),
            });
        let (mut bands, inline) = tracked::changes(changes, &palette);
        // A comment reads as a saved note does; its author's colour stays on
        // the margin card.
        bands.extend(drawn.comments.iter().map(|range| Band {
            range: range.clone(),
            tint: palette.annotation_highlight,
            shape: BandShape::Note,
        }));
        self.lattice.update(cx, |lattice, cx| {
            lattice.set_bands(LAYER, bands, cx);
            lattice.set_inline_texts(LAYER, inline, cx);
        });
    }

    /// The caret moved: draw again when it is on another suggestion. The
    /// ranges are those last set, which the next set from Overleaf renews.
    pub(super) fn overleaf_caret_moved(&mut self, cx: &mut Context<Self>) {
        if !self.overleaf_review.drawn.changes.is_empty()
            && self.overleaf_current(cx) != self.overleaf_review.current
        {
            self.draw_overleaf_review(cx);
        }
    }
}

impl EditorPanel {
    /// The comment threads marked in the source as last shown: each one's
    /// thread id and UTF-16 span.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn overleaf_comment_marks(&self) -> Vec<(String, i64, i64)> {
        self.overleaf_review
            .shown
            .iter()
            .flat_map(|(_, comments, _)| comments)
            .map(|mark| (mark.thread_id.clone(), mark.from, mark.len))
            .collect()
    }

    /// The selection, as a comment would quote it: its start in UTF-16
    /// units and its text; none when nothing is selected.
    pub fn overleaf_selection(&self, cx: &App) -> Option<(i64, String)> {
        use editor::ToOffset as _;
        let editor = self.editor.read(cx);
        let snapshot = editor.buffer().read(cx).snapshot(cx);
        let selection = editor.selections.newest_anchor();
        let (start, end) = (
            selection.start.to_offset(&snapshot).0,
            selection.end.to_offset(&snapshot).0,
        );
        let (from, to) = (start.min(end), start.max(end));
        let text = self.buffer.read(cx).text();
        let quote = text.get(from..to)?.to_string();
        if quote.trim().is_empty() {
            return None;
        }
        Some((text[..from].encode_utf16().count() as i64, quote))
    }
}

/// Overleaf's tracked changes in a Markdown file's visual editor, as the
/// Tauri app's canvas hands them to it (`markdownVisualChanges`,
/// `overleafTrackChangeActions`): the page paints them as the source does,
/// and a card's Accept or Reject comes back as the source's cards' do.
impl EditorPanel {
    /// Whether the file is Markdown, whose visual editor paints suggestions.
    pub(crate) fn paints_markdown_changes(&self) -> bool {
        lattice_editor::markdown::is_markdown(&self.path)
    }

    /// Paint `review` (`{ changes, authors, canAct }`) in the visual editor,
    /// now or when it is made.
    pub(crate) fn set_markdown_overleaf_changes(
        &mut self,
        review: serde_json::Value,
        cx: &mut Context<Self>,
    ) {
        self.overleaf_review.markdown = Some(review);
        if let Some(document) = self.markdown_document().cloned() {
            self.forward_markdown_review(&document, cx);
        }
    }

    /// Hand the suggestions last set to `document`, the visual editor.
    pub(super) fn forward_markdown_review(
        &self,
        document: &Entity<StructuredDocument>,
        cx: &mut Context<Self>,
    ) {
        if let Some(review) = self.overleaf_review.markdown.clone() {
            document.update(cx, |document, cx| document.set_markdown_changes(review, cx));
        }
    }
}

/// The hover card over a suggestion.
struct ChangeCards {
    cards: Cards,
    panel: WeakEntity<EditorPanel>,
}

impl HoverProvider for ChangeCards {
    fn target(&self, _: &BufferSnapshot, offset: usize, _: &App) -> Option<HoverTarget> {
        let cards = self.cards.borrow();
        let hits: Vec<_> = cards
            .iter()
            .filter(|(range, _)| range.start <= offset && offset < range.end)
            .collect();
        let start = hits.iter().map(|(range, _)| range.start).min()?;
        let end = hits.iter().map(|(range, _)| range.end).max()?;
        let marks: Vec<ChangeMark> = hits.into_iter().map(|(_, mark)| mark.clone()).collect();
        let panel = self.panel.clone();
        Some(HoverTarget {
            range: start..end,
            id: "overleaf-suggestion",
            card: Rc::new(move |_, _, cx| change_card(&marks, &panel, cx).into_any_element()),
        })
    }
}

/// For each suggestion: who, what, and Accept and Reject for that one alone.
fn change_card(
    marks: &[ChangeMark],
    panel: &WeakEntity<EditorPanel>,
    cx: &App,
) -> impl IntoElement {
    let palette = cx.palette().clone();
    let mut card = change_card::card("overleaf-suggestion-card", cx);
    // A reject takes text out of the file, which a timed draft holds still.
    let drafting = panel
        .upgrade()
        .is_some_and(|panel| panel.read(cx).draft_running());
    for (index, mark) in marks.iter().enumerate() {
        let change = &mark.change;
        let decide = |act: ReviewAction| {
            let panel = panel.clone();
            move |_: &gpui::ClickEvent, _: &mut gpui::Window, cx: &mut App| {
                let act = act.clone();
                panel
                    .update(cx, |_, cx| cx.emit(EditorPanelEvent::OverleafReview(act)))
                    .ok();
            }
        };
        let (accept, reject) = change_card::actions(
            ("overleaf-suggestion-accept", index),
            ("overleaf-suggestion-reject", index),
        );
        let buttons = (
            accept
                .disabled(!mark.can_act)
                .on_click(decide(ReviewAction::Accept(change.id.clone()))),
            reject
                .disabled(!mark.can_act || drafting)
                .on_click(decide(ReviewAction::Reject(change.id.clone()))),
        );
        let entry = change_card::entry(mark.entry(), buttons, cx);
        card = card.child(entry.when(index > 0, |this| {
            this.pt(px(8.)).border_t_1().border_color(palette.line)
        }));
    }
    card
}

#[cfg(test)]
mod tests {
    use super::bytes_at;

    #[test]
    fn utf16_positions_become_byte_offsets() {
        // "é" is one UTF-16 unit and two bytes; "🔵" two units, four bytes.
        // Asked out of order, each gets its own.
        assert_eq!(bytes_at("é🔵ab", &[3, 1, 99, 0, -1]), vec![6, 2, 8, 0, 0]);
        // Inside the emoji: never splits it.
        assert_eq!(bytes_at("🔵a", &[1]), vec![4]);
    }
}
