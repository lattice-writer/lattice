//! Capability-relative project writes on Windows. Directory handles remain
//! anchored to the selected root even when another process renames a parent.
use crate::signed_writes::{file_text, After, Before};
use crate::util::{atomic_write_temporary, err, same_folder_case_change};
use cap_std::fs::{Dir, OpenOptions};
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

const REFUSED: &str = "Symbolic links cannot be used for project file operations.";

/// How long replacing a file waits for another process to let go of it.
/// pdflatex, a PDF viewer or an indexer that has the file open without
/// `FILE_SHARE_DELETE` (the C runtime's `fopen` never passes it) makes the
/// rename onto it fail with `ERROR_ACCESS_DENIED` until it closes the file,
/// which a build that started on the last save does within a moment.
const REPLACE_WAIT: Duration = Duration::from_secs(2);

fn replace(parent: &Dir, temporary: &OsStr, name: &OsStr) -> std::io::Result<()> {
    let started = Instant::now();
    loop {
        match parent.rename(temporary, parent, name) {
            Err(error)
                if error.kind() == std::io::ErrorKind::PermissionDenied
                    && started.elapsed() < REPLACE_WAIT =>
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            result => return result,
        }
    }
}

pub struct ProjectDir {
    root: Dir,
    /// Canonical, for the bibliography turn guard's record of Lattice's own writes.
    path: std::path::PathBuf,
}

impl ProjectDir {
    pub fn open(root: &Path) -> Result<Self, String> {
        let path = root.canonicalize().map_err(err)?;
        Ok(Self {
            root: Dir::open_ambient_dir(&path, cap_std::ambient_authority()).map_err(err)?,
            path,
        })
    }

    fn components(relative: &str) -> Result<Vec<OsString>, String> {
        let path = Path::new(relative);
        if path.as_os_str().is_empty() || !path.components().all(|part| matches!(part, Component::Normal(name) if crate::platform_windows::valid_name(name))) {
            return Err("The requested path is outside the project.".into());
        }
        Ok(path.components().map(|part| part.as_os_str().to_os_string()).collect())
    }

