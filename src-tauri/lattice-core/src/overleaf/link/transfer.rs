use super::*;
use crate::overleaf::clock;

/// What "Open from Overleaf" would do with a project, so the app can ask
/// before it acts rather than quietly pick.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloneTarget {
    /// `open` — already linked here, just open it.
    /// `fresh` — nothing in the way, download it.
    /// `occupied` — a folder of that name holds files but is not linked to
    /// any Overleaf project. Unlinking leaves exactly this, so it is the
    /// state a project is in after Stop syncing.
    pub kind: String,
    pub path: String,
    /// The folder's name, for saying which one is meant.
    pub folder: String,
}

/// `fresh`, `open` or `occupied`, as in [`CloneTarget::kind`].
pub(super) fn occupancy(root: &Path, project_id: &str) -> &'static str {
    if !root.exists() || fs::read_dir(root).is_ok_and(|mut entries| entries.next().is_none()) {
        "fresh"
    } else if load_state(root).is_ok_and(|state| state.project_id == project_id) {
        "open"
    } else {
        "occupied"
    }
}

/// Describe the destination without touching anything.
pub fn clone_target(
    project_id: &str, project_name: &str, dest_parent: &Path,
) -> Result<CloneTarget, String> {
    let folder = sanitize_project_name(project_name)?;
    if let Some(linked) = linked_download(dest_parent, project_id) {
        let folder = linked.file_name().map_or(folder, |name| name.to_string_lossy().into_owned());
        return Ok(CloneTarget {
            kind: "open".into(),
            path: linked.to_string_lossy().into_owned(),
            folder,
        });
    }
    let root = dest_parent.join(&folder);
    let kind = occupancy(&root, project_id).to_string();
    Ok(CloneTarget { kind, path: root.to_string_lossy().into_owned(), folder })
}

/// Plenty for anyone's downloads, and a bound on what one lookup reads.
const MAX_DOWNLOADS: usize = 500;

/// The folders directly inside `dest_parent`, where projects download, each
/// a candidate copy of some project. A download is named after the project's
/// title when it was made, and Overleaf lets anyone rename a project, so the
/// folder that holds a project is found by reading each one's own link, never
/// by its name.
pub fn download_folders(dest_parent: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dest_parent) else { return Vec::new() };
    let mut folders: Vec<PathBuf> = (entries.flatten())
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .take(MAX_DOWNLOADS)
        .collect();
    folders.sort();
    folders
}

/// The folder in `dest_parent` already linked to `project_id`, whatever the
/// project is called now.
fn linked_download(dest_parent: &Path, project_id: &str) -> Option<PathBuf> {
    (download_folders(dest_parent).into_iter())
        .find(|folder| load_state(folder).is_ok_and(|state| state.project_id == project_id))
}

/// Ready a folder already linked to `project_id` to open again, recording the
/// role the dashboard now reports. That role is the one thing that can have
/// changed while the folder sat there. A missing dashboard role clears an old
/// writable role: unknown must fail closed until realtime supplies fresh
/// evidence.
pub fn reopen_local_copy(
    config_dir: &Path, root: &Path, project_id: &str, project_name: Option<&str>,
    access_level: Option<&str>,
) -> Result<(), String> {
    with_state_lock(root, || {
        let mut state = load_state(root)?;
        if state.project_id != project_id {
            return Err(format!(
                "{} is no longer linked to this Overleaf project.",
                root.display()
            ));
        }
        let retitled = state.retitle(project_name);
        if retitled || state.permission.as_deref() != access_level {
            state.permission = access_level.map(str::to_string);
            save_state(root, &state)?;
        }
        Ok(())
    })?;
    remember_local_copy(config_dir, root);
    Ok(())
}

