// Lattice's test of the merge it adds to quiet.md's board model.

//! An outside change to a `.excalidraw` file merged into the open board
//! (`Board::reconcile`).

use lattice_board_core::board::new_element::{ElementOpts, new_element};
use lattice_board_core::board::types::{Element, ElementType};
use lattice_board_core::whiteboard::Board;

fn rect(id: &str, x: f64, version: i64, index: &str) -> Element {
    let mut e = new_element(
        ElementType::Rectangle,
        ElementOpts {
            x,
            ..Default::default()
        },
    );
    e.id = id.into();
    e.version = version;
    e.version_nonce = 1;
    e.index = Some(index.into());
    e
}

fn board(elements: Vec<Element>) -> Board {
    Board {
        elements,
        ..Default::default()
    }
}

fn ids(v: &[Element]) -> Vec<(&str, f64)> {
    v.iter()
        .filter(|e| !e.is_deleted)
        .map(|e| (e.id.as_str(), e.x))
        .collect()
}

#[test]
fn the_later_version_of_each_element_wins() {
    let base = board(vec![rect("a", 0., 1, "a0"), rect("b", 0., 1, "a1")]);
    let local = vec![rect("a", 10., 2, "a0"), rect("b", 0., 1, "a1")];
    let mut remote = board(vec![rect("a", 0., 1, "a0"), rect("b", 20., 2, "a1")]);
    assert_eq!(
        ids(&Board::reconcile(&local, &base, &mut remote)),
        [("a", 10.), ("b", 20.)]
    );
}

#[test]
fn deletions_outside_apply_and_local_additions_stay() {
    let base = board(vec![rect("a", 0., 1, "a0"), rect("b", 0., 1, "a1")]);
    let local = vec![
        rect("a", 0., 1, "a0"),
        rect("b", 0., 1, "a1"),
        rect("c", 5., 1, "a2"),
    ];
    let mut remote = board(vec![rect("a", 0., 1, "a0"), rect("d", 7., 1, "a3")]);
    assert_eq!(
        ids(&Board::reconcile(&local, &base, &mut remote)),
        [("a", 0.), ("c", 5.), ("d", 7.)]
    );
}

#[test]
fn an_element_changed_here_survives_its_deletion_outside() {
    let base = board(vec![rect("a", 0., 1, "a0")]);
    let local = vec![rect("a", 3., 2, "a0")];
    assert_eq!(
        ids(&Board::reconcile(&local, &base, &mut board(vec![]))),
        [("a", 3.)]
    );
}

/// What a program that rewrites the JSON leaves: a new value under the
/// same `version` and `versionNonce`.
#[test]
fn an_edit_outside_without_a_new_version_replaces_an_untouched_element() {
    let base = board(vec![rect("a", 0., 1, "a0")]);
    let local = base.elements.clone();
    let mut remote = board(vec![rect("a", 20., 1, "a0")]);
    let next = Board::reconcile(&local, &base, &mut remote);
    assert_eq!(ids(&next), [("a", 20.)]);
    assert!(next[0].version > 1, "caches and undo key on the version");

    // the same program edits it again, still writing version 1
    let base = remote;
    let mut remote = board(vec![rect("a", 30., 1, "a0")]);
    let again = Board::reconcile(&next, &base, &mut remote);
    assert_eq!(ids(&again), [("a", 30.)]);
    assert!(again[0].version > next[0].version);
}

#[test]
fn an_older_version_outside_replaces_an_untouched_element() {
    let base = board(vec![rect("a", 10., 5, "a0")]);
    let mut remote = board(vec![rect("a", 0., 2, "a0")]);
    let next = Board::reconcile(&base.elements, &base, &mut remote);
    assert_eq!(ids(&next), [("a", 0.)]);
    assert!(next[0].version > 5);
}

#[test]
fn unsaved_and_outside_changes_to_different_elements_both_stay() {
    let base = board(vec![rect("a", 0., 1, "a0"), rect("b", 0., 1, "a1")]);
    let local = vec![rect("a", 10., 2, "a0"), rect("b", 0., 1, "a1")];
    let mut remote = board(vec![rect("a", 0., 1, "a0"), rect("b", 20., 1, "a1")]);
    assert_eq!(
        ids(&Board::reconcile(&local, &base, &mut remote)),
        [("a", 10.), ("b", 20.)]
    );
}

#[test]
fn an_element_restored_outside_after_a_saved_deletion_shows() {
    let base = board(vec![]);
    let mut deleted = rect("a", 0., 2, "a0");
    deleted.is_deleted = true;
    let mut remote = board(vec![rect("a", 0., 1, "a0")]);
    assert_eq!(
        ids(&Board::reconcile(&[deleted], &base, &mut remote)),
        [("a", 0.)]
    );
}

#[test]
fn words_rewritten_outside_are_what_the_text_editor_opens() {
    let file = |words: &str| {
        Board::from_file(&format!(
            r#"{{"type":"excalidraw","elements":[{{"type":"text","id":"t","x":0,"y":0,"width":90,"height":25,"text":"{words}","originalText":"Old title"}}]}}"#
        ))
        .expect("a board")
    };
    let base = file("Old title");
    let mut remote = file("New title");
    let next = Board::reconcile(&base.elements, &base, &mut remote);
    let text = next[0].text().expect("a text element");
    assert_eq!(
        (text.text.as_str(), text.original_text.as_str()),
        ("New title", "New title")
    );
}
