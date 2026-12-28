//! The writer's own typing while only others' changes wait for review: what
//! of it joins the base, and what stays inside a waiting change.

use super::{Edit, Hunk, apply, edits_between, hunks, is_space, is_word, shared};
use std::ops::Range;

/// The writer's latest run of typing inside a waiting change, in the text last
/// seen.
#[derive(Clone, Debug)]
pub struct TypingRun {
    /// The text `range` is measured in. A version restored or switched to
    /// leaves the run of another text, whose offsets mean nothing and can fall
    /// inside a character.
    seen: String,
    range: Range<usize>,
    /// The run has taken the change over, so whatever is typed against it
    /// stays with it, wherever a later diff places the change.
    took_over: bool,
}

impl TypingRun {
    /// Only spaces, if anything, between the run and `other`.
    fn meets(&self, seen: &str, other: Range<usize>) -> bool {
        let spaces = |from: usize, to: usize| from >= to || seen[from..to].chars().all(is_space);
        spaces(self.range.end, other.start) && spaces(other.end, self.range.start)
    }

    /// The run after an edit from `seen` to `text` that is not part of it:
    /// one elsewhere moves it, one against it ends it.
    pub fn follow(self, seen: &str, text: &str) -> Option<Self> {
        self.after(seen, text, &edits_between(seen, text))
    }

    /// `follow`, by the edits already worked out from the two texts.
    fn after(mut self, seen: &str, text: &str, edits: &[Edit]) -> Option<Self> {
        if self.seen != seen {
            return None;
        }
        let (mut added, mut gone) = (0, 0);
        for edit in edits {
            if edit.range.start <= self.range.end && edit.range.end >= self.range.start {
                return None;
            }
            if edit.range.end < self.range.start {
                added += edit.insert.len();
                gone += edit.range.len();
            }
        }
        self.range = self.range.start + added - gone..self.range.end + added - gone;
        self.seen = text.to_string();
        Some(self)
    }
}

/// The edits from `seen` to `text` when only the two texts tell them, as after
/// a Visual page's edit. A diff puts a comma typed at the end of a run after
/// the equal one that follows, where it would no longer meet the run, so an
/// insertion goes back to `run_end` when it is exactly the text it would pass,
/// and to the end of the keystroke's edit before it when it ends with it. A
/// looser rule for the run would take in a clause put in past the comma. A
/// character equal to the one a waiting change starts with is likewise placed
/// inside the change, so what no run meets and reads the same at its start
/// goes there.
fn guessed_edits(run: Option<&TypingRun>, waiting: &[Hunk], seen: &str, text: &str) -> Vec<Edit> {
    let run_end = run.map(|run| run.range.end);
    let mut edits: Vec<Edit> = Vec::new();
    for edit in edits_between(seen, text) {
        let at = edit.range.start;
        let before = edits.last().map(|last| last.range.end);
        let free = before.unwrap_or(0);
        let moved = [(before, false), (run_end, true)]
            .into_iter()
            .find_map(|(stop, whole)| {
                let stop =
                    stop.filter(|&stop| edit.range.is_empty() && free <= stop && stop < at)?;
                let gap = seen.get(stop..at)?;
                let fits = if whole {
                    edit.insert == gap
                } else {
                    edit.insert.ends_with(gap)
                };
                fits.then_some((stop, gap))
            });
        let Some((stop, gap)) = moved else {
            edits.push(edit);
            continue;
        };
        let insert = format!("{gap}{}", &edit.insert[..edit.insert.len() - gap.len()]);
        match edits.last_mut() {
            Some(last) if last.range.end == stop => last.insert.push_str(&insert),
            _ => edits.push(Edit {
                range: stop..stop,
                insert,
            }),
        }
    }
    for index in 0..edits.len() {
        let edit = &edits[index];
        // A word diff can give a typed letter as the whole word replaced.
        let (head, tail) = kept_ends(seen, edit);
        if head + tail < edit.range.len() {
            continue;
        }
        let at = edit.range.start + head;
        let added = &edit.insert[head..edit.insert.len() - tail];
        if added.is_empty() || run.is_some_and(|run| run.meets(seen, at..at)) {
            continue;
        }
        let front = waiting
            .iter()
            .filter(|hunk| hunk.from < hunk.to && hunk.from <= at && at <= hunk.to)
            .find_map(|hunk| {
                let gap = &seen[hunk.from..at];
                let both = format!("{gap}{added}");
                let free = index
                    .checked_sub(1)
                    .is_none_or(|before| edits[before].range.end < hunk.from);
                (free && both.ends_with(gap)).then(|| Edit {
                    range: hunk.from..hunk.from,
                    insert: both[..added.len()].to_string(),
                })
            });
        if let Some(front) = front {
            edits[index] = front;
        }
    }
    edits
}

