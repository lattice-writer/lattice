//! The entry's rule: while a file is being drafted or is read-only, a command
//! of the writer's never changes it; the Agent, collaborators, the disk and
//! saving an editor's own text still do.

use std::path::{Path, PathBuf};

use super::*;

const WRITERS: [Writer; 5] = [
    Writer::You,
    Writer::Agent,
    Writer::Collaborator,
    Writer::Disk,
    Writer::Kept,
];

/// A project of `paper/intro.tex` and `notes.md`.
fn project() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir(project.path().join("paper")).unwrap();
    std::fs::write(project.path().join("paper/intro.tex"), "written").unwrap();
    std::fs::write(project.path().join("notes.md"), "notes").unwrap();
    project
}

/// Every writer, against a draft or not, against each kind of read-only, for a
/// command that names the file, its folder, the project or another file, and
/// that may only add files.
#[test]
fn only_the_writers_own_commands_are_refused_and_only_where_they_reach() {
    let project = project();
    let root = project.path();
    let intro = root.join("paper/intro.tex");
    let method = root.join("paper/method.tex");
    // Each name a command may give, and whether that reaches `intro.tex` and
    // `method.tex`.
    let reaches = [
        (intro.clone(), true, false),
        (root.join("paper"), true, true),
        (root.to_path_buf(), true, true),
        (root.join("notes.md"), false, false),
    ];
    let read_only = [
        ReadOnly::No,
        ReadOnly::All,
        ReadOnly::Files(vec![intro.clone()]),
        ReadOnly::Files(vec![method.clone()]),
    ];
    for writer in WRITERS {
        for drafting in [false, true] {
            for adds in [false, true] {
                for held in &read_only {
                    for (named, reaches_intro, reaches_method) in &reaches {
                        let drafted: &[&Path] = if drafting { &[&intro] } else { &[] };
                        let answer =
                            decide(writer, drafted.iter().copied(), held, adds, root, &|file| {
                                within(file, named)
                            });
                        let case =
                            format!("{writer:?} {drafting} {adds} {held:?} {}", named.display());
                        let asks = writer == Writer::You;
                        if asks && drafting && *reaches_intro {
                            assert_eq!(answer, Err(Refusal::Drafted(intro.clone())), "{case}");
                            continue;
                        }
                        let read_only_hit = match held {
                            ReadOnly::No => false,
                            ReadOnly::All => !adds,
                            ReadOnly::Files(files) if files.contains(&intro) => *reaches_intro,
                            ReadOnly::Files(_) => *reaches_method,
                        };
                        assert_eq!(
                            matches!(answer, Err(Refusal::ReadOnly(_))),
                            asks && read_only_hit,
                            "{case}"
                        );
                        assert_eq!(answer.is_ok(), !(asks && read_only_hit), "{case}");
                    }
                }
            }
        }
    }
}

/// A drafted file's buffer takes every writer but the person writing.
#[test]
fn a_drafted_buffer_takes_only_the_other_writers() {
    for writer in WRITERS {
        assert!(buffer_open(writer, false, false), "{writer:?}");
        for held in [false, true] {
            assert_eq!(
                buffer_open(writer, true, held),
                writer != Writer::You,
                "{writer:?} {held}"
            );
        }
    }
}

/// So does the buffer of a read-only file.
#[test]
fn a_read_only_buffer_takes_only_the_other_writers() {
    for writer in WRITERS {
        assert_eq!(
            buffer_open(writer, false, true),
            writer != Writer::You,
            "{writer:?}"
        );
    }
}

/// A draft that starts after a command got its leave still stops the write.
#[test]
fn a_write_asks_again_for_the_files_it_names() {
    let project = project();
    let root = project.path();
    let intro = root.join("paper/intro.tex");
    let drafted = vec![intro.clone()];
    let nothing = |_: &Path| false;
    for target in [intro.clone(), root.join("paper"), root.to_path_buf()] {
        assert_eq!(
            first_reached(drafted.clone(), &nothing, &[&target]),
            Some(intro.clone()),
            "{}",
            target.display()
        );
    }
    let notes = root.join("notes.md");
    assert_eq!(first_reached(drafted.clone(), &nothing, &[&notes]), None);
    assert_eq!(
        first_reached(drafted, &|file| file.ends_with("intro.tex"), &[]),
        Some(intro)
    );
}

#[test]
fn a_replace_that_passes_over_drafts_is_stopped_by_one_it_does_not() {
    let project = project();
    let root = project.path();
    let intro = root.join("paper/intro.tex");
    let skipped = |names: &[&str]| -> Option<PathBuf> {
        let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        first_unskipped(vec![intro.clone()], root, &names)
    };
    assert_eq!(skipped(&["paper/intro.tex"]), None);
    assert_eq!(skipped(&["notes.md"]), Some(intro.clone()));
    assert_eq!(skipped(&[]), Some(intro.clone()));
}

/// Importing `Intro.tex` on a Mac writes into `intro.tex`. The disk under the
/// test says which it is, so the answer is read off it.
#[test]
fn another_spelling_of_a_file_is_that_file_where_the_disk_says_so() {
    let project = project();
    let root = project.path();
    let intro = root.join("paper/intro.tex");
    for other in ["paper/Intro.tex", "PAPER/intro.tex"] {
        let other = root.join(other);
        let one_file = other.exists();
        if cfg!(target_os = "macos") {
            assert!(one_file, "the macOS runner's disk ignores case");
        }
        assert_eq!(same_file(&intro, &other), one_file, "{}", other.display());
        assert_eq!(within(&intro, &other), one_file, "{}", other.display());
    }
    assert!(!same_file(&intro, &root.join("notes.md")));
    assert!(!within(&intro, &root.join("notes.md")));
}
