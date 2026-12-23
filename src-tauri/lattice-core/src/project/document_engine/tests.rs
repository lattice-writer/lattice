//! Intent: "我就是希望有地方可以对单独某个文件指定编译配置" (one file gets its
//! own engine, every other file keeps the project's).

use super::*;
use crate::project::{default_manifest, delete_entry, rename_entry, write_manifest};
use crate::test_support::TempDir;

const PAPER: &str = "\\documentclass{article}\n\\begin{document}x\\end{document}\n";
const CHINESE: &str =
    "\\documentclass{article}\n\\usepackage{xeCJK}\n\\begin{document}中文\\end{document}\n";

fn project(label: &str) -> TempDir {
    let root = TempDir::new(label);
    write_manifest(&root, &default_manifest("paper")).unwrap();
    root
}

fn engine_of(root: &Path, document: &str) -> String {
    read_manifest_for(root, document).unwrap().engine
}

/// The choices as saved.
fn stored(root: &Path) -> Vec<(String, String)> {
    let documents = read_store(root).unwrap().documents;
    documents.into_iter().collect()
}

fn chosen(model: &BTreeMap<String, Option<&str>>) -> Vec<(String, String)> {
    model.iter().filter_map(|(path, engine)| Some((path.clone(), (*engine)?.to_string()))).collect()
}

/// Seeded, so every run checks the same sequences.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }
}

/// The rule: a document builds with the engine last chosen for it, through
/// renames and moves made in Lattice, else the project's; choosing never
/// changes another document's engine or the project's. A move that fails
/// changes no file or choice, and an Undo restores only the choice it was
/// offered for, never a newer one or a file made at that path later.
#[test]
fn each_document_keeps_its_own_engine_through_any_sequence_of_changes() {
    const NAMES: [&str; 4] = ["main.tex", "cvpr/main.tex", "cvpr/main_arxiv_zh.tex", "Supp.tex"];
    let mut random = Random(0x1a77_1ce5);
    for case in 0..60 {
        let root = project("engine-rule");
        // Path to chosen engine, for the files that exist.
        let mut model: BTreeMap<String, Option<&str>> = BTreeMap::new();
        for step in 0..20 {
            let name = NAMES[random.below(NAMES.len())].to_string();
            match (random.below(6), model.get(&name).copied()) {
                (0, _) if !model.contains_key(&name) => {
                    root.write(&name, PAPER);
                    model.insert(name, None);
                }
                (0 | 1, Some(_)) => {
                    let engine =
                        [None, Some("pdf"), Some("xelatex"), Some("lualatex")][random.below(4)];
                    set_document_engine(&root, &name, engine).unwrap();
                    model.insert(name, engine);
                }
                (2, Some(choice)) => {
                    let to = format!("moved{step}.tex");
                    let new = rename_entry(&root, &name, &to).unwrap();
                    model.remove(&name);
                    model.insert(new.clone(), choice);
                    assert_eq!(stored(&root), chosen(&model), "case {case} step {step}: moved");
                    // And back, so the fixed names keep being exercised.
                    let back = name.rsplit('/').next().unwrap();
                    let restored = rename_entry(&root, &new, back).unwrap();
                    model.remove(&new);
                    model.insert(restored, choice);
                }
                (3, Some(_)) => {
                    delete_entry(&root, &name).unwrap();
                    model.remove(&name);
                }
                // The last step of a rename, telling Overleaf's sync state,
                // fails.
                (4, Some(choice)) => {
                    let made = set_document_engine(&root, &name, choice).unwrap();
                    root.write(".research/overleaf.json", "{");
                    let to = format!("failed{step}.tex");
                    assert!(rename_entry(&root, &name, &to).is_err(), "case {case} step {step}");
                    fs::remove_file(root.join(".research/overleaf.json")).unwrap();
                    let holds = document_engine_change_holds(&root, &name, made.change);
                    assert!(holds, "case {case} step {step}: a failed move ends no change");
                }
                // An Undo pressed at once, after a newer choice, or after the
                // file was replaced.
                (5, Some(choice)) => {
                    let (engine, newer) = match choice {
                        Some("xelatex") => ("lualatex", "pdf"),
                        _ => ("xelatex", "lualatex"),
                    };
                    let change = set_document_engine(&root, &name, Some(engine)).unwrap().change;
                    let later = random.below(3);
                    if later == 0 {
                        undo_document_engine(&root, &name, change).unwrap();
                        model.insert(name, choice);
                    } else {
                        if later == 1 {
                            set_document_engine(&root, &name, Some(newer)).unwrap();
                            model.insert(name.clone(), Some(newer));
                        } else {
                            delete_entry(&root, &name).unwrap();
                            root.write(&name, PAPER);
                            model.insert(name.clone(), None);
                        }
                        assert!(!document_engine_change_holds(&root, &name, change));
                        assert!(undo_document_engine(&root, &name, change).is_err());
                    }
                }
                _ => {}
            }
            assert_eq!(stored(&root), chosen(&model), "case {case} step {step}: saved");
            for (path, choice) in &model {
                assert_eq!(
                    engine_of(&root, path),
                    choice.unwrap_or("pdf"),
                    "case {case} step {step}: {path}"
                );
            }
            assert_eq!(read_manifest(&root).unwrap().engine, "pdf", "case {case} step {step}");
        }
    }
}

