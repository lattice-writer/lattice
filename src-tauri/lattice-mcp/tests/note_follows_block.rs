//! LATT-1117's approved rules for a note on one picture or page, on every case
//! up to the bounds below:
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
const DIGEST: u32 = 626_361_835;
const FRAGMENT_DIGEST: u32 = 1_638_743_920;

#[derive(Clone, Copy, PartialEq)]
struct Item {
    id: u32,
    kind: char,
    sized: bool,
    aligned: bool,
    moved: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Name {
    Resize,
    Align,
    Repath,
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

fn file_of(item: &Item) -> String {
    let new = if item.moved { "-new" } else { "" };
    let extension = if item.kind == 'p' { "html" } else { "png" };
    format!("{}{new}.{extension}", item.kind)
}

fn written(item: &Item) -> String {
    match item.kind {
        't' => return format!("Words 🙂 {}.", item.id),
        'c' => return "```\n![a](a.png)\n```".into(),
        _ => {}
    }
    let width = if item.sized { " width=\"300\"" } else { "" };
    let align = if item.aligned { " align=\"left\"" } else { "" };
    let (file, kind) = (file_of(item), item.kind);
    if kind == 'p' {
        format!("<iframe src=\"{file}\"{width}{align}></iframe>")
    } else if item.sized || item.aligned {
        format!("<img src=\"{file}\" alt=\"{kind}\"{width}{align}>")
    } else {
        format!("![{kind}]({file})")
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
        Name::Repath => next[edit.at].moved ^= true,
        Name::Copy => next.insert(edit.at + 1, Item { id: fresh, ..next[edit.at] }),
        Name::Delete => {
            next.remove(edit.at);
        }
        Name::Insert => next.insert(
            edit.at,
            Item { id: fresh, kind: 't', sized: false, aligned: false, moved: false },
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
        all.extend(level.iter().map(|list| {
            list.iter()
                .enumerate()
                .map(|(id, &kind)| Item {
                    id: id as u32,
                    kind,
                    sized: false,
                    aligned: false,
                    moved: false,
                })
                .collect()
        }));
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
                if let Some(next) = block_reanchor(&second.text, &made) {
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
                    for (doc, at, got, count) in
                        [(&middle, &second, &found, 1), (&last, &third, &landed, 2)]
                    {
                        let landed_on = got.as_ref().and_then(|got| {
                            doc.iter().find(|item| at.spans.get(&item.id) == Some(got))
                        });
                        // Another picture that stands exactly where a deleted
                        // one stood reads as the deleted one re-pathed.
                        let own = at.spans.contains_key(&noted.id);
                        let replaced = !own
                            && got.as_ref().is_some_and(|got| {
                                Utf16::new(&at.text).to_units(got.start) == made.from as usize
                                    && at.text[..got.start].ends_with(&made.prefix)
                                    && at.text[got.end..].starts_with(&made.suffix)
                            });
                        // Copies of one picture read alike, so which of them a
                        // note is on is only asked while its own size,
                        // alignment or file changes.
                        if got.is_some()
                            && landed_on.map(|item| item.kind) != Some(noted.kind)
                            && !replaced
                        {
                            strayed.push(format!("{:?} -> {:?}", first.text, at.text));
                        }
                        let alone = ![&start, &middle, doc].iter().any(|list| {
                            list.iter().filter(|item| item.kind == noted.kind).count() > 1
                        });
                        let in_place = steps[..count].iter().enumerate().all(|(index, edit)| {
                            matches!(edit.name, Name::Resize | Name::Align | Name::Repath)
                                && before[index][edit.at].id == noted.id
                        });
                        if own
                            && (alone || (in_place && distinct))
                            && landed_on.map(|item| item.id) != Some(noted.id)
                        {
                            lost.push(format!("{:?} -> {:?}", first.text, at.text));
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
            if item.kind == 't' {
                passages.push(span.clone());
            }
            if let Some(next) = start.get(at + 1) {
                let next = first.spans[&next.id].clone();
                passages.push(span.start + 2..next.end - 2);
                passages.push(span.start..next.end);
            }
        }
        for passage in passages {
            let made = note_on(&first.text, passage);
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
