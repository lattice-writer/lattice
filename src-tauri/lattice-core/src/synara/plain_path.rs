use std::path::{Path, PathBuf};

/// Tauri reports Windows resource folders as `\\?\D:\…`. Node's JS realpath
/// (run on a script's entry path) splits that as a UNC root and lstats the bare
/// `D:`, which fails with EISDIR, so the service must get the plain `D:\…` form.
pub(super) fn plain(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::plain;
    use std::path::Path;

    #[test]
    fn strips_the_verbatim_prefix_from_a_drive_path() {
        let verbatim = Path::new(r"\\?\D:\a\_temp\lattice-installed-x\synara-runtime");
        assert_eq!(plain(verbatim), Path::new(r"D:\a\_temp\lattice-installed-x\synara-runtime"));
    }

    #[test]
    fn keeps_unc_and_ordinary_paths() {
        for kept in
            [r"\\?\UNC\host\share\x", r"C:\Program Files\Lattice", "/Applications/Lattice.app"]
        {
            assert_eq!(plain(Path::new(kept)), Path::new(kept));
        }
    }
}
