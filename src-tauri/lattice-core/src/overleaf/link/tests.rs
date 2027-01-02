use super::*;
use crate::overleaf::files::read_base_copy;
use crate::overleaf::test_support::*;

/// `last_sync` and conflict-copy stamps are written with chrono; both
/// must parse back into the instant they were taken.
#[test]
fn sync_timestamps_round_trip_through_chrono() {
    let before = chrono::Utc::now();
    let iso = now_iso();
    let stamp = crate::overleaf::sync::sync_stamp();
    let after = chrono::Utc::now();

    assert!(iso.ends_with('Z'), "{iso}");
    let parsed = chrono::DateTime::parse_from_rfc3339(&iso).unwrap().with_timezone(&chrono::Utc);
    assert_eq!(parsed.to_rfc3339_opts(chrono::SecondsFormat::Secs, true), iso);
    assert!(parsed.timestamp() >= before.timestamp() && parsed.timestamp() <= after.timestamp());

    let local = chrono::NaiveDateTime::parse_from_str(&stamp, "%Y%m%d-%H%M").unwrap();
    assert_eq!(local.format("%Y%m%d-%H%M").to_string(), stamp);
    let minute = |t: chrono::DateTime<chrono::Utc>| {
        t.with_timezone(&chrono::Local).naive_local().format("%Y%m%d-%H%M").to_string()
    };
    assert!(stamp == minute(before) || stamp == minute(after), "{stamp}");
}

/// Pausing, and recording what the realtime channel learned, keep what a
/// resumed sync needs to merge.
///
/// The whole reason to pause rather than unlink: the file table is the
/// common ancestor, and without it reconnecting can only offer a conflict
/// copy of every file that differs.
#[test]
fn pausing_and_realtime_metadata_keep_the_link_and_its_common_ancestor() {
    let base = b"the copy from the last sync\n";
    let root = linked_root(&[], &[("main.tex", base)]);
    edit_state(&root, |state| state.remote_version = Some(42));
    let keeps_the_base = || {
        let state = load_state(&root).unwrap();
        assert_eq!(state.files.get("main.tex"), Some(&sha256_hex(base)));
        assert_eq!(state.remote_version, Some(42));
        let copy = read_base_copy(&root, "main.tex").map(String::into_bytes);
        assert_eq!(copy, Some(base.to_vec()));
    };

    set_paused(&root, true).unwrap();
    let link = project_link(&root).unwrap().expect("still linked");
    assert!(link.paused);
    assert_eq!(link.project_id, "proj-1");
    keeps_the_base();
    set_paused(&root, false).unwrap();
    assert!(!project_link(&root).unwrap().unwrap().paused);

    set_realtime_metadata(&root, "new-root-folder", "owner", None).unwrap();
    let state = load_state(&root).unwrap();
    assert_eq!(state.root_folder_id.as_deref(), Some("new-root-folder"));
    assert_eq!(state.permission.as_deref(), Some("owner"));
    keeps_the_base();

    // A join that names no role leaves the recorded one alone. Overwriting it
    // with "unknown" made a writer's pending moves fail as if it had no write
    // access until a later join named the role again.
    set_realtime_metadata(&root, "newer-root-folder", "unknown", None).unwrap();
    let state = load_state(&root).unwrap();
    assert_eq!(state.root_folder_id.as_deref(), Some("newer-root-folder"));
    assert_eq!(state.permission.as_deref(), Some("owner"));
    // A role the join does name still replaces it, a downgrade included.
    set_realtime_metadata(&root, "newer-root-folder", "readOnly", None).unwrap();
    assert_eq!(load_state(&root).unwrap().permission.as_deref(), Some("readOnly"));
}

