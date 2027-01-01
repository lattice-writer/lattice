//! Who wrote what the write entry put into a project's files, kept until
//! track changes reads the file and signs the change with it.
//!
//! The entry names the writer around its call ([`sign`]); every write made on
//! that thread meanwhile notes what the file held before and what the write
//! put there ([`noting`]). A write made any other way, by another program or
//! on a thread of its own, notes nothing and is signed by when it is seen.

use crate::project::{is_tracked_location, Author, LARGEST_TRACKED_FILE};
use std::cell::RefCell;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{ErrorKind, Read as _};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// One signed write of a file. `before` is none where it was not there,
/// `after` where the write removed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signed {
    /// Its place among the noted writes, to compare with a [`mark`].
    pub at: u64,
    pub before: Option<String>,
    pub after: Option<String>,
    pub by: Author,
}

/// What a write leaves in its file.
#[derive(Clone, Copy)]
pub enum After<'a> {
    Bytes(&'a [u8]),
    /// What the file copied from holds.
    Copy(&'a Path),
    Removed,
    /// Another program writes it (git), so it is read back.
    OnDisk,
}

/// A file's text before a write: none inside where there is no file, and
/// none at all where what is there is not text tracking would read.
pub(crate) type Before = Option<Option<String>>;

thread_local! {
    static SIGNER: RefCell<Option<Author>> = const { RefCell::new(None) };
}

// Never trimmed: a write dropped unread would be signed as someone else's.
// Only text track changes reads is noted, and reading it takes it out.
static HELD: Mutex<Vec<(PathBuf, Signed)>> = Mutex::new(Vec::new());
static NOTED: AtomicU64 = AtomicU64::new(0);

/// Every write noted by now is at or below this, so on disk for a read that
/// starts after the call.
pub fn mark() -> u64 {
    NOTED.load(Ordering::SeqCst)
}

fn held() -> MutexGuard<'static, Vec<(PathBuf, Signed)>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes on this thread are [`sign`]'s author's until this is dropped.
#[must_use = "dropping it at once signs nothing"]
pub struct Signing {
    before: Option<Author>,
    /// The signer is this thread's, so this must be dropped on it.
    thread: PhantomData<*const ()>,
}

pub fn sign(by: Option<Author>) -> Signing {
    Signing { before: SIGNER.replace(by), thread: PhantomData }
}

impl Drop for Signing {
    fn drop(&mut self) {
        SIGNER.set(self.before.take());
    }
}

/// The nearest folder above `path` that track changes has originals for.
fn tracking_root(path: &Path) -> Option<&Path> {
    path.ancestors().skip(1).find(|folder| folder.join(".research/review").is_dir())
}

/// Whether track changes reads `path`, so a note of it is taken again.
fn tracked(path: &Path) -> bool {
    tracking_root(path).is_some_and(|root| {
        path.strip_prefix(root)
            .ok()
            .and_then(Path::to_str)
            .is_some_and(|relative| is_tracked_location(root, &relative.replace('\\', "/")))
    })
}

/// `name` as `folder` lists it: a disk that ignores case opens `Intro.tex`
/// for `intro.tex`, and track changes reads the listed name.
fn listed(folder: &Path, name: &OsStr) -> OsString {
    if folder.join(name).symlink_metadata().is_err() {
        return name.to_os_string();
    }
    let Ok(entries) = fs::read_dir(folder) else {
        return name.to_os_string();
    };
    let folded = |name: &OsStr| name.to_string_lossy().to_lowercase();
    let mut other = None;
    for entry in entries.filter_map(Result::ok) {
        let found = entry.file_name();
        if found == name {
            return found;
        }
        if folded(&found) == folded(name) {
            other = Some(found);
        }
    }
    other.unwrap_or_else(|| name.to_os_string())
}

/// `path` under one spelling, whether or not it is still there.
fn key(path: &Path) -> Option<PathBuf> {
    let root = tracking_root(path)?;
    let mut key = root.canonicalize().ok()?;
    for part in path.strip_prefix(root).ok()?.components() {
        let name = listed(&key, part.as_os_str());
        key.push(name);
    }
    Some(key)
}

/// `bytes` as the text tracking would read.
pub(crate) fn text(bytes: Vec<u8>) -> Option<String> {
    (bytes.len() as u64 <= LARGEST_TRACKED_FILE).then(|| String::from_utf8(bytes).ok()).flatten()
}

/// The text of the open `file`, if it is a plain file of trackable text.
pub(crate) fn file_text(file: fs::File) -> Option<String> {
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(LARGEST_TRACKED_FILE + 1).read_to_end(&mut bytes).ok()?;
    text(bytes)
}

/// What `path` holds, never through a link there: a write that refuses one
/// must not have read past it first.
fn read(path: &Path) -> Before {
    match path.symlink_metadata() {
        Ok(found) if found.is_file() => {
            let mut options = fs::OpenOptions::new();
            options.read(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt as _;
                options.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
            }
            file_text(options.open(path).ok()?).map(Some)
        }
        Ok(_) => None,
        Err(error) => (error.kind() == ErrorKind::NotFound).then_some(None),
    }
}

/// Make one `write` of `path`, noting it when someone is signing.
pub fn noting<T, E>(
    path: &Path, after: After, write: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    noting_from(path, || read(path), after, write)
}

/// [`noting`], for a caller that reads the file its own way.
pub(crate) fn noting_from<T, E>(
    path: &Path, before: impl FnOnce() -> Before, after: After,
    write: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let Some(by) = SIGNER.with_borrow(Clone::clone) else {
        return write();
    };
    let Some(before) = tracked(path).then(before).flatten() else {
        return write();
    };
    // Taken now: a removal leaves nothing to spell the name by.
    let spelled = key(path);
    let copied = match after {
        After::Copy(source) => fs::File::open(source).ok().and_then(file_text),
        _ => None,
    };
    let written = write()?;
    let after = match after {
        After::Bytes(bytes) => text(bytes.to_vec()).map(Some),
        After::Copy(_) => copied.map(Some),
        After::Removed => Some(None),
        After::OnDisk => read(path),
    };
    let key = match after {
        Some(Some(_)) => key(path),
        _ => spelled,
    };
    if let (Some(key), Some(after)) = (key, after) {
        if before.is_some() || after.is_some() {
            let mut held = held();
            let at = NOTED.fetch_add(1, Ordering::SeqCst) + 1;
            held.push((key, Signed { at, before, after, by }));
        }
    }
    Ok(written)
}

/// `remove` a folder holding `files`, each with its text, noting each as its
/// own removal.
#[cfg(windows)]
pub(crate) fn noting_removed(
    files: Vec<(PathBuf, String)>, remove: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    remove()?;
    for (path, text) in files {
        noting_from(&path, || Some(Some(text)), After::Removed, || Ok::<_, String>(()))?;
    }
    Ok(())
}

/// The signed writes of `path` that a read saw, oldest first: those noted by
/// `mark`, and those after it up to the first that `holds` what was read.
/// A later one stays for the read that sees it.
pub fn take(path: &Path, mark: u64, holds: impl Fn(&Signed) -> bool) -> Vec<Signed> {
    // Most reads follow no signed write, and need not ask the disk.
    if held().is_empty() {
        return Vec::new();
    }
    let Some(key) = key(path) else {
        return Vec::new();
    };
    let mut held = held();
    let (mut noted, mut shown) = (None, None);
    for (_, signed) in held.iter().filter(|(written, _)| *written == key) {
        if signed.at <= mark {
            noted = Some(signed.at);
        } else if shown.is_none() && holds(signed) {
            shown = Some(signed.at);
        }
    }
    let Some(upto) = noted.max(shown) else {
        return Vec::new();
    };
    let mut taken = Vec::new();
    held.retain(|(written, signed)| {
        let same = *written == key && signed.at <= upto;
        if same {
            taken.push(signed.clone());
        }
        !same
    });
    taken
}

/// A file or folder about to be moved, whose notes go with it.
pub struct Moving(Option<PathBuf>);

pub fn moving(from: &Path) -> Moving {
    // Asked before the move, while the disk still lists the name.
    Moving((!held().is_empty()).then(|| key(from)).flatten())
}

impl Moving {
    pub fn to(self, to: &Path) {
        let (Some(from), Some(to)) = (self.0, key(to)) else {
            return;
        };
        for (path, _) in held().iter_mut() {
            if let Ok(rest) = path.strip_prefix(&from) {
                *path = if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) };
            }
        }
    }
}

