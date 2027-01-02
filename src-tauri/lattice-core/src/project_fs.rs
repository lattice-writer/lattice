//! Race-free mutations beneath an already selected project root.
//!
//! On Unix every pathname lookup after opening the root is relative to a
//! directory descriptor and uses `O_NOFOLLOW`.  Holding those descriptors
//! makes replacing a pathname with a symlink harmless: the operation remains
//! attached to the directory that was opened.

use crate::signed_writes::{file_text, After, Before};
use crate::util::{atomic_write_temporary, err, same_folder_case_change};
use rustix::fd::{AsFd, OwnedFd};
use rustix::fs::{self, AtFlags, FileType, Mode, OFlags};
use rustix::io::Errno;
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path};

const OUTSIDE: &str = "The requested path is outside the project.";
const SYMLINK_REFUSED: &str = "Symbolic links cannot be used for project file operations.";

fn components(relative: &str) -> Result<Vec<OsString>, String> {
    let path = Path::new(relative);
    if path.as_os_str().is_empty() || path.is_absolute() {
        return Err(OUTSIDE.to_string());
    }
    path.components()
        .map(|component| match component {
            Component::Normal(name) => Ok(name.to_os_string()),
            _ => Err(OUTSIDE.to_string()),
        })
        .collect()
}

/// Open the directory `name` beneath `parent` without following links.
fn open_directory(parent: impl AsFd, name: impl rustix::path::Arg) -> Result<OwnedFd, Errno> {
    fs::openat(
        parent,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
}

/// Type of `name` beneath `parent`, never following a final symlink.
fn file_type_at(parent: impl AsFd, name: impl rustix::path::Arg) -> Result<FileType, Errno> {
    fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)
        .map(|stat| FileType::from_raw_mode(stat.st_mode))
}

pub struct ProjectDir {
    root: OwnedFd,
    /// Canonical, for the bibliography turn guard's record of Lattice's own writes.
    path: std::path::PathBuf,
}

impl ProjectDir {
    pub fn open(root: &Path) -> Result<Self, String> {
        let root = root.canonicalize().map_err(err)?;
        Ok(Self { root: open_directory(fs::CWD, &root).map_err(err)?, path: root })
    }

    /// The (descriptor of the) folder holding `relative`, and its final name.
    fn open_parent(&self, relative: &str, create: bool) -> Result<(OwnedFd, OsString), String> {
        let mut parts = components(relative)?;
        let name = parts.pop().ok_or_else(|| OUTSIDE.to_string())?;
        let mut directory = open_directory(&self.root, ".").map_err(err)?;
        for part in parts {
            directory = match open_directory(&directory, &part) {
                Ok(fd) => fd,
                Err(Errno::NOENT) if create => {
                    match fs::mkdirat(&directory, &part, Mode::from_bits_truncate(0o755)) {
                        Ok(()) | Err(Errno::EXIST) => {}
                        Err(error) => return Err(err(error)),
                    }
                    open_directory(&directory, &part).map_err(err)?
                }
                Err(error) => return Err(err(error)),
            };
        }
        Ok((directory, name))
    }

    pub fn atomic_write(&self, relative: &str, bytes: &[u8]) -> Result<(), String> {
        crate::signed_writes::noting_from(
            &self.path.join(relative),
            || self.held_text(relative),
            After::Bytes(bytes),
            || self.write_file(relative, bytes),
        )
        .inspect(|()| crate::bib_turn_guard::note_write(&self.path, relative))
    }

    /// What `relative` holds before a write, read beneath the verified
    /// folders and never through a link.
    fn held_text(&self, relative: &str) -> Before {
        match self.open_parent(relative, false) {
            Ok((parent, name)) => text_at(&parent, &name),
            // Its folders are not made yet, unless a link stands among them.
            Err(_) => self.path.join(relative).symlink_metadata().is_err().then_some(None),
        }
    }