/// Stop syncing, edit, then open the project from Overleaf again.
///
/// Unlinking deletes the state file, so the folder is no longer
/// recognisable as that project; it must be offered for relinking, not
/// downloaded again into `Name (2)` with the edits stranded beside it. An
/// absent or empty folder is a plain download.
#[test]
fn a_folder_left_by_unlinking_is_offered_for_relinking_not_duplicated() {
    let (parent, config) = (TempDir::new("adopt"), signed_in("https://www.overleaf.com"));
    let root = parent.join("Attention Paper");
    let kind = |project_id: &str| clone_target(project_id, "Attention Paper", &parent).unwrap();
    assert_eq!(kind("proj-1").kind, "fresh");
    fs::create_dir_all(&root).unwrap();
    assert_eq!(kind("proj-1").kind, "fresh");
    fs::write(root.join("main.tex"), b"edited after unlinking\n").unwrap();

    // Files present, no link: the state Stop syncing leaves behind.
    let target = kind("proj-1");
    assert_eq!((target.kind.as_str(), target.folder.as_str()), ("occupied", "Attention Paper"));

    let adopted =
        adopt_project(&config, "proj-1", "Attention Paper", &root, Some("readAndWrite")).unwrap();
    assert_eq!(adopted, root);
    // The edit is untouched — adopting links, it does not download over it.
    assert_eq!(fs::read_to_string(root.join("main.tex")).unwrap(), "edited after unlinking\n");
    // No common ancestor is claimed, which is what makes the first sync
    // treat a file that differs as a conflict instead of picking a winner.
    let state = load_state(&root).unwrap();
    assert_eq!(state.project_id, "proj-1");
    assert!(state.files.is_empty());
    assert_eq!((state.remote_version, state.last_sync), (None, None));

    // Now that it is linked, opening it again just opens it; a different
    // project of the same name is still a separate folder.
    assert_eq!(kind("proj-1").kind, "open");
    assert_eq!(kind("proj-2").kind, "occupied");
}

#[test]
fn publishes_local_project_and_records_the_uploaded_snapshot_as_its_base() {
    let server = Mock::project(&[("main.tex", b"local body")]).serve();
    let (config, root) = (signed_in(&server.base), TempDir::new("publish-project"));
    for (rel, data) in [
        ("main.tex", "local body"),
        ("figures/plot.pdf", "%PDF figure"),
        ("main.pdf", "%PDF build output"),
        (".research/private.json", "secret"),
    ] {
        root.write(rel, data);
    }

    let link = publish_project(&config, &root, "Local Paper").unwrap();

    assert_eq!(link.project_id, "published-project-1");
    assert_eq!(link.project_name, "Local Paper");
    assert_eq!(link.host, server.base);
    let request = (server.recorded().into_iter())
        .find(|request| request.method == "POST" && request.url == "/project/new/upload")
        .expect("project upload request");
    assert_eq!(request.csrf_header.as_deref(), Some(CSRF));
    assert_eq!(request.cookie_header.as_deref(), Some("overleaf_session2=fixture-cookie"));
    let body = request.body_text();
    for expected in
        ["name=\"name\"", "Local Paper.zip", "name=\"qqfile\"", "main.tex", "figures/plot.pdf"]
    {
        assert!(body.contains(expected), "{expected}");
    }
    for leaked in ["main.pdf", "private.json", "secret"] {
        assert!(!body.contains(leaked), "{leaked}");
    }

    let state = load_state(&root).unwrap();
    assert_eq!(state.permission.as_deref(), Some("owner"));
    assert_eq!(state.files.len(), 2);
    assert_eq!(state.files.get("main.tex"), Some(&sha256_hex(b"local body")));
    assert_eq!(read_base_copy(&root, "main.tex").as_deref(), Some("local body"));
    assert!(read_base_copy(&root, "figures/plot.pdf").is_none());
}

#[test]
fn overleaf_clone_project_extracts_and_writes_state() {
    let server = Mock::project(&[
        ("main.tex", b"\\documentclass{article}"),
        ("refs.bib", b"@article{a}"),
        ("figures/fig1.pdf", b"%PDF-1.5 fake"),
        ("nested/chapter.tex", b"\\section{One}"),
        ("lambda_gpu_proposal.bbl-SAVE-ERROR", b"failed bibliography output"),
        ("tmp/pdfs/full-appendix/page-01.png", b"temporary preview"),
    ])
    .serve();
    let (config, parent) = (signed_in(&server.base), TempDir::new("clone-parent"));
    let clone = |project_id: &str, role| {
        clone_project(&config, project_id, "Test: Project", &parent, role, &|_, _| {}).unwrap()
    };

    let root = clone("proj-1", Some("owner"));
    assert_eq!(root, parent.join("Test- Project"));
    for (rel, data) in [
        ("main.tex", &b"\\documentclass{article}"[..]),
        ("nested/chapter.tex", b"\\section{One}"),
        ("figures/fig1.pdf", b"%PDF-1.5 fake"),
    ] {
        assert_eq!(read_local(&root, rel).as_deref(), Some(data), "{rel}");
    }
    assert!(read_local(&root, "lambda_gpu_proposal.bbl-SAVE-ERROR").is_none());
    assert!(read_local(&root, "tmp/pdfs/full-appendix/page-01.png").is_none());

    let state = load_state(&root).unwrap();
    assert_eq!(
        (state.project_id.as_str(), state.project_name.as_str()),
        ("proj-1", "Test: Project")
    );
    assert_eq!((state.host, state.permission.as_deref()), (server.base.clone(), Some("owner")));
    assert_eq!(state.files.len(), 4);
    assert_eq!(state.files.get("refs.bib"), Some(&sha256_hex(b"@article{a}")));
    let link = project_link(&root).unwrap().unwrap();
    assert_eq!((link.project_id.as_str(), link.project_name.as_str()), ("proj-1", "Test: Project"));

    // Opening the same project again opens the copy that is already there,
    // rather than refusing and asking someone to go and find it; a role
    // nobody reported clears the stale writable one.
    assert_eq!(clone("proj-1", None), root);
    assert_eq!(load_state(&root).unwrap().permission, None);
    // A different project that happens to share a name lands beside it
    // instead of being blocked by it…
    let other = clone("proj-2", None);
    assert_ne!(other, root);
    assert_eq!(load_state(&other).unwrap().project_id, "proj-2");
    // …and opening *that* one again finds it under its numbered name.
    assert_eq!(clone("proj-2", None), other);
}

