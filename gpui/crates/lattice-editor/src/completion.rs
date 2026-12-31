//! Completion sources for Zed's completion menu.
//!
//! The Tauri app gives CodeMirror's autocomplete a list of sources
//! (`src/editor/latex/latex-completions.ts`, `latex-command-completions.ts`):
//! each looks at the text before the caret and, when the caret is in its
//! kind of slot, answers with the range to replace and the options, filtered
//! and ordered by itself. A [`CompletionSource`] does the same here, and the
//! adapter hands every source's answer to Zed's menu through one
//! `editor::CompletionProvider`.
//!
//! Sources filter and order their own options, as the citation source must
//! (it matches titles as well as keys), so the provider turns Zed's own
//! filtering and sorting off and asks again on every keystroke. A picked
//! option replaces its range with `insert` and puts the caret `caret` bytes
//! into it, as a CodeMirror template puts it in the first empty `{}`.
//!
//! A source that has to ask elsewhere (TexLab) answers later: its list
//! joins the others', after them, without the options an earlier source
//! already offered. As CodeMirror's `updateSyncTime`, the menu waits for it
//! [`SYNC_TIME`] at most and then shows what it has; an answer that comes
//! after that and offers something new opens the menu again where it was
//! asked, if nothing was typed, the menu was not dismissed and its first
//! row is still the one selected meanwhile, so the row the writer moved to
//! stays selected as CodeMirror keeps it.
//!
//! During a timed draft (`crate::draft`) text is only added at the writing
//! point, so the menu lists just the options that start with what is typed,
//! and each adds only the rest there (`append_only`).

use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use anyhow::Result;
use editor::{CompletionProvider, Editor, SelectionEffects, ToPoint as _};
use futures::future::{Either, join_all, select};
use gpui::{App, Context, Entity, SharedString, Task, WeakEntity, Window};
use language::{Buffer, BufferSnapshot, CodeLabel, ToOffset as _};
use project::{
    Completion, CompletionDisplayOptions, CompletionResponse, CompletionSource as ZedSource,
};

/// How much text before the caret a source sees (the Tauri app's `textBefore`).
pub const TEXT_BEFORE: usize = 600;

/// What a source is asked.
pub struct CompletionQuery<'a> {
    pub text: &'a BufferSnapshot,
    /// The caret, a byte offset.
    pub offset: usize,
    /// Up to [`TEXT_BEFORE`] bytes before the caret, on a character boundary.
    pub before: &'a str,
}

impl CompletionQuery<'_> {
    /// The byte offset of `before`'s start.
    pub fn before_start(&self) -> usize {
        self.offset - self.before.len()
    }
}

/// What kind of thing an option is, for its icon.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompletionKind {
    #[default]
    Command,
    Environment,
    Citation,
    Label,
    Package,
    /// A project file (an `\input`'s or a figure's path).
    File,
}

/// One option.
#[derive(Clone, Debug, PartialEq)]
pub struct CompletionItem {
    /// What the menu shows.
    pub label: SharedString,
    /// What replaces the list's range.
    pub insert: String,
    /// Where the caret goes in `insert`, in bytes; its end when `None`.
    pub caret: Option<usize>,
    /// Quiet text at the row's end.
    pub detail: Option<SharedString>,
    pub kind: CompletionKind,
    /// Open the menu again once it went in: a `\cite{}` picked from the
    /// command list lists the keys next, as the Tauri app's brace path does.
    pub reopen: bool,
    /// Runs after the option went in: a language server's auto-import edits
    /// and its resolve request, which the menu cannot know of.
    pub pick: Option<PickHook>,
}

/// What a source does once its option was picked. `Send + Sync` because the
/// menu's confirm closure is.
#[derive(Clone)]
pub struct PickHook(pub Arc<PickFn>);

pub type PickFn = dyn Send + Sync + Fn(&mut Window, &mut App);

impl std::fmt::Debug for PickHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PickHook")
    }
}

impl PartialEq for PickHook {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// A source's answer: the range its options replace, and the options.
#[derive(Clone, Debug, PartialEq)]
pub struct CompletionList {
    pub range: Range<usize>,
    pub items: Vec<CompletionItem>,
}

/// A source of completions.
pub trait CompletionSource {
    /// The options for the caret in `query`, if the caret is in this
    /// source's kind of slot.
    fn complete(&self, query: &CompletionQuery, cx: &App) -> Option<CompletionList>;

    /// Whether this source would answer later for the caret in `query`
    /// (the typed character opens the menu then).
    fn asks_later(&self, _query: &CompletionQuery, _cx: &App) -> bool {
        false
    }

