//! `.overleafignore` on the real sync path: leaving a file out deletes
//! nothing on either side, brings nothing down, and bringing it back merges
//! it against the last agreed copy; Remove from Overleaf refuses a file a
//! co-author touched.

use super::*;
use crate::overleaf::files::IGNORE_FILE;
use crate::overleaf::test_support::{entity_id, SharedProject};
use std::sync::{Arc, Mutex};

struct Lab {
    shared: Arc<Mutex<SharedProject>>,
    server: MockServer,
    config: crate::test_support::TempDir,
    root: crate::test_support::TempDir,
}

fn owned(files: Files) -> Vec<(String, Vec<u8>)> {
    files.iter().map(|(path, bytes)| (path.to_string(), bytes.to_vec())).collect()
}

/// Overleaf holds `remote` at version 40, which this copy last agreed on as
/// `base`; the disk here holds `local`.
fn lab(remote: Files, local: Files, base: Files) -> Lab {
    let shared = SharedProject::new(&owned(remote), 40);
    let server = Mock { shared: Some(Arc::clone(&shared)), ..Default::default() }.serve();
    let (config, root) = linked(&server, local, base);
    edit_state(&root, |state| {
        state.remote_version = Some(40);
        state.agreed_version = Some(40);
        state.unsettled = Some([].into());
    });
    Lab { shared, server, config, root }
}

impl Lab {
    fn sync(&self) -> OverleafSyncResult {
        sync(&self.config, &self.root, NO_LIVE, None).unwrap()
    }

    fn ignore(&self, rules: &str) {
        fs::write(self.root.join(IGNORE_FILE), rules).unwrap();
    }

    fn downloads(&self) -> usize {
        self.server.with_method("GET").iter().filter(|r| r.url.ends_with("/download/zip")).count()
    }

    /// A co-author's edit of `path` on Overleaf.
    fn their_edit(&self, path: &str, text: &str) {
        let mut shared = self.shared.lock().unwrap();
        shared.files.insert(path.to_string(), text.as_bytes().to_vec());
        shared.update(&[path], json!([]));
    }
}

/// Without the rules, `notes/b.tex` (deleted here) would be offered for
/// deletion on Overleaf, where the writer's "Delete on Overleaf too" setting
/// removes it, and `notes/c.tex` (deleted on Overleaf) deleted here. The
/// setting only ever acts on `skipped_remote_deletes`, so with both empty no
/// setting can delete anything.
#[test]
fn a_folder_whose_every_file_is_left_out_is_not_called_gone_from_overleaf() {
    let both: Files = &[("main.tex", b"body"), ("drafts/a.tex", b"a"), ("drafts/b.tex", b"b")];
    let lab = lab(both, both, both);
    lab.ignore("/drafts/a.tex\n/drafts/b.tex\n");

    let result = lab.sync();
    assert!(result.kept_folders.is_empty(), "{:?}", result.kept_folders);
    assert_eq!(result.left_on_overleaf, ["drafts/a.tex", "drafts/b.tex"]);
    assert!(lab.root.join("drafts/a.tex").exists() && lab.root.join("drafts/b.tex").exists());
}

