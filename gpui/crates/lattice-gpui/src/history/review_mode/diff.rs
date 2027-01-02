//! Review mode's tracked changes, worked out rather than recorded
//! (`src/history/review-mode-diff.ts`): every difference between the base
//! (the text when review mode was turned on, plus whatever was accepted
//! since) and the text now is one change. Nothing is logged keystroke by
//! keystroke, so an undo, a paste, the Agent's edit or a file changed on
//! disk all read the way they leave the text, and a change typed and then
//! typed away is simply gone.
//!
//! A difference is found in two passes: the lines that changed (Myers), then
//! the words inside them, so a corrected word reads as that word, not as its
//! whole line removed and retyped. A replacement is a deletion and an
//! insertion at the same place, drawn as both and accepted or rejected as
//! one.
//!
//! Offsets here are bytes of the texts, which always have `\n` line breaks.

use std::ops::Range;

use similar::{Algorithm, DiffTag, capture_diff_slices};

mod steps;
mod typing;
pub use steps::{State, Steps};
pub use typing::{TypingRun, base_beside};

/// `base[base_from..base_to]` became `current[from..to]`. Either side may be
/// empty, never both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub base_from: usize,
    pub base_to: usize,
    pub from: usize,
    pub to: usize,
}

impl Hunk {
    pub fn removed<'a>(&self, base: &'a str) -> &'a str {
        &base[self.base_from..self.base_to]
    }

    pub fn added<'a>(&self, current: &'a str) -> &'a str {
        &current[self.from..self.to]
    }
}

/// An edit to a text: `range` becomes `insert`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub insert: String,
}

/// Past this many lines in the changed middle, or tokens in one changed
/// stretch, the stretch is one change: matching costs more than one broad
/// change saves.
const LINE_LIMIT: usize = 4_000;
const WORD_LIMIT: usize = 1_500;

/// Lines of `text`, each keeping its own line break, so they join back into
/// it (`splitLines`).
fn split_lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// Han, kana and Hangul have no spaces between words, so each character
/// stands alone.
fn is_cjk(character: char) -> bool {
    matches!(character as u32,
        0x2E80..=0x2FDF | 0x3005..=0x3007 | 0x3021..=0x3029 | 0x3038..=0x303B
        | 0x3040..=0x30FF | 0x3131..=0x318E | 0x31F0..=0x31FF | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xF900..=0xFAFF
        | 0xFF66..=0xFF9F | 0xFFA0..=0xFFDC | 0x20000..=0x323AF)
}

fn is_word(character: char) -> bool {
    !is_cjk(character) && (character.is_alphanumeric() || character == '_' || is_mark(character))
}

/// A combining mark, which belongs to the word it follows.
fn is_mark(character: char) -> bool {
    matches!(character as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

fn is_space(character: char) -> bool {
    character.is_whitespace() && character != '\n'
}

/// Words, runs of spaces, and single marks (`TOKEN`). A backslash is its own
/// mark, so `\emph` → `\textbf` changes the command's name, not its slash.
fn tokens(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, character)) = chars.next() {
        let mut end = start + character.len_utf8();
        let run: Option<fn(char) -> bool> = if is_word(character) {
            Some(is_word)
        } else if is_space(character) {
            Some(is_space)
        } else {
            None
        };
        if let Some(run) = run {
            while let Some(&(at, next)) = chars.peek() {
                if !run(next) {
                    break;
                }
                end = at + next.len_utf8();
                chars.next();
            }
        }
        out.push(&text[start..end]);
    }
    out
}

/// A run of `a`'s items `[a_from, a_to)` that became `b`'s `[b_from, b_to)`.
struct Run {
    a_from: usize,
    a_to: usize,
    b_from: usize,
    b_to: usize,
}

/// The runs where `a` and `b` differ, in order (`changedRuns`), or one run
/// over both when they are past `limit`.
fn changed_runs(a: &[&str], b: &[&str], limit: usize) -> Vec<Run> {
    if a.len() + b.len() > limit * 2 {
        return vec![Run {
            a_from: 0,
            a_to: a.len(),
            b_from: 0,
            b_to: b.len(),
        }];
    }
    // Only which items left `a` and which arrived in `b` is taken from the
    // ops: similar 2.7.0 leaves an op's position on the other side stale after
    // sliding it, which puts a change where it is not.
    let mut deleted = vec![false; a.len()];
    let mut inserted = vec![false; b.len()];
    for op in capture_diff_slices(Algorithm::Myers, a, b) {
        if op.tag() != DiffTag::Equal {
            if op.tag() != DiffTag::Insert {
                deleted[op.old_range()].fill(true);
            }
            if op.tag() != DiffTag::Delete {
                inserted[op.new_range()].fill(true);
            }
        }
    }
    let mut runs: Vec<Run> = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        let (a_from, b_from) = (i, j);
        while i < a.len() && deleted[i] {
            i += 1;
        }
        while j < b.len() && inserted[j] {
            j += 1;
        }
        if (i, j) == (a_from, b_from) {
            // The kept items pair off in order.
            i += 1;
            j += 1;
            continue;
        }
        runs.push(Run {
            a_from,
            a_to: i,
            b_from,
            b_to: j,
        });
    }
    runs
}