    fn write_file(&self, relative: &str, bytes: &[u8]) -> Result<(), String> {
        let (parent, name) = self.open_parent(relative, true)?;
        let existing = fs::statat(&parent, &name, AtFlags::SYMLINK_NOFOLLOW).ok();
        if existing.is_some_and(|stat| FileType::from_raw_mode(stat.st_mode) == FileType::Symlink) {
            return Err(SYMLINK_REFUSED.into());
        }
        let mut temporary = None;
        for _ in 0..16 {
            let candidate = atomic_write_temporary(&name);
            match fs::openat(
                &parent,
                &candidate,
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::from_bits_truncate(0o600),
            ) {
                Ok(fd) => {
                    if let Some(stat) = existing {
                        fs::fchmod(&fd, Mode::from_raw_mode(stat.st_mode)).map_err(err)?;
                    }
                    temporary = Some((candidate, fd));
                    break;
                }
                Err(Errno::EXIST) => continue,
                Err(error) => return Err(err(error)),
            }
        }
        let (temporary_name, fd) =
            temporary.ok_or_else(|| "Could not allocate a temporary project file.".to_string())?;
        let result = (|| {
            let mut file = std::fs::File::from(fd);
            file.write_all(bytes).map_err(err)?;
            file.sync_all().map_err(err)?;
            drop(file);
            // Recheck the destination immediately before the descriptor-relative rename.
            if matches!(file_type_at(&parent, &name), Ok(FileType::Symlink)) {
                return Err(SYMLINK_REFUSED.into());
            }
            fs::renameat(&parent, &temporary_name, &parent, &name).map_err(err)
        })();
        if result.is_err() {
            let _ = fs::unlinkat(&parent, &temporary_name, AtFlags::empty());
        }
        result
    }

    pub fn rename(&self, source: &str, destination: &str) -> Result<(), String> {
        self.rename_into(source, destination, false)
            .inspect(|()| crate::bib_turn_guard::note_move(&self.path, source, destination))
    }

    /// [`rename`](Self::rename), creating the folders `destination` needs.
    pub fn move_file(&self, source: &str, destination: &str) -> Result<(), String> {
        self.rename_into(source, destination, true)
            .inspect(|()| crate::bib_turn_guard::note_move(&self.path, source, destination))
    }

    fn rename_into(&self, source: &str, destination: &str, create: bool) -> Result<(), String> {
        let moving = crate::signed_writes::moving(&self.path.join(source));
        self.rename_entry(source, destination, create)
            .inspect(|()| moving.to(&self.path.join(destination)))
    }

    fn rename_entry(&self, source: &str, destination: &str, create: bool) -> Result<(), String> {
        let (source_parent, source_name) = self.open_parent(source, false)?;
        let (destination_parent, destination_name) = self.open_parent(destination, create)?;
        if file_type_at(&source_parent, &source_name).map_err(err)? == FileType::Symlink {
            return Err("Symbolic links cannot be moved or renamed.".into());
        }
        match fs::statat(&destination_parent, &destination_name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(existing) => {
                // On a disk that ignores case, `readme.md` → `README.md` finds
                // the file being renamed at its destination.
                let itself = same_folder_case_change(source, destination)
                    && fs::statat(&source_parent, &source_name, AtFlags::SYMLINK_NOFOLLOW)
                        .is_ok_and(|stat| {
                            stat.st_dev == existing.st_dev && stat.st_ino == existing.st_ino
                        });
                if !itself {
                    return Err("A file or folder already exists with that name.".into());
                }
                // A direct rename keeps the old spelling there, so it goes
                // through a temporary name, as `respell` does.
                let temporary = atomic_write_temporary(&destination_name);
                fs::renameat(&source_parent, &source_name, &source_parent, &temporary)
                    .map_err(err)?;
                return fs::renameat(&source_parent, &temporary, &source_parent, &destination_name)
                    .map_err(|error| {
                        let _ =
                            fs::renameat(&source_parent, &temporary, &source_parent, &source_name);
                        err(error)
                    });
            }
            Err(Errno::NOENT) => {}
            Err(error) => return Err(err(error)),
        }
        fs::renameat(&source_parent, &source_name, &destination_parent, &destination_name)
            .map_err(err)
    }