/// Fold a project name into a safe folder name, mirroring
/// `project::validate_new_project_name` (no separators) and stripping
/// characters macOS cannot store.
pub(super) fn sanitize_project_name(name: &str) -> Result<String, String> {
    let cleaned: String = (name.trim().chars())
        .map(|c| match c {
            '/' | '\\' | ':' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().to_string();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return Err("That Overleaf project name cannot be used as a folder name.".to_string());
    }
    Ok(cleaned)
}

/// Link a folder that is already on disk to an Overleaf project, without
/// downloading over it.
///
/// No base copies are written, and the file table starts empty, which is the
/// truth: there is no common ancestor for these two copies. The first sync
/// therefore treats every file that differs as a conflict — Overleaf's version
/// takes the path and the local one is kept beside it as
/// `name (local conflict …)` — and files that are byte-identical stay quiet.
/// Nothing is overwritten silently and nothing is thrown away.
/// True when `.research/overleaf.json` exists on disk, including as a dangling
/// symlink (unlike `Path::exists()`, which follows symlinks and returns false).
pub(super) fn state_entry_exists(root: &Path) -> bool {
    fs::symlink_metadata(state_path(root)).is_ok()
}

/// Like [`adopt_project`], failing closed on corrupt/unreadable existing link
/// state and returning `(root, adopted_fresh)` where `adopted_fresh` is `false`
/// if the folder was already linked to `project_id`.
pub fn adopt_project_checked(
    config_dir: &Path, project_id: &str, project_name: &str, root: &Path,
    access_level: Option<&str>,
) -> Result<(PathBuf, bool), String> {
    let session = load_session(config_dir)?;
    if !root.is_dir() {
        return Err(format!("{} is not a folder.", root.display()));
    }
    let linked = SyncState::linked(session.host, project_id, project_name, access_level);
    let adopted_fresh = with_state_lock(root, || {
        if state_entry_exists(root) {
            let mut existing = load_state(root)?;
            if existing.project_id != project_id {
                return Err(
                    "This folder is already linked to a different Overleaf project. Stop syncing it first before linking another project."
                        .to_string(),
                );
            }
            let retitled = existing.retitle(Some(project_name));
            if retitled || existing.permission.as_deref() != access_level {
                existing.permission = access_level.map(str::to_string);
                save_state(root, &existing)?;
            }
            return Ok(false);
        }
        save_state(root, &linked)?;
        Ok(true)
    })?;
    remember_local_copy(config_dir, root);
    Ok((root.to_path_buf(), adopted_fresh))
}

pub fn adopt_project(
    config_dir: &Path, project_id: &str, project_name: &str, root: &Path,
    access_level: Option<&str>,
) -> Result<PathBuf, String> {
    adopt_project_checked(config_dir, project_id, project_name, root, access_level)
        .map(|(path, _)| path)
}

/// Result of [`clone_fresh_project`], distinguishing a fresh download from an
/// already-linked folder that the caller should lease before reopening.
pub enum CloneFreshOutcome {
    Cloned(PathBuf),
    AlreadyLinked(PathBuf),
}

fn clone_project_inner(
    config_dir: &Path, project_id: &str, project_name: &str, dest_parent: &Path,
    access_level: Option<&str>, progress: DownloadProgress, allow_reopen: bool,
) -> Result<CloneFreshOutcome, String> {
    let session = load_session(config_dir)?;
    let folder_name = sanitize_project_name(project_name)?;
    // Renamed on Overleaf since it was downloaded: the folder keeps the old
    // title, and it is still this project's copy.
    if let Some(linked) = linked_download(dest_parent, project_id) {
        if allow_reopen {
            reopen_local_copy(config_dir, &linked, project_id, Some(project_name), access_level)?;
            return Ok(CloneFreshOutcome::Cloned(linked));
        }
        return Ok(CloneFreshOutcome::AlreadyLinked(linked));
    }
    let candidates = std::iter::once(folder_name.clone())
        .chain((2..100).map(|suffix| format!("{folder_name} ({suffix})")))
        .map(|name| dest_parent.join(name));
    let mut selected: Option<PathBuf> = None;
    for candidate in candidates {
        match occupancy(&candidate, project_id) {
            "fresh" => {
                selected = Some(candidate);
                break;
            }
            "open" => {
                if allow_reopen {
                    reopen_local_copy(
                        config_dir,
                        &candidate,
                        project_id,
                        Some(project_name),
                        access_level,
                    )?;
                    return Ok(CloneFreshOutcome::Cloned(candidate));
                }
                return Ok(CloneFreshOutcome::AlreadyLinked(candidate));
            }
            _ => {}
        }
    }
    let root =
        selected.ok_or_else(|| "Too many folders with this name already exist.".to_string())?;
    let client = http_client(120)?;
    // This version was observed before the downloaded snapshot. Recording a
    // newer version fetched afterwards could claim that edits made while the
    // zip was in flight are already present on disk.
    let remote_version = fetch_remote_version(&client, &session.host, &session.cookie, project_id);
    let zip_bytes =
        download_project_zip(&client, &session.host, &session.cookie, project_id, progress)?;
    let mut entries = read_zip_entries(&zip_bytes)?;
    // Paths only letter case tells apart would land on one file here. One of
    // each is written; the version stays unknown so the first probe syncs, and
    // that sync names the rest.
    let (collisions, _) = set_aside(&mut entries, &mut BTreeMap::new(), &BTreeMap::new());

    let existed_before = fs::symlink_metadata(&root).is_ok();
    fs::create_dir_all(&root).map_err(err)?;
    // A `.overleafignore` someone put on Overleaf holds here from the start:
    // what it leaves out is not brought down, as a sync would not. The file
    // itself is written once, like the other excluded files below, so its
    // rules are this copy's; no sync carries it either way after that.
    let ignore =
        entries.get(IGNORE_FILE).map(|bytes| OverleafIgnore::parse(bytes)).unwrap_or_default();
    let result = with_state_lock(&root, || {
        if state_entry_exists(&root) {
            return Err("This folder is already linked to an Overleaf project.".to_string());
        }
        if fs::read_dir(&root).map_err(err)?.next().is_some() {
            return Err("This folder already contains files. Try downloading again.".to_string());
        }
        let mut files = BTreeMap::new();
        let mut ignored_on_overleaf = BTreeMap::new();
        let mut written_files: Vec<String> = Vec::new();
        let mut written_bases: Vec<String> = Vec::new();
        let step = (|| -> Result<(), String> {
            for (rel, data) in &entries {
                // Never materialize private app folders (`.git`, `.research`, `.omp`)
                // from an Overleaf ZIP archive.
                if is_in_app_folder(rel)
                    || is_transient_pdf_render_path(rel)
                    || is_latex_save_error_path(rel)
                {
                    continue;
                }
                if ignore.is_ignored(rel) {
                    ignored_on_overleaf.insert(rel.clone(), None);
                    continue;
                }
                write_local_file(&root, rel, data)?;
                written_files.push(rel.clone());
                if !excluded_in(&entries, rel, &ignore) {
                    files.insert(rel.clone(), sha256_hex(data));
                    // The freshly cloned state is the first common ancestor, so later
                    // syncs can merge concurrent edits, not pick a winner.
                    write_base_copy(&root, rel, data)?;
                    written_bases.push(rel.clone());
                }
            }
            let state = SyncState {
                last_sync: Some(now_iso()),
                agreed_at: Some(clock::now_ms(&session.host)),
                remote_version: remote_version.filter(|_| collisions.is_empty()),
                files,
                ignored_on_overleaf,
                ignore_rules: ignore.fingerprint().map(str::to_string),
                ..SyncState::linked(session.host, project_id, project_name, access_level)
            };
            save_state(&root, &state)
        })();
        if let Err(error) = step {
            for rel in written_bases.iter().rev() {
                remove_base_copy(&root, rel);
            }
            remove_base_copy(&root, ".gitignore");
            if let Ok(project) = ProjectDir::open(&root) {
                for rel in written_files.iter().rev() {
                    let _ = project.remove(rel);
                    prune_empty_parent_dirs(&project, rel, None);
                }
                let _ = project.remove_empty_dir(BASE_DIR);
                let _ = project.remove_empty_dir(STATE_DIR);
            }
            if !existed_before {
                let _ = fs::remove_dir(&root);
            }
            return Err(error);
        }
        Ok(())
    });
    result?;
    remember_local_copy(config_dir, &root);
    Ok(CloneFreshOutcome::Cloned(root))
}

/// Download a project without reopening an already-linked copy so callers can
/// acquire the destination's exclusive lease before calling `reopen_local_copy`.
pub fn clone_fresh_project(
    config_dir: &Path, project_id: &str, project_name: &str, dest_parent: &Path,
    access_level: Option<&str>, progress: DownloadProgress,
) -> Result<CloneFreshOutcome, String> {
    clone_project_inner(
        config_dir,
        project_id,
        project_name,
        dest_parent,
        access_level,
        progress,
        false,
    )
}

/// Download a project and link it. `access_level` is what the dashboard said
/// this account may do, so syncing respects it even before the realtime
/// channel has a chance to confirm.
///
/// A project that is already downloaded here simply opens: a second copy of a
/// project that syncs would only be a second thing to keep in step. A folder of
/// the same name holding something else does not block the download either;
/// the copy lands beside it under a numbered name, the way a second download of
/// the same file would.
pub fn clone_project(
    config_dir: &Path, project_id: &str, project_name: &str, dest_parent: &Path,
    access_level: Option<&str>, progress: DownloadProgress,
) -> Result<PathBuf, String> {
    match clone_project_inner(
        config_dir,
        project_id,
        project_name,
        dest_parent,
        access_level,
        progress,
        true,
    )? {
        CloneFreshOutcome::Cloned(root) | CloneFreshOutcome::AlreadyLinked(root) => Ok(root),
    }
}

/// Create a new Overleaf project from the current local files and make this
/// folder its synchronized working copy.
///
/// The archive is built from the same filtered snapshot ordinary sync uses, so app state, credentials, build output and
/// oversized files cannot leak through a broader export path. Recording that
/// snapshot as the first common ancestor means an edit made locally while the
/// upload is in flight is pushed by the next sync rather than mistaken for
/// content already present remotely.
pub fn publish_project(
    config_dir: &Path, root: &Path, requested_name: &str,
) -> Result<OverleafLink, String> {
    if state_entry_exists(root) {
        return Err("This project is already linked to an Overleaf project.".to_string());
    }
    let project_name = sanitize_project_name(requested_name)?;
    // Everything here goes up, so a guarded turn's direct edits go back first.
    crate::bib_turn_guard::settle(root, None)?;
    let LocalFiles { files, oversized, rejected } = read_local_files(root)?;
    if !oversized.is_empty() {
        return Err(format!("These files are too large for Overleaf: {}.", oversized.join(", ")));
    }
    // Overleaf's import would rename each, and the link would then disagree
    // with Overleaf about every one from its first sync.
    if !rejected.is_empty() {
        let names: Vec<&str> = rejected.iter().map(|file| file.path.as_str()).collect();
        return Err(format!(
            "Overleaf does not allow these file names. Rename them first: {}.",
            names.join(", ")
        ));
    }
    if files.is_empty() {
        return Err("This project has no files that can be uploaded to Overleaf.".to_string());
    }
    let unresolved: Vec<&str> = (files.iter())
        .filter(|(_, bytes)| has_conflict_markers(bytes))
        .map(|(path, _)| path.as_str())
        .collect();
    if !unresolved.is_empty() {
        return Err(format!(
            "Resolve the conflict markers before publishing: {}.",
            unresolved.join(", ")
        ));
    }

    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (path, bytes) in &files {
        writer
            .start_file(path, zip::write::SimpleFileOptions::default())
            .map_err(err)
            .and_then(|()| writer.write_all(bytes).map_err(err))
            .map_err(|error| format!("Could not prepare {path} for Overleaf: {error}"))?;
    }
    let archive = writer
        .finish()
        .map_err(|error| format!("Could not finish the Overleaf archive: {error}"))?
        .into_inner();

    let session = load_session(config_dir)?;
    let client = http_client(180)?;
    let csrf = csrf_token(&client, &session.host, &session.cookie)?;
    let archive_name = format!("{project_name}.zip");
    let part = reqwest::blocking::multipart::Part::bytes(archive)
        .file_name(archive_name.clone())
        .mime_str("application/zip")
        .map_err(err)?;
    let form =
        reqwest::blocking::multipart::Form::new().text("name", archive_name).part("qqfile", part);
    let request = client
        .post(format!("{}/project/new/upload", session.host))
        .header(COOKIE, &session.cookie)
        .header("X-Csrf-Token", &csrf)
        .header(ACCEPT, JSON)
        .multipart(form);
    let response =
        send_as(request, |error| format!("Could not upload the project to Overleaf: {error}"))?;
    let status = response.status();
    let body = response.text().unwrap_or_default();
    let payload = serde_json::from_str::<Value>(&body).ok();
    let field = |key: &str| payload.as_ref().and_then(|value| value.get(key));
    let success = field("success").and_then(Value::as_bool).unwrap_or(status.is_success());
    if !status.is_success() || !success {
        let detail = field("error").and_then(Value::as_str).unwrap_or(body.trim());
        let detail = if detail.is_empty() { "the server did not explain why" } else { detail };
        return Err(format!("Overleaf could not create the project ({status}): {detail}"));
    }
    let project_id = field("project_id")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| "Overleaf created the project but returned no project id.".to_string())?
        .to_string();

    let remote_version = fetch_remote_version(&client, &session.host, &session.cookie, &project_id);
    let state = SyncState {
        last_sync: Some(now_iso()),
        agreed_at: Some(clock::now_ms(&session.host)),
        remote_version,
        files: files.iter().map(|(path, bytes)| (path.clone(), sha256_hex(bytes))).collect(),
        ignore_rules: OverleafIgnore::of(root).fingerprint().map(str::to_string),
        ..SyncState::linked(session.host.clone(), &project_id, &project_name, Some("owner"))
    };
    let finish_link = with_state_lock(root, || {
        if state_entry_exists(root) {
            return Err("This project is already linked to an Overleaf project.".to_string());
        }
        let base_dir_existed = fs::symlink_metadata(root.join(BASE_DIR)).is_ok();
        let base_gitignore_existed =
            fs::symlink_metadata(root.join(BASE_DIR).join(".gitignore")).is_ok();
        let mut written_bases: Vec<&str> = Vec::new();
        let step = (|| -> Result<(), String> {
            for (path, bytes) in &files {
                write_base_copy(root, path, bytes)?;
                written_bases.push(path.as_str());
            }
            save_state(root, &state)
        })();
        if let Err(error) = step {
            for rel in written_bases.iter().rev() {
                remove_base_copy(root, rel);
            }
            if !base_gitignore_existed {
                remove_base_copy(root, ".gitignore");
            }
            if !base_dir_existed {
                if let Ok(project) = ProjectDir::open(root) {
                    let _ = project.remove_empty_dir(BASE_DIR);
                }
            }
            return Err(error);
        }
        Ok(())
    });
    if let Err(error) = finish_link {
        return Err(format!(
            "Overleaf created {}/project/{project_id}, but Lattice could not link this folder: {error}",
            session.host
        ));
    }
    remember_local_copy(config_dir, root);
    Ok(state.link())
}