#[test]
fn adding_a_pattern_deletes_nothing_on_either_side() {
    let base: Files = &[
        ("main.tex", b"body"),
        ("notes/a.tex", b"kept on both"),
        ("notes/b.tex", b"deleted here"),
        ("notes/c.tex", b"deleted there"),
    ];
    let remote: Files = &[
        ("main.tex", b"body"),
        ("notes/a.tex", b"kept on both"),
        ("notes/b.tex", b"deleted here"),
    ];
    let local: Files = &[
        ("main.tex", b"body"),
        ("notes/a.tex", b"kept on both"),
        ("notes/c.tex", b"deleted there"),
    ];
    let lab = lab(remote, local, base);
    lab.ignore("/notes/\n");

    let result = lab.sync();
    assert!(result.deleted_local.is_empty(), "{:?}", result.deleted_local);
    assert!(result.skipped_remote_deletes.is_empty(), "{:?}", result.skipped_remote_deletes);
    assert!(result.pulled.is_empty() && result.pushed.is_empty());
    assert_eq!(result.left_on_overleaf, ["notes/a.tex", "notes/b.tex"]);
    assert!(result.not_pulled.is_empty());
    assert_eq!(lab.downloads(), 1, "new rules: Overleaf's copy is read, not the table");
    assert!(lab.server.with_method("DELETE").is_empty());
    assert!(lab.server.uploads().is_empty());
    assert_eq!(read_local(&lab.root, "notes/c.tex").unwrap(), b"deleted there");
    assert_eq!(read_local(&lab.root, "notes/a.tex").unwrap(), b"kept on both");
    assert!(lab.shared.lock().unwrap().files.contains_key("notes/b.tex"));
    let state = load_state(&lab.root).unwrap();
    assert_eq!(state.files.keys().collect::<Vec<_>>(), ["main.tex"]);
    let on_overleaf: Vec<_> = state.ignored_on_overleaf.iter().collect();
    let agreed = Some(HistoryFrom::Version(40));
    assert_eq!(
        on_overleaf,
        [(&"notes/a.tex".to_string(), &agreed), (&"notes/b.tex".to_string(), &agreed)]
    );

    // Edits stop travelling, both ways, and the file is named only once.
    fs::write(lab.root.join("notes/a.tex"), "edited here").unwrap();
    lab.their_edit("notes/b.tex", "edited there");
    let again = lab.sync();
    assert!(again.pulled.is_empty() && again.pushed.is_empty() && again.deleted_local.is_empty());
    assert!(again.skipped_remote_deletes.is_empty() && again.left_on_overleaf.is_empty());
    assert!(read_local(&lab.root, "notes/b.tex").is_none());
    assert_eq!(lab.shared.lock().unwrap().files["notes/a.tex"], b"kept on both");
    assert!(lab.server.uploads().is_empty());
}

#[test]
fn a_co_authors_file_the_rules_match_is_not_pulled_until_they_let_it() {
    let base: Files = &[("main.tex", b"body")];
    let remote: Files =
        &[("main.tex", b"body"), ("data/run.csv", b"1,2,3"), ("data/keep.csv", b"4")];
    let lab = lab(remote, base, base);
    lab.ignore("*.csv\n!/data/keep.csv\n");
    let result = lab.sync();
    assert_eq!(result.pulled, ["data/keep.csv"]);
    assert_eq!(result.not_pulled, ["data/run.csv"]);
    assert!(result.left_on_overleaf.is_empty(), "never synced here: not left behind");
    assert!(read_local(&lab.root, "data/run.csv").is_none());
    assert!(!state_files(&lab.root).contains_key("data/run.csv"));
    // Named on every sync that looks, so its absence here stays explained.
    assert_eq!(lab.sync().not_pulled, ["data/run.csv"]);

    fs::remove_file(lab.root.join(IGNORE_FILE)).unwrap();
    let back = lab.sync();
    assert_eq!(back.pulled, ["data/run.csv"]);
    assert!(back.not_pulled.is_empty());
    assert_eq!(read_local(&lab.root, "data/run.csv").unwrap(), b"1,2,3");
}

/// Both sides edited the file while it was left out. Overleaf's version had
/// not moved since the last sync, so the table could have stood in for its
/// copy and sent this copy up over the co-author's edit; new rules make the
/// sync read Overleaf's copy instead, and the two edits merge.
#[test]
fn bringing_a_file_back_merges_both_sides_edits_against_the_last_agreed_copy() {
    let base: Files = &[("main.tex", b"body"), ("notes/a.tex", b"one\ntwo\nthree\n")];
    let lab = lab(base, base, base);
    lab.ignore("/notes/\n");
    lab.sync();
    lab.their_edit("notes/a.tex", "ONE\ntwo\nthree\n");
    fs::write(lab.root.join("notes/a.tex"), "one\ntwo\nTHREE\n").unwrap();
    let held = lab.sync();
    assert!(held.pulled.is_empty() && held.pushed.is_empty() && held.merged.is_empty());

    fs::write(lab.root.join(IGNORE_FILE), "").unwrap();
    let downloads = lab.downloads();
    let back = lab.sync();
    assert_eq!(lab.downloads(), downloads + 1);
    assert_eq!(back.merged, ["notes/a.tex"]);
    assert!(back.conflicts.is_empty() && back.deleted_local.is_empty());
    assert!(back.skipped_remote_deletes.is_empty());
    assert_eq!(text(&lab.root, "notes/a.tex"), "ONE\ntwo\nTHREE\n");
    let uploads = lab.server.uploads();
    assert_eq!(uploads.len(), 1, "the merged file goes up");
    assert!(uploads[0].body_text().contains("ONE\ntwo\nTHREE\n"));
    assert!(load_state(&lab.root).unwrap().ignored_on_overleaf.is_empty());
}

