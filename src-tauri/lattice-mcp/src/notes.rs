//! What the annotation list's rules need and no window does: an annotation's
//! status, the intents a note may carry, and finding its passage again.
//!
//! The native app's `annotations::model` draws these with localized words, so
//! the words stay there; the judgments live here so the MCP host (`list_annotations`,
//! the discussion tools) and both apps read them the same way.

use lattice_core::project::{AnnotationRevision, EditorComment};

use crate::drawn::{DrawnBlock, context_around, drawn_blocks, quoted_block, sides_beside};

/// How many characters of context a note keeps on either side of its quote.
pub const CONTEXT: usize = 32;

/// The words an annotation's intent is stored as, which a note asks of the
/// agent (`ANNOTATION_INTENTS`).
pub const INTENTS: [&str; 5] = ["rewrite", "shorten", "clarify", "cite", "fix"];

/// Whether `key` is one of the stored intents.
pub fn is_intent(key: &str) -> bool {
    INTENTS.contains(&key)
}

/// Where an annotation stands, as its card and pin show it
/// (`annotationStatus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Open,
    Proposed,
    Asked,
    /// The writer answered the agent's question, which now waits on the
    /// agent: an outside agent's until it asks or proposes again, the in-app
    /// one's until the revision that reads the answer lands.
    Answered,
    Accepted,
    Rejected,
    Failed,
    Resolved,
}

impl Status {
    pub fn of(comment: &EditorComment) -> Self {
        let revision = comment.revision.as_ref();
        let state = revision.map(|revision| revision.state.as_str());
        if state == Some("accepted") {
            return Status::Accepted;
        }
        if comment.resolved {
            return Status::Resolved;
        }
        match state {
            Some("proposed") => Status::Proposed,
            Some("asked") if revision.is_some_and(answered) => Status::Answered,
            Some("asked") => Status::Asked,
            Some("rejected") => Status::Rejected,
            Some("failed") => Status::Failed,
            _ => Status::Open,
        }
    }

    /// The word the MCP tools and the annotations file's readers use.
    pub fn key(self) -> &'static str {
        match self {
            Status::Open => "open",
            Status::Proposed => "proposed",
            Status::Asked => "asked",
            Status::Answered => "answered",
            Status::Accepted => "accepted",
            Status::Rejected => "rejected",
            Status::Failed => "failed",
            Status::Resolved => "resolved",
        }
    }
}

/// Whether `revision` is the agent's question with the writer's answer to it.
pub fn answered(revision: &AnnotationRevision) -> bool {
    revision.state == "asked"
        && revision.answer.as_deref().is_some_and(|answer| !answer.trim().is_empty())
}

/// A local annotation, as opposed to an Overleaf thread or a citation reason:
/// it takes a pin.
pub fn is_note(comment: &EditorComment) -> bool {
    comment.citation.is_none()
}

/// What a card says of a note: its words, else the intent it asks for
/// (`annotationNote`), worded by `intent_label`, which each app localizes.
pub fn note_text(comment: &EditorComment, intent_label: impl Fn(&str) -> Option<String>) -> String {
    if !comment.body.is_empty() {
        return comment.body.clone();
    }
    comment
        .intent
        .as_deref()
        .filter(|key| is_intent(key))
        .and_then(intent_label)
        .unwrap_or_default()
}

/// A text's UTF-16 and byte offsets, converted both ways.
pub struct Utf16<'a> {
    text: &'a str,
}

impl<'a> Utf16<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { text }
    }

    /// The byte offset of UTF-16 offset `units`, or `None` past the end or
    /// inside a surrogate pair.
    pub fn to_byte(&self, units: usize) -> Option<usize> {
        let mut counted = 0;
        for (byte, ch) in self.text.char_indices() {
            if counted == units {
                return Some(byte);
            }
            counted += ch.len_utf16();
            if counted > units {
                return None;
            }
        }
        (counted == units).then_some(self.text.len())
    }

    /// The UTF-16 offset of byte `byte` (clamped to a character boundary
    /// before it).
    pub fn to_units(&self, byte: usize) -> usize {
        let mut byte = byte.min(self.text.len());
        while !self.text.is_char_boundary(byte) {
            byte -= 1;
        }
        self.text[..byte].encode_utf16().count()
    }
}