/// Forget what was noted under `root`: tracking starts over there.
pub fn clear(root: &Path) {
    let Ok(root) = root.canonicalize() else {
        return;
    };
    held().retain(|(path, _)| !path.starts_with(&root));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::test_support::Fixture;
    use crate::project_fs::ProjectDir;

    /// A project track changes has originals for.
    fn tracked_project(name: &str) -> Fixture {
        let fixture = Fixture::empty(name);
        fs::create_dir_all(fixture.root.join(".research/review")).unwrap();
        fixture
    }

    fn taken(path: &Path) -> Vec<(Option<String>, Option<String>)> {
        take(path, u64::MAX, |_| true).into_iter().map(|w| (w.before, w.after)).collect()
    }

    fn some(text: &str) -> Option<String> {
        Some(text.to_string())
    }

    /// Another program saving between the write and the note of it must not be
    /// signed as the writer's.
    #[test]
    fn notes_what_the_write_put_there_not_a_later_save() {
        let project = tracked_project("signed-later-save");
        let path = project.root.join("main.tex");
        let _signed = sign(Some(Author::You));
        noting(&path, After::Bytes(b"mine"), || {
            fs::write(&path, "mine")?;
            fs::write(&path, "theirs")
        })
        .unwrap();
        assert_eq!(taken(&path), [(None, some("mine"))]);
    }

    #[test]
    fn a_read_takes_what_it_saw_and_leaves_the_later_write() {
        let project = tracked_project("signed-read-mark");
        let path = project.root.join("main.tex");
        let dir = ProjectDir::open(&project.root).unwrap();
        let _signed = sign(Some(Author::Agent));
        dir.atomic_write("main.tex", b"A").unwrap();
        let read = mark();
        dir.atomic_write("main.tex", b"B").unwrap();
        let saw = take(&path, read, |write| write.after.as_deref() == Some("A"));
        assert_eq!(saw.len(), 1);
        assert_eq!(taken(&path), [(some("A"), some("B"))]);
    }

    #[test]
    fn notes_follow_a_move_and_a_removed_folder_notes_each_file() {
        let project = tracked_project("signed-move-remove");
        let dir = ProjectDir::open(&project.root).unwrap();
        let _signed = sign(Some(Author::You));
        dir.atomic_write("old.tex", b"kept").unwrap();
        dir.move_file("old.tex", "part/new.tex").unwrap();
        assert_eq!(taken(&project.root.join("part/new.tex")), [(None, some("kept"))]);
        project.write("part/other.tex", "there");
        dir.remove("part").unwrap();
        assert_eq!(taken(&project.root.join("part/new.tex")), [(some("kept"), None)]);
        assert_eq!(taken(&project.root.join("part/other.tex")), [(some("there"), None)]);
    }

    /// Only a disk that ignores case opens one spelling for the other.
    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn a_write_under_another_case_is_noted_as_the_disk_lists_it() {
        let project = tracked_project("signed-case");
        project.write("intro.tex", "one");
        let _signed = sign(Some(Author::You));
        let path = project.root.join("Intro.tex");
        noting(&path, After::Bytes(b"two"), || fs::write(&path, "two")).unwrap();
        assert_eq!(taken(&project.root.join("intro.tex")), [(some("one"), some("two"))]);
    }

    #[test]
    fn an_imported_text_figure_is_noted_and_private_files_are_not() {
        let project = tracked_project("signed-import");
        let outside = Fixture::empty("signed-import-source");
        outside.write("plot.svg", "<svg/>");
        let _signed = sign(Some(Author::You));
        let dir = ProjectDir::open(&project.root).unwrap();
        dir.atomic_write(".research/notes.md", b"private").unwrap();
        assert_eq!(taken(&project.root.join(".research/notes.md")), []);
        let imported = crate::project::import_assets(
            &project.root,
            &[outside.root.join("plot.svg").to_string_lossy().into_owned()],
            "figures",
        )
        .unwrap();
        assert_eq!(taken(&project.root.join(&imported[0])), [(None, some("<svg/>"))]);
    }

    /// The whole of a large replacement is still there to be read.
    #[test]
    fn nothing_unread_is_dropped_for_room() {
        let project = tracked_project("signed-many");
        let dir = ProjectDir::open(&project.root).unwrap();
        let _signed = sign(Some(Author::Agent));
        for n in 0..600 {
            dir.atomic_write(&format!("{n}.tex"), b"x").unwrap();
        }
        assert_eq!(taken(&project.root.join("0.tex")), [(None, some("x"))]);
    }
}
