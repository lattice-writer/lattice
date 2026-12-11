//! Intent: LATT-282 agent-fallback, protection "review". After an unsandboxed
//! turn every `.bib` holds its starting content, plus Lattice's own writes,
//! plus the entries the writer accepts; whatever else the agent did is put
//! back and held.

use super::*;
use crate::test_support::TempDir;

const A: &str = "@article{a,\n  title = {Original A},\n}\n";
const B: &str = "@book{b,\n  title = {Original B},\n}\n";

struct Fixture {
    root: TempDir,
    data: TempDir,
}

impl Fixture {
    fn new() -> Self {
        let root = TempDir::new("bib-turn-root");
        root.write("main.tex", "\\bibliography{refs}");
        root.write("refs.bib", A);
        fs::create_dir_all(root.join("sub")).unwrap();
        root.write("sub/more.bib", B);
        Self { root, data: TempDir::new("bib-turn-data") }
    }

    fn read(&self, relative: &str) -> Option<String> {
        fs::read_to_string(self.root.join(relative)).ok()
    }

    /// Lattice's own route to disk, which records the write.
    fn lattice_write(&self, relative: &str, text: &str) {
        ProjectDir::open(&self.root).unwrap().atomic_write(relative, text.as_bytes()).unwrap();
    }
}

#[test]
fn a_direct_write_creation_and_deletion_are_put_back_and_held() {
    let project = Fixture::new();
    begin(&project.data, &project.root).unwrap();
    fs::write(project.root.join("refs.bib"), "@misc{forged,}\n").unwrap();
    fs::remove_file(project.root.join("sub/more.bib")).unwrap();
    fs::write(project.root.join("new.bib"), "@misc{fresh,}\n").unwrap();
    // Not a bibliography, and a hidden folder's copy is Lattice's own.
    fs::write(project.root.join("notes.txt"), "kept").unwrap();
    fs::create_dir_all(project.root.join(".research/base")).unwrap();
    fs::write(project.root.join(".research/base/refs.bib"), "sync copy").unwrap();

    let held = end(&project.data, &project.root).unwrap();

    assert_eq!(project.read("refs.bib").as_deref(), Some(A));
    assert_eq!(project.read("sub/more.bib").as_deref(), Some(B));
    assert_eq!(project.read("new.bib"), None);
    assert_eq!(project.read("notes.txt").as_deref(), Some("kept"));
    assert_eq!(project.read(".research/base/refs.bib").as_deref(), Some("sync copy"));
    let by_path = |path: &str| held.iter().find(|change| change.path == path).unwrap().clone();
    assert_eq!(held.len(), 3);
    assert_eq!(
        by_path("refs.bib"),
        HeldChange {
            path: "refs.bib".into(),
            baseline: Some(A.into()),
            agent: Some("@misc{forged,}\n".into())
        }
    );
    assert_eq!(by_path("sub/more.bib").agent, None);
    assert_eq!(by_path("new.bib").baseline, None);
    // Held across a restart until the writer settles it.
    assert_eq!(pending(&project.data, &project.root).unwrap().len(), 3);
    let rest = resolve(&project.data, &project.root, "refs.bib").unwrap();
    assert_eq!(rest.len(), 2);
}

#[test]
fn lattices_own_writes_stay_and_become_the_baseline() {
    let project = Fixture::new();
    begin(&project.data, &project.root).unwrap();
    let cited = format!("{A}\n@misc{{cited,}}\n");
    project.lattice_write("refs.bib", &cited);
    ProjectDir::open(&project.root).unwrap().remove("sub/more.bib").unwrap();
    project.lattice_write("added.bib", "@misc{added,}\n");
    // The agent then overwrites what Lattice wrote.
    fs::write(project.root.join("refs.bib"), "@misc{forged,}\n").unwrap();

    let held = end(&project.data, &project.root).unwrap();

    assert_eq!(project.read("refs.bib"), Some(cited.clone()));
    assert_eq!(project.read("sub/more.bib"), None);
    assert_eq!(project.read("added.bib").as_deref(), Some("@misc{added,}\n"));
    assert_eq!(held.iter().map(|change| change.path.as_str()).collect::<Vec<_>>(), ["refs.bib"]);
    assert_eq!(held[0].baseline, Some(cited));
}

