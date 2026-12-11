//! Intent: LATT-282 agent-fallback, protection "review". After an unsandboxed
//! turn every `.bib` holds its starting content plus Lattice's own writes;
//! whatever else the agent did is put back and held until the writer settles
//! it.

use super::*;
use crate::papers::{commit_merged, HistoryMode};
use crate::test_support::TempDir;

const A: &str = "@article{a,\n  title = {Original A},\n}\n";
const B: &str = "@book{b,\n  title = {Original B},\n}\n";
const FORGED: &str = "@misc{forged,}\n";
const CITED: &str = "@misc{cited,}\n";

struct Fixture {
    root: TempDir,
    data: TempDir,
}

impl Fixture {
    fn new() -> Self {
        let root = TempDir::new("bib-turn-root");
        root.write("main.tex", "\\bibliography{refs}");
        root.write("refs.bib", A);
        root.write("sub/more.bib", B);
        // Opening a folder writes its manifest (`project::open`), and
        // the bibliography actions read it, so every project here has one.
        let mut manifest = crate::project::default_manifest("fixture");
        manifest.primary_bibliography = "refs.bib".into();
        crate::project::write_manifest(&root, &manifest).unwrap();
        Self { root, data: TempDir::new("bib-turn-data") }
    }

    fn begin(&self) {
        begin(&self.data, &self.root).unwrap();
    }

    fn end(&self) -> Vec<HeldChange> {
        end(&self.data, &self.root).unwrap()
    }

    fn read(&self, relative: &str) -> Option<String> {
        fs::read_to_string(self.root.join(relative)).ok()
    }

    /// The agent's own route to disk, which Lattice does not see.
    fn agent(&self, relative: &str, text: &str) {
        self.root.write(relative, text);
    }

    fn project(&self) -> ProjectDir {
        ProjectDir::open(&self.root).unwrap()
    }

    /// The agent's typed Cite tool: read, splice, write.
    fn cite(&self, relative: &str, entry: &str) {
        let merge = |before: &str| Ok((format!("{before}{entry}"), "key".to_string(), false));
        commit_merged(&self.root, relative, HistoryMode::Defer, &merge).unwrap();
    }