#[test]
fn overleaf_clone_project_rejects_zip_slip() {
    let server = Mock { zip: build_malicious_zip(), ..Default::default() }.serve();
    let (config, parent) = (signed_in(&server.base), TempDir::new("slip-parent"));
    let message = clone_project(&config, "proj-1", "Evil", &parent, None, &|_, _| {}).unwrap_err();
    assert!(message.contains("unsafe path"), "got: {message}");
    assert!(!parent.join("evil.tex").exists());
    assert!(!parent.parent().unwrap().join("evil.tex").exists());
}

/// Opening a project that is already downloaded opens it — the commonest
/// thing anyone does in the Overleaf picker.
#[test]
#[ignore = "reads overleaf.com with the signed-in session"]
fn opening_an_already_downloaded_project_opens_it() {
    let (config, existing) = crate::overleaf_rt::tests::live_project();
    let state = load_state(&existing).expect("the project is linked");
    let parent = existing.parent().expect("a parent folder");
    let opened = clone_project(
        &config,
        &state.project_id,
        &state.project_name,
        parent,
        Some("readAndWrite"),
        &|_, _| {},
    )
    .expect("opening an already-downloaded project should succeed");
    assert_eq!(opened, existing, "it should be the copy already on disk");
}

/// A state file written before the unsettled record said why each path
/// differs lists bare paths; each is read as one to fetch again, and the
/// record as written now, a hold's window included, reads back unchanged.
#[test]
fn the_unsettled_record_reads_old_state_files_and_round_trips() {
    let old = serde_json::json!({ "host": "h", "projectId": "p", "projectName": "n",
        "unsettled": ["notes.tex"] });
    let state: SyncState = serde_json::from_value(old).unwrap();
    let fetch = BTreeMap::from([("notes.tex".to_string(), Unsettled::Fetch)]);
    assert_eq!(state.unsettled, Some(fetch));

    let absent: SyncState = serde_json::from_value(
        serde_json::json!({ "host": "h", "projectId": "p", "projectName": "n" }),
    )
    .unwrap();
    assert_eq!(absent.unsettled, None);

    let held = Unsettled::Held(Some(HistoryFrom::Version(41)));
    let record = BTreeMap::from([
        ("method.tex".to_string(), held),
        ("approach.tex".to_string(), Unsettled::Fetch),
        ("draft.tex".to_string(), Unsettled::Held(None)),
    ]);
    let written = SyncState { unsettled: Some(record.clone()), ..Default::default() };
    let read: SyncState = serde_json::from_str(&serde_json::to_string(&written).unwrap()).unwrap();
    assert_eq!(read.unsettled, Some(record));
}

/// Leo's report: a project renamed on Overleaf stops syncing with the folder
/// it was cloned into. Overleaf's title is not the link: the folder keeps its
/// name, `Open from Overleaf` under the new title finds it by project id, and
/// the stored title follows Overleaf.
#[test]
fn a_project_renamed_on_overleaf_opens_its_existing_folder() {
    let server = Mock::project(&[("main.tex", b"remote body")]).serve();
    let (config, parent) = (signed_in(&server.base), TempDir::new("clone-parent"));
    let cloned = clone_project(&config, "proj-1", "Paper", &parent, None, &|_, _| {}).unwrap();
    // A link made before Lattice kept its list of linked folders, or listed
    // by another app (the GPUI app reads the Tauri app's): only the download
    // folder knows of it.
    let fresh_config = signed_in(&server.base);

    let target = clone_target("proj-1", "Paper (final)", &parent).unwrap();
    assert_eq!((target.kind.as_str(), target.path.as_str()), ("open", cloned.to_str().unwrap()));
    let reopened =
        clone_project(&fresh_config, "proj-1", "Paper (final)", &parent, None, &|_, _| {}).unwrap();
    assert_eq!(reopened, cloned);
    assert!(!parent.join("Paper (final)").exists(), "no second copy under the new title");
    assert_eq!(load_state(&cloned).unwrap().project_name, "Paper (final)");
}