/// Overleaf's sync deletes a local file without `ProjectDir` and reports it with
/// `note_write`, under the root as the project opened it (not canonical).
#[test]
fn a_deletion_a_sync_reports_is_not_put_back() {
    let project = Fixture::new();
    begin(&project.data, &project.root).unwrap();
    fs::remove_file(project.root.join("sub/more.bib")).unwrap();
    fs::write(project.root.join("refs.bib"), "@misc{forged,}\n").unwrap();
    note_write(&project.root.join("sub/.."), "sub/more.bib");

    let held = end(&project.data, &project.root).unwrap();

    assert_eq!(project.read("sub/more.bib"), None);
    assert_eq!(held.iter().map(|change| change.path.as_str()).collect::<Vec<_>>(), ["refs.bib"]);
}

#[test]
fn a_second_begin_keeps_the_first_baseline() {
    let project = Fixture::new();
    begin(&project.data, &project.root).unwrap();
    fs::write(project.root.join("refs.bib"), "@misc{forged,}\n").unwrap();
    begin(&project.data, &project.root).unwrap();
    end(&project.data, &project.root).unwrap();
    assert_eq!(project.read("refs.bib").as_deref(), Some(A));
}

#[test]
fn a_turn_a_crash_left_behind_is_settled_at_the_next_begin() {
    let project = Fixture::new();
    begin(&project.data, &project.root).unwrap();
    fs::write(project.root.join("refs.bib"), "@misc{forged,}\n").unwrap();
    // The process died: its memory is gone, its journal is not.
    let root = project.root.canonicalize().unwrap();
    assert!(turns().remove(&root).is_some());
    ACTIVE.fetch_sub(1, Ordering::SeqCst);

    begin(&project.data, &project.root).unwrap();

    assert_eq!(project.read("refs.bib").as_deref(), Some(A));
    assert_eq!(pending(&project.data, &project.root).unwrap()[0].path, "refs.bib");
    end(&project.data, &project.root).unwrap();
}

#[test]
fn an_unchanged_turn_holds_nothing_and_a_guarded_project_is_the_only_one_watched() {
    let project = Fixture::new();
    let other = Fixture::new();
    begin(&project.data, &project.root).unwrap();
    // A write in a project that is not guarded is not recorded anywhere.
    other.lattice_write("refs.bib", "@misc{x,}\n");
    assert!(end(&project.data, &project.root).unwrap().is_empty());
    assert_eq!(other.read("refs.bib").as_deref(), Some("@misc{x,}\n"));
}

/// The rule, over generated turns: afterwards each `.bib` is its starting
/// content with Lattice's writes applied, plus accepted entries, and it is
/// held exactly where the agent's last word differs from that. The seed is
/// fixed, so the cases are the same on every run.
#[test]
fn property_each_bibliography_ends_as_start_plus_lattice_plus_accepted() {
    const FILES: [&str; 3] = ["refs.bib", "sub/more.bib", "extra.bib"];
    let mut state: u64 = 0x5EED_0282;
    let mut next = move |bound: u64| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) % bound
    };
    for case in 0..120 {
        let project = Fixture::new();
        let mut expected: BTreeMap<&str, Option<String>> =
            FILES.iter().map(|file| (*file, project.read(file))).collect();
        begin(&project.data, &project.root).unwrap();
        for step in 0..(1 + next(10)) {
            let file = FILES[next(3) as usize];
            let text = format!("@misc{{case{case}step{step},}}\n");
            match next(4) {
                0 => fs::write(project.root.join(file), &text).unwrap(),
                1 => {
                    let _ = fs::remove_file(project.root.join(file));
                }
                2 => {
                    project.lattice_write(file, &text);
                    expected.insert(file, Some(text));
                }
                _ => {
                    if project.read(file).is_some() {
                        ProjectDir::open(&project.root).unwrap().remove(file).unwrap();
                        expected.insert(file, None);
                    }
                }
            }
        }
        // What the agent last left, for the files that end up differing.
        let agent_last: BTreeMap<&str, Option<String>> =
            FILES.iter().map(|file| (*file, project.read(file))).collect();
        let held = end(&project.data, &project.root).unwrap();
        for file in FILES {
            assert_eq!(project.read(file), expected[file], "case {case}: {file} after the turn");
            let held_change = held.iter().find(|change| change.path == file);
            assert_eq!(
                held_change.is_some(),
                agent_last[file] != expected[file],
                "case {case}: {file} held"
            );
            if let Some(change) = held_change {
                assert_eq!(change.agent, agent_last[file], "case {case}: {file} agent text");
                assert_eq!(change.baseline, expected[file], "case {case}: {file} baseline");
                // The writer accepts every second one.
                if case % 2 == 0 {
                    match &change.agent {
                        Some(text) => project.lattice_write(file, text),
                        None => ProjectDir::open(&project.root).unwrap().remove(file).unwrap(),
                    }
                    assert_eq!(project.read(file), agent_last[file], "case {case}: {file} accepted");
                }
            }
        }
    }
}
