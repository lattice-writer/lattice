//! What `list_annotations` answers: the project's annotations, read from its
//! `.research/annotations.json`, the file both apps keep, so a project in a
//! background tab is listed as well as the one on screen.

use std::path::{Component, Path};

use lattice_core::project::{EditorComment, read_annotations};
use serde_json::{Value, json};

use super::notes::{self, Status};
use super::tools::AnnotationFilter;

/// The project's annotations that `status` keeps, in the order the file holds
/// them, limited to `path` when one is named. Citation reasons are not
/// annotations: they take no pin and are not listed.
pub fn listing(
    root: &Path, status: AnnotationFilter, path: Option<&str>,
    intent_label: &dyn Fn(&str) -> Option<String>,
) -> Result<Value, String> {
    let all = read_annotations(root)?;
    let wanted = |comment: &&EditorComment| {
        notes::is_note(comment)
            && path.is_none_or(|path| comment.path == path)
            && match status {
                AnnotationFilter::Open => !comment.resolved,
                AnnotationFilter::Resolved => comment.resolved,
                AnnotationFilter::All => true,
            }
    };
    let notes: Vec<Value> = all
        .annotations
        .iter()
        .filter(wanted)
        .map(|comment| entry(root, comment, intent_label))
        .collect();
    Ok(json!({ "count": notes.len(), "annotations": notes }))
}

pub(crate) fn state(status: Status) -> &'static str {
    status.key()
}

fn entry(
    root: &Path, comment: &EditorComment, intent_label: &dyn Fn(&str) -> Option<String>,
) -> Value {
    let passage = passage_of(root, comment);
    let mut value = json!({
        "id": comment.id,
        "number": comment.number,
        "path": comment.path,
        "line": passage.as_ref().map(|passage| passage.line),
        "quote": passage.and_then(|passage| passage.quote).unwrap_or_else(|| comment.quote.clone()),
        "note": notes::note_text(comment, intent_label),
        "intent": comment.intent,
        "status": state(Status::of(comment)),
        "resolved": comment.resolved,
        "author": comment.author_name,
        "createdAt": comment.created_at,
        "replies": comment.replies.iter().map(|reply| json!({
            "author": reply.author_name,
            "body": reply.body,
            "createdAt": reply.created_at,
        })).collect::<Vec<_>>(),
    });
    if let Some(pdf) = &comment.pdf {
        value["pdfPage"] = json!(pdf.page);
    }
    if let Some(revision) = &comment.revision {
        if revision.state == "requested" {
            value["requestedOf"] = json!(revision.agent);
            value["requestedAt"] = json!(revision.at);
        }
        let mut proposal = json!({
            "round": revision.round,
            "state": revision.state,
            "text": revision.text,
            "reason": revision.reason,
            "question": revision.question,
            "answer": revision.answer,
        });
        // `agent` names the program a request went to (`requestedOf`) until
        // that program proposes or asks; after that, the program that did.
        // Null is the in-app Agent's, so a program can tell its own proposal,
        // another program's and the Agent's apart.
        if revision.state != "requested" {
            proposal["program"] = json!(revision.agent);
        }
        value["proposal"] = proposal;
    }
    value
}

struct Passage {
    /// 1-based.
    line: usize,
    /// The block as it is written now, for a note on a picture or page whose
    /// source changed since the note was last stored.
    quote: Option<String>,
}