    fn parent(&self, relative: &str, create: bool) -> Result<(Dir, OsString), String> {
        let mut parts = Self::components(relative)?;
        let name = parts.pop().ok_or("Choose a file name.")?;
        let mut parent = self.root.try_clone().map_err(err)?;
        for part in parts {
            if create {
                match parent.create_dir(&part) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(err(error)),
                }
            }
            Self::reject_link(&parent, &part)?;
            parent = parent.open_dir(&part).map_err(err)?;
        }
        Ok((parent, name))
    }

    fn reject_link(parent: &Dir, name: &std::ffi::OsStr) -> Result<(), String> {
        match parent.symlink_metadata(name) {
            Ok(meta) if meta.file_type().is_symlink() => Err(REFUSED.into()),
            Ok(_) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(err(error)),
        }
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
        match self.parent(relative, false) {
            Ok((parent, name)) => text_at(&parent, &name),
            // Its folders are not made yet, unless a link stands among them.
            Err(_) => self.path.join(relative).symlink_metadata().is_err().then_some(None),
        }
    }

    fn write_file(&self, relative: &str, bytes: &[u8]) -> Result<(), String> {
        let (parent, name) = self.parent(relative, true)?;
        Self::reject_link(&parent, &name)?;
        let temporary = atomic_write_temporary(&name);
        let result = (|| {
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            let mut file = parent.open_with(&temporary, &options).map_err(err)?;
            file.write_all(bytes).map_err(err)?;
            file.sync_all().map_err(err)?;
            drop(file);
            Self::reject_link(&parent, &name)?;
            replace(&parent, &temporary, &name).map_err(err)
        })();
        if result.is_err() {
            let _ = parent.remove_file(&temporary);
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

    fn rename_entry(
        &self, source_relative: &str, destination_relative: &str, create: bool,
    ) -> Result<(), String> {
        let (from, source) = self.parent(source_relative, false)?;
        let (to, destination) = self.parent(destination_relative, create)?;
        Self::reject_link(&from, &source)?;
        match to.symlink_metadata(&destination) {
            // The disk ignores case, so `readme.md` → `README.md` finds the
            // file being renamed; a direct rename keeps the old spelling.
            Ok(_) if same_folder_case_change(source_relative, destination_relative) => {
                let temporary = atomic_write_temporary(&destination);
                from.rename(&source, &from, &temporary).map_err(err)?;
                return from.rename(&temporary, &to, &destination).map_err(|error| {
                    let _ = from.rename(&temporary, &from, &source);
                    err(error)
                });
            }
            Ok(_) => return Err("A file or folder already exists with that name.".into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(err(error)),
        }
        from.rename(source, &to, destination).map_err(err)
    }

    /// Give each folder and the file along `relative` that exact spelling,
    /// where the entry here differs from it only in letter case, renaming
    /// through a temporary name because Windows disks ignore case.
    /// What is missing is left alone.
    pub fn respell(&self, relative: &str) -> Result<(), String> {
        let parts = Self::components(relative)?;
        let mut directory = self.root.try_clone().map_err(err)?;
        for (index, part) in parts.iter().enumerate() {
            let names: Vec<OsString> = directory
                .entries()
                .map_err(err)?
                .filter_map(Result::ok)
                .map(|entry| entry.file_name())
                .collect();
            let folded = |name: &OsString| name.to_string_lossy().to_lowercase();
            if !names.contains(part) {
                let Some(current) = names.iter().find(|name| folded(name) == folded(part)) else {
                    return Ok(());
                };
                let temporary = atomic_write_temporary(part);
                directory.rename(current, &directory, &temporary).map_err(err)?;
                if let Err(error) = directory.rename(&temporary, &directory, part) {
                    let _ = directory.rename(&temporary, &directory, current);
                    return Err(err(error));
                }
            }
            if index + 1 < parts.len() {
                Self::reject_link(&directory, part)?;
                directory = directory.open_dir(part).map_err(err)?;
            }
        }
        Ok(())
    }

    pub fn remove(&self, relative: &str) -> Result<(), String> {
        let (parent, name) = self.parent(relative, false)?;
        let metadata = parent.symlink_metadata(&name).map_err(err)?;
        let path = self.path.join(relative);
        if metadata.is_dir() && !metadata.file_type().is_symlink() {
            let mut held = Vec::new();
            if let Ok(directory) = parent.open_dir(&name) {
                files_beneath(&directory, &path, &mut held);
            }
            crate::signed_writes::noting_removed(held, || {
                parent.remove_dir_all(name).map_err(err)
            })?;
        } else {
            crate::signed_writes::noting_from(
                &path,
                || text_at(&parent, &name),
                After::Removed,
                || parent.remove_file(&name).map_err(err),
            )?;
        }
        crate::bib_turn_guard::note_write(&self.path, relative);
        Ok(())
    }

    pub fn remove_empty_dir(&self, relative: &str) -> Result<(), String> {
        let (parent, name) = self.parent(relative, false)?;
        Self::reject_link(&parent, &name)?;
        parent.remove_dir(&name).map_err(err)
    }

    pub fn prune_json_files(&self, relative: &str, limit: usize) -> Result<(), String> {
        let (directory, _) = self.parent(&format!("{relative}/entry"), false)?;
        let mut names = directory
            .entries()
            .map_err(err)?
            .filter_map(Result::ok)
            .map(|entry| entry.file_name())
            .filter(|name| Path::new(name).extension().is_some_and(|ext| ext == "json"))
            .collect::<Vec<_>>();
        names.sort();
        let remove = names.len().saturating_sub(limit);
        for name in names.into_iter().take(remove) {
            directory.remove_file(name).map_err(err)?;
        }
        Ok(())
    }
}

/// The text of `name` beneath `parent`, never following a link.
fn text_at(parent: &Dir, name: &OsStr) -> Before {
    match parent.symlink_metadata(name) {
        Ok(found) if found.is_file() => file_text(parent.open(name).ok()?.into_std()).map(Some),
        Ok(_) => None,
        Err(error) => (error.kind() == std::io::ErrorKind::NotFound).then_some(None),
    }
}

/// The trackable files beneath `directory`, with the text each holds.
fn files_beneath(directory: &Dir, path: &Path, into: &mut Vec<(PathBuf, String)>) {
    let Ok(entries) = directory.entries() else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name();
        let child = path.join(&name);
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => {
                if let Ok(directory) = directory.open_dir(&name) {
                    files_beneath(&directory, &child, into);
                }
            }
            _ => {
                if let Some(Some(text)) = text_at(directory, &name) {
                    into.push((child, text));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ProjectDir;
    use crate::project::test_support::Fixture;
    use std::os::windows::fs::OpenOptionsExt;
    use std::time::{Duration, Instant};

    #[test]
    fn a_write_waits_for_a_reader_that_does_not_share_delete() {
        let fixture = Fixture::empty("replace-held-file");
        std::fs::write(fixture.path("main.tex"), "before").unwrap();
        // FILE_SHARE_READ | FILE_SHARE_WRITE, as pdflatex's fopen opens it.
        let reader = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1 | 2)
            .open(fixture.path("main.tex"))
            .unwrap();
        // The reader blocks a plain replace, as it blocked the label rename.
        std::fs::write(fixture.path("replacement"), "after").unwrap();
        let blocked = std::fs::rename(fixture.path("replacement"), fixture.path("main.tex"));
        assert_eq!(blocked.unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
        std::fs::remove_file(fixture.path("replacement")).unwrap();
        let project = ProjectDir::open(&fixture.root).unwrap();
        let started = Instant::now();
        let held = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(reader);
        });
        project.atomic_write("main.tex", b"after").unwrap();
        held.join().unwrap();
        assert!(started.elapsed() >= Duration::from_millis(250));
        assert_eq!(fixture.read("main.tex"), "after");
    }
}