/// The span of `text` a note quotes, as byte offsets, found again
/// (`resolveCommentAnchor`): at its stored offsets when the quote is still
/// there; else by its quote with the context around it, when that occurs
/// once; else by its quote alone, when that occurs once. A quote that
/// repeats without its context cannot be placed safely, so it is not. A note
/// on one picture or page also stays with it through a new size, alignment or
/// file (`resolve_block`).
pub fn resolve_anchor(
    text: &str, from: u32, to: u32, quote: &str, prefix: &str, suffix: &str,
) -> Option<std::ops::Range<usize>> {
    let units = Utf16::new(text);
    if let Some(noted) = quoted_block(quote) {
        let at = units.to_byte(from as usize);
        return resolve_block(text, at, quote, prefix, suffix, &noted);
    }
    if to > from
        && let (Some(start), Some(end)) = (units.to_byte(from as usize), units.to_byte(to as usize))
        && text.get(start..end) == Some(quote)
    {
        return Some(start..end);
    }
    if quote.is_empty() {
        return None;
    }
    if !prefix.is_empty() || !suffix.is_empty() {
        let needle = format!("{prefix}{quote}{suffix}");
        if let Some(at) = text.find(&needle) {
            if occurs_after(text, &needle, at) {
                return None;
            }
            let start = at + prefix.len();
            return Some(start..start + quote.len());
        }
    }
    let at = text.find(quote)?;
    // Without its context, a repeated quote could land on unrelated text.
    if occurs_after(text, quote, at) {
        return None;
    }
    Some(at..at + quote.len())
}

/// A note on a picture or page, which only ever lands on one the text shows
/// (a sample of its source in code is not the picture), and keeps to it through
/// a new size, alignment or file (`resolveBlock`). `from` is its stored offset
/// in bytes, `None` when the text no longer has one.
fn resolve_block(
    text: &str, from: Option<usize>, quote: &str, prefix: &str, suffix: &str, noted: &DrawnBlock,
) -> Option<std::ops::Range<usize>> {
    let blocks = drawn_blocks(text);
    let written = |block: &DrawnBlock| &text[block.range.clone()];
    let only = |wanted: &dyn Fn(&DrawnBlock) -> bool| {
        let mut found = blocks.iter().filter(|block| wanted(block));
        let first = found.next()?;
        found.next().is_none().then(|| first.range.clone())
    };
    let drawn_at = |start: usize| blocks.iter().any(|block| block.range.start == start);
    let sides = |range: &std::ops::Range<usize>| sides_beside(text, range, prefix, suffix);
    // A note on a sample of a picture's source is a note on words, which stays
    // where it was while the text around it holds, whole or on one side: a
    // picture of that file elsewhere must not take it.
    if let Some(start) = from
        && !drawn_at(start)
        && text.get(start..).is_some_and(|rest| rest.starts_with(quote))
    {
        let whole = start.checked_sub(prefix.len()).is_some_and(|at| {
            text.get(at..).is_some_and(|rest| rest.starts_with(&format!("{prefix}{quote}{suffix}")))
        });
        let passage = start..start + quote.len();
        if whole || sides(&passage).contains(&true) {
            return Some(passage);
        }
    }
    let unchanged = |block: &DrawnBlock| written(block) == quote;
    let kept = blocks.iter().any(unchanged);
    // The block beside the noted one, moved into its place, would read as the
    // noted one re-pathed; what the note kept of its surroundings names it. A
    // side that full was cut off, maybe inside that neighbour.
    let space = [' ', '\t', '\n', '\r', '\x0c'];
    let before = prefix.trim_end_matches(space);
    let after = suffix.trim_start_matches(space);
    let cut = |side: &str| side.encode_utf16().count() >= CONTEXT - 1;
    let was_beside = |block: &DrawnBlock| {
        let text = written(block);
        (!before.is_empty()
            && (before.ends_with(text) || (cut(prefix) && text.ends_with(before))))
            || (!after.is_empty()
                && (after.starts_with(text) || (cut(suffix) && text.starts_with(after))))
    };
    // Another file is the noted one re-pathed only where it starts where the
    // noted one did and says the same besides, and, while the noted one is still
    // shown somewhere, was not its neighbour.
    let re_pathed = |block: &DrawnBlock| {
        Some(block.range.start) == from && block.page == noted.page && block.rest == noted.rest
    };
    let could_be_it = |block: &DrawnBlock| {
        block.file == noted.file || (re_pathed(block) && (!kept || !was_beside(block)))
    };
    let in_place = |block: &DrawnBlock| sides(&block.range) == [true, true] && could_be_it(block);
    let placed = blocks.iter().any(in_place);
    // Words written beside the noted block leave it at its offsets with one side
    // changed, while a copy elsewhere may still read as it did. With both copies
    // in place, text written above can bring the other one to those offsets.
    if let Some(stayed) =
        blocks.iter().find(|block| Some(block.range.start) == from && unchanged(block))
        && (!placed || in_place(stayed) || sides(&stayed.range).contains(&true))
    {
        return Some(stayed.range.clone());
    }
    let exact = |block: &DrawnBlock| in_place(block) && unchanged(block);
    if blocks.iter().any(exact) {
        return only(&exact);
    }
    if placed {
        return only(&in_place);
    }
    if !prefix.is_empty() || !suffix.is_empty() {
        let needle = format!("{prefix}{quote}{suffix}");
        if let Some(at) = text.find(&needle)
            && !occurs_after(text, &needle, at)
            && !drawn_at(at + prefix.len())
        {
            let start = at + prefix.len();
            return Some(start..start + quote.len());
        }
    }
    only(&unchanged).or_else(|| only(&|block| !noted.file.is_empty() && block.file == noted.file))
}