    /// The process died: its memory is gone, its journal is not.
    fn crash(&self) {
        let root = self.root.canonicalize().unwrap();
        assert!(turns().remove(&root).is_some());
        ACTIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

fn texts(held: &[HeldChange]) -> Vec<(&str, Option<&str>, Option<&str>)> {
    let mut texts: Vec<_> = (held.iter())
        .map(|change| (change.path.as_str(), change.baseline.as_deref(), change.agent.as_deref()))
        .collect();
    texts.sort();
    texts
}

#[test]
fn a_direct_write_creation_and_deletion_are_put_back_and_held_until_resolved() {
    let project = Fixture::new();
    project.begin();
    project.agent("refs.bib", FORGED);
    fs::remove_file(project.root.join("sub/more.bib")).unwrap();
    project.agent("new.bib", CITED);
    // Not a bibliography, and a hidden folder's copy is Lattice's own.
    project.agent("notes.txt", "kept");
    project.agent(".research/base/refs.bib", "sync copy");

    let held = project.end();

    assert_eq!(project.read("refs.bib").as_deref(), Some(A));
    assert_eq!(project.read("sub/more.bib").as_deref(), Some(B));
    assert_eq!(project.read("new.bib"), None);
    assert_eq!(project.read("notes.txt").as_deref(), Some("kept"));
    assert_eq!(project.read(".research/base/refs.bib").as_deref(), Some("sync copy"));
    assert_eq!(
        texts(&held),
        [
            ("new.bib", None, Some(CITED)),
            ("refs.bib", Some(A), Some(FORGED)),
            ("sub/more.bib", Some(B), None),
        ]
    );
    // Held across a restart until the writer settles it.
    assert_eq!(pending(&project.data, &project.root).unwrap().len(), 3);
    let refs = held.iter().find(|change| change.path == "refs.bib").unwrap();
    let rest = resolve(&project.data, &project.root, std::slice::from_ref(&refs.id)).unwrap();
    assert_eq!(rest.len(), 2);
}

#[test]
fn a_typed_citation_stays_and_the_direct_edit_before_it_is_held() {
    let project = Fixture::new();
    project.begin();
    project.agent("refs.bib", FORGED);
    project.cite("refs.bib", CITED);

    let held = project.end();

    assert_eq!(project.read("refs.bib"), Some(format!("{A}{CITED}")));
    assert_eq!(texts(&held), [("refs.bib", Some(A), Some(FORGED))]);
}

#[test]
fn an_editor_save_over_a_direct_edit_keeps_the_writers_text_only() {
    let project = Fixture::new();
    project.begin();
    project.agent("refs.bib", &format!("{A}{FORGED}"));
    let typed = A.replace("Original A", "Typed A");
    crate::project::apply_editor_transaction(
        &project.root,
        "refs.bib".into(),
        typed.clone(),
        Some(A.into()),
        None,
    )
    .unwrap();

    let held = project.end();

    assert_eq!(project.read("refs.bib"), Some(typed));
    assert_eq!(held[0].agent, Some(format!("{A}{FORGED}")));
}

/// Run one of Lattice's own read-and-rewrite actions over a bibliography the
/// agent has just appended to, and end the turn.
fn rewrite_after_direct_edit(rewrite: impl FnOnce(&Path)) -> (Option<String>, Vec<HeldChange>) {
    let project = Fixture::new();
    project.begin();
    project.agent("refs.bib", &format!("{A}{FORGED}"));
    rewrite(&project.root);
    let held = project.end();
    (project.read("refs.bib"), held)
}

fn assert_only_the_rewrite_stays(rewrite: impl FnOnce(&Path), expected: &str) {
    let (now, held) = rewrite_after_direct_edit(rewrite);
    assert_eq!(now.as_deref(), Some(expected));
    assert_eq!(texts(&held), [("refs.bib", Some(A), Some(format!("{A}{FORGED}").as_str()))]);
}

#[test]
fn the_entry_editor_does_not_adopt_a_direct_edit() {
    assert_only_the_rewrite_stays(
        |root| {
            crate::project::save_bib_entry(root, "a", "@article{a,\n  title = {Edited},\n}")
                .unwrap();
        },
        "@article{a,\n  title = {Edited},\n}\n",
    );
}

#[test]
fn replace_all_does_not_adopt_a_direct_edit() {
    assert_only_the_rewrite_stays(
        |root| {
            crate::project::replace_in_project(root, "Original A", "Replaced A", true, false)
                .unwrap();
        },
        &A.replace("Original A", "Replaced A"),
    );
}

#[test]
fn a_citation_key_rename_does_not_adopt_a_direct_edit() {
    assert_only_the_rewrite_stays(
        |root| {
            crate::project::Symbol::Citation.rename(root, "a", "renamed").unwrap();
        },
        &A.replace("{a,", "{renamed,"),
    );
}

#[test]
fn lattices_folder_moves_and_deletions_are_not_undone() {
    let project = Fixture::new();
    project.agent("old/deep/kept.bib", A);
    project.begin();
    // The agent edits a file Lattice then moves with its folder.
    project.agent("old/deep/kept.bib", FORGED);
    project.project().rename("old", "new").unwrap();
    project.project().remove("sub").unwrap();

    let held = project.end();

    assert_eq!(project.read("new/deep/kept.bib").as_deref(), Some(A));
    assert_eq!(project.read("old/deep/kept.bib"), None);
    assert_eq!(project.read("sub/more.bib"), None);
    assert_eq!(texts(&held), [("new/deep/kept.bib", Some(A), Some(FORGED))]);
}

#[test]
fn a_second_begin_keeps_the_first_baseline() {
    let project = Fixture::new();
    project.begin();
    project.agent("refs.bib", FORGED);
    project.begin();
    // A second begin that started over would put the first turn back here.
    assert_eq!(project.read("refs.bib").as_deref(), Some(FORGED));
    assert!(read_held(&project.data, &project.root.canonicalize().unwrap()).is_empty());
    project.end();
    assert_eq!(project.read("refs.bib").as_deref(), Some(A));
}

#[test]
fn a_turn_a_crash_left_behind_is_settled_when_the_project_next_opens() {
    let project = Fixture::new();
    project.begin();
    project.agent("refs.bib", FORGED);
    project.crash();

    let held = pending(&project.data, &project.root).unwrap();

    assert_eq!(project.read("refs.bib").as_deref(), Some(A));
    assert_eq!(texts(&held), [("refs.bib", Some(A), Some(FORGED))]);
    // What the writer does from then on is theirs.
    project.agent("refs.bib", CITED);
    assert_eq!(pending(&project.data, &project.root).unwrap(), held);
    assert_eq!(project.read("refs.bib").as_deref(), Some(CITED));
}

#[test]
fn a_file_changed_in_two_turns_is_held_twice() {
    let project = Fixture::new();
    for agent in [FORGED, CITED] {
        project.begin();
        project.agent("refs.bib", agent);
        project.end();
    }
    assert_eq!(
        texts(&pending(&project.data, &project.root).unwrap()),
        [("refs.bib", Some(A), Some(CITED)), ("refs.bib", Some(A), Some(FORGED))]
    );
}

/// A file locked while the turn began (Zotero's export, antivirus) is not
/// one the turn created.
#[cfg(unix)]
#[test]
fn a_bibliography_that_could_not_be_read_is_never_deleted_or_rewritten() {
    use std::os::unix::fs::PermissionsExt;
    let project = Fixture::new();
    let locked = project.root.join("refs.bib");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    project.begin();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).unwrap();

    assert!(project.end().is_empty());

    assert_eq!(project.read("refs.bib").as_deref(), Some(A));
}

/// One file that cannot be written does not lose the rest.
#[cfg(unix)]
#[test]
fn a_failed_put_back_holds_every_change_and_retries_only_what_is_left() {
    use std::os::unix::fs::PermissionsExt;
    let project = Fixture::new();
    project.begin();
    project.agent("refs.bib", FORGED);
    project.agent("sub/more.bib", FORGED);
    let folder = project.root.join("sub");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();

    assert!(end(&project.data, &project.root).is_err());

    assert_eq!(project.read("refs.bib").as_deref(), Some(A));
    assert_eq!(read_held(&project.data, &project.root.canonicalize().unwrap()).len(), 2);
    // The writer's own later edit to the file already put back stays.
    project.agent("refs.bib", CITED);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(pending(&project.data, &project.root).unwrap().len(), 2);
    assert_eq!(project.read("sub/more.bib").as_deref(), Some(B));
    assert_eq!(project.read("refs.bib").as_deref(), Some(CITED));
}

#[test]
fn only_the_guarded_project_is_watched() {
    let project = Fixture::new();
    let other = Fixture::new();
    project.begin();
    assert!(guarding(&project.root) && !guarding(&other.root));
    other.cite("refs.bib", CITED);
    assert!(project.end().is_empty());
    assert!(!guarding(&project.root));
    assert_eq!(other.read("refs.bib"), Some(format!("{A}{CITED}")));
}

/// The rule, over generated turns: afterwards each `.bib` is its starting
/// content with Lattice's own changes applied, and every direct change the
/// agent made that was still there when Lattice next built on the file, or
/// when the turn ended, is held. The seed is fixed, so the cases are the
/// same on every run.
#[test]
fn property_each_bibliography_ends_as_start_plus_lattices_own_changes() {
    const FILES: [&str; 3] = ["refs.bib", "sub/more.bib", "extra.bib"];
    type Texts = BTreeMap<&'static str, Option<String>>;
    type Held = BTreeSet<(String, Option<String>, Option<String>)>;
    fn hold(held: &mut Held, file: &str, base: &Texts, disk: &Texts) {
        if base[file] != disk[file] {
            held.insert((file.to_string(), base[file].clone(), disk[file].clone()));
        }
    }
    let mut state: u64 = 0x5EED_0282;
    let mut next = move |bound: u64| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) % bound
    };
    for case in 0..200 {
        let project = Fixture::new();
        // What Lattice may leave, and what is there.
        let mut base: Texts = FILES.iter().map(|file| (*file, project.read(file))).collect();
        let mut disk = base.clone();
        let mut held = Held::new();
        project.begin();
        for step in 0..(1 + next(12)) {
            let file = FILES[next(3) as usize];
            let text = format!("@misc{{case{case}step{step},}}\n");
            match next(6) {
                0 => {
                    project.agent(file, &text);
                    disk.insert(file, Some(text));
                }
                1 => {
                    let _ = fs::remove_file(project.root.join(file));
                    disk.insert(file, None);
                }
                2 => {
                    project.project().atomic_write(file, text.as_bytes()).unwrap();
                    base.insert(file, Some(text.clone()));
                    disk.insert(file, Some(text));
                }
                3 => {
                    if disk[file].is_some() {
                        project.project().remove(file).unwrap();
                        base.insert(file, None);
                        disk.insert(file, None);
                    }
                }
                4 => {
                    project.cite(file, &text);
                    hold(&mut held, file, &base, &disk);
                    let cited = format!("{}{text}", base[file].clone().unwrap_or_default());
                    base.insert(file, Some(cited.clone()));
                    disk.insert(file, Some(cited));
                }
                _ => {
                    let to = FILES[next(3) as usize];
                    if disk[file].is_some() && disk[to].is_none() {
                        project.project().move_file(file, to).unwrap();
                        let moved = disk.insert(file, None).flatten();
                        disk.insert(to, moved);
                        if let Some(was) = base.insert(file, None).flatten() {
                            base.insert(to, Some(was));
                        }
                    }
                }
            }
        }
        for file in FILES {
            hold(&mut held, file, &base, &disk);
        }

        let kept = project.end();

        for file in FILES {
            assert_eq!(project.read(file), base[file], "case {case}: {file} after the turn");
        }
        let kept: Held =
            (kept.into_iter()).map(|change| (change.path, change.baseline, change.agent)).collect();
        assert_eq!(kept, held, "case {case}: held for review");
    }
}
