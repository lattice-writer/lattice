//! The folders outside a project that the writer lets the Agent read
//! (Settings › Agent, or the Agent's `request_folder_access` question).
//!
//! Nothing here is a sandbox. On macOS the Agent can read any file the
//! writer can, so a grant tells the Agent what it may read without asking
//! again (as `readableFolders` in its context) rather than opening what was
//! shut. For that reason the list is kept in the app's own
//! `agent-read-folders.json`, outside every project, keyed by the project's
//! resolved path: a project cloned from someone else carries no grants, and
//! the Agent cannot add one by editing a project file.
//!
//! A grant is a folder, never a file: asking about a file asks about the
//! folder that holds it. The home folder or a folder above it, a folder
//! fewer than three levels deep, a hidden folder of the home folder
//! (`~/.ssh`, `~/.aws`), the keychains and the app's own files are never
//! granted.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

/// The most folders one project lets the Agent read; the Agent's page refuses
/// a longer list (`MAX_READABLE_FOLDERS` in the fork's `embedMode.ts`).
pub const MAX_READ_FOLDERS: usize = 64;
/// The fewest named folders a granted folder has once resolved, as for the
/// Agent's working folder (`agent_folder.rs`).
const MIN_COMPONENTS: usize = 3;
/// The app-local file of the grants, in Application Support.
const GRANTS: &str = "agent-read-folders.json";

const MISSING: &str = "That file or folder isn't there.";
const TOO_SHALLOW: &str = "The Agent can only be given a folder at least three levels deep.";
const ABOVE_HOME: &str = "The Agent can't be given the home folder or a folder above it.";
const PRIVATE: &str = "The Agent can't be given a hidden folder of the home folder, the keychains or Lattice's own files.";
const TOO_MANY: &str = "A project can let the Agent read at most 64 folders. Remove one first.";
const NO_SUPPORT: &str = "Lattice can't find its Application Support folder.";

/// What a path the Agent asks about comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadTarget {
    /// Inside the project: the Agent reads it already.
    InProject(PathBuf),
    /// A folder the project already lets the Agent read, or one inside it.
    Granted(PathBuf),
    /// A folder to ask about.
    Ask(PathBuf),
}

struct Places {
    home: Option<PathBuf>,
    grants: Option<PathBuf>,
}

fn named(path: &Path) -> usize {
    path.components().filter(|part| matches!(part, Component::Normal(_))).count()
}

/// Grants and revocations read, change and write the one file: one at a
/// time, so a Settings Add racing the Agent's Always loses neither.
static WRITES: Mutex<()> = Mutex::new(());

/// The macOS data volume, which also shows every user folder under this
/// prefix (a firmlink): `/System/Volumes/Data/Users/x` is `/Users/x`.
const DATA_VOLUME: &str = "/System/Volumes/Data";

/// `path` resolved, and named as from `/` when it was reached through the
/// data volume's prefix, so the home folder's checks see it.
fn resolve(path: &Path) -> std::io::Result<PathBuf> {
    let resolved = fs::canonicalize(path)?;
    let Ok(rest) = resolved.strip_prefix(DATA_VOLUME) else {
        return Ok(resolved);
    };
    let firm = Path::new("/").join(rest);
    Ok(if same_file(&resolved, &firm) { firm } else { resolved })
}

