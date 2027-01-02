//! Who wrote into a tracked file since its base. The changes themselves are
//! worked out from the base and the text, so what has to be remembered is
//! only where each party wrote: spans of the text last seen, moved along as
//! it is edited. A change then names everyone whose span it meets, and one
//! that no span meets was written while nothing watched.
//!
//! A span that an edit overlaps or touches grows to take the edit in, with
//! both names: text two parties wrote into is signed by both.

use std::ops::Range;

use serde::{Deserialize, Serialize};

/// How much of its earlier states an authorship keeps, so an undo puts the
/// names back.
const EARLIER_BYTES: usize = 8 * 1024 * 1024;
const EARLIER_STATES: usize = 32;

/// Who made a change. The order is the order names are listed in.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Author {
    /// Typed or edited in Lattice.
    You,
    /// The Agent: its own writes, and in the native app any write nobody
    /// signed while the Agent panel's turn ran.
    Agent,
    /// An MCP client, by the name it gave.
    Client(String),
    /// Any other write to the file.
    Outside,
}

/// A span of the text `by` wrote into; empty where text was only removed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Touch {
    pub from: usize,
    pub to: usize,
    pub by: Vec<Author>,
}

/// One prior authorship snapshot stored as compact inverse edits rather than a
/// full copy of `seen`, keeping normal typing O(edit) in time and memory.
#[derive(Clone, Debug)]
struct EarlierEntry {
    /// Inverse edits (in forward order) that turn the text after this step
    /// back into the text before it.
    inverse: Vec<(Range<usize>, String)>,
    touches: Vec<Touch>,
}

