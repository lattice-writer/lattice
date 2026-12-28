//! Which folder `open_project` opens for what an agent asked, or why none:
//! the native app's tool (`gpui` `shell/mcp_host/open_project.rs`) gathers
//! the projects it knows and this decides, without a window.
//!
//! Two rules hold whatever the spelling: a shared or system folder is never
//! opened unasked, since opening one writes `.research` and `.gitignore` into
//! it, and a name that fits two folders opens neither.

use std::path::{Path, PathBuf};

use lattice_core::project::{KnownFolders, SharedFolderKind, classify_shared_folder};

/// How many projects a name that fits none is answered with.
const LISTED: usize = 10;

/// A project Lattice knows: one a window holds now, or a recent one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    /// The name its tab or the recent projects show.
    pub name: String,
    pub folder: PathBuf,
    /// A window holds it now.
    pub open: bool,
    /// When a window last opened it, in ms since the epoch.
    pub opened_at: Option<u64>,
}

/// The shared folders of this account.
pub fn shared_folders() -> KnownFolders {
    with_system_temp(KnownFolders::detect())
}

/// `known` with the temporary folders its `TMPDIR` may not name.
fn with_system_temp(mut known: KnownFolders) -> KnownFolders {
    #[cfg(target_os = "macos")]
    known.temp.extend(crate::launch::user_temp());
    if cfg!(unix) {
        known.temp.extend([PathBuf::from("/tmp"), PathBuf::from("/var/tmp")]);
    }
    known
}

/// The folder to open for `asked`, a project's name or a folder, at `now` ms
/// since the epoch; the error is what the agent is told, and then nothing is
/// opened. A project a window already holds is answered even in a shared
/// folder, since answering it opens nothing.
pub fn resolve(
    asked: &str, known: &[Known], shared: &KnownFolders, now: u64,
) -> Result<PathBuf, String> {
    let asked = asked.trim();
    if asked.is_empty() {
        return Err("Give the project's name or its folder. Nothing was opened.".to_string());
    }
    let entries = entries(known);
    if let Some(folder) = as_folder(asked, shared) {
        if !folder.exists() {
            return Err(format!("The folder {} is not there. Nothing was opened.", shown(&folder)));
        }
        if !folder.is_dir() {
            return Err(format!(
                "{} is a file, not a project's folder. Nothing was opened.",
                shown(&folder)
            ));
        }
        let folder = canonical(&folder);
        let open = entries.iter().any(|entry| entry.open && same_folder(&entry.folder, &folder));
        return allowed(folder, open, shared);
    }
    let wanted = normalized(asked);
    let matches: Vec<&Entry> = entries
        .iter()
        .filter(|entry| entry.names.iter().any(|name| normalized(name) == wanted))
        .collect();
    // A folder that is gone still counts: the writer may mean that copy.
    match matches.as_slice() {
        [only] if only.folder.is_dir() => allowed(only.folder.clone(), only.open, shared),
        [gone] => Err(format!(
            "The folder of {asked} ({}) is not there any more: it was moved, renamed or deleted, \
             or its drive is not connected. Nothing was opened.",
            shown(&gone.folder)
        )),
        [] => Err(nothing_matches(asked, &wanted, &entries, now)),
        _ => Err(format!(
            "More than one folder matches {asked}, so nothing was opened. Call open_project again \
             with one of these folders:\n{}",
            listing(&matches, now)
        )),
    }
}

/// One folder and every name it goes by.
struct Entry {
    folder: PathBuf,
    /// The name it was first known by, then the other names and the folder's.
    names: Vec<String>,
    open: bool,
    opened_at: Option<u64>,
}

/// `known` with each folder once, open projects first, then the newest.
fn entries(known: &[Known]) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for project in known {
        let folder = canonical(&project.folder);
        let entry = match entries.iter().position(|entry| same_folder(&entry.folder, &folder)) {
            Some(at) => &mut entries[at],
            None => {
                let names =
                    folder.file_name().map(|name| name.to_string_lossy().into_owned()).into_iter();
                entries.push(Entry {
                    names: std::iter::once(project.name.clone()).chain(names).collect(),
                    folder,
                    open: false,
                    opened_at: None,
                });
                entries.last_mut().expect("just pushed")
            }
        };
        entry.names.push(project.name.clone());
        entry.open |= project.open;
        entry.opened_at = entry.opened_at.max(project.opened_at);
    }
    entries.sort_by_key(|entry| std::cmp::Reverse((entry.open, entry.opened_at)));
    entries
}

/// `asked` as a folder, when it is written as one.
fn as_folder(asked: &str, shared: &KnownFolders) -> Option<PathBuf> {
    if let Some(home) = &shared.home {
        if asked == "~" {
            return Some(home.clone());
        }
        if let Some(rest) = asked.strip_prefix("~/") {
            return Some(home.join(rest));
        }
    }
    let path = Path::new(asked);
    path.is_absolute().then(|| path.to_path_buf())
}

/// A name with case, surrounding spaces and the difference between spaces,
/// hyphens and underscores taken out.
fn normalized(name: &str) -> String {
    name.to_lowercase()
        .split(|c: char| c.is_whitespace() || c == '-' || c == '_')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// One folder, however two paths spell it. The file system's own identity
/// covers what resolving a path does not: letter case on a volume that
/// ignores it, and macOS's second path to the data volume.
pub fn same_folder(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if let (Ok(a), Ok(b)) = (std::fs::metadata(a), std::fs::metadata(b)) {
            return (a.dev(), a.ino()) == (b.dev(), b.ino());
        }
    }
    a.components().eq(b.components()) || a.canonicalize().is_ok_and(|a| a == canonical(b))
}