#[cfg(unix)]
fn same_file(one: &Path, other: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (fs::metadata(one), fs::metadata(other)) {
        (Ok(one), Ok(other)) => one.dev() == other.dev() && one.ino() == other.ino(),
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_file(_: &Path, _: &Path) -> bool {
    false
}

fn key(path: &Path) -> Option<String> {
    resolve(path).ok().map(|path| path.to_string_lossy().into_owned())
}

impl Places {
    fn host() -> Self {
        Self {
            home: crate::host_paths::home_dir().and_then(|home| resolve(&home).ok()),
            grants: crate::commands::app_support_dir().map(|dir| dir.join(GRANTS)),
        }
    }

    /// The folder `path` names (a file's own folder), resolved, or why it may
    /// not be given.
    fn folder(&self, path: &Path) -> Result<PathBuf, &'static str> {
        let resolved = resolve(path).map_err(|_| MISSING)?;
        let folder = if resolved.is_dir() {
            resolved
        } else {
            resolved.parent().map(Path::to_path_buf).ok_or(MISSING)?
        };
        if named(&folder) < MIN_COMPONENTS {
            return Err(TOO_SHALLOW);
        }
        let home = self.home.as_deref().ok_or(ABOVE_HOME)?;
        if home.starts_with(&folder) {
            return Err(ABOVE_HOME);
        }
        if home.join("Library/Keychains").starts_with(&folder) {
            return Err(PRIVATE);
        }
        if let Ok(below) = folder.strip_prefix(home) {
            let mut parts = below.components();
            let first = parts.next().map(|part| part.as_os_str().to_string_lossy().into_owned());
            let second = parts.next().map(|part| part.as_os_str().to_string_lossy().into_owned());
            if first.as_deref().is_some_and(|name| name.starts_with('.'))
                || (first.as_deref() == Some("Library") && second.as_deref() == Some("Keychains"))
            {
                return Err(PRIVATE);
            }
        }
        let own = self.grants.as_deref().and_then(Path::parent).and_then(|dir| resolve(dir).ok());
        if own.is_some_and(|own| own.starts_with(&folder) || folder.starts_with(&own)) {
            return Err(PRIVATE);
        }
        Ok(folder)
    }

    fn all(&self) -> BTreeMap<String, Vec<String>> {
        self.grants
            .as_deref()
            .and_then(|file| fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save(&self, all: &BTreeMap<String, Vec<String>>) -> Result<(), String> {
        let file = self.grants.as_deref().ok_or(NO_SUPPORT)?;
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir).map_err(|error| error.to_string())?;
        }
        let temporary = file.with_file_name(crate::util::atomic_write_temporary(file.as_os_str()));
        let bytes = serde_json::to_vec_pretty(all).map_err(|error| error.to_string())?;
        fs::write(&temporary, bytes).map_err(|error| error.to_string())?;
        fs::rename(&temporary, file).map_err(|error| error.to_string())
    }

    /// The folders the project at `root` lets the Agent read that are still
    /// there and may still be given, in the order they were granted.
    fn read_folders(&self, root: &Path) -> Vec<PathBuf> {
        let Some(project) = key(root) else {
            return Vec::new();
        };
        self.all()
            .remove(&project)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|folder| self.folder(Path::new(&folder)).ok())
            .take(MAX_READ_FOLDERS)
            .collect()
    }

    fn target(&self, root: &Path, path: &Path) -> Result<ReadTarget, String> {
        let resolved = resolve(path).map_err(|_| MISSING.to_string())?;
        let project = resolve(root).map_err(|_| MISSING.to_string())?;
        if resolved.starts_with(&project) {
            return Ok(ReadTarget::InProject(resolved));
        }
        let folder = self.folder(&resolved).map_err(str::to_string)?;
        Ok(match self.read_folders(root).into_iter().find(|granted| folder.starts_with(granted)) {
            Some(granted) => ReadTarget::Granted(granted),
            None => ReadTarget::Ask(folder),
        })
    }

    fn grant(&self, root: &Path, path: &Path) -> Result<Vec<PathBuf>, String> {
        let folder = self.folder(path).map_err(str::to_string)?;
        let project = key(root).ok_or_else(|| MISSING.to_string())?;
        let folders = self.read_folders(root);
        if folders.iter().any(|granted| folder.starts_with(granted)) {
            return Ok(folders);
        }
        // The list as stored: a folder on a disk that is unplugged now
        // stays granted for when it is back.
        let mut all = self.all();
        let stored = all.entry(project).or_default();
        // A folder holding granted ones stands for them.
        stored.retain(|granted| !Path::new(granted).starts_with(&folder));
        if stored.len() >= MAX_READ_FOLDERS {
            return Err(TOO_MANY.to_string());
        }
        stored.push(folder.to_string_lossy().into_owned());
        self.save(&all)?;
        Ok(self.read_folders(root))
    }

    fn revoke(&self, root: &Path, folder: &Path) -> Result<Vec<PathBuf>, String> {
        let project = key(root).ok_or_else(|| MISSING.to_string())?;
        let mut all = self.all();
        let Some(kept) = all.get_mut(&project) else {
            return Ok(Vec::new());
        };
        // As written, so a folder that has since gone can still be removed.
        let named = folder.to_string_lossy();
        let resolved = key(folder);
        kept.retain(|granted| *granted != named && Some(granted) != resolved.as_ref());
        if kept.is_empty() {
            all.remove(&project);
        }
        self.save(&all)?;
        Ok(self.read_folders(root))
    }
}

