//! The rule, from the request that every change be signed by who made it: a
//! tracked change names each party that wrote into it, and no party that
//! never wrote there.

use super::*;

/// A character of the text with whoever wrote it since the base.
#[derive(Clone)]
struct Cell {
    ch: char,
    by: Option<Author>,
}

/// A fixed-seed generator, so every run checks the same cases.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((self.0 >> 33) as usize) % bound.max(1)
    }
}

fn text(cells: &[Cell]) -> String {
    cells.iter().map(|cell| cell.ch).collect()
}

fn byte(cells: &[Cell], index: usize) -> usize {
    cells[..index].iter().map(|cell| cell.ch.len_utf8()).sum()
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
        let mut cells: Vec<Cell> = base.chars().map(|ch| Cell { ch, by: None }).collect();
        let mut authorship = Authorship::new(base);
        let mut editors: Vec<Author> = Vec::new();
        // Each insertion is of characters no text held before, so no edit
        // happens to restore an earlier text (that is undo's own test).
        let mut fresh = 0x5000u32;
        for step in 0..12 {
            let author = authors[random.below(authors.len())].clone();
            let start = random.below(cells.len() + 1);
            let end = start + random.below((cells.len() - start).min(5) + 1);
            let mut length = random.below(4);
            // The writer's own deletions can put back an earlier text too.
            if author == Some(Author::You) && length == 0 {
                length = 1;
            }
            let insert: String = (0..length)
                .map(|_| {
                    fresh += 1;
                    char::from_u32(fresh).unwrap()
                })
                .collect();
            if start == end && insert.is_empty() {
                continue;
            }
            let range = byte(&cells, start)..byte(&cells, end);
            authorship.record(&[(range.clone(), insert.clone())], author.as_ref());
            cells.splice(start..end, insert.chars().map(|ch| Cell { ch, by: author.clone() }));
            editors.extend(author.clone());
            let case = format!("seed {seed}, step {step}");

            assert_eq!(authorship.seen, text(&cells), "{case}");
            let mut last = None;
            for touch in &authorship.touches {
                assert!(touch.from <= touch.to && touch.to <= authorship.seen.len(), "{case}");
                assert!(authorship.seen.is_char_boundary(touch.from), "{case}");
                assert!(authorship.seen.is_char_boundary(touch.to), "{case}");
                assert!(last.is_none_or(|last| touch.from > last), "{case}: spans meet");
                assert!(!touch.by.is_empty(), "{case}");
                assert!(touch.by.iter().all(|name| editors.contains(name)), "{case}");
                last = Some(touch.to);
            }
            for (index, cell) in cells.iter().enumerate() {
                let from = byte(&cells, index);
                let to = from + cell.ch.len_utf8();
                let holding =
                    authorship.touches.iter().find(|touch| touch.from <= from && touch.to >= to);
                match &cell.by {
                    Some(writer) => assert!(
                        holding.is_some_and(|touch| touch.by.contains(writer)),
                        "{case}: {writer:?} is not named for {:?}",
                        cell.ch
                    ),
                    None => assert!(holding.is_none(), "{case}: {:?} was not written", cell.ch),
                }
            }
            if let Some(author) = &author {
                let at = range.start;
                assert!(
                    authorship.authors(at..at + insert.len()).contains(author),
                    "{case}: the edit just made is not signed"
                );
            }
        }
    }
}

#[test]
fn a_change_two_parties_wrote_into_names_both() {
    let mut authorship = Authorship::new("The score is 71.\n");
    authorship.record(&[(13..15, "seventy four".into())], Some(&Author::Agent));
    authorship.record(&[(13..20, "eighty".into())], Some(&Author::You));
    assert_eq!(authorship.seen, "The score is eighty four.\n");
    assert_eq!(authorship.authors(13..24), [Author::You, Author::Agent]);
}

#[test]
fn an_undone_reject_is_signed_as_it_was() {
    let mut authorship = Authorship::new("Cats sleep.\n");
    authorship.record(&[(0..4, "Dogs".into())], Some(&Author::Agent));
    // Reject, which the writer's editor makes as an edit, then undo it.
    authorship.record(&[(0..4, "Cats".into())], Some(&Author::You));
    authorship.keep(&[]);
    authorship.record(&[(0..4, "Dogs".into())], Some(&Author::You));
    assert_eq!(authorship.authors(0..4), [Author::Agent]);
}

#[test]
fn text_no_one_was_seen_writing_is_from_outside_lattice() {
    let authorship = Authorship::new("Cats sleep.\n");
    assert_eq!(authorship.authors(0..4), [Author::Outside]);
}