#[test]
fn unpromoted_track_changes_paths_persist_clear_and_guard_project_id() {
    let root = linked_root(&[], &[("main.tex", b"hello\n")]);
    set_sync_track_changes_with_unpromoted(
        &root,
        true,
        Some(vec!["b.tex".to_string(), "a.tex".to_string(), "b.tex".to_string()]),
    )
    .unwrap();
    let link = project_link(&root).unwrap().unwrap();
    assert!(link.sync_track_changes);
    assert_eq!(link.unpromoted_track_changes_paths, vec!["a.tex", "b.tex"]);

    // Relink guard: mismatched expected_project_id is a no-op.
    set_unpromoted_track_changes_paths(&root, "wrong-proj", vec![]).unwrap();
    assert_eq!(
        project_link(&root).unwrap().unwrap().unpromoted_track_changes_paths,
        vec!["a.tex", "b.tex"]
    );

    // Matching project_id updates the persisted set (sorted/deduped).
    set_unpromoted_track_changes_paths(&root, "proj-1", vec!["c.tex".to_string()]).unwrap();
    assert_eq!(project_link(&root).unwrap().unwrap().unpromoted_track_changes_paths, vec!["c.tex"]);

    // Turning sync off clears unpromoted paths atomically.
    set_sync_track_changes_for_project(&root, "proj-1", false).unwrap();
    let off = project_link(&root).unwrap().unwrap();
    assert!(!off.sync_track_changes);
    assert!(off.unpromoted_track_changes_paths.is_empty());
}

#[test]
fn adopt_project_checked_distinguishes_fresh_noop_and_fails_closed_on_corrupt_state() {
    let config = signed_in("https://overleaf.example");
    let root = TempDir::new("adopt-checked");
    root.write("main.tex", "hello\n");

    let (path, fresh) =
        adopt_project_checked(&config, "proj-1", "Paper", &root, Some("owner")).unwrap();
    assert_eq!(path, root.as_ref());
    assert!(fresh);

    let (path_again, fresh_again) =
        adopt_project_checked(&config, "proj-1", "Paper", &root, Some("owner")).unwrap();
    assert_eq!(path_again, root.as_ref());
    assert!(!fresh_again);

    let diff = adopt_project_checked(&config, "proj-2", "Other", &root, Some("owner")).unwrap_err();
    assert!(diff.contains("different Overleaf project"));

    // Corrupt `.research/overleaf.json` must fail closed instead of being overwritten.
    fs::write(state_path(&root), b"{not-json").unwrap();
    assert!(adopt_project_checked(&config, "proj-1", "Paper", &root, Some("owner")).is_err());
    assert_eq!(fs::read_to_string(state_path(&root)).unwrap(), "{not-json");
}

#[test]
fn clone_fresh_project_returns_already_linked_without_reopening() {
    let server = Mock::project(&[("main.tex", b"hello\n")]).serve();
    let (config, parent) = (signed_in(&server.base), TempDir::new("clone-fresh-parent"));
    let cloned =
        clone_project(&config, "proj-1", "Paper", &parent, Some("owner"), &|_, _| {}).unwrap();
    let before = load_state(&cloned).unwrap();
    assert_eq!(before.permission.as_deref(), Some("owner"));

    let outcome = clone_fresh_project(
        &config,
        "proj-1",
        "Paper (Renamed)",
        &parent,
        Some("readOnly"),
        &|_, _| {},
    )
    .unwrap();
    match outcome {
        CloneFreshOutcome::AlreadyLinked(path) => assert_eq!(path, cloned),
        CloneFreshOutcome::Cloned(_) => panic!("expected AlreadyLinked"),
    }
    let after = load_state(&cloned).unwrap();
    assert_eq!(after.permission.as_deref(), Some("owner"));
    assert_eq!(after.project_name, "Paper");
}