#[test]
fn moving_a_folder_carries_the_choices_inside_it() {
    let root = project("engine-folder");
    root.write("cvpr/main_arxiv_zh.tex", CHINESE);
    root.write("cvpr-old.tex", PAPER);
    set_document_engine(&root, "cvpr/main_arxiv_zh.tex", Some("xelatex")).unwrap();
    rename_entry(&root, "cvpr", "eccv").unwrap();
    assert_eq!(stored(&root), [("eccv/main_arxiv_zh.tex".to_string(), "xelatex".to_string())]);
    assert_eq!(engine_of(&root, "eccv/main_arxiv_zh.tex"), "xelatex");
    assert_eq!(unmatched_document_engines(&root).unwrap(), Vec::new());
}

/// The captain's narrower scope: a rename made outside Lattice (Overleaf, a
/// file manager) is not followed. The file starts on the project's engine and
/// the choice is reported, to be made again or forgotten.
#[test]
fn a_rename_outside_lattice_returns_the_file_to_the_project_engine() {
    let root = project("engine-outside");
    root.write("zh.tex", CHINESE);
    set_document_engine(&root, "zh.tex", Some("xelatex")).unwrap();
    fs::rename(root.join("zh.tex"), root.join("zh-camera.tex")).unwrap();
    assert_eq!(engine_of(&root, "zh-camera.tex"), "pdf");
    let lost = UnmatchedEngine { document: "zh.tex".into(), engine: "xelatex".into() };
    assert_eq!(unmatched_document_engines(&root).unwrap(), vec![lost]);
    forget_unmatched_document_engine(&root, "zh.tex").unwrap();
    assert_eq!(unmatched_document_engines(&root).unwrap(), Vec::new());
}

/// The captain's narrower scope: after an engine change the PDF is held back
/// until a build that read
/// that choice writes it. A build from before it, finishing late, releases
/// nothing.
#[test]
fn a_changed_engine_holds_the_pdf_back_until_that_engine_writes_it() {
    let root = project("engine-stale");
    root.write("zh.tex", CHINESE);
    root.write("main.tex", PAPER);
    root.write("zh.pdf", "%PDF-1.5 pdfTeX");
    root.write("main.pdf", "%PDF-1.5 paper");
    assert!(!pdf_awaits_rebuild(&root, "zh.tex"));
    let change = set_document_engine(&root, "zh.tex", Some("xelatex")).unwrap().change;
    assert!(pdf_awaits_rebuild(&root, "zh.tex"));
    assert!(!pdf_awaits_rebuild(&root, "main.tex"));
    let stale = rebuild_ticket(&root, "zh.tex");
    undo_document_engine(&root, "zh.tex", change).unwrap();
    pdf_rebuilt(&root, "zh.tex", stale).unwrap();
    assert!(pdf_awaits_rebuild(&root, "zh.tex"), "a build from before the latest choice");
    pdf_rebuilt(&root, "zh.tex", rebuild_ticket(&root, "zh.tex")).unwrap();
    assert!(!pdf_awaits_rebuild(&root, "zh.tex"));

    // The views' read path: no bytes of a held-back PDF are handed on.
    set_document_engine(&root, "main.tex", Some("lualatex")).unwrap();
    assert!(crate::latex::read_compiled_pdf(&root).is_err());
    pdf_rebuilt(&root, "main.tex", rebuild_ticket(&root, "main.tex")).unwrap();
    assert_eq!(crate::latex::read_compiled_pdf(&root).unwrap(), b"%PDF-1.5 paper");
}

#[test]
fn a_rename_that_fails_leaves_the_file_and_every_choice_as_they_were() {
    let root = project("engine-rollback");
    root.write("zh.tex", CHINESE);
    root.write("main.tex", PAPER);
    set_document_engine(&root, "zh.tex", Some("xelatex")).unwrap();
    set_document_engine(&root, "main.tex", Some("lualatex")).unwrap();
    // The last step of a rename, telling Overleaf's sync state, fails on this.
    root.write(".research/overleaf.json", "{");
    assert!(rename_entry(&root, "zh.tex", "zh-final.tex").is_err());
    assert!(root.join("zh.tex").is_file());
    let kept = [("main.tex", "lualatex"), ("zh.tex", "xelatex")];
    assert_eq!(stored(&root), kept.map(|(path, engine)| (path.to_string(), engine.to_string())));
}

/// The captain's finish rule: no engine choice is lost, even when a failed
/// rename cannot put the file back.
#[test]
fn a_file_a_failed_rename_could_not_put_back_keeps_its_choice() {
    let root = project("engine-stranded");
    root.write("zh.tex", CHINESE);
    set_document_engine(&root, "zh.tex", Some("xelatex")).unwrap();
    let engines = move_document_engines(&root, "zh.tex", Some("zh-final.tex")).unwrap();
    fs::rename(root.join("zh.tex"), root.join("zh-final.tex")).unwrap();
    engines.rollback(true);
    assert_eq!(stored(&root), [("zh-final.tex".to_string(), "xelatex".to_string())]);
    assert!(pdf_awaits_rebuild(&root, "zh-final.tex"));
}