    /// The options it answers later with, when it [`asks_later`](Self::asks_later).
    fn complete_later(
        &self,
        _query: &CompletionQuery,
        _cx: &App,
    ) -> Option<Task<Option<CompletionList>>> {
        None
    }
}

pub(crate) type Sources = Rc<RefCell<Vec<Rc<dyn CompletionSource>>>>;

/// The labels the menu was last given, in order.
pub(crate) type Offered = Rc<RefCell<Vec<SharedString>>>;

/// How long the menu waits for the sources that answer later
/// (CodeMirror's default `updateSyncTime`).
pub const SYNC_TIME: Duration = Duration::from_millis(100);

/// The answers that came after [`SYNC_TIME`], for the text and caret they
/// were asked at.
pub(crate) struct LateAnswers {
    snapshot: BufferSnapshot,
    offset: usize,
    lists: Vec<CompletionList>,
}

pub(crate) type Late = Rc<RefCell<Option<LateAnswers>>>;

/// The text before `offset`, at most [`TEXT_BEFORE`] bytes, starting on a
/// character boundary.
pub(crate) fn text_before(text: &BufferSnapshot, offset: usize) -> String {
    let mut start = offset.saturating_sub(TEXT_BEFORE);
    start = text.clip_offset(start, language::Bias::Right);
    text.text_for_range(start..offset).collect()
}

/// Every source's options at `offset`, in source order, and, when
/// `ask_later`, the answers still to come.
pub(crate) fn collect(
    sources: &[Rc<dyn CompletionSource>],
    text: &BufferSnapshot,
    offset: usize,
    ask_later: bool,
    cx: &App,
) -> (Vec<CompletionList>, Vec<Task<Option<CompletionList>>>) {
    let before = text_before(text, offset);
    let query = CompletionQuery {
        text,
        offset,
        before: &before,
    };
    let lists = sources
        .iter()
        .filter_map(|source| source.complete(&query, cx))
        .filter(|list| !list.items.is_empty())
        .collect();
    let later = sources
        .iter()
        .filter(|_| ask_later)
        .filter_map(|source| source.complete_later(&query, cx))
        .collect();
    (lists, later)
}

/// Whether any source has options at `offset`, or would answer later.
fn any_options(
    sources: &[Rc<dyn CompletionSource>],
    text: &BufferSnapshot,
    offset: usize,
    cx: &App,
) -> bool {
    let before = text_before(text, offset);
    let query = CompletionQuery {
        text,
        offset,
        before: &before,
    };
    sources.iter().any(|source| {
        source.asks_later(&query, cx)
            || source
                .complete(&query, cx)
                .is_some_and(|list| !list.items.is_empty())
    })
}

/// `lists` with each of `later` joined after them.
fn join_later(lists: &mut Vec<CompletionList>, later: impl IntoIterator<Item = CompletionList>) {
    for list in later {
        if let Some(list) = without_offered(lists, list) {
            lists.push(list);
        }
    }
}

/// `later`'s options without those `earlier` lists offer already.
pub(crate) fn without_offered(
    earlier: &[CompletionList],
    mut later: CompletionList,
) -> Option<CompletionList> {
    let offered: std::collections::HashSet<&str> = earlier
        .iter()
        .flat_map(|list| list.items.iter().map(|item| item.insert.as_str()))
        .collect();
    later
        .items
        .retain(|item| !offered.contains(item.insert.as_str()));
    (!later.items.is_empty()).then_some(later)
}

/// What a draft offers of `list` with the caret at the writing point
/// `offset`: every option rewritten to what it adds there.
fn append_only(
    list: CompletionList,
    text: &BufferSnapshot,
    offset: usize,
) -> Option<CompletionList> {
    if !(list.range.start..=list.range.end).contains(&offset) {
        return None;
    }
    let typed: String = text.text_for_range(list.range.start..offset).collect();
    let after: String = text.text_for_range(offset..list.range.end).collect();
    let items: Vec<CompletionItem> = list
        .items
        .into_iter()
        .filter_map(|item| appendable(item, &typed, &after))
        .collect();
    (!items.is_empty()).then_some(CompletionList {
        range: offset..offset,
        items,
    })
}

/// `item` as an addition between `typed` and `after`, the parts of its range
/// before and behind the writing point, both of which stay. `None` when it
/// does not start with `typed`, would not keep `after`, edits elsewhere too,
/// or has nothing left to add (its row would take Enter and write nothing).
fn appendable(mut item: CompletionItem, typed: &str, after: &str) -> Option<CompletionItem> {
    if item.pick.is_some() {
        return None;
    }
    let rest = match item.caret.filter(|caret| *caret < item.insert.len()) {
        // A template stops where its caret would go: nothing is written
        // behind the writing point.
        Some(caret) if after.is_empty() => item.insert.get(..caret)?.strip_prefix(typed)?,
        Some(_) => return None,
        None => item.insert.strip_prefix(typed)?.strip_suffix(after)?,
    };
    if rest.is_empty() {
        return None;
    }
    item.insert = rest.to_string();
    item.caret = None;
    Some(item)
}

/// The adapter's `editor::CompletionProvider`: the sources, in order.
pub(crate) struct Provider {
    pub sources: Sources,
    pub editor: gpui::WeakEntity<Editor>,
    pub offered: Offered,
    pub late: Late,
    /// The menu row selected, from its top.
    pub selected: Rc<Cell<usize>>,
    /// Set when lists may not open by themselves; a picked option then does
    /// not reopen the menu either.
    pub asked_only: Rc<Cell<bool>>,
}

impl Provider {
    fn respond(&self, lists: Vec<CompletionList>, asked: &Asked) -> Vec<CompletionResponse> {
        respond(&self.editor, &self.offered, &self.asked_only, lists, asked)
    }
}

/// Where a list was asked for.
struct Asked {
    buffer: Entity<Buffer>,
    snapshot: BufferSnapshot,
    offset: usize,
    /// The writing point, when the buffer is being drafted.
    draft: Option<language::Anchor>,
}

/// The menu's response for `lists`, remembered as what was offered.
fn respond(
    editor: &WeakEntity<Editor>,
    offered: &Offered,
    asked_only: &Rc<Cell<bool>>,
    mut lists: Vec<CompletionList>,
    asked: &Asked,
) -> Vec<CompletionResponse> {
    let Asked {
        buffer,
        snapshot,
        offset,
        draft,
    } = asked;
    if let Some(point) = draft {
        let at_point = point.to_offset(snapshot) == *offset;
        lists = lists
            .into_iter()
            .filter(|_| at_point)
            .filter_map(|list| append_only(list, snapshot, *offset))
            .collect();
    }
    *offered.borrow_mut() = lists
        .iter()
        .flat_map(|list| list.items.iter().map(|item| item.label.clone()))
        .collect();
    let completions: Vec<Completion> = lists
        .into_iter()
        .flat_map(|list| {
            let start = snapshot.anchor_before(list.range.start);
            let end = snapshot.anchor_after(list.range.end.max(list.range.start));
            // A draft's addition sits at the writing point itself: text a
            // collaborator puts there first is not inside the range.
            let range = if draft.is_some() {
                end..end
            } else {
                start..end
            };
            list.items
                .into_iter()
                .map(|item| completion(editor, asked_only, item, range.clone(), start, buffer))
                .collect::<Vec<_>>()
        })
        .collect();
    vec![CompletionResponse {
        completions,
        display_options: CompletionDisplayOptions {
            dynamic_width: true,
        },
        // Sources filter by themselves, on every keystroke.
        is_incomplete: true,
    }]
}

fn icon(kind: CompletionKind) -> Option<SharedString> {
    match kind {
        // The book the Tauri app draws beside a citation (`citationIcon`).
        CompletionKind::Citation => Some("icons/book-open.svg".into()),
        _ => None,
    }
}

fn completion(
    editor: &WeakEntity<Editor>,
    asked_only: &Rc<Cell<bool>>,
    item: CompletionItem,
    range: Range<language::Anchor>,
    start: language::Anchor,
    buffer: &Entity<Buffer>,
) -> Completion {
    let label = CodeLabel::plain(item.label.to_string(), None);
    let caret = item.caret.filter(|caret| *caret < item.insert.len());
    let reopen = item.reopen && !asked_only.get();
    let pick = item.pick.clone();
    let moves = caret.is_some() || reopen || pick.is_some();
    let confirm = {
        let editor = editor.clone();
        let buffer = buffer.downgrade();
        let caret = caret.unwrap_or(item.insert.len());
        Arc::new(move |_, window: &mut Window, cx: &mut App| {
            // The draft's gate checks what an accept wrote.
            crate::draft::note_accept(buffer.entity_id(), cx);
            if !moves {
                return false;
            }
            if let Some(pick) = &pick {
                // After the menu's own edit, so the hook sees the text as picked.
                let hook = pick.clone();
                window.defer(cx, move |window, cx| (hook.0)(window, cx));
            }
            place_caret(
                editor.clone(),
                buffer.clone(),
                start,
                caret,
                reopen,
                window,
                cx,
            );
            false
        }) as Arc<dyn Send + Sync + Fn(_, &mut Window, &mut App) -> bool>
    };
    Completion {
        replace_range: range,
        new_text: item.insert,
        label,
        documentation: item
            .detail
            .map(project::lsp_store::CompletionDocumentation::SingleLine),
        source: ZedSource::Custom,
        icon_path: icon(item.kind),
        icon_color: None,
        match_start: None,
        snippet_deduplication_key: None,
        insert_text_mode: None,
        confirm: Some(confirm),
        group: None,
    }
}

/// After a picked option went in at `start`, put the caret `caret` bytes in,
/// and open the menu again when `reopen`. The menu applies the option inside
/// the editor's own update, so this runs once that is over.
fn place_caret(
    editor: gpui::WeakEntity<Editor>,
    buffer: gpui::WeakEntity<Buffer>,
    start: language::Anchor,
    caret: usize,
    reopen: bool,
    window: &mut Window,
    cx: &mut App,
) {
    window.defer(cx, move |window, cx| {
        let (Some(editor), Some(buffer)) = (editor.upgrade(), buffer.upgrade()) else {
            return;
        };
        let snapshot = buffer.read(cx).snapshot();
        let target = (start.to_offset(&snapshot) + caret).min(snapshot.len());
        let point = snapshot.offset_to_point(target);
        editor.update(cx, |editor, cx| {
            editor.change_selections(SelectionEffects::default(), window, cx, |selections| {
                selections.select_ranges([point..point])
            });
            if reopen {
                editor.show_completions(&editor::actions::ShowCompletions, window, cx);
            }
        });
    });
}

impl CompletionProvider for Provider {
    fn completions(
        &self,
        buffer: &Entity<Buffer>,
        buffer_position: language::Anchor,
        _trigger: editor::CompletionContext,
        window: &mut Window,
        cx: &mut Context<Editor>,
    ) -> Task<Result<Vec<CompletionResponse>>> {
        let snapshot = buffer.read(cx).snapshot();
        let offset = buffer_position.to_offset(&snapshot);
        let sources = self.sources.borrow().clone();
        let late = self.late.borrow().as_ref().and_then(|late| {
            (late.offset == offset
                && late.snapshot.remote_id() == snapshot.remote_id()
                && late.snapshot.version() == snapshot.version())
            .then(|| late.lists.clone())
        });
        let (mut lists, later) = collect(&sources, &snapshot, offset, late.is_none(), cx);
        if let Some(late) = late {
            join_later(&mut lists, late);
        }
        let asked = Asked {
            buffer: buffer.clone(),
            draft: crate::draft::writing_point(buffer, cx),
            snapshot: snapshot.clone(),
            offset,
        };
        if later.is_empty() {
            return Task::ready(Ok(self.respond(lists, &asked)));
        }
        let (editor, offered, asked_only, late, selected, buffer) = (
            self.editor.clone(),
            self.offered.clone(),
            self.asked_only.clone(),
            self.late.clone(),
            self.selected.clone(),
            buffer.clone(),
        );
        let timer = cx.background_executor().timer(SYNC_TIME);
        cx.spawn_in(window, async move |_, cx| {
            match select(Box::pin(join_all(later)), timer).await {
                Either::Left((answers, _)) => join_later(&mut lists, answers.into_iter().flatten()),
                Either::Right(((), answers)) => {
                    let (editor, snapshot, buffer, mut joined) = (
                        editor.clone(),
                        snapshot.clone(),
                        buffer.clone(),
                        lists.clone(),
                    );
                    cx.spawn(async move |cx| {
                        let shown = joined.len();
                        join_later(&mut joined, answers.await.into_iter().flatten());
                        if joined.len() == shown {
                            return;
                        }
                        let lists = joined.split_off(shown);
                        editor
                            .update_in(cx, |editor, window, cx| {
                                let caret = editor
                                    .selections
                                    .newest_anchor()
                                    .head()
                                    .to_point(&editor.buffer().read(cx).snapshot(cx));
                                let unchanged = buffer.read(cx).version() == *snapshot.version()
                                    && caret == snapshot.offset_to_point(offset);
                                let kept = shown == 0
                                    || (editor.has_visible_completions_menu()
                                        && selected.get() == 0);
                                if !unchanged || !kept {
                                    return;
                                }
                                *late.borrow_mut() = Some(LateAnswers {
                                    snapshot,
                                    offset,
                                    lists,
                                });
                                editor.show_completions(
                                    &editor::actions::ShowCompletions,
                                    window,
                                    cx,
                                );
                            })
                            .ok();
                    })
                    .detach();
                }
            }
            Ok(respond(&editor, &offered, &asked_only, lists, &asked))
        })
    }