#[test]
fn remove_from_overleaf_takes_only_what_nobody_changed_there_since() {
    let base: Files =
        &[("main.tex", b"body"), ("notes/a.tex", b"mine"), ("notes/b.tex", b"mine too")];
    let lab = lab(base, base, base);
    let remove = |path: &str, kind: &str| {
        remove_ignored(&lab.config, &lab.root, path, kind, &entity_id(path))
    };
    // Still synced: deleting it here is how it goes there.
    assert!(remove("notes", "folder").is_err());

    lab.ignore("/notes/\n");
    lab.sync();
    lab.their_edit("notes/b.tex", "their edit");
    assert_eq!(remove("notes", "folder"), Ok(RemoteDelete::ChangedOnOverleaf));
    assert_eq!(remove("notes/b.tex", "doc"), Ok(RemoteDelete::ChangedOnOverleaf));
    assert!(lab.server.with_method("DELETE").is_empty());

    assert_eq!(remove("notes/a.tex", "doc"), Ok(RemoteDelete::Deleted));
    let deletes = lab.server.with_method("DELETE");
    assert_eq!(deletes.len(), 1);
    assert!(deletes[0].url.ends_with(&format!("/doc/{}", entity_id("notes/a.tex"))));
    assert_eq!(read_local(&lab.root, "notes/a.tex").unwrap(), b"mine", "the copy here stays");
}

#[test]
fn remove_from_overleaf_refuses_a_folder_that_still_holds_a_file_that_syncs() {
    let base: Files = &[("main.tex", b"body"), ("notes/a.tex", b"out"), ("notes/keep.tex", b"in")];
    let lab = lab(base, base, base);
    lab.ignore("/notes/\n!/notes/keep.tex\n");
    let result = lab.sync();
    assert_eq!(result.left_on_overleaf, ["notes/a.tex"]);
    let removed = remove_ignored(&lab.config, &lab.root, "notes", "folder", &entity_id("notes"));
    assert!(removed.is_err(), "{removed:?}");
    assert!(lab.server.with_method("DELETE").is_empty());
    let one =
        remove_ignored(&lab.config, &lab.root, "notes/a.tex", "doc", &entity_id("notes/a.tex"));
    assert_eq!(one, Ok(RemoteDelete::Deleted));
    assert!(lab.shared.lock().unwrap().files.contains_key("notes/keep.tex"));
}

#[test]
fn a_file_overleaf_had_changed_when_it_was_left_out_is_never_removed_there() {
    let base: Files = &[("main.tex", b"body"), ("notes/a.tex", b"mine")];
    let remote: Files = &[("main.tex", b"body"), ("notes/a.tex", b"their edit, never pulled")];
    let lab = lab(remote, base, base);
    lab.ignore("/notes/\n");
    let result = lab.sync();
    assert_eq!(result.left_on_overleaf, ["notes/a.tex"]);
    assert_eq!(read_local(&lab.root, "notes/a.tex").unwrap(), b"mine");
    let removed = remove_ignored(&lab.config, &lab.root, "notes", "folder", &entity_id("notes"));
    assert_eq!(removed, Ok(RemoteDelete::NotAgreed));
    assert!(lab.server.with_method("DELETE").is_empty());
}