/// Whether `folder` is where a volume is mounted.
fn volume_root(folder: &Path) -> bool {
    // The data volume's root shares its device with the folder above it, so
    // the system is asked for the mount point.
    #[cfg(target_os = "macos")]
    if mount_point(folder).is_some_and(|mounted| same_folder(&mounted, folder)) {
        return true;
    }
    let Some(parent) = folder.parent() else {
        return true;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if let (Ok(folder), Ok(parent)) = (std::fs::metadata(folder), std::fs::metadata(parent)) {
            return folder.dev() != parent.dev();
        }
    }
    let _ = parent;
    false
}

#[cfg(target_os = "macos")]
fn mount_point(folder: &Path) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt as _;
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    // SAFETY: a zeroed `statfs` is valid, and the path ends in NUL.
    let mut stats: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(path.as_ptr(), &mut stats) } != 0 {
        return None;
    }
    // SAFETY: the system ends the name in NUL.
    let name = unsafe { std::ffi::CStr::from_ptr(stats.f_mntonname.as_ptr()) };
    Some(std::ffi::OsStr::from_bytes(name.to_bytes()).into())
}

/// Which shared folder `folder` is, if it is one.
pub fn shared_kind(folder: &Path, shared: &KnownFolders) -> Option<SharedFolderKind> {
    let folder = canonical(folder);
    if volume_root(&folder) {
        return Some(SharedFolderKind::DriveRoot);
    }
    if let Some(home) = shared.home.as_deref().map(canonical) {
        if same_folder(&folder, &home) {
            return Some(SharedFolderKind::Home);
        }
        if home.ancestors().skip(1).any(|above| same_folder(&folder, above)) {
            return Some(SharedFolderKind::AboveHome);
        }
    }
    let one_of = |folders: &[PathBuf]| folders.iter().any(|known| same_folder(&folder, known));
    if one_of(&shared.desktop) {
        return Some(SharedFolderKind::Desktop);
    }
    if one_of(&shared.downloads) {
        return Some(SharedFolderKind::Downloads);
    }
    if one_of(&shared.documents) {
        return Some(SharedFolderKind::Documents);
    }
    if folder.ancestors().any(|above| shared.temp.iter().any(|temp| same_folder(above, temp))) {
        return Some(SharedFolderKind::Temp);
    }
    classify_shared_folder(&folder, shared)
}

fn allowed(folder: PathBuf, open: bool, shared: &KnownFolders) -> Result<PathBuf, String> {
    if !open {
        may_open(&folder, shared)?;
    }
    Ok(folder)
}

/// Whether a window may be opened on `folder` unasked; the error is what the
/// agent is told.
pub fn may_open(folder: &Path, shared: &KnownFolders) -> Result<(), String> {
    let Some(kind) = shared_kind(folder, shared) else {
        return Ok(());
    };
    let what = match kind {
        SharedFolderKind::Home => "the home folder",
        SharedFolderKind::AboveHome => "a folder that holds the home folder",
        SharedFolderKind::Desktop => "the Desktop",
        SharedFolderKind::Downloads => "the Downloads folder",
        SharedFolderKind::Documents => "the Documents folder",
        SharedFolderKind::DriveRoot => "the root of a drive",
        SharedFolderKind::Temp => "in a temporary folder",
    };
    Err(format!(
        "{} is {what}, which open_project does not open, because opening it adds a .research \
         folder and .gitignore entries there. Nothing was opened. Name a project folder inside it, \
         or ask the user to open it in Lattice.",
        shown(folder)
    ))
}

fn nothing_matches(asked: &str, wanted: &str, entries: &[Entry], now: u64) -> String {
    let there = entries.iter().filter(|entry| entry.folder.is_dir());
    let (mut listed, rest): (Vec<&Entry>, Vec<&Entry>) = there.partition(|entry| {
        !wanted.is_empty() && entry.names.iter().any(|name| normalized(name).contains(wanted))
    });
    listed.extend(rest);
    listed.truncate(LISTED);
    if listed.is_empty() {
        return format!(
            "Lattice knows no project named {asked} and has no recent project. Call open_project \
             with the project's folder."
        );
    }
    format!(
        "Lattice knows no project named {asked}, so nothing was opened. Call open_project again \
         with a name or folder below, or with another folder:\n{}",
        listing(&listed, now)
    )
}

fn listing(entries: &[&Entry], now: u64) -> String {
    entries
        .iter()
        .map(|entry| {
            let when = if entry.open {
                "open now".to_string()
            } else {
                entry.opened_at.map_or_else(
                    || "last opened at an unknown time".to_string(),
                    |at| format!("last opened {}", ago(now.saturating_sub(at))),
                )
            };
            let gone = if entry.folder.is_dir() { "" } else { ", the folder is not there" };
            format!("- {}: {} ({when}{gone})", entry.names[0], shown(&entry.folder))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn ago(ms: u64) -> String {
    let minutes = ms / 60_000;
    let (count, unit) = match minutes {
        0 => return "just now".to_string(),
        1..60 => (minutes, "minute"),
        60..1_440 => (minutes / 60, "hour"),
        _ => (minutes / 1_440, "day"),
    };
    format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" })
}

fn shown(folder: &Path) -> String {
    folder.display().to_string()
}

// The rules are the Mac app's, and their cases are written as its paths.
#[cfg(all(test, unix))]
mod tests;