/// Whether `made` turns `seen` into `text`.
fn gives(seen: &str, made: &[Edit], text: &str) -> bool {
    let (mut at, mut rest) = (0, text);
    for edit in made {
        let Some(after) = seen
            .get(at..edit.range.start)
            .and_then(|kept| rest.strip_prefix(kept))
            .and_then(|after| after.strip_prefix(edit.insert.as_str()))
        else {
            return false;
        };
        (at, rest) = (edit.range.end, after);
    }
    seen.get(at..) == Some(rest)
}

/// The buffer's edits, none of them counted as inside a change or a run it only
/// carries along: Format document, its undo and a paragraph pasted again are
/// each one edit from the first difference to the last. `None` where such an
/// edit also spans lines beyond them and keeps at least half of what it
/// replaces, which only the two texts tell apart. Where most of it goes, as when
/// other lines are pasted over these, the texts would pair unrelated words.
fn narrowed(
    made: Vec<Edit>,
    seen: &str,
    text: &str,
    waiting: &[Hunk],
    run: Option<&TypingRun>,
) -> Option<Vec<Edit>> {
    let mut edits = Vec::with_capacity(made.len());
    for mut edit in made {
        let held: Vec<Range<usize>> = waiting
            .iter()
            .map(|hunk| hunk.from..hunk.to)
            .chain(run.map(|run| run.range.clone()))
            .filter(|range| edit.range.start < range.end && edit.range.end > range.start)
            .collect();
        if !held.is_empty() {
            let (head, tail) = kept_ends(seen, &edit);
            let cut = edit.range.start + head..edit.range.end - tail;
            // Where words were only removed the range is empty, and an edit
            // that stops there does not reach across them.
            let clear = |r: &Range<usize>| {
                if r.is_empty() {
                    cut.end <= r.start || cut.start >= r.end
                } else {
                    cut.end < r.start || cut.start > r.end
                }
            };
            if held.iter().all(clear) {
                edit.insert = edit.insert[head..edit.insert.len() - tail].to_string();
                edit.range = cut;
            } else if seen[cut.clone()].contains('\n')
                && held.iter().any(|r| cut.start < r.start || cut.end > r.end)
                && 2 * guessed_edits(run, waiting, seen, text)
                    .iter()
                    .map(|guess| guess.range.len())
                    .sum::<usize>()
                    <= cut.len()
            {
                return None;
            }
        }
        if !edit.range.is_empty() || !edit.insert.is_empty() {
            edits.push(edit);
        }
    }
    Some(edits)
}

/// Whether `after` put next to `before` reads as one word.
fn one_word(before: &str, after: &str) -> bool {
    before.chars().next_back().is_some_and(is_word) && after.chars().next().is_some_and(is_word)
}

