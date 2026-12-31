//! How the migration puts files and folders in the app's own folders: each
//! appears whole or not at all.

use std::path::{Path, PathBuf};

use anyhow::Context as _;

/// Copy the folder `from` to `to`, which does not exist yet: into a hidden
/// folder beside it, moved into place once whole, so an interrupted copy
/// never reads as a finished one. Links are neither followed nor copied.
pub(super) fn copy_tree(from: &Path, to: &Path) -> anyhow::Result<()> {
    #[allow(clippy::disallowed_methods, reason = "app state, not a project file")]
    fn copy(from: &Path, to: &Path) -> anyhow::Result<()> {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let target = to.join(entry.file_name());
            if kind.is_dir() {
                copy(&entry.path(), &target)?;
            } else if kind.is_file() {
                std::fs::copy(entry.path(), &target)?;
            }
        }
        Ok(())
    }
    let (Some(parent), Some(name)) = (to.parent(), to.file_name()) else {
        anyhow::bail!("{} is not a folder to copy into", to.display());
    };
    std::fs::create_dir_all(parent)?;
    let staging = parent.join(format!(
        ".{}.migrating-{}",
        name.to_string_lossy(),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&staging);
    let result = copy(from, &staging).and_then(|()| Ok(std::fs::rename(&staging, to)?));
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result.with_context(|| format!("copying {} to {}", from.display(), to.display()))
}

pub(super) fn write_atomic(path: &Path, text: &str) -> anyhow::Result<()> {
    write_file(path, text, false)
}

/// Write `text` beside `path` and move it over, so a reader never sees half
/// a file; a `private` one is the owner's alone before it holds anything.
#[allow(clippy::disallowed_methods, reason = "app state, not a project file")]
pub(super) fn write_file(path: &Path, text: &str, private: bool) -> anyhow::Result<()> {
    let Some(parent) = path.parent() else {
        anyhow::bail!("{} has no folder", path.display());
    };
    std::fs::create_dir_all(parent)?;
    let mut partial = path.as_os_str().to_owned();
    partial.push(".migrating");
    let partial = PathBuf::from(partial);
    let _ = std::fs::remove_file(&partial);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    std::io::Write::write_all(&mut options.open(&partial)?, text.as_bytes())?;
    std::fs::rename(&partial, path).with_context(|| format!("writing {}", path.display()))
}