fn starts(items: &[&str]) -> Vec<usize> {
    let mut starts = Vec::with_capacity(items.len() + 1);
    starts.push(0);
    for item in items {
        starts.push(starts.last().copied().unwrap_or(0) + item.len());
    }
    starts
}

/// Every place `base` and `current` differ, in document order.
pub fn hunks(base: &str, current: &str) -> Vec<Hunk> {
    if base == current {
        return Vec::new();
    }
    let b_bytes = base.as_bytes();
    let c_bytes = current.as_bytes();
    // Most of a long paper is untouched: trim common whole lines on raw bytes
    // before splitting lines or building offset tables.
    let max_prefix = b_bytes.len().min(c_bytes.len());
    let mut common_prefix = 0;
    while common_prefix < max_prefix && b_bytes[common_prefix] == c_bytes[common_prefix] {
        common_prefix += 1;
    }
    let prefix = b_bytes[..common_prefix]
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |at| at + 1);
    let max_suffix = (b_bytes.len() - prefix).min(c_bytes.len() - prefix);
    let mut common_suffix = 0;
    while common_suffix < max_suffix
        && b_bytes[b_bytes.len() - 1 - common_suffix] == c_bytes[c_bytes.len() - 1 - common_suffix]
    {
        common_suffix += 1;
    }
    let mut b_end = b_bytes.len() - common_suffix;
    let mut c_end = c_bytes.len() - common_suffix;
    if (b_end > prefix && b_bytes[b_end - 1] != b'\n')
        || (c_end > prefix && c_bytes[c_end - 1] != b'\n')
    {
        match b_bytes[b_end..].iter().position(|&b| b == b'\n') {
            Some(offset) => {
                b_end += offset + 1;
                c_end += offset + 1;
            }
            None => {
                b_end = b_bytes.len();
                c_end = c_bytes.len();
            }
        }
    }
    let a = split_lines(&base[prefix..b_end]);
    let b = split_lines(&current[prefix..c_end]);
    let a_starts = starts(&a);
    let b_starts = starts(&b);
    let mut out = Vec::new();
    for run in changed_runs(&a, &b, LINE_LIMIT) {
        let base_from = prefix + a_starts[run.a_from];
        let from = prefix + b_starts[run.b_from];
        word_hunks(
            &base[base_from..prefix + a_starts[run.a_to]],
            &current[from..prefix + b_starts[run.b_to]],
            base_from,
            from,
            &mut out,
        );
    }
    out
}

/// The word-level changes inside one changed stretch of lines, offset to
/// where it sits.
fn word_hunks(before: &str, after: &str, base_offset: usize, offset: usize, out: &mut Vec<Hunk>) {
    let a = tokens(before);
    let b = tokens(after);
    let a_starts = starts(&a);
    let b_starts = starts(&b);
    let first = out.len();
    for run in changed_runs(&a, &b, WORD_LIMIT) {
        let hunk = Hunk {
            base_from: base_offset + a_starts[run.a_from],
            base_to: base_offset + a_starts[run.a_to],
            from: offset + b_starts[run.b_from],
            to: offset + b_starts[run.b_to],
        };
        // "a b c" → "x y z" matches the spaces and nothing else; three
        // changes a space apart read as the one phrase that was rewritten.
        if out.len() > first
            && let Some(previous) = out.last_mut()
            && previous.to < hunk.from
            && after[previous.to - offset..hunk.from - offset]
                .chars()
                .all(is_space)
        {
            previous.base_to = hunk.base_to;
            previous.to = hunk.to;
        } else {
            out.push(hunk);
        }
    }
    // Two words replaced by one also match up a space either way round; the
    // space both sides keep is not part of the change.
    let space_at =
        |text: &str, at: usize| text[at..].chars().next().is_some_and(char::is_whitespace);
    for hunk in &mut out[first..] {
        while hunk.base_to > hunk.base_from && hunk.to > hunk.from {
            let (Some(x), Some(y)) = (
                before[..hunk.base_to - base_offset].chars().next_back(),
                after[..hunk.to - offset].chars().next_back(),
            ) else {
                break;
            };
            if x != y || !y.is_whitespace() {
                break;
            }
            hunk.base_to -= x.len_utf8();
            hunk.to -= y.len_utf8();
        }
        while hunk.base_to > hunk.base_from && hunk.to > hunk.from {
            let (Some(x), Some(y)) = (
                before[hunk.base_from - base_offset..].chars().next(),
                after[hunk.from - offset..].chars().next(),
            ) else {
                break;
            };
            if x != y || !space_at(after, hunk.from - offset) {
                break;
            }
            hunk.base_from += x.len_utf8();
            hunk.from += y.len_utf8();
        }
    }
}