/// The base after the writer's own change from `seen` to `text`: what they did
/// beside the waiting changes becomes part of it. What replaces text inside a
/// waiting change leaves the base there as it was, so rejecting it still
/// writes the original; so does the rest of a `run` of typing that took the
/// change over. What they type where text was only removed joins the base, and
/// when the removed text then stands beside itself again there, the removal is
/// over. Also whether anything stayed inside a change, and the run now.
/// `made` are the edits the source's buffer made, where it made them.
pub fn base_beside(
    base: &str,
    seen: &str,
    text: &str,
    made: Option<Vec<Edit>>,
    run: Option<TypingRun>,
) -> (String, bool, Option<TypingRun>) {
    if text == base {
        return (base.to_string(), true, None);
    }
    let waiting = hunks(base, seen);
    // A run no change stands against any more is over.
    let run = run.filter(|run| {
        run.seen == seen
            && waiting
                .iter()
                .any(|hunk| run.meets(seen, hunk.from..hunk.to))
    });
    let within = |edit: &Edit, hunk: &Hunk| {
        let Range { start, end } = edit.range;
        let theirs = run
            .as_ref()
            .is_some_and(|run| run.range.start <= hunk.from && hunk.to <= run.range.end);
        // The buffer tells a letter added to a changed word, or the space
        // beside it taken out, as an edit next to the change, where two texts
        // show the word replaced. In front counts too: a first letter taken
        // into the base makes one word of the two, and what is typed next
        // would leave that letter there. Where text was only removed, a
        // deletion can join two words the base has apart.
        let (before, after) = (&seen[..start], &seen[end..]);
        let insert = edit.insert.as_str();
        let lengthens = start == hunk.to
            && one_word(before, if insert.is_empty() { after } else { insert })
            || end == hunk.from && one_word(if insert.is_empty() { before } else { insert }, after);
        ((hunk.from < hunk.to || insert.is_empty()) && lengthens)
            || (hunk.from < hunk.to && start < hunk.to && end > hunk.from)
            // Taking out what stands on both sides of removed words must not
            // settle their removal.
            || (hunk.from == hunk.to && start < hunk.from && hunk.from < end)
            || (theirs && hunk.base_from < hunk.base_to && start <= hunk.to && end >= hunk.from)
    };
    // The buffer's own edits say what two texts can only guess: which of the
    // punctuation a paste shares with its neighbours it replaced.
    let edits = made
        .filter(|made| gives(seen, made, text))
        .and_then(|made| narrowed(made, seen, text, &waiting, run.as_ref()))
        .unwrap_or_else(|| guessed_edits(run.as_ref(), &waiting, seen, text));
    // Unlike a co-author's, text typed where a change starts stays before
    // what the base has there.
    let to_base = |at: usize, passed: &dyn Fn(usize) -> bool| {
        waiting
            .iter()
            .take_while(|hunk| passed(hunk.to))
            .last()
            .map_or(at, |hunk| hunk.base_to + at - hunk.to)
    };
    let mut inside = false;
    let mut mapped = Vec::new();
    for edit in &edits {
        let continued = run
            .as_ref()
            .is_some_and(|run| run.took_over && run.meets(seen, edit.range.clone()));
        if continued || waiting.iter().any(|hunk| within(edit, hunk)) {
            inside = true;
            continue;
        }
        let Range { start, end } = edit.range;
        // A letter that starts the word after a removal goes behind the
        // removed words, not before them.
        let removed_here = end == start
            && !one_word(&edit.insert, &seen[end..])
            && waiting
                .iter()
                .any(|hunk| hunk.from == start && hunk.to == start);
        let from = to_base(start, &|to| to < start || to == start && !removed_here);
        let to = if end == start {
            from
        } else {
            to_base(end, &|to| to < end).max(from)
        };
        mapped.push(Edit {
            range: from..to,
            insert: edit.insert.clone(),
        });
    }
    let based = without_undone_removal(apply(base, &mapped), &edits, text);
    if !inside {
        let run = run.and_then(|run| run.after(seen, text, &edits));
        return (based, false, run);
    }
    let met = run.filter(|run| edits.iter().any(|edit| run.meets(seen, edit.range.clone())));
    let typed = typed_span(met.as_ref().map(|run| run.range.clone()), seen, &edits);
    let mut run = typed.map(|mut range| {
        let mut took_over = false;
        if let Some(met) = &met {
            range.start = range.start.min(met.range.start);
            took_over = met.took_over;
        }
        // It took some of a change's new text out.
        took_over = took_over
            || edits.iter().any(|edit| {
                let (head, tail) = kept_ends(seen, edit);
                let cut = edit.range.start + head..edit.range.end - tail;
                head + tail < edit.range.len()
                    && waiting.iter().any(|hunk| {
                        hunk.base_from < hunk.base_to && cut.start < hunk.to && cut.end > hunk.from
                    })
            });
        TypingRun {
            seen: text.to_string(),
            range,
            took_over,
        }
    });
    // A step of several edits spans the Agent's words between them, which must
    // not be taken out of the text as the writer's.
    if edits.len() == 1
        && let Some(based) = run
            .as_ref()
            .and_then(|run| typed_before_a_change(&based, text, run))
    {
        return (based, false, None);
    }
    // A run that covers all of a change's new text has taken it over. Asked
    // only now: punctuation a typed sentence shares with the original splits
    // the comparison, and for a moment it covers a change it merely precedes.
    if let Some(run) = &mut run {
        let covers = |hunk: &Hunk| {
            hunk.base_from < hunk.base_to
                && run.range.start <= hunk.from
                && hunk.to <= run.range.end
        };
        run.took_over = run.took_over || hunks(&based, text).iter().any(covers);
    }
    (
        based,
        true,
        run.filter(|run| run.took_over || edits.len() == 1),
    )
}