/// The folders outside the project at `root` the Agent may read.
pub fn read_folders(root: &Path) -> Vec<PathBuf> {
    Places::host().read_folders(root)
}

/// What `path`, which the Agent asks to read, comes to for the project at
/// `root`: inside it, already granted, or a folder to ask about.
pub fn read_target(root: &Path, path: &Path) -> Result<ReadTarget, String> {
    Places::host().target(root, path)
}

/// Let the Agent of the project at `root` read the folder `path` names (a
/// file's own folder). Returns the project's folders.
pub fn grant_read_folder(root: &Path, path: &Path) -> Result<Vec<PathBuf>, String> {
    let _one_at_a_time = WRITES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    Places::host().grant(root, path)
}

/// Stop letting the Agent of the project at `root` read `folder`. Returns
/// the project's folders.
pub fn revoke_read_folder(root: &Path, folder: &Path) -> Result<Vec<PathBuf>, String> {
    let _one_at_a_time = WRITES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    Places::host().revoke(root, folder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::test_support::Fixture;

    struct Scene {
        _fixture: Fixture,
        places: Places,
        root: PathBuf,
        home: PathBuf,
    }

    /// A home folder holding a project and a Zotero-like storage folder, and
    /// grants of their own beside it, as the real ones are.
    fn scene(label: &str) -> Scene {
        let fixture = Fixture::empty(label);
        let base = fs::canonicalize(&fixture.root).unwrap();
        let home = base.join("home");
        let root = home.join("papers").join("paper");
        fs::create_dir_all(root.join(".research")).unwrap();
        fs::create_dir_all(home.join("Zotero/storage/XZNA6DVR")).unwrap();
        fs::write(home.join("Zotero/storage/XZNA6DVR/paper.pdf"), b"%PDF").unwrap();
        fs::create_dir_all(home.join("papers/StyleSSP")).unwrap();
        fs::create_dir_all(home.join(".ssh")).unwrap();
        fs::create_dir_all(home.join("Library/Keychains")).unwrap();
        let places =
            Places { home: Some(home.clone()), grants: Some(base.join("support").join(GRANTS)) };
        Scene { _fixture: fixture, places, root, home }
    }

    #[test]
    fn a_file_asks_about_its_folder_and_a_grant_answers_for_what_is_inside() {
        let scene = scene("read-folders-grant");
        let (places, root, home) = (&scene.places, &scene.root, &scene.home);
        let zotero = home.join("Zotero/storage/XZNA6DVR");
        assert_eq!(
            places.target(root, &zotero.join("paper.pdf")).unwrap(),
            ReadTarget::Ask(zotero.clone())
        );
        assert_eq!(places.grant(root, &zotero.join("paper.pdf")).unwrap(), vec![zotero.clone()]);
        assert_eq!(
            places.target(root, &zotero.join("paper.pdf")).unwrap(),
            ReadTarget::Granted(zotero.clone())
        );
        assert_eq!(
            places.target(root, &root.join(".research")).unwrap(),
            ReadTarget::InProject(root.join(".research"))
        );
        // Granting again, or a folder inside, changes nothing; a folder
        // holding a grant stands for it.
        assert_eq!(places.grant(root, &zotero).unwrap(), vec![zotero.clone()]);
        let storage = home.join("Zotero/storage");
        assert_eq!(places.grant(root, &storage).unwrap(), vec![storage.clone()]);
        assert_eq!(places.read_folders(root), vec![storage.clone()]);
    }

    #[test]
    fn grants_belong_to_one_project_and_are_revoked_by_name() {
        let scene = scene("read-folders-revoke");
        let (places, root, home) = (&scene.places, &scene.root, &scene.home);
        let style = home.join("papers/StyleSSP");
        places.grant(root, &style).unwrap();
        let other = home.join("papers/other");
        fs::create_dir_all(&other).unwrap();
        assert!(places.read_folders(&other).is_empty());
        assert_eq!(places.revoke(root, &style).unwrap(), Vec::<PathBuf>::new());
        assert!(places.all().is_empty());
        // A folder that has gone is left out, and can still be removed.
        places.grant(root, &style).unwrap();
        fs::remove_dir(&style).unwrap();
        assert!(places.read_folders(root).is_empty());
        places.revoke(root, &style).unwrap();
        assert!(places.all().is_empty());
    }

    #[test]
    fn home_hidden_folders_keychains_and_the_apps_own_are_never_granted() {
        let scene = scene("read-folders-refused");
        let (places, root, home) = (&scene.places, &scene.root, &scene.home);
        assert_eq!(places.grant(root, home).unwrap_err(), ABOVE_HOME);
        assert_eq!(places.grant(root, &home.join(".ssh")).unwrap_err(), PRIVATE);
        assert_eq!(places.grant(root, &home.join("Library/Keychains")).unwrap_err(), PRIVATE);
        assert_eq!(places.grant(root, Path::new("/")).unwrap_err(), TOO_SHALLOW);
        assert_eq!(places.grant(root, &home.join("missing")).unwrap_err(), MISSING);
        let support = places.grants.as_deref().unwrap().parent().unwrap().to_path_buf();
        fs::create_dir_all(support.join("inner")).unwrap();
        assert_eq!(places.grant(root, &support.join("inner")).unwrap_err(), PRIVATE);
        assert_eq!(places.grant(root, &home.join("Library")).unwrap_err(), PRIVATE);
        let homeless = Places { home: None, grants: places.grants.clone() };
        assert_eq!(homeless.grant(root, &home.join("papers/StyleSSP")).unwrap_err(), ABOVE_HOME);
    }

    #[test]
    fn a_project_lets_the_agent_read_at_most_the_cap() {
        let scene = scene("read-folders-cap");
        let (places, root, home) = (&scene.places, &scene.root, &scene.home);
        for index in 0..MAX_READ_FOLDERS {
            let folder = home.join("many").join(index.to_string());
            fs::create_dir_all(&folder).unwrap();
            places.grant(root, &folder).unwrap();
        }
        let one_more = home.join("many-more");
        fs::create_dir_all(&one_more).unwrap();
        assert_eq!(places.grant(root, &one_more).unwrap_err(), TOO_MANY);
        assert_eq!(places.read_folders(root).len(), MAX_READ_FOLDERS);
    }

    #[test]
    fn a_folder_that_is_gone_stays_granted_through_another_grant() {
        let scene = scene("read-folders-unplugged");
        let (places, root, home) = (&scene.places, &scene.root, &scene.home);
        let style = home.join("papers/StyleSSP");
        places.grant(root, &style).unwrap();
        let away = home.join("away");
        fs::rename(&style, &away).unwrap();
        places.grant(root, &home.join("Zotero/storage")).unwrap();
        fs::rename(&away, &style).unwrap();
        assert_eq!(places.read_folders(root), vec![style, home.join("Zotero/storage")]);
    }

    /// The data volume's prefix names the same home folder, so its hidden
    /// folders stay refused through it.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_data_volumes_name_for_a_folder_is_checked_as_the_folder() {
        let scene = scene("read-folders-firmlink");
        let (places, root, home) = (&scene.places, &scene.root, &scene.home);
        let through = Path::new(DATA_VOLUME).join(home.strip_prefix("/").unwrap());
        if !through.exists() {
            return;
        }
        assert_eq!(places.grant(root, &through.join(".ssh")).unwrap_err(), PRIVATE);
        assert_eq!(places.grant(root, &through).unwrap_err(), ABOVE_HOME);
        assert_eq!(
            places.grant(root, &through.join("papers/StyleSSP")).unwrap(),
            vec![home.join("papers/StyleSSP")]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_names_the_folder_it_leads_to() {
        let scene = scene("read-folders-link");
        let (places, root, home) = (&scene.places, &scene.root, &scene.home);
        let link = home.join("papers/zotero-link");
        std::os::unix::fs::symlink(home.join("Zotero/storage"), &link).unwrap();
        assert_eq!(places.grant(root, &link).unwrap(), vec![home.join("Zotero/storage")]);
        let to_ssh = home.join("papers/ssh-link");
        std::os::unix::fs::symlink(home.join(".ssh"), &to_ssh).unwrap();
        assert_eq!(places.grant(root, &to_ssh).unwrap_err(), PRIVATE);
    }
}
