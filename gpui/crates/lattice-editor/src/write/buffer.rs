//! The calls that change an open file's text, each for the holder of a
//! [`Pass`](super::Pass).

#![allow(clippy::disallowed_methods)]

use std::{ops::Range, sync::Arc};

use editor::{
    Editor,
    actions::{Redo, Undo},
};
use gpui::{Context, Window};
use language::{Buffer, Diff, TransactionId};
use multi_buffer::{Anchor, MultiBuffer};
use project::search::SearchQuery;
use workspace::searchable::{SearchToken, SearchableItem as _};

use super::Pass;

pub fn edit<S: language::ToOffset, T: Into<Arc<str>>>(
    _: &Pass,
    buffer: &mut Buffer,
    edits: impl IntoIterator<Item = (Range<S>, T)>,
    cx: &mut Context<Buffer>,
) {
    buffer.edit(edits, None, cx);
}

pub fn set_text(_: &Pass, buffer: &mut Buffer, text: &str, cx: &mut Context<Buffer>) {
    buffer.set_text(text, cx);
}

pub fn apply_diff(
    _: &Pass,
    buffer: &mut Buffer,
    diff: Diff,
    cx: &mut Context<Buffer>,
) -> Option<TransactionId> {
    buffer.apply_diff(diff, cx)
}

pub fn undo(_: &Pass, buffer: &mut Buffer, cx: &mut Context<Buffer>) -> Option<TransactionId> {
    buffer.undo(cx)
}

pub fn redo(_: &Pass, buffer: &mut Buffer, cx: &mut Context<Buffer>) -> Option<TransactionId> {
    buffer.redo(cx)
}

pub fn multibuffer_edit<S: multi_buffer::ToOffset, T: Into<Arc<str>>>(
    _: &Pass,
    buffer: &mut MultiBuffer,
    edits: impl IntoIterator<Item = (Range<S>, T)>,
    cx: &mut Context<MultiBuffer>,
) {
    buffer.edit(edits, None, cx);
}

pub fn editor_edit<S: multi_buffer::ToOffset, T: Into<Arc<str>>>(
    _: &Pass,
    editor: &mut Editor,
    edits: impl IntoIterator<Item = (Range<S>, T)>,
    cx: &mut Context<Editor>,
) {
    editor.edit(edits, cx);
}

pub fn editor_insert(
    _: &Pass,
    editor: &mut Editor,
    text: &str,
    window: &mut Window,
    cx: &mut Context<Editor>,
) {
    editor.insert(text, window, cx);
}

pub fn editor_replace(
    _: &Pass,
    editor: &mut Editor,
    found: &Range<Anchor>,
    query: &SearchQuery,
    window: &mut Window,
    cx: &mut Context<Editor>,
) {
    editor.replace(found, query, SearchToken::default(), window, cx);
}

pub fn editor_replace_all(
    _: &Pass,
    editor: &mut Editor,
    found: &[Range<Anchor>],
    query: &SearchQuery,
    window: &mut Window,
    cx: &mut Context<Editor>,
) {
    editor.replace_all(&mut found.iter(), query, SearchToken::default(), window, cx);
}

pub fn editor_undo(_: &Pass, editor: &mut Editor, window: &mut Window, cx: &mut Context<Editor>) {
    editor.undo(&Undo, window, cx);
}

pub fn editor_redo(_: &Pass, editor: &mut Editor, window: &mut Window, cx: &mut Context<Editor>) {
    editor.redo(&Redo, window, cx);
}