impl EarlierEntry {
    fn byte_len(&self) -> usize {
        self.inverse.iter().map(|(_, text)| text.len()).sum()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Authorship {
    /// The text the spans are measured in.
    pub seen: String,
    /// In order, neither overlapping nor adjacent.
    pub touches: Vec<Touch>,
    /// Who removed the whole file, while its deletion waits.
    #[serde(default)]
    pub deleted: Option<Author>,
    #[serde(skip)]
    earlier: Vec<EarlierEntry>,
}

impl Authorship {
    pub fn new(seen: impl Into<String>) -> Self {
        Self { seen: seen.into(), ..Self::default() }
    }

    /// `edits` turned `seen` into its new text: each replaces a range of
    /// `seen`, in order, none overlapping. With no `author` (a co-author's
    /// edit, which is not reviewed) the spans only move. `undoes` says the
    /// edit came from the editor's undo history, not from typing.
    pub fn record(
        &mut self, edits: &[(Range<usize>, String)], author: Option<&Author>, undoes: bool,
    ) {
        if edits.is_empty() {
            return;
        }
        let before_touches = self.touches.clone();
        let mut shift: isize = 0;
        let mut inverse = Vec::with_capacity(edits.len());
        let mut valid_edits = true;
        let mut prev_end = 0usize;
        for (range, insert) in edits {
            if range.start < prev_end
                || range.start > range.end
                || range.end > self.seen.len()
                || !self.seen.is_char_boundary(range.start)
                || !self.seen.is_char_boundary(range.end)
            {
                valid_edits = false;
                break;
            }
            prev_end = range.end;
            let Some(start) = range.start.checked_add_signed(shift) else {
                valid_edits = false;
                break;
            };
            let Some(end) = start.checked_add(insert.len()) else {
                valid_edits = false;
                break;
            };
            let Some(ins_len) = isize::try_from(insert.len()).ok() else {
                valid_edits = false;
                break;
            };
            let Some(del_len) = isize::try_from(range.len()).ok() else {
                valid_edits = false;
                break;
            };
            let Some(next_shift) = shift.checked_add(ins_len).and_then(|v| v.checked_sub(del_len))
            else {
                valid_edits = false;
                break;
            };
            inverse.push((start..end, self.seen[range.clone()].to_string()));
            shift = next_shift;
        }
        if !valid_edits {
            self.earlier.clear();
            return;
        }
        // Last first, so the earlier ranges still hold.
        for (range, insert) in edits.iter().rev() {
            self.seen.replace_range(range.clone(), insert);
            self.apply(range.clone(), insert.len(), author);
        }
        self.join();
        // An earlier text typed again, or written back by anyone else, is a
        // new change: only an undo puts the old names back.
        if undoes && !self.earlier.is_empty() {
            let mut candidate = self.seen.clone();
            let mut safe = true;
            for (range, removed) in inverse.iter().rev() {
                if range.start <= range.end
                    && range.end <= candidate.len()
                    && candidate.is_char_boundary(range.start)
                    && candidate.is_char_boundary(range.end)
                {
                    candidate.replace_range(range.clone(), removed);
                } else {
                    safe = false;
                    break;
                }
            }
            if safe {
                for entry in self.earlier.iter().rev() {
                    let mut entry_safe = true;
                    for (range, removed) in entry.inverse.iter().rev() {
                        if range.start <= range.end
                            && range.end <= candidate.len()
                            && candidate.is_char_boundary(range.start)
                            && candidate.is_char_boundary(range.end)
                        {
                            candidate.replace_range(range.clone(), removed);
                        } else {
                            entry_safe = false;
                            break;
                        }
                    }
                    if !entry_safe {
                        self.earlier.clear();
                        break;
                    }
                    if candidate == self.seen {
                        self.touches = entry.touches.clone();
                        break;
                    }
                }
            } else {
                self.earlier.clear();
            }
        }
        self.earlier.push(EarlierEntry { inverse, touches: before_touches });
        let mut bytes = 0;
        let keep = self
            .earlier
            .iter()
            .rev()
            .take(EARLIER_STATES)
            .take_while(|entry| {
                bytes += entry.byte_len();
                bytes <= EARLIER_BYTES
            })
            .count();
        self.earlier.drain(..self.earlier.len() - keep);
    }

    fn apply(&mut self, range: Range<usize>, inserted: usize, author: Option<&Author>) {
        let end = range.start + inserted;
        // Where a position past the replaced range lands.
        let moved = |at: usize| at - range.end + end;
        let mut merged =
            Touch { from: range.start, to: end, by: author.cloned().into_iter().collect() };
        let mut out = Vec::with_capacity(self.touches.len() + 1);
        for touch in self.touches.drain(..) {
            if touch.to < range.start {
                out.push(touch);
            } else if touch.from > range.end {
                out.push(Touch { from: moved(touch.from), to: moved(touch.to), by: touch.by });
            } else if author.is_some() {
                merged.from = merged.from.min(touch.from);
                if touch.to > range.end {
                    merged.to = merged.to.max(moved(touch.to));
                }
                merged.by.extend(touch.by);
            } else {
                // What is left of the span on either side of the edit.
                if touch.from < range.start {
                    out.push(Touch { from: touch.from, to: range.start, by: touch.by.clone() });
                }
                if touch.to > range.end {
                    out.push(Touch { from: end, to: moved(touch.to), by: touch.by });
                }
            }
        }
        if author.is_some() {
            merged.by.sort();
            merged.by.dedup();
            out.push(merged);
        }
        out.sort_by_key(|touch| (touch.from, touch.to));
        self.touches = out;
    }

    /// Spans that came to meet become one.
    fn join(&mut self) {
        let mut out: Vec<Touch> = Vec::with_capacity(self.touches.len());
        for touch in self.touches.drain(..) {
            match out.last_mut() {
                Some(last) if touch.from <= last.to => {
                    last.to = last.to.max(touch.to);
                    last.by.extend(touch.by);
                    last.by.sort();
                    last.by.dedup();
                }
                _ => out.push(touch),
            }
        }
        self.touches = out;
    }

    /// Everyone whose span meets `range` of `seen`, or the outside when no
    /// one's does.
    pub fn authors(&self, range: Range<usize>) -> Vec<Author> {
        let mut by: Vec<Author> = self
            .touches
            .iter()
            .filter(|touch| touch.from <= range.end && touch.to >= range.start)
            .flat_map(|touch| touch.by.iter().cloned())
            .collect();
        by.sort();
        by.dedup();
        if by.is_empty() {
            by.push(Author::Outside);
        }
        by
    }

    /// Everyone who wrote anywhere in the file, or removed it.
    pub fn everyone(&self) -> Vec<Author> {
        let mut by: Vec<Author> = match &self.deleted {
            Some(author) => vec![author.clone()],
            None => self.touches.iter().flat_map(|touch| touch.by.iter().cloned()).collect(),
        };
        by.sort();
        by.dedup();
        if by.is_empty() {
            by.push(Author::Outside);
        }
        by
    }

    /// Keep only the spans that meet one of `changes`: what was accepted or
    /// put back is no longer anyone's change.
    pub fn keep(&mut self, changes: &[Range<usize>]) {
        self.touches.retain(|touch| {
            changes.iter().any(|change| touch.from <= change.end && touch.to >= change.start)
        });
    }
}

#[cfg(test)]
mod tests;