/// The base with what the writer typed straight before a waiting change, such
/// as a sentence before the Agent's: once the typing no longer ends inside a
/// word, a change that starts where it stood without it shows it was never
/// part of that change.
fn typed_before_a_change(base: &str, text: &str, run: &TypingRun) -> Option<String> {
    let Range { start, end } = run.range;
    let typed = &text[start..end];
    if run.took_over || typed.chars().next_back().is_none_or(is_word) {
        return None;
    }
    let rest = format!("{}{}", &text[..start], &text[end..]);
    let hunk = hunks(base, &rest)
        .into_iter()
        .find(|hunk| hunk.from == start && hunk.from < hunk.to)?;
    Some(apply(
        base,
        &[Edit {
            range: hunk.base_from..hunk.base_from,
            insert: typed.to_string(),
        }],
    ))
}

/// The bytes at the start and, past those, at the end of what `edit` replaces
/// in `seen` that its new text keeps.
fn kept_ends(seen: &str, edit: &Edit) -> (usize, usize) {
    let gone = &seen[edit.range.clone()];
    let head = shared(gone.chars(), edit.insert.chars());
    let rest = gone[head..].chars().rev();
    (head, shared(rest, edit.insert[head..].chars().rev()))
}

/// Where the writer's typing stands after `made` changed `seen`; `typed` is
/// where it stood in `seen`. Text that only grew a word counts from what was added, so the rest of the word stays whoever's it was.
fn typed_span(typed: Option<Range<usize>>, seen: &str, made: &[Edit]) -> Option<Range<usize>> {
    let edits: Vec<Edit> = made
        .iter()
        .cloned()
        .map(|mut edit| {
            let (head, tail) = kept_ends(seen, &edit);
            if head + tail == edit.range.len() {
                let at = edit.range.start + head;
                edit.range = at..at;
                edit.insert = edit.insert[head..edit.insert.len() - tail].to_string();
            }
            edit
        })
        .collect();
    let (Some(first), Some(last)) = (edits.first(), edits.last()) else {
        return typed;
    };
    let (mut from, mut to) = (first.range.start, last.range.end);
    let joins = |typed: &Range<usize>| {
        edits
            .iter()
            .any(|edit| edit.range.start <= typed.end && edit.range.end >= typed.start)
    };
    if let Some(typed) = typed.filter(joins) {
        (from, to) = (from.min(typed.start), to.max(typed.end));
    }
    let added: usize = edits.iter().map(|edit| edit.insert.len()).sum();
    let gone: usize = edits.iter().map(|edit| edit.range.len()).sum();
    Some(from..to + added - gone)
}

/// `base` without a removal that `edits`, which gave `text`, put back: what it
/// still has as removed stands beside itself again where one of them was.
fn without_undone_removal(base: String, edits: &[Edit], text: &str) -> String {
    let mut typed = Vec::with_capacity(edits.len());
    let (mut added, mut gone) = (0, 0);
    for edit in edits {
        let from = edit.range.start + added - gone;
        typed.push(from..from + edit.insert.len());
        added += edit.insert.len();
        gone += edit.range.len();
    }
    let over = hunks(&base, text).into_iter().find(|hunk| {
        if hunk.from != hunk.to {
            return false;
        }
        let removed = hunk.removed(&base);
        let (at, length) = (hunk.from, removed.len());
        let meets = |from: usize, to: usize| {
            typed
                .iter()
                .any(|range| range.start < to && range.end > from)
        };
        base[..hunk.base_from].ends_with(removed) && meets(at.saturating_sub(length), at)
            || base[hunk.base_to..].starts_with(removed) && meets(at, at + length)
    });
    match over {
        Some(hunk) => apply(
            &base,
            &[Edit {
                range: hunk.base_from..hunk.base_to,
                insert: String::new(),
            }],
        ),
        None => base,
    }
}