/// Where the annotation's passage is now, found again by its quote and context
/// the way the editor places its pin; `None` when the file is gone, the
/// passage is, or the stored path leaves the project.
fn passage_of(root: &Path, comment: &EditorComment) -> Option<Passage> {
    let relative = Path::new(&comment.path);
    if relative.components().any(|part| !matches!(part, Component::Normal(_))) {
        return None;
    }
    let text = std::fs::read_to_string(root.join(relative)).ok()?;
    let start = notes::anchor_of(&text, comment)?.start;
    Some(Passage {
        line: text[..start].bytes().filter(|byte| *byte == b'\n').count() + 1,
        quote: notes::block_reanchor(&text, comment).map(|next| next.quote),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comment(id: &str, number: u32, path: &str, quote: &str, from: u32, resolved: bool) -> Value {
        json!({
            "id": id, "number": number, "path": path,
            "from": from, "to": from + quote.len() as u32,
            "quote": quote, "prefix": "", "suffix": "", "body": format!("note {number}"),
            "authorId": "a", "authorName": "Ada", "resolved": resolved,
            "replies": [{ "id": "r", "authorId": "b", "authorName": "Bo", "body": "ok", "createdAt": "t" }],
            "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z",
        })
    }

    fn project() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("main.tex"), "one\ntwo\nthree words here\n").unwrap();
        std::fs::create_dir_all(dir.path().join(".research")).unwrap();
        let mut reason = comment("c3", 3, "main.tex", "one", 0, false);
        reason["citation"] = json!({ "key": "k", "role": "method" });
        std::fs::write(
            dir.path().join(".research/annotations.json"),
            json!({ "schemaVersion": 2, "annotations": [
                comment("c1", 1, "main.tex", "three words", 8, false),
                comment("c2", 2, "other.tex", "gone", 0, true),
                reason,
            ], "rounds": [] })
            .to_string(),
        )
        .unwrap();
        dir
    }

    #[test]
    fn open_annotations_carry_the_line_their_passage_is_on_and_their_replies() {
        let dir = project();
        let listed = listing(dir.path(), AnnotationFilter::Open, None, &|_| None).unwrap();
        assert_eq!(listed["count"], 1);
        let note = &listed["annotations"][0];
        assert_eq!((note["id"].clone(), note["line"].clone()), (json!("c1"), json!(3)));
        assert_eq!(note["status"], "open");
        assert_eq!(note["replies"][0]["author"], "Bo");
    }

    // LATT-1117: programs outside the editor read a picture's current path.
    #[test]
    fn a_note_on_a_picture_quotes_it_as_the_file_writes_it_now() {
        let dir = project();
        std::fs::write(dir.path().join("notes.md"), "# Runs\n\n![Loss](figures/loss-v2.svg)\n")
            .unwrap();
        let mut note = comment("c1", 1, "notes.md", "![Loss](loss.svg)", 8, false);
        note["prefix"] = json!("# Runs\n\n");
        note["suffix"] = json!("\n");
        std::fs::write(
            dir.path().join(".research/annotations.json"),
            json!({ "schemaVersion": 2, "annotations": [note], "rounds": [] }).to_string(),
        )
        .unwrap();
        let listed = listing(dir.path(), AnnotationFilter::Open, None, &|_| None).unwrap();
        let note = &listed["annotations"][0];
        assert_eq!(
            (note["quote"].clone(), note["line"].clone()),
            (json!("![Loss](figures/loss-v2.svg)"), json!(3))
        );
    }

    #[test]
    fn the_filter_and_path_narrow_the_list_and_citation_reasons_are_never_listed() {
        let dir = project();
        let resolved = listing(dir.path(), AnnotationFilter::Resolved, None, &|_| None).unwrap();
        assert_eq!(resolved["annotations"][0]["id"], "c2");
        assert_eq!(resolved["annotations"][0]["line"], Value::Null);
        assert_eq!(
            listing(dir.path(), AnnotationFilter::All, None, &|_| None).unwrap()["count"],
            2
        );
        assert_eq!(
            listing(dir.path(), AnnotationFilter::All, Some("other.tex"), &|_| None).unwrap()["count"],
            1
        );
    }

    // LATT-664: a connected program can tell who made a proposal or asked a
    // question waiting on a note: itself, another program, or the in-app Agent.
    #[test]
    fn a_proposal_or_question_names_the_program_that_made_it() {
        let dir = project();
        let revised = |id: &str, number: u32, revision: Value| {
            let mut note = comment(id, number, "main.tex", "three words", 8, false);
            note["revision"] = revision;
            note
        };
        std::fs::write(
            dir.path().join(".research/annotations.json"),
            json!({ "schemaVersion": 2, "rounds": [], "annotations": [
                revised("by-program", 1, json!({
                    "round": 4, "state": "proposed", "original": "three words",
                    "text": "three short words", "reason": "Tighter.", "agent": "claude-code",
                    "at": "2026-12-15T18:00:00.000Z",
                })),
                revised("by-agent", 2, json!({ "round": 4, "state": "asked", "question": "Which words?" })),
                revised("sent", 3, json!({
                    "round": 0, "state": "requested", "agent": "codex",
                    "at": "2026-12-15T18:01:00.000Z",
                })),
            ] })
            .to_string(),
        )
        .unwrap();

        let listed = listing(dir.path(), AnnotationFilter::Open, None, &|_| None).unwrap();
        let notes = &listed["annotations"];
        assert_eq!(notes[0]["proposal"]["program"], "claude-code");
        assert_eq!(notes[0]["proposal"]["reason"], "Tighter.");
        assert_eq!(notes[1]["proposal"].get("program"), Some(&Value::Null));
        // A request names the program it went to, which has made nothing yet.
        assert_eq!(notes[2]["requestedOf"], "codex");
        assert_eq!(notes[2]["proposal"].get("program"), None);
    }

    #[test]
    fn a_project_without_annotations_lists_none() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            listing(dir.path(), AnnotationFilter::All, None, &|_| None).unwrap()["count"],
            0
        );
    }
}
