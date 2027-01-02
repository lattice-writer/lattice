//! The rule, from the request that every change be signed by who made it: a
//! tracked change names each party that wrote into it, and no party that
//! never wrote there.
//!
//! Sampled rather than proved: the code works on strings and vectors no prover
//! here reads, and there is no model to check it against but this one, which
//! is kept per character and per point between characters.

use std::collections::BTreeSet;

use super::*;

type Names = Option<BTreeSet<Author>>;

/// The text with who wrote each character (`cells`) and who removed text at
/// each point between them (`gaps`, one more than the cells).
#[derive(Clone)]
struct Model {
    cells: Vec<(char, Names)>,
    gaps: Vec<Names>,
}

impl Model {
    fn new(text: &str) -> Self {
        let cells: Vec<_> = text.chars().map(|ch| (ch, None)).collect();
        let gaps = vec![None; cells.len() + 1];
        Self { cells, gaps }
    }

    fn text(&self) -> String {
        self.cells.iter().map(|(ch, _)| *ch).collect()
    }

    fn byte(&self, index: usize) -> usize {
        self.cells[..index].iter().map(|(ch, _)| ch.len_utf8()).sum()
    }

    /// The stretches written into, as cell positions, each with every name in
    /// it: written characters that share a point are one stretch.
    fn stretches(&self) -> Vec<(usize, usize, BTreeSet<Author>)> {
        let mut out = Vec::new();
        let mut at = 0;
        while at <= self.cells.len() {
            if self.gaps[at].is_none() && self.cells.get(at).is_none_or(|cell| cell.1.is_none()) {
                at += 1;
                continue;
            }
            let from = at;
            let mut names: BTreeSet<Author> = self.gaps[at].iter().flatten().cloned().collect();
            while let Some((_, Some(written))) = self.cells.get(at) {
                names.extend(written.iter().cloned());
                at += 1;
                names.extend(self.gaps[at].iter().flatten().cloned());
            }
            out.push((from, at, names));
            at += 1;
        }
        out
    }

    /// Give every part of a stretch all its names.
    fn settle(&mut self) {
        for (from, to, names) in self.stretches() {
            for gap in &mut self.gaps[from..=to] {
                *gap = Some(names.clone());
            }
            for cell in &mut self.cells[from..to] {
                cell.1 = Some(names.clone());
            }
        }
    }

    fn edit(&mut self, start: usize, end: usize, insert: &str, author: Option<&Author>) {
        let count = insert.chars().count();
        let new_cells: Vec<(char, Names)>;
        let new_gaps: Vec<Names>;
        if let Some(author) = author {
            let mut names = BTreeSet::from([author.clone()]);
            for gap in &self.gaps[start..=end] {
                names.extend(gap.iter().flatten().cloned());
            }
            for cell in &self.cells[start..end] {
                names.extend(cell.1.iter().flatten().cloned());
            }
            new_cells = insert.chars().map(|ch| (ch, Some(names.clone()))).collect();
            new_gaps = vec![Some(names); count + 1];
        } else {
            // Not reviewed: what stood on either side keeps its names.
            let left = (start > 0 && self.cells[start - 1].1.is_some())
                .then(|| self.gaps[start].clone())
                .flatten();
            let right = self
                .cells
                .get(end)
                .is_some_and(|cell| cell.1.is_some())
                .then(|| self.gaps[end].clone())
                .flatten();
            new_cells = insert.chars().map(|ch| (ch, None)).collect();
            let mut gaps = vec![None; count + 1];
            gaps[0] = left;
            if let Some(right) = right {
                gaps[count].get_or_insert_with(BTreeSet::new).extend(right);
            }
            new_gaps = gaps;
        }
        self.cells.splice(start..end, new_cells);
        self.gaps.splice(start..=end, new_gaps);
        self.settle();
    }

    fn spans(&self) -> Vec<Touch> {
        self.stretches()
            .into_iter()
            .map(|(from, to, names)| Touch {
                from: self.byte(from),
                to: self.byte(to),
                by: names.into_iter().collect(),
            })
            .collect()
    }
}

/// A fixed-seed generator, so every run checks the same cases.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((self.0 >> 33) as usize) % bound.max(1)
    }
}