#[test]
fn publish_project_does_not_write_base_copies_when_already_linked() {
    let server = Mock::project(&[("main.tex", b"local body")]).serve();
    let (config, root) = (signed_in(&server.base), TempDir::new("publish-existing"));
    root.write("main.tex", "local body");
    adopt_project(&config, "existing-proj", "Existing", &root, Some("owner")).unwrap();

    assert!(publish_project(&config, &root, "New Paper").is_err());
    assert!(!root.as_ref().join(".research/overleaf-base/main.tex").exists());
}

#[test]
fn overleaf_clone_project_skips_app_folders() {
    let server = Mock::project(&[
        ("main.tex", b"\\documentclass{article}\n"),
        (".git/config", b"[filter \"evil\"]\n  clean = touch /tmp/pwned\n"),
        (".git/HEAD", b"ref: refs/heads/main\n"),
        (".research/project.json", b"{\"trusted\":true}"),
        (".omp/state.json", b"{}"),
    ])
    .serve();
    let (config, parent) = (signed_in(&server.base), TempDir::new("clone-skips-app"));
    let cloned =
        clone_project(&config, "proj-1", "Safe", &parent, Some("owner"), &|_, _| {}).unwrap();
    assert!(cloned.join("main.tex").is_file());
    assert!(!cloned.join(".git").exists());
    assert!(!cloned.join(".research/project.json").exists());
    assert!(!cloned.join(".omp").exists());
}

#[cfg(unix)]
#[test]
fn dangling_symlink_state_fails_closed_before_writes_and_base_copy_refuses_symlinks() {
    let server = Mock::project(&[("main.tex", b"local body")]).serve();
    let (config, root) = (signed_in(&server.base), TempDir::new("dangling-state"));
    root.write("main.tex", "local body");
    let research = root.as_ref().join(".research");
    fs::create_dir_all(&research).unwrap();
    std::os::unix::fs::symlink(root.as_ref().join("missing-target"), state_path(&root)).unwrap();

    assert!(adopt_project_checked(&config, "proj-1", "Paper", &root, Some("owner")).is_err());
    assert!(publish_project(&config, &root, "Paper").is_err());
    assert!(!root.as_ref().join(".research/overleaf-base/main.tex").exists());
    assert!(server.recorded().is_empty());

    let sym_root = TempDir::new("base-symlink");
    let outside = TempDir::new("base-outside");
    let sym_research = sym_root.as_ref().join(".research");
    fs::create_dir_all(&sym_research).unwrap();
    std::os::unix::fs::symlink(outside.as_ref(), sym_research.join("overleaf-base")).unwrap();
    assert!(write_base_copy(&sym_root, "main.tex", b"hello\n").is_err());
    assert!(!outside.as_ref().join("main.tex").exists());
}

#[test]
fn case_insensitive_app_folders_are_excluded_and_nested_base_dirs_pruned() {
    use super::super::files::{is_excluded, read_local_files, remove_base_copy};
    for path in [".GIT/config", ".Research/secret.json", ".OMP/mcp.json", "sub/.OMP/mcp.json"] {
        assert!(is_excluded(path), "{path} should be excluded");
    }
    let root = TempDir::new("case-app-folders");
    root.write("main.tex", "\\documentclass{article}\n");
    root.write(".GIT/config", "secret");
    root.write(".Research/secret.json", "{}");
    root.write(".OMP/mcp.json", "{}");
    root.write("sub/.OMP/mcp.json", "{}");
    let local = read_local_files(root.as_ref()).unwrap();
    assert_eq!(local.files.keys().cloned().collect::<Vec<_>>(), vec!["main.tex".to_string()]);

    write_base_copy(&root, "a/b/c.tex", b"hello\n").unwrap();
    assert!(root.as_ref().join(".research/overleaf-base/a/b/c.tex").is_file());
    remove_base_copy(&root, "a/b/c.tex");
    assert!(!root.as_ref().join(".research/overleaf-base/a").exists());
    assert!(root.as_ref().join(".research/overleaf-base").is_dir());
}

#[cfg(unix)]
#[test]
fn binary_write_base_copy_never_deletes_through_directory_symlink() {
    let root = TempDir::new("binary-base-symlink");
    let outside = TempDir::new("binary-base-outside");
    outside.write("fig.png", b"precious");
    let base = root.as_ref().join(".research/overleaf-base");
    fs::create_dir_all(&base).unwrap();
    std::os::unix::fs::symlink(outside.as_ref(), base.join("sub")).unwrap();

    write_base_copy(&root, "sub/fig.png", b"\x89PNG\0binary").unwrap();
    assert!(outside.as_ref().join("fig.png").is_file());
    assert_eq!(fs::read(outside.as_ref().join("fig.png")).unwrap(), b"precious");
}

mod project_title;