/// What to store for a note on a picture or page whose block or surroundings
/// have changed, so that the next change starts from them and programs reading
/// the file of annotations see the block as it is written now; `None` for a
/// text note, and where nothing changed (`blockReanchor`).
pub fn block_reanchor(text: &str, comment: &EditorComment) -> Option<Reanchor> {
    quoted_block(&comment.quote)?;
    let range = anchor_of(text, comment)?;
    if !drawn_blocks(text).iter().any(|block| block.range == range) {
        return None;
    }
    let (prefix, suffix) = context_around(text, &range);
    let quote = text[range.clone()].to_string();
    let units = Utf16::new(text);
    let from = units.to_units(range.start) as u32;
    // The offsets are kept too: they are what tells a re-pathed block from
    // another that moved in, and a block left in place from its copy.
    if from == comment.from
        && quote == comment.quote
        && prefix == comment.prefix
        && suffix == comment.suffix
    {
        return None;
    }
    Some(Reanchor { from, to: units.to_units(range.end) as u32, quote, prefix, suffix })
}

/// A note's anchor as stored, in UTF-16 units.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reanchor {
    pub from: u32,
    pub to: u32,
    pub quote: String,
    pub prefix: String,
    pub suffix: String,
}

impl Reanchor {
    pub fn apply(self, comment: &mut EditorComment) {
        comment.from = self.from;
        comment.to = self.to;
        comment.quote = self.quote;
        comment.prefix = self.prefix;
        comment.suffix = self.suffix;
    }
}

/// Whether `needle` occurs again in `text` after its occurrence at byte `at`
/// (`indexOf(needle, at + 1)`).
fn occurs_after(text: &str, needle: &str, at: usize) -> bool {
    let step = text[at..].chars().next().map_or(1, char::len_utf8);
    text[at + step..].contains(needle)
}

/// A comment's span in `text`, found again.
pub fn anchor_of(text: &str, comment: &EditorComment) -> Option<std::ops::Range<usize>> {
    // A citation reason is placed nowhere by its quote: the panel lists only
    // those whose cite is gone, and its stale context could name some other
    // cite (`annotationAnchor`).
    if comment.citation.is_some() {
        return None;
    }
    resolve_anchor(text, comment.from, comment.to, &comment.quote, &comment.prefix, &comment.suffix)
}

/// The `CONTEXT` characters before byte `start` and after byte `end`.
pub fn context(text: &str, start: usize, end: usize) -> (String, String) {
    let prefix: String = {
        let before: Vec<char> = text[..start].chars().rev().take(CONTEXT).collect();
        before.into_iter().rev().collect()
    };
    let suffix: String = text[end..].chars().take(CONTEXT).collect();
    (prefix, suffix)
}