    /// Give each folder and the file along `relative` that exact spelling,
    /// where the entry here differs from it only in letter case, renaming
    /// through a temporary name so a disk that ignores case takes the change.
    /// What is missing is left alone.
    pub fn respell(&self, relative: &str) -> Result<(), String> {
        let parts = components(relative)?;
        let mut directory = open_directory(&self.root, ".").map_err(err)?;
        for (index, part) in parts.iter().enumerate() {
            let names: Vec<OsString> =
                fs::Dir::read_from(open_directory(&directory, ".").map_err(err)?)
                    .map_err(err)?
                    .filter_map(Result::ok)
                    .map(|entry| OsString::from_vec(entry.file_name().to_bytes().to_vec()))
                    .collect();
            let folded = |name: &OsString| name.to_string_lossy().to_lowercase();
            if !names.contains(part) {
                let Some(current) = names.iter().find(|name| folded(name) == folded(part)) else {
                    return Ok(());
                };
                // The renamed file is the real one, so a bibliography must
                // not pass through a name the agent guard would let it open.
                let temporary = atomic_write_temporary(part);
                fs::renameat(&directory, current, &directory, &temporary).map_err(err)?;
                if let Err(error) = fs::renameat(&directory, &temporary, &directory, part) {
                    let _ = fs::renameat(&directory, &temporary, &directory, current);
                    return Err(err(error));
                }
            }
            if index + 1 < parts.len() {
                directory = open_directory(&directory, part).map_err(err)?;
            }
        }
        Ok(())
    }

    pub fn remove(&self, relative: &str) -> Result<(), String> {
        let (parent, name) = self.open_parent(relative, false)?;
        remove_entry(&parent, &name, &self.path.join(relative))?;
        crate::bib_turn_guard::note_write(&self.path, relative);
        Ok(())
    }

    pub fn remove_empty_dir(&self, relative: &str) -> Result<(), String> {
        let (parent, name) = self.open_parent(relative, false)?;
        if file_type_at(&parent, &name).map_err(err)? != FileType::Directory {
            return Err(SYMLINK_REFUSED.into());
        }
        fs::unlinkat(&parent, &name, AtFlags::REMOVEDIR).map_err(err)
    }

    pub fn prune_json_files(&self, relative: &str, limit: usize) -> Result<(), String> {
        let (directory, _) = self.open_parent(&format!("{relative}/entry"), false)?;
        let mut names = fs::Dir::read_from(open_directory(&directory, ".").map_err(err)?)
            .map_err(err)?
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_bytes().ends_with(b".json"))
            .map(|entry| entry.file_name().to_owned())
            .collect::<Vec<_>>();
        names.sort();
        let remove_count = names.len().saturating_sub(limit);
        for name in names.into_iter().take(remove_count) {
            fs::unlinkat(&directory, name, AtFlags::empty()).map_err(err)?;
        }
        Ok(())
    }
}

/// The text of `name` beneath `parent`, never following a link.
fn text_at(parent: impl AsFd, name: impl rustix::path::Arg) -> Before {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    match fs::openat(parent, name, flags, Mode::empty()) {
        Ok(fd) => file_text(std::fs::File::from(fd)).map(Some),
        Err(Errno::NOENT) => Some(None),
        Err(_) => None,
    }
}

