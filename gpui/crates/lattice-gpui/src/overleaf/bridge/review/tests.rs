use super::events::{back_in_place, parse_authors, point_after, touches};
use super::*;
use lattice_core::overleaf_rt::ot::{apply_ops, delete, insert};
use serde_json::json;

/// "quick " detached from "The quick brown fox" at 4, then `ops`: is it
/// back where it was?
fn back_after(ops: &[OtOp]) -> bool {
    let text = apply_ops("The brown fox", ops).expect("ops fit the text");
    let detached = Detached {
        thread_id: "t".into(),
        position: point_after(4, ops),
        text: "quick ".into(),
        restored: false,
    };
    back_in_place(&text, &detached)
}

#[test]
fn a_detached_passage_is_back_only_exactly_where_it_was() {
    // Undo, or pasting it back in place.
    assert!(back_after(&[insert(4, "quick ")]));
    // The same, after an edit before it moved everything along.
    assert!(back_after(&[insert(0, "So "), insert(7, "quick ")]));
    // An edit after it changes nothing.
    assert!(back_after(&[insert(13, "!"), insert(4, "quick ")]));
    // Pasted elsewhere, or with anything more or less, it is not back.
    assert!(!back_after(&[insert(10, "quick ")]));
    assert!(!back_after(&[insert(4, "quick")]));
    assert!(!back_after(&[insert(4, "quickly ")]));
    assert!(!back_after(&[]));
    // A deletion across its point pulls the point to where it began.
    assert!(!back_after(&[delete(2, "e br"), insert(4, "quick ")]));
    assert!(back_after(&[delete(2, "e br"), insert(2, "quick ")]));
}

#[test]
fn only_edits_at_a_detached_passage_decide_whether_it_is_back() {
    let detached = Detached {
        thread_id: "t".into(),
        position: 4,
        text: "quick ".into(),
        restored: false,
    };
    // At its point, or inside what of it is back (a diff can split it).
    assert!(touches(&insert(4, "quick "), &detached));
    assert!(touches(&insert(7, "ck "), &detached));
    assert!(touches(&insert(10, "x"), &detached));
    // Elsewhere, or no insertion at all.
    assert!(!touches(&insert(3, "quick "), &detached));
    assert!(!touches(&insert(11, "quick "), &detached));
    // A deletion from the span it is back in, but none past it.
    assert!(touches(&delete(6, "ic"), &detached));
    assert!(touches(&delete(2, "e q"), &detached));
    assert!(!touches(&delete(10, "brown "), &detached));
    assert!(!touches(&delete(0, "The "), &detached));
}

#[test]
fn a_detached_point_counts_utf16_units() {
    // "bé " detached before "c" of "a 𝛼 c", at 5: "𝛼" is two units.
    let ops = [insert(0, "𝛼"), insert(7, "bé ")];
    let text = apply_ops("a 𝛼 c", &ops).expect("ops fit the text");
    let detached = Detached {
        thread_id: "t".into(),
        position: point_after(5, &ops),
        text: "bé ".into(),
        restored: false,
    };
    assert_eq!((text.as_str(), detached.position), ("𝛼a 𝛼 bé c", 7));
    assert!(back_in_place(&text, &detached));
}

#[test]
fn suggestion_authors_parse_in_both_shapes_overleaf_uses() {
    let listed = json!([
        { "id": "u1", "first_name": "Ada", "last_name": "Lovelace" },
        { "_id": "u2", "email": "grace@example.edu" },
        { "id": "u3" },
    ]);
    let authors = parse_authors(&listed);
    assert_eq!(authors.get("u1").map(String::as_str), Some("Ada Lovelace"));
    assert_eq!(
        authors.get("u2").map(String::as_str),
        Some("grace@example.edu")
    );
    assert!(!authors.contains_key("u3"));
    let wrapped = json!({ "users": [{ "id": "u4", "first_name": "Emmy" }] });
    assert_eq!(
        parse_authors(&wrapped).get("u4").map(String::as_str),
        Some("Emmy")
    );
}
