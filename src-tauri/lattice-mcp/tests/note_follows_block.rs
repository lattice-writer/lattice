//! LATT-1117's approved rules for a note on one picture or page, on every case
//! of the documents below:
//! 1. it lands on the same block or is not found, never on other content;
//! 2. `resolve_anchor` and `resolveCommentAnchor` give one answer;
//! 3. a note on text is placed as before.
//!
//! The same cases, in the same order, run in
//! `src/editor/comments/drawn-blocks.test.ts`, and both must produce `DIGEST`
//! and `FRAGMENT_DIGEST`.

use std::{collections::HashMap, ops::Range};

use lattice_core::project::EditorComment;
use lattice_mcp::{
    drawn::{context_around, drawn_blocks},
    notes::{Utf16, anchor_of, block_reanchor},
};

const ITEMS: usize = 4;
const DIGEST: u32 = 4_194_067_415;
const FRAGMENT_DIGEST: u32 = 1_638_743_920;

#[derive(Clone, Copy, PartialEq)]
struct Item {
    id: u32,
    kind: char,
    shows: char,
    sized: bool,
    aligned: bool,
    moved: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Name {
    Resize,
    Align,
    Repath,
    Point,
    Reword,
    Move,
    Copy,
    Insert,
    Delete,
    Undo,
}

#[derive(Clone, Copy)]
struct Edit {
    name: Name,
    at: usize,
    to: usize,
}

fn is_block(kind: char) -> bool {
    matches!(kind, 'a' | 'b' | 'p')
}

// Long enough that the 32 units a note keeps end before a neighbour's name.
const FOLDER: &str = "figures/of-the-experiment/";

fn file_of(item: &Item) -> String {
    let new = if item.moved { "-new" } else { "" };
    let extension = if item.kind == 'p' { "html" } else { "png" };
    format!("{FOLDER}{}{new}.{extension}", item.shows)
}

fn written(item: &Item) -> String {
    match item.kind {
        // `moved` is a new file for a block and new words for text.
        't' if item.moved => return format!("Now, words 🙂 {}!", item.id),
        't' => return format!("Words 🙂 {}.", item.id),
        'r' if item.moved => return "Say what that picture shows now.".into(),
        'r' => return "Prompt: what is in this picture?".into(),
        'c' => return format!("```\n![x]({FOLDER}a.png)\n```"),
        _ => {}
    }
    let width = if item.sized { " width=\"300\"" } else { "" };
    let align = if item.aligned { " align=\"left\"" } else { "" };
    let file = file_of(item);
    if item.kind == 'p' {
        format!("<iframe src=\"{file}\"{width}{align}></iframe>")
    } else if item.sized || item.aligned {
        format!("<img src=\"{file}\" alt=\"x\"{width}{align}>")
    } else {
        format!("![x]({file})")
    }
}

struct Page {
    text: String,
    spans: HashMap<u32, Range<usize>>,
}

fn render(doc: &[Item]) -> Page {
    let mut page = Page { text: String::new(), spans: HashMap::new() };
    for item in doc {
        if !page.text.is_empty() {
            page.text.push_str("\n\n");
        }
        let from = page.text.len();
        page.text.push_str(&written(item));
        page.spans.insert(item.id, from..page.text.len());
    }
    page
}

fn edits(doc: &[Item]) -> Vec<Edit> {
    let edit = |name, at, to| Edit { name, at, to };
    let mut all = Vec::new();
    for (at, item) in doc.iter().enumerate() {
        if is_block(item.kind) {
            for name in [Name::Resize, Name::Align, Name::Repath, Name::Copy] {
                all.push(edit(name, at, 0));
            }
            // Point this block at the file another one shows.
            for (to, other) in doc.iter().enumerate() {
                if is_block(other.kind)
                    && (other.kind == 'p') == (item.kind == 'p')
                    && file_of(other) != file_of(item)
                {
                    all.push(edit(Name::Point, at, to));
                }
            }
        }
        if matches!(item.kind, 't' | 'r') {
            all.push(edit(Name::Reword, at, 0));
        }
        all.push(edit(Name::Delete, at, 0));
        for to in (0..doc.len()).filter(|to| *to != at) {
            all.push(edit(Name::Move, at, to));
        }
    }
    all.extend((0..=doc.len()).map(|at| edit(Name::Insert, at, 0)));
    all
}

/// `before` is the document `edit` follows, which undo goes back to; `fresh` is
/// an id no item has.
fn apply(doc: &[Item], edit: Edit, fresh: u32, before: &[Item]) -> Vec<Item> {
    let mut next = doc.to_vec();
    match edit.name {
        Name::Undo => return before.to_vec(),
        Name::Resize => next[edit.at].sized ^= true,
        Name::Align => next[edit.at].aligned ^= true,
        Name::Repath | Name::Reword => next[edit.at].moved ^= true,
        Name::Point => {
            next[edit.at].shows = doc[edit.to].shows;
            next[edit.at].moved = doc[edit.to].moved;
        }
        Name::Copy => next.insert(edit.at + 1, Item { id: fresh, ..next[edit.at] }),
        Name::Delete => {
            next.remove(edit.at);
        }
        Name::Insert => next.insert(
            edit.at,
            Item { id: fresh, kind: 't', shows: 't', sized: false, aligned: false, moved: false },
        ),
        Name::Move => {
            let item = next.remove(edit.at);
            next.insert(edit.to, item);
        }
    }
    next
}

fn note_on(text: &str, range: Range<usize>) -> EditorComment {
    let units = Utf16::new(text);
    let (prefix, suffix) = context_around(text, &range);
    serde_json::from_value(serde_json::json!({
        "id": "note", "path": "notes.md", "body": "", "authorId": "me", "authorName": "Me",
        "createdAt": "", "updatedAt": "",
        "from": units.to_units(range.start), "to": units.to_units(range.end),
        "quote": &text[range], "prefix": prefix, "suffix": suffix,
    }))
    .unwrap()
}

/// A note on words keeps what stands around it, however that is cut.
fn text_note(text: &str, range: Range<usize>) -> EditorComment {
    let mut note = note_on(text, range.clone());
    let mut units = 0;
    let mut before: Vec<char> = text[..range.start]
        .chars()
        .rev()
        .take_while(|found| {
            units += found.len_utf16();
            units <= 32
        })
        .collect();
    before.reverse();
    note.prefix = before.into_iter().collect();
    let mut units = 0;
    note.suffix = text[range.end..]
        .chars()
        .take_while(|found| {
            units += found.len_utf16();
            units <= 32
        })
        .collect();
    note
}

fn document(list: &[char]) -> Vec<Item> {
    list.iter()
        .enumerate()
        .map(|(id, &kind)| Item {
            id: id as u32,
            kind,
            shows: kind,
            sized: false,
            aligned: false,
            moved: false,
        })
        .collect()
}

fn documents() -> Vec<Vec<Item>> {
    let mut level: Vec<Vec<char>> = vec![Vec::new()];
    let mut all = Vec::new();
    for _ in 0..ITEMS {
        level = level
            .iter()
            .flat_map(|head| {
                ['t', 'a', 'b', 'p', 'c'].map(|kind| {
                    let mut list = head.clone();
                    list.push(kind);
                    list
                })
            })
            .collect();
        all.extend(level.iter().map(|list| document(list)));
    }
    // Two pictures between the same words, further apart than the bounds reach.
    for one in ['a', 'b', 'p'] {
        for two in ['a', 'b', 'p'] {
            all.push(document(&['r', one, 'r', 'r', two, 'r']));
        }
    }
    all
}

/// FNV-1a over UTF-16 units.
fn hash(seed: u32, value: &str) -> u32 {
    value.encode_utf16().fold(seed, |out, unit| (out ^ u32::from(unit)).wrapping_mul(0x0100_0193))
}

fn span_text(units: &Utf16, range: &Option<Range<usize>>) -> String {
    match range {
        Some(range) => format!("{},{};", units.to_units(range.start), units.to_units(range.end)),
        None => "-;".into(),
    }
}

/// The rules before a picture or page had any of its own.
fn previous(text: &str, note: &EditorComment) -> Option<Range<usize>> {
    let units = Utf16::new(text);
    let quote = note.quote.as_str();
    if let (Some(from), Some(to)) =
        (units.to_byte(note.from as usize), units.to_byte(note.to as usize))
        && to > from
        && text.get(from..to) == Some(quote)
    {
        return Some(from..to);
    }
    let only = |needle: &str| {
        let found: Vec<usize> = text
            .char_indices()
            .filter(|(at, _)| text[*at..].starts_with(needle))
            .map(|(at, _)| at)
            .take(2)
            .collect();
        (found.first().copied(), found.len() > 1)
    };
    if !note.prefix.is_empty() || !note.suffix.is_empty() {
        let (at, again) = only(&format!("{}{quote}{}", note.prefix, note.suffix));
        if let Some(at) = at {
            let start = at + note.prefix.len();
            return (!again).then(|| start..start + quote.len());
        }
    }
    let (at, again) = only(quote);
    at.filter(|_| !again).map(|at| at..at + quote.len())
}

#[test]
fn a_note_on_a_block_stays_on_it_or_is_unplaced() {
    let mut digest = 0x811c_9dc5;
    let mut cases = 0;
    let (mut strayed, mut lost) = (Vec::new(), Vec::new());
    for start in documents() {
        let first = render(&start);
        for noted in start.iter().filter(|item| is_block(item.kind)) {
            let span = first.spans[&noted.id].clone();
            let made = note_on(&first.text, span.clone());
            // Blocks written alike between the same words cannot be told apart.
            let distinct = first
                .spans
                .values()
                .filter(|other| {
                    let other = note_on(&first.text, (*other).clone());
                    (other.quote, other.prefix, other.suffix)
                        == (made.quote.clone(), made.prefix.clone(), made.suffix.clone())
                })
                .count()
                == 1;
            for one in edits(&start) {
                let middle = apply(&start, one, 10, &start);
                let second = render(&middle);
                let found = anchor_of(&second.text, &made);
                let mut kept = made.clone();
                let next = block_reanchor(&second.text, &made);
                let reanchored = next.is_some();
                if let Some(next) = next {
                    next.apply(&mut kept);
                }
                digest = hash(digest, &span_text(&Utf16::new(&second.text), &found));
                digest = hash(
                    digest,
                    &format!(
                        "{},{},{},{},{};",
                        kept.from, kept.to, kept.quote, kept.prefix, kept.suffix
                    ),
                );
                let mut after = edits(&middle);
                after.push(Edit { name: Name::Undo, at: 0, to: 0 });
                for two in after {
                    let last = apply(&middle, two, 11, &start);
                    let third = render(&last);
                    let landed = anchor_of(&third.text, &kept);
                    digest = hash(digest, &span_text(&Utf16::new(&third.text), &landed));
                    cases += 1;

                    let steps = [one, two];
                    let before = [&start, &middle];
                    // `stored` is the note as it was saved when that document was read.
                    for (doc, at, got, count, stored) in
                        [(&middle, &second, &found, 1, &made), (&last, &third, &landed, 2, &kept)]
                    {
                        let landed_on = got.as_ref().and_then(|got| {
                            doc.iter().find(|item| at.spans.get(&item.id) == Some(got))
                        });
                        // Another picture that stands exactly where the noted
                        // one was last saved reads as the noted one re-pathed; with the
                        // noted one still shown elsewhere, only when it was not
                        // the one beside it.
                        let own = at.spans.contains_key(&noted.id);
                        let mine = doc.iter().find(|item| item.id == noted.id);
                        let saved_again = count == 2 && reanchored;
                        let saved = if saved_again { &middle } else { &start };
                        // The block the note was saved on, which among copies need
                        // not be the noted one; past the end where there is none.
                        let saved_at = if saved_again { &second } else { &first };
                        let place = saved
                            .iter()
                            .position(|item| {
                                Utf16::new(&saved_at.text).to_units(saved_at.spans[&item.id].start)
                                    == stored.from as usize
                            })
                            .unwrap_or(saved.len() + 1);
                        let beside = landed_on.is_some_and(|landed| {
                            [place.checked_sub(1), Some(place + 1)].into_iter().flatten().any(
                                |near| {
                                    saved
                                        .get(near)
                                        .is_some_and(|item| written(item) == written(landed))
                                },
                            )
                        });
                        // Pointed at its neighbour's file while a copy of it stays,
                        // it reads as that neighbour moved into its place, and the
                        // copy takes the note.
                        let unsure = steps[..count].iter().any(|edit| edit.name == Name::Point)
                            && mine.is_some_and(|mine| {
                                [place.checked_sub(1), Some(place + 1)].into_iter().flatten().any(
                                    |near| {
                                        saved
                                            .get(near)
                                            .is_some_and(|item| written(item) == written(mine))
                                    },
                                )
                            })
                            && doc
                                .iter()
                                .any(|item| item.id != noted.id && written(item) == stored.quote);
                        // Pointing one block at another's file can leave two
                        // written alike between the same words, as no new document
                        // does.
                        let read = if saved_again { &second } else { &first };
                        let twins = read
                            .spans
                            .values()
                            .filter(|span| {
                                let other = note_on(&read.text, (*span).clone());
                                (&other.quote, &other.prefix, &other.suffix)
                                    == (&stored.quote, &stored.prefix, &stored.suffix)
                            })
                            .count()
                            > 1;
                        // The noted one gone and its neighbour copied into its place
                        // reads exactly as the noted one pointed at that neighbour's
                        // file.
                        let repointed = beside
                            && landed_on.is_some_and(|landed| {
                                let pointed: Vec<Item> = saved
                                    .iter()
                                    .map(|item| {
                                        let mut item = *item;
                                        if item.id == noted.id {
                                            (item.shows, item.moved) = (landed.shows, landed.moved);
                                        }
                                        item
                                    })
                                    .collect();
                                render(&pointed).text == at.text
                            });
                        // With the neighbour written twice, saved or now, one of the
                        // two in the noted one's place is followed by what followed
                        // that one.
                        let doubled = beside
                            && landed_on.is_some_and(|landed| {
                                [saved, doc].iter().any(|list| {
                                    list.iter()
                                        .filter(|item| written(item) == written(landed))
                                        .count()
                                        > 1
                                })
                            });
                        let replaced = (!beside || repointed || doubled)
                            && got.as_ref().is_some_and(|got| {
                                Utf16::new(&at.text).to_units(got.start) == stored.from as usize
                                    && at.text[..got.start].ends_with(&stored.prefix)
                                    && at.text[got.end..].starts_with(&stored.suffix)
                            });
                        // Copies of one picture read alike, so which of them a
                        // note is on is only asked while its own size,
                        // alignment or file changes.
                        let last = mine
                            .or_else(|| middle.iter().find(|item| item.id == noted.id))
                            .unwrap_or(noted);
                        let copy = landed_on.is_some_and(|landed| {
                            written(landed) == stored.quote
                                || written(landed) == written(last)
                                || landed.kind == noted.kind
                                || file_of(landed) == file_of(last)
                        });
                        let alone = !steps[..count].iter().any(|edit| edit.name == Name::Point)
                            && ![&start, &middle, doc].iter().any(|list| {
                                list.iter().filter(|item| item.kind == noted.kind).count() > 1
                            });
                        let in_place = steps[..count].iter().enumerate().all(|(index, edit)| {
                            matches!(
                                edit.name,
                                Name::Resize | Name::Align | Name::Repath | Name::Point
                            ) && before[index][edit.at].id == noted.id
                        });
                        // One change to the noted block's own file or look never
                        // hands the note to another.
                        if got.is_some()
                            && ((!copy && !replaced)
                                || (count == 1
                                    && in_place
                                    && distinct
                                    && !unsure
                                    && !twins
                                    && landed_on.map(|item| item.id) != Some(noted.id)))
                        {
                            strayed.push(format!("{:?} -> {:?}", first.text, at.text));
                        }
                        // Words written beside the noted block leave it where it was.
                        let held = at.spans.get(&noted.id).is_some_and(|own| {
                            Utf16::new(&at.text).to_units(own.start) == made.from as usize
                                && steps[..count].iter().all(|edit| edit.name == Name::Reword)
                                && (at.text[..own.start].ends_with(&made.prefix)
                                    || at.text[own.end..].starts_with(&made.suffix))
                        });
                        if own
                            && (alone || held || (in_place && distinct && !unsure && !twins))
                            && landed_on.map(|item| item.id) != Some(noted.id)
                        {
                            lost.push(format!("{:?} -> {:?}", first.text, at.text));
                        }
                        // The note is saved on that other picture now, and follows it.
                        if (replaced && landed_on.map(|item| item.kind) != Some(noted.kind))
                            || (unsure && landed_on.map(|item| item.id) != Some(noted.id))
                        {
                            break;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(
        (strayed.len(), lost.len()),
        (0, 0),
        "strayed {:?}, lost {:?}",
        &strayed[..strayed.len().min(5)],
        &lost[..lost.len().min(5)]
    );
    assert_eq!(digest, DIGEST, "{cases} cases");
}

#[test]
fn a_note_on_text_is_placed_as_before() {
    let mut cases = 0;
    let mut changed = Vec::new();
    for start in documents() {
        let first = render(&start);
        // One text item, and each run from one item's middle into the next.
        let mut passages = Vec::new();
        for (at, item) in start.iter().enumerate() {
            let span = first.spans[&item.id].clone();
            if matches!(item.kind, 't' | 'r') {
                passages.push(span.clone());
            }
            if let Some(next) = start.get(at + 1) {
                let next = first.spans[&next.id].clone();
                passages.push(span.start + 2..next.end - 2);
                passages.push(span.start..next.end);
            }
        }
        // A sample of a picture's source keeps its note while the words around it stand.
        for item in start.iter().filter(|item| item.kind == 'c') {
            let span = first.spans[&item.id].clone();
            let made = text_note(&first.text, span.start + 4..span.end - 4);
            let needle = format!("{}{}{}", made.prefix, made.quote, made.suffix);
            for one in edits(&start) {
                let text = render(&apply(&start, one, 10, &start)).text;
                let units = Utf16::new(&text);
                // A side shorter than 31 units had reached that end of the file.
                let here = units.to_byte(made.from as usize).filter(|from| {
                    let drawn = drawn_blocks(&text).iter().any(|block| block.range.start == *from);
                    if drawn || !text[*from..].starts_with(&made.quote) {
                        return false;
                    }
                    let (head, tail) = (&text[..*from], &text[from + made.quote.len()..]);
                    let long = |side: &str| side.encode_utf16().count() >= 31;
                    let before = if long(&made.prefix) {
                        head.ends_with(&made.prefix)
                    } else {
                        head == made.prefix
                    };
                    let after = if long(&made.suffix) {
                        tail.starts_with(&made.suffix)
                    } else {
                        tail == made.suffix
                    };
                    before || after
                });
                let stored =
                    here.and_then(|from| from.checked_sub(made.prefix.len())).or_else(|| {
                        (made.from as usize)
                            .checked_sub(made.prefix.encode_utf16().count())
                            .and_then(|at| units.to_byte(at))
                            .filter(|at| text[*at..].starts_with(&needle))
                    });
                // Every start, overlapping ones too, as `indexOf` counts them.
                let once: Vec<usize> = text
                    .char_indices()
                    .filter(|(at, _)| text[*at..].starts_with(&needle))
                    .map(|(at, _)| at)
                    .collect();
                let Some(at) = stored.or_else(|| (once.len() == 1).then(|| once[0])) else {
                    continue;
                };
                cases += 1;
                let start = at + made.prefix.len();
                if anchor_of(&text, &made) != Some(start..start + made.quote.len()) {
                    changed.push((made.quote.clone(), text));
                }
            }
        }
        for passage in passages {
            let made = text_note(&first.text, passage);
            for one in edits(&start) {
                let text = render(&apply(&start, one, 10, &start)).text;
                cases += 1;
                if anchor_of(&text, &made) != previous(&text, &made)
                    || block_reanchor(&text, &made).is_some()
                {
                    changed.push((made.quote.clone(), text));
                }
            }
        }
    }
    assert!(
        changed.is_empty(),
        "{} changed: {:?}",
        changed.len(),
        &changed[..changed.len().min(5)]
    );
    assert!(cases > 10_000);
}

// LATT-1117's approved table: a deleted picture's note is unplaced, and undo
// brings it back. The note is as the editor makes it, then as it is saved once
// the text has settled.
#[test]
fn a_note_is_unplaced_when_its_page_is_deleted_from_a_row_of_alike_ones() {
    let [one, two, three] = ["a", "b", "c"].map(|name| {
        format!("<iframe src=\"demo/experiments/{name}.html\" width=\"100%\"></iframe>")
    });
    let source = format!("{one}\n\n{two}\n\n{three}");
    let mut saved = text_note(&source, 0..one.len());
    if let Some(next) = block_reanchor(&source, &saved) {
        next.apply(&mut saved);
    }
    assert_eq!(anchor_of(&format!("{two}\n\n{three}"), &saved), None);
    assert_eq!(anchor_of(&source, &saved), Some(0..one.len()));
}

// Each new source is what the editor writes for the picture under another
// file, as `drawn-blocks.test.ts` asserts of its serializer.
#[test]
fn a_note_stays_when_the_editor_writes_its_picture_anew_under_another_file() {
    for (old, written) in [
        ("![label](<figures/loss curve.png>)", "![label](figures/new.png)"),
        ("<img src=\"a.png\" width=\"300\">", "<img src=\"b.png\" width=\"300\" />"),
        ("![figures/a.png](figures/a.png)", "![figures/a.png](figures/b.png)"),
        ("![A &amp; B](a.png 'Run')", "![A & B](b.png \"Run\")"),
        ("![*label*](a.png)", "![label](b.png)"),
        ("![$x^2$ `loss`](a.png)", "![x^2 loss](b.png)"),
    ] {
        let around = |block: &str| format!("Before.\n\n{block}\n\nAfter.");
        let made = note_on(&around(old), 9..9 + old.len());
        assert_eq!(anchor_of(&around(written), &made), Some(9..9 + written.len()), "{old}");
    }
}

#[test]
fn finds_the_same_blocks_in_every_run_of_up_to_four_pieces_of_markup() {
    // Where the two scanners could differ: nesting, escapes, code, comments, wide characters.
    let pieces = [
        "![",
        "](",
        ")",
        "(",
        "[",
        "]",
        "<img ",
        "<iframe ",
        "</iframe>",
        "src=a.png ",
        "src=\"p.html\"",
        ">",
        "/>",
        "a.png",
        " \"t\"",
        "`",
        "```\n",
        "~~~\n",
        "> ",
        "- ",
        "\\",
        "<!--",
        "-->",
        "\n",
        " ",
        "图🙂",
        "&amp;",
        "data:x,",
        "?v#h",
    ];
    let mut level = vec![String::new()];
    let mut digest = 0x811c_9dc5;
    let mut cases = 0;
    for _ in 0..4 {
        level = level
            .iter()
            .flat_map(|head| pieces.iter().map(move |piece| format!("{head}{piece}")))
            .collect();
        for text in &level {
            cases += 1;
            let units = Utf16::new(text);
            for block in drawn_blocks(text) {
                digest = hash(
                    digest,
                    &format!(
                        "{cases}:{},{},{},{};",
                        units.to_units(block.range.start),
                        units.to_units(block.range.end),
                        if block.page { "page" } else { "picture" },
                        block.file
                    ),
                );
                let mut alone = note_on(text, block.range.clone());
                (alone.from, alone.to) = (0, 0);
                (alone.prefix, alone.suffix) = ("x".into(), "y".into());
                let twice = format!("{text}\n{text}");
                digest = hash(digest, &span_text(&Utf16::new(&twice), &anchor_of(&twice, &alone)));
                digest = hash(
                    digest,
                    &span_text(&units, &anchor_of(text, &note_on(text, block.range.clone()))),
                );
            }
        }
    }
    assert_eq!((cases, digest), (732_540, FRAGMENT_DIGEST));
}