/// Unlink `name` beneath `parent`; a real directory is emptied first, a
/// symlink is removed itself and never followed. Each file is noted as its
/// own removal; `path` is what it is noted as.
fn remove_entry(
    parent: &OwnedFd, name: impl rustix::path::Arg + Copy, path: &Path,
) -> Result<(), String> {
    if file_type_at(parent, name).map_err(err)? != FileType::Directory {
        return crate::signed_writes::noting_from(
            path,
            || text_at(parent, name),
            After::Removed,
            || fs::unlinkat(parent, name, AtFlags::empty()).map_err(err),
        );
    }
    let directory = open_directory(parent, name).map_err(err)?;
    for entry in fs::Dir::read_from(open_directory(&directory, ".").map_err(err)?).map_err(err)? {
        let entry = entry.map_err(err)?;
        if !matches!(entry.file_name().to_bytes(), b"." | b"..") {
            let child = OsStr::from_bytes(entry.file_name().to_bytes());
            remove_entry(&directory, entry.file_name(), &path.join(child))?;
        }
    }
    fs::unlinkat(parent, name, AtFlags::REMOVEDIR).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::test_support::Fixture;
    use std::fs;

    #[test]
    fn validates_paths_replaces_files_atomically_and_prunes_old_json() {
        use crate::test_support::symlink;
        let fixture = Fixture::empty("capability-basic");
        let outside = Fixture::empty("capability-basic-outside");
        let project = ProjectDir::open(&fixture.root).unwrap();
        assert!(project.atomic_write("../escape", b"bad").is_err());
        assert!(project.atomic_write("/escape", b"bad").is_err());
        project.atomic_write("nested/file.txt", b"first").unwrap();
        project.atomic_write("nested/file.txt", b"second").unwrap();
        assert_eq!(fixture.read("nested/file.txt"), "second");

        symlink(outside.path("missing"), fixture.path("final-link")).unwrap();
        assert!(project.atomic_write("final-link", b"bad").is_err());
        symlink(&outside.root, fixture.path("directory-link")).unwrap();
        assert!(project.atomic_write("directory-link/file", b"bad").is_err());
        assert!(!outside.path("file").exists());
        assert!(!outside.path("missing").exists());

        // Pruning keeps the newest (last-sorting) JSON files and anything else.
        for index in 0..5 {
            fixture.write(&format!("history/{index:02}.json"), "{}\n");
        }
        fixture.write("history/notes.txt", "kept");
        project.prune_json_files("history", 3).unwrap();
        let mut names = fs::read_dir(fixture.path("history"))
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect::<Vec<_>>();
        names.sort();
        assert_eq!(names, ["02.json", "03.json", "04.json", "notes.txt"]);
    }

    #[test]
    fn raced_parent_swaps_never_mutate_outside() {
        use crate::test_support::symlink;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        let fixture = Fixture::empty("capability-race");
        let outside = Fixture::empty("capability-race-outside");
        outside.write("sentinel", b"safe");
        fs::create_dir(fixture.path("parent")).unwrap();
        let running = Arc::new(AtomicBool::new(true));
        let swapper = {
            let running = Arc::clone(&running);
            let (parent, held, outside) =
                (fixture.path("parent"), fixture.path("held"), outside.root.clone());
            std::thread::spawn(move || {
                while running.load(Ordering::Relaxed) {
                    if fs::rename(&parent, &held).is_ok() {
                        if symlink(&outside, &parent).is_ok() {
                            std::thread::yield_now();
                            let _ = fs::remove_file(&parent);
                        }
                        let _ = fs::rename(&held, &parent);
                    }
                }
            })
        };

        for index in 0..500 {
            if let Ok(project) = ProjectDir::open(&fixture.root) {
                let _ = project.atomic_write("parent/sentinel", b"changed");
                let source = format!("parent/source-{index}");
                let destination = format!("parent/destination-{index}");
                let _ = project.atomic_write(&source, b"source");
                let _ = project.rename(&source, &destination);
                let _ = project.remove(&destination);
            }
        }
        running.store(false, Ordering::Relaxed);
        swapper.join().unwrap();
        assert_eq!(outside.read("sentinel"), "safe");
        assert_eq!(fs::read_dir(&outside.root).unwrap().count(), 1);
        let _ = fs::remove_file(fixture.path("parent"));
        let _ = fs::rename(fixture.path("held"), fixture.path("parent"));
    }
}