    fn is_completion_trigger(
        &self,
        buffer: &Entity<Buffer>,
        position: language::Anchor,
        _text: &str,
        _trigger_in_words: bool,
        cx: &mut Context<Editor>,
    ) -> bool {
        let snapshot = buffer.read(cx).snapshot();
        let offset = position.to_offset(&snapshot);
        let sources = self.sources.borrow().clone();
        any_options(&sources, &snapshot, offset, cx)
    }

    fn selection_changed(
        &self,
        selected: Option<&fuzzy::StringMatch>,
        _window: &mut Window,
        _cx: &mut App,
    ) {
        self.selected
            .set(selected.map_or(0, |selected| selected.candidate_id));
    }

    fn filter_completions(&self) -> bool {
        false
    }

    fn sort_completions(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::latex::vocabulary;

    fn item(insert: &str, caret: Option<usize>) -> CompletionItem {
        CompletionItem {
            label: insert.to_string().into(),
            insert: insert.to_string(),
            caret,
            detail: None,
            kind: CompletionKind::Command,
            reopen: false,
            pick: None,
        }
    }

    /// The timed-draft ask: an option is listed only when it starts with what
    /// is typed, and adds only the rest, leaving nothing behind the caret.
    #[test]
    fn a_draft_option_adds_only_the_rest_of_what_is_typed() {
        let rest = |insert, caret, typed, after| {
            appendable(item(insert, caret), typed, after).map(|item| (item.insert, item.caret))
        };
        let added = |text: &str| Some((text.to_string(), None));
        assert_eq!(rest("\\textbf{}", Some(8), "\\te", ""), added("xtbf{"));
        assert_eq!(rest("itemize}", None, "ite", "}"), added("mize"));
        assert_eq!(rest("vaswani2017", None, "vas", "2017"), added("wani"));
        assert_eq!(
            rest("\\Section{}", Some(9), "\\se", ""),
            None,
            "another case"
        );
        assert_eq!(
            rest("vaswani2017", None, "attention", ""),
            None,
            "a title match"
        );
        assert_eq!(
            rest("vaswani2017", None, "vas", "2018"),
            None,
            "the key's end differs"
        );
        assert_eq!(rest("\\alpha", None, "\\alpha", ""), None, "nothing to add");
        let mut imports = item("path", None);
        imports.pick = Some(PickHook(Arc::new(|_: &mut Window, _: &mut App| {})));
        assert_eq!(
            appendable(imports, "pa", ""),
            None,
            "it edits elsewhere too"
        );
    }

    /// The same rule over every built-in command and environment, against
    /// every prefix of every one of them, with nothing, its own last one or
    /// two characters, or a brace behind the caret.
    #[test]
    fn a_draft_never_rewrites_typed_text_or_writes_behind_the_caret() {
        let options: Vec<(String, Option<usize>)> = vocabulary::COMMANDS
            .iter()
            .map(|entry| match entry.template {
                Some(template) => (
                    template.to_string(),
                    template.find("{}").map(|group| group + 1),
                ),
                None => (entry.name.to_string(), None),
            })
            .chain(
                vocabulary::ENVIRONMENTS
                    .iter()
                    .map(|entry| (format!("{}}}", entry.name), None)),
            )
            .collect();
        let mut typed: Vec<&str> = options
            .iter()
            .flat_map(|(text, _)| text.char_indices().map(|(at, _)| &text[..at]))
            .collect();
        typed.sort_unstable();
        typed.dedup();
        for (insert, caret) in &options {
            let whole = &insert[..caret.unwrap_or(insert.len())];
            let tail = |count: usize| {
                let start = insert.char_indices().rev().nth(count - 1);
                &insert[start.map_or(0, |(at, _)| at)..]
            };
            for typed in &typed {
                for after in ["", "}", tail(1), tail(2)] {
                    let Some(kept) = appendable(item(insert, *caret), typed, after) else {
                        continue;
                    };
                    assert_eq!(
                        format!("{typed}{}{after}", kept.insert),
                        whole,
                        "{insert:?} with {typed:?} typed, {after:?} behind"
                    );
                    assert!(!kept.insert.is_empty() && kept.caret.is_none());
                }
            }
        }
    }
}