/// The base once `hunk` is accepted: what the text has there replaces what
/// the base had. A replacement is accepted or rejected whole.
pub fn accepted_base(base: &str, current: &str, hunk: &Hunk) -> String {
    let mut out = String::with_capacity(base.len() + hunk.to - hunk.from);
    out.push_str(&base[..hunk.base_from]);
    out.push_str(hunk.added(current));
    out.push_str(&base[hunk.base_to..]);
    out
}

/// The base once all of `hunks`, in document order, are accepted.
pub fn accepted_base_of(base: &str, current: &str, hunks: &[Hunk]) -> String {
    // From the last, so the earlier ones keep their places in the base.
    hunks.iter().rev().fold(base.to_string(), |base, hunk| {
        accepted_base(&base, current, hunk)
    })
}

/// The edit to the text that rejects `hunk`: what the base had there comes
/// back.
pub fn reject_edit(base: &str, hunk: &Hunk) -> Edit {
    Edit {
        range: hunk.from..hunk.to,
        insert: hunk.removed(base).to_string(),
    }
}

/// `text` with `edits` (in its offsets, in order, not overlapping) made.
pub fn apply(text: &str, edits: &[Edit]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for edit in edits {
        out.push_str(&text[at..edit.range.start]);
        out.push_str(&edit.insert);
        at = edit.range.end;
    }
    out.push_str(&text[at..]);
    out
}

/// The base after someone else's edit to the text: `remote`, made to the
/// text `before` (which differs from `base` by `hunks`), carried over to the
/// base, so a co-author's words become part of what is reviewed against
/// rather than the writer's own tracked changes (`advancedBase`).
///
/// A point inside one of the writer's changes, or at either end of one,
/// lands after what the base has there, except the end of a co-author's
/// range that stops where the writer's change starts, which stays before it: text the co-author typed inside the
/// writer's insertion lands in the base at that insertion, so rejecting the
/// insertion keeps it; text they deleted that only the writer had added
/// never was in the base. Whether `remote` touched one of the writer's
/// changes comes back too, so that can be said aloud.
pub fn advanced_base(base: &str, hunks: &[Hunk], remote: &[Edit]) -> (String, bool) {
    let map = |at: usize, closes: bool| -> usize {
        let mut delta: isize = 0;
        for hunk in hunks {
            if at < hunk.from {
                break;
            }
            if closes && at == hunk.from {
                return hunk.base_from;
            }
            if at <= hunk.to {
                return hunk.base_to;
            }
            delta = hunk.base_to as isize - hunk.to as isize;
        }
        (at as isize + delta) as usize
    };
    let touched = touches(hunks, remote);
    let mut mapped: Vec<Edit> = remote
        .iter()
        .map(|edit| {
            let start = map(edit.range.start, false);
            let closes = edit.range.end > edit.range.start;
            Edit {
                range: start..map(edit.range.end, closes).max(start),
                insert: edit.insert.clone(),
            }
        })
        .collect();
    mapped.sort_by_key(|edit| edit.range.start);
    // Two edits mapped onto one point keep their order and never overlap.
    let mut at = 0;
    for edit in &mut mapped {
        edit.range.start = edit.range.start.max(at);
        edit.range.end = edit.range.end.max(edit.range.start);
        at = edit.range.end;
    }
    (apply(base, &mapped), touched)
}

/// The edit that turned `before` into `after`, worked out from the two.
pub fn edits_between(before: &str, after: &str) -> Vec<Edit> {
    hunks(before, after)
        .into_iter()
        .map(|hunk| Edit {
            range: hunk.base_from..hunk.base_to,
            insert: hunk.added(after).to_string(),
        })
        .collect()
}

fn touches(hunks: &[Hunk], edits: &[Edit]) -> bool {
    edits.iter().any(|edit| {
        hunks
            .iter()
            .any(|hunk| edit.range.start <= hunk.to && edit.range.end >= hunk.from)
    })
}