/// The captain's finish rule: a rename refused over a file already at the new
/// name, such as `Main.tex` beside `main.tex` on Linux, costs neither file its
/// choice.
#[test]
fn a_rename_that_never_happened_leaves_both_choices() {
    let root = project("engine-refused");
    root.write("zh.tex", CHINESE);
    root.write("zh-final.tex", CHINESE);
    set_document_engine(&root, "zh.tex", Some("xelatex")).unwrap();
    set_document_engine(&root, "zh-final.tex", Some("lualatex")).unwrap();
    let engines = move_document_engines(&root, "zh.tex", Some("zh-final.tex")).unwrap();
    engines.rollback(false);
    let kept = [("zh-final.tex", "lualatex"), ("zh.tex", "xelatex")];
    assert_eq!(stored(&root), kept.map(|(path, engine)| (path.to_string(), engine.to_string())));
}

/// The approved engine plan: a move or deletion and a choice cannot interleave,
/// and a PDF read cannot straddle a release.
#[test]
fn no_choice_is_made_while_a_file_is_moved_or_its_pdf_is_read() {
    let root = project("engine-locked");
    let other = project("engine-unlocked");
    root.write("zh.tex", CHINESE);
    set_document_engine(&root, "zh.tex", Some("xelatex")).unwrap();
    let moved = move_document_engines(&root, "zh.tex", Some("zh-final.tex")).unwrap();
    assert!(store_lock(&root).try_lock().is_err());
    assert!(store_lock(&other).try_lock().is_ok());
    moved.rollback(false);
    assert_eq!(stored(&root), [("zh.tex".to_string(), "xelatex".to_string())]);
    assert_eq!(
        read_released(&root, "main.tex", || store_lock(&root).try_lock().is_err()),
        Some(true)
    );
    assert_eq!(read_released(&root, "zh.tex", || ()), None);
}

/// The captain's narrower scope: a changed engine shows no earlier PDF, moved
/// with its file or not.
#[test]
fn a_pdf_still_held_back_stays_so_where_its_folder_moves() {
    let root = project("engine-moved-hold");
    root.write("paper/main.tex", "\\documentclass{article}");
    set_document_engine(&root, "paper/main.tex", Some("xelatex")).unwrap();
    set_document_engine(&root, "paper/main.tex", None).unwrap();
    crate::project::rename_entry(&root, "paper", "cvpr").unwrap();
    assert!(pdf_awaits_rebuild(&root, "cvpr/main.tex"));
    assert!(stored(&root).is_empty());
}

/// A deletion that stops partway forgets only what it took.
#[test]
fn a_folder_deletion_that_stops_partway_keeps_the_choices_of_the_files_left() {
    let root = project("engine-partial");
    root.write("cvpr/gone.tex", CHINESE);
    root.write("cvpr/left.tex", PAPER);
    set_document_engine(&root, "cvpr/gone.tex", Some("xelatex")).unwrap();
    set_document_engine(&root, "cvpr/left.tex", Some("lualatex")).unwrap();
    // Following the project again keeps an Undo and no entry.
    let followed = set_document_engine(&root, "cvpr/gone.tex", None).unwrap().change;
    // Chosen again, so the deletion has both an entry and an Undo to forget.
    let chosen = set_document_engine(&root, "cvpr/gone.tex", Some("xelatex")).unwrap().change;
    let engines = move_document_engines(&root, "cvpr", None).unwrap();
    fs::remove_file(root.join("cvpr/gone.tex")).unwrap();
    engines.rollback(false);
    assert_eq!(stored(&root), [("cvpr/left.tex".to_string(), "lualatex".to_string())]);
    root.write("cvpr/gone.tex", CHINESE);
    assert!(!document_engine_change_holds(&root, "cvpr/gone.tex", followed));
    assert!(!document_engine_change_holds(&root, "cvpr/gone.tex", chosen));
}

#[test]
fn picking_what_a_document_already_follows_saves_nothing() {
    let root = project("engine-unchanged");
    root.write("main.tex", PAPER);
    set_document_engine(&root, "main.tex", None).unwrap();
    assert!(!uses_document_engines(&root));
}

#[test]
fn a_chapter_takes_no_engine_of_its_own() {
    let root = project("engine-chapter");
    root.write("sections/method.tex", "\\section{Method}\n");
    assert!(set_document_engine(&root, "sections/method.tex", Some("xelatex")).is_err());
    assert!(!uses_document_engines(&root));
}

#[test]
fn an_unreadable_store_stops_the_build_instead_of_using_another_engine() {
    let root = project("engine-broken");
    root.write("main.tex", PAPER);
    root.write(STORE, "{");
    assert!(read_manifest_for(&root, "main.tex").is_err());
}