#[test]
fn every_span_names_who_wrote_it_and_no_one_else() {
    let authors = [
        Some(Author::You),
        Some(Author::Agent),
        Some(Author::Client("Claude Code".into())),
        Some(Author::Outside),
        // A co-author's edit, which is not reviewed.
        None,
    ];
    for seed in 0..3000u64 {
        let mut random = Random(seed + 1);
        let base: String = "One two.\n三四 five é\n".chars().take(random.below(20)).collect();
        let mut model = Model::new(&base);
        let mut earlier: Vec<Model> = Vec::new();
        let mut authorship = Authorship::new(base);
        // Each insertion is of characters no text held before, so only an
        // undo or a deletion can bring an earlier text back.
        let mut fresh = 0x5000u32;
        for step in 0..12 {
            let case = format!("seed {seed}, step {step}");
            // The writer takes an edit back, the whole earlier text at once.
            let undo = !earlier.is_empty() && random.below(8) == 0;
            let (start, end, insert, author) = if undo {
                let to = &earlier[random.below(earlier.len())];
                (0, model.cells.len(), to.text(), Some(Author::You))
            } else {
                let author = authors[random.below(authors.len())].clone();
                let start = random.below(model.cells.len() + 1);
                let end = start + random.below((model.cells.len() - start).min(5) + 1);
                let insert: String = (0..random.below(4))
                    .map(|_| {
                        fresh += 1;
                        char::from_u32(fresh).unwrap()
                    })
                    .collect();
                (start, end, insert, author)
            };
            if start == end && insert.is_empty() {
                continue;
            }
            let range = model.byte(start)..model.byte(end);
            authorship.record(&[(range, insert.clone())], author.as_ref(), undo);
            let before = model.clone();
            model.edit(start, end, &insert, author.as_ref());
            // Undoing back to an earlier text puts its names back.
            let restored = earlier.iter().rev().find(|state| state.text() == model.text());
            if let (true, Some(state)) = (undo, restored) {
                model = state.clone();
            }
            earlier.push(before);

            assert_eq!(authorship.seen, model.text(), "{case}");
            assert_eq!(authorship.touches, model.spans(), "{case}");
        }
    }
}

#[test]
fn a_change_two_parties_wrote_into_names_both() {
    let mut authorship = Authorship::new("The score is 71.\n");
    authorship.record(&[(13..15, "seventy four".into())], Some(&Author::Agent), false);
    authorship.record(&[(13..20, "eighty".into())], Some(&Author::You), false);
    assert_eq!(authorship.seen, "The score is eighty four.\n");
    assert_eq!(authorship.authors(13..24), [Author::You, Author::Agent]);
}

#[test]
fn an_undone_reject_is_signed_as_it_was() {
    let mut authorship = Authorship::new("Cats sleep.\n");
    authorship.record(&[(0..4, "Dogs".into())], Some(&Author::Agent), false);
    // Reject, which the writer's editor makes as an edit, then undo it.
    authorship.record(&[(0..4, "Cats".into())], Some(&Author::You), false);
    authorship.keep(&[]);
    authorship.record(&[(0..4, "Dogs".into())], Some(&Author::You), true);
    assert_eq!(authorship.authors(0..4), [Author::Agent]);
    // Rejected again and typed out by hand, it is the writer's.
    authorship.record(&[(0..4, "Cats".into())], Some(&Author::You), false);
    authorship.keep(&[]);
    authorship.record(&[(0..4, "Dogs".into())], Some(&Author::You), false);
    assert_eq!(authorship.authors(0..4), [Author::You]);
}

#[test]
fn text_no_one_was_seen_writing_is_from_outside_lattice() {
    let authorship = Authorship::new("Cats sleep.\n");
    assert_eq!(authorship.authors(0..4), [Author::Outside]);
}

#[test]
fn invalid_or_overlapping_edits_leave_seen_and_touches_untouched() {
    let mut authorship = Authorship::new("Hello world.\n");
    authorship.record(&[(0..5, "Hi".into())], Some(&Author::Agent), false);
    let expected_seen = authorship.seen.clone();
    let expected_touches = authorship.touches.clone();

    // First edit is valid, second overlaps it.
    authorship.record(&[(0..2, "Hey".into()), (1..4, "!".into())], Some(&Author::You), false);
    assert_eq!(authorship.seen, expected_seen);
    assert_eq!(authorship.touches, expected_touches);
    // Undo history was cleared so a subsequent undo cannot mis-attribute.
    assert!(authorship.earlier.is_empty());

    // Re-add valid undo state, then feed an out-of-bounds edit after a valid one.
    authorship.record(&[(0..2, "Yo".into())], Some(&Author::You), false);
    let seen_after = authorship.seen.clone();
    let touches_after = authorship.touches.clone();
    authorship.record(&[(0..2, "Bad".into()), (5..999, "!".into())], Some(&Author::Agent), false);
    assert_eq!(authorship.seen, seen_after);
    assert_eq!(authorship.touches, touches_after);
    assert!(authorship.earlier.is_empty());
}