/// The bytes the two have in common from their start.
fn shared(a: impl Iterator<Item = char>, b: impl Iterator<Item = char>) -> usize {
    a.zip(b)
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum()
}

/// The stretch of `before` that `edit` could stand in: an insertion or a
/// removal in text that repeats reads the same further up or down.
fn reach(before: &str, edit: &Edit) -> Range<usize> {
    let Range { start, end } = edit.range;
    let gone = &before[start..end];
    let moved = match (gone.is_empty(), edit.insert.is_empty()) {
        (true, _) => edit.insert.as_str(),
        (_, true) => gone,
        _ => return start..end,
    };
    let up = shared(before[..start].chars().rev(), moved.chars().rev().cycle());
    let down = shared(before[end..].chars(), moved.chars().cycle());
    start - up..end + down
}

/// The base after a file went from `before` to `after` through someone
/// else (an Overleaf sync pulled a co-author's edits into it), and whether
/// that touched the writer's changes (`baseAfterSync`).
///
/// An edit is left out when the base would then differ no less from `after`
/// than without it: the base already has it, accepted as it was read or typed
/// before a merge committed it. Inside a waiting change whose original does
/// not hold its words, it is always made.
pub fn base_after(base: &str, before: &str, after: &str) -> (String, bool) {
    if base == before {
        return (after.to_string(), false);
    }
    let waiting = hunks(base, before);
    let edits = edits_between(before, after);
    // A left-out edit still counts as touching what the writer changed.
    let touched = touches(&waiting, &edits);
    let left = |edits: &[Edit]| -> usize {
        #[cfg(test)]
        tests::COMPARISONS.set(tests::COMPARISONS.get() + 1);
        hunks(&advanced_base(base, &waiting, edits).0, after)
            .iter()
            .map(|hunk| hunk.base_to - hunk.base_from + hunk.to - hunk.from)
            .sum()
    };
    let mut kept: Vec<Edit> = Vec::new();
    // What `left` gives for `kept`, where known.
    let mut known = None;
    for edit in edits {
        let theirs = waiting.iter().any(|hunk| {
            edit.range.start < hunk.to
                && edit.range.end > hunk.from
                && !hunk.removed(base).contains(&edit.insert)
        });
        // Each comparison reads the whole file. The base can only have an edit
        // already where it differs from `before`, and the diff against it may
        // place the same change anywhere it reads the same.
        let stretch = reach(before, &edit);
        let near = waiting.iter().any(|hunk| {
            let after_it = stretch.start.saturating_sub(hunk.to);
            let before_it = hunk.from.saturating_sub(stretch.end);
            after_it.max(before_it) <= edit.range.len() + edit.insert.len()
        });
        if theirs || !near {
            kept.push(edit);
            known = None;
            continue;
        }
        let without = known.unwrap_or_else(|| left(&kept));
        kept.push(edit);
        let with = left(&kept);
        if with >= without {
            kept.pop();
        }
        known = Some(with.min(without));
    }
    (advanced_base(base, &waiting, &kept).0, touched)
}

/// The hunk at `at` (touching either end counts), or with `after` the first
/// after it.
pub fn hunk_at(hunks: &[Hunk], at: usize, after: bool) -> Option<usize> {
    let idx = hunks.partition_point(|hunk| hunk.to < at);
    let hunk = hunks.get(idx)?;
    if hunk.from <= at {
        return Some(idx);
    }
    after.then_some(idx)
}

/// The change after (`forward`) or before the selection `from..to`,
/// wrapping round at the ends (`moveToChange`).
pub fn step_from(
    hunks: &[Hunk],
    selection: std::ops::Range<usize>,
    head: usize,
    forward: bool,
) -> Option<usize> {
    // The caret rests at the start of the change it was taken to, so the
    // change it is on, not the selection, is where the next one is counted
    // from: from inside an insertion the plain rule would return it again.
    let origin =
        hunk_at(hunks, head, false).map_or(selection, |index| hunks[index].from..hunks[index].to);
    step(hunks, origin.start, origin.end, forward)
}

fn step(hunks: &[Hunk], from: usize, to: usize, forward: bool) -> Option<usize> {
    if hunks.is_empty() {
        return None;
    }
    let found = if forward {
        hunks
            .iter()
            .position(|hunk| hunk.from > from || (hunk.from == from && hunk.to > to))
    } else {
        hunks.iter().rposition(|hunk| hunk.from < from)
    };
    Some(found.unwrap_or(if forward { 0 } else { hunks.len() - 1 }))
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod walk_tests;
