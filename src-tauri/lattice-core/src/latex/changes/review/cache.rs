use super::project;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// Validate a project-relative path, rejecting traversal, absolute, and hidden segments.
pub(super) fn validate_relative_path(raw: &str, label: &str) -> Result<String, String> {
    use std::path::Component;
    let normalized = raw.replace('\\', "/");
    let path = Path::new(&normalized);
    if path.is_absolute() {
        return Err(format!("Invalid {label} \"{raw}\": must be project-relative."));
    }
    let mut parts: Vec<&str> = Vec::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(name) => {
                let s = name
                    .to_str()
                    .ok_or_else(|| format!("Invalid {label} \"{raw}\": non-UTF-8 component."))?;
                parts.push(s);
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("Invalid {label} \"{raw}\": must stay inside the project."));
            }
        }
    }
    if parts.is_empty() || parts.iter().any(|part| part.starts_with('.')) {
        return Err(format!("Invalid {label} \"{raw}\": hidden or empty paths are not allowed."));
    }
    Ok(parts.join("/"))
}

/// Normalize and validate every override path so it stays strictly inside `older/`.
pub(super) fn validate_overrides(
    raw: &[(String, String)],
) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::with_capacity(raw.len());
    for (rel, text) in raw {
        out.push((validate_relative_path(rel, "override path")?, text.clone()));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// Refuse any existing symlink along `rel` under `base`.
pub(super) fn ensure_no_symlinks_under(base: &Path, rel: &Path) -> Result<(), String> {
    let mut cur = base.to_path_buf();
    for component in rel.components() {
        cur.push(component);
        if let Ok(meta) = fs::symlink_metadata(&cur) {
            if meta.file_type().is_symlink() {
                return Err(format!("Refusing to follow symlink at \"{}\".", cur.display()));
            }
        }
    }
    Ok(())
}

/// Resolve `rel` under `base`, refusing parent symlinks (and removing a leaf
/// symlink only when `replace_leaf_symlink` is true, propagating errors).
pub(super) fn join_safe_under(
    base: &Path, rel: &str, replace_leaf_symlink: bool,
) -> Result<PathBuf, String> {
    let segments: Vec<&str> = rel.split('/').collect();
    let mut cur = base.to_path_buf();
    for (i, segment) in segments.iter().enumerate() {
        cur.push(segment);
        let is_leaf = i + 1 == segments.len();
        if let Ok(meta) = fs::symlink_metadata(&cur) {
            if meta.file_type().is_symlink() {
                if is_leaf && replace_leaf_symlink {
                    fs::remove_file(&cur).map_err(|error| error.to_string())?;
                } else {
                    return Err(format!("Refusing to follow symlink at \"{}\".", cur.display()));
                }
            }
        }
    }
    Ok(cur)
}

/// True only when `paper_pdf` exists and its mtime is strictly newer than every
/// input file in `root` (excluding hidden entries except `.latexmkrc`, marked-build
/// outputs in `paper_pdf`'s folder, `paper_pdf` itself, and TeX auxiliary files).
pub(super) fn paper_pdf_is_fresh(paper_pdf: &Path, root: &Path, outputs: &str) -> bool {
    const AUX_EXTS: &[&str] = &[
        "aux",
        "log",
        "fls",
        "fdb_latexmk",
        "out",
        "toc",
        "lof",
        "lot",
        "nav",
        "snm",
        "vrb",
        "bcf",
        "blg",
        "idx",
        "ilg",
        "ind",
        "xdv",
        "dvi",
    ];
    if fs::symlink_metadata(paper_pdf).is_ok_and(|m| m.file_type().is_symlink()) {
        return false;
    }
    if let Ok(rel) = paper_pdf.strip_prefix(root) {
        if ensure_no_symlinks_under(root, rel).is_err() {
            return false;
        }
    }
    let Ok(pdf_mtime) = fs::metadata(paper_pdf).and_then(|m| m.modified()) else {
        return false;
    };
    let doc_dir = paper_pdf.parent();
    let entries = WalkDir::new(root).max_depth(8).into_iter().filter_entry(|entry| {
        if entry.depth() == 0 {
            return true;
        }
        !(entry.file_type().is_dir() && entry.file_name().to_string_lossy().starts_with('.'))
    });
    for result in entries {
        let Ok(entry) = result else {
            return false;
        };
        if !(entry.file_type().is_file() || entry.file_type().is_symlink()) {
            continue;
        }
        if entry.path() == paper_pdf {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if (entry.path().parent() == doc_dir && name.starts_with(outputs))
            || name.ends_with(".run.xml")
            || name.ends_with(".synctex.gz")
        {
            continue;
        }
        if let Some(ext) = entry.path().extension().and_then(|e| e.to_str()) {
            if AUX_EXTS.iter().any(|aux| ext.eq_ignore_ascii_case(aux)) {
                continue;
            }
        }
        let Ok(input_mtime) = fs::metadata(entry.path()).and_then(|m| m.modified()) else {
            return false;
        };
        if input_mtime >= pdf_mtime {
            return false;
        }
    }
    true
}

pub(super) struct InputsDigest {
    pub(super) hash: String,
    pub(super) same_content: bool,
}

/// SHA-256 over all mirrored inputs in `older` and `newer`, explicit overrides,
/// document name, and manifest build settings.
pub(super) fn inputs_digest(
    older: &Path, newer: &Path, document: &str, manifest: &crate::models::ProjectManifest,
    overrides: &[(String, String)], doc_dir: &Path, outputs: &str,
) -> Option<InputsDigest> {
    let list_files = |root: &Path| -> Option<BTreeSet<PathBuf>> {
        let mut files = BTreeSet::new();
        let entries = WalkDir::new(root).max_depth(8).into_iter().filter_entry(|entry| {
            entry.depth() == 0
                || !(entry.file_type().is_dir()
                    && entry.file_name().to_string_lossy().starts_with('.'))
        });
        for entry in entries {
            let entry = entry.ok()?;
            if !(entry.file_type().is_file() || entry.file_type().is_symlink()) {
                continue;
            }
            let rel = entry.path().strip_prefix(root).ok()?.to_path_buf();
            if !is_marked_output(&rel, doc_dir, outputs) {
                files.insert(rel);
            }
        }
        Some(files)
    };
    let older_files = list_files(older)?;
    let newer_files = list_files(newer)?;
    let mut same_content = true;
    let mut hasher = Sha256::new();
    hasher.update(document.as_bytes());
    hasher.update(b"\0");
    hasher.update(format!("{:?}:{}", manifest.engine, manifest.trusted).as_bytes());
    hasher.update(b"\0");
    for (rel, text) in overrides {
        hasher.update(b"ov:");
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        hasher.update((text.len() as u64).to_le_bytes());
        hasher.update(text.as_bytes());
        hasher.update(b"\0");
    }
    for rel in older_files.union(&newer_files) {
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        let reviewable = project::is_reviewable_path(&rel_str);
        if reviewable {
            let o = if older_files.contains(rel) {
                Some(fs::read(older.join(rel)).ok()?)
            } else {
                None
            };
            let n = if newer_files.contains(rel) {
                Some(fs::read(newer.join(rel)).ok()?)
            } else {
                None
            };
            if o != n {
                same_content = false;
            }
            hasher.update(rel_str.as_bytes());
            hasher.update(b"\0o:");
            if let Some(bytes) = &o {
                hasher.update((bytes.len() as u64).to_le_bytes());
                hasher.update(bytes);
            } else {
                hasher.update(b"none");
            }
            hasher.update(b"\0n:");
            if let Some(bytes) = &n {
                hasher.update((bytes.len() as u64).to_le_bytes());
                hasher.update(bytes);
            } else {
                hasher.update(b"none");
            }
            hasher.update(b"\0");
        } else {
            // Hash non-reviewable assets/styles/auxiliary inputs so figure,
            // .sty, .cls, .bbl, or .tikz edits invalidate the cached marked PDF.
            let n_path = newer.join(rel);
            let o_path = older.join(rel);
            if overrides.iter().any(|(ov_rel, _)| ov_rel == rel_str.as_str()) {
                let o_bytes =
                    if older_files.contains(rel) { Some(fs::read(&o_path).ok()?) } else { None };
                let n_bytes =
                    if newer_files.contains(rel) { Some(fs::read(&n_path).ok()?) } else { None };
                if o_bytes != n_bytes {
                    same_content = false;
                }
            }
            hasher.update(b"a:");
            hasher.update(rel_str.as_bytes());
            for (tag, path, present) in [
                (b"\0o:", &o_path, older_files.contains(rel)),
                (b"\0n:", &n_path, newer_files.contains(rel)),
            ] {
                hasher.update(tag);
                if !present {
                    hasher.update(b"none");
                    continue;
                }
                let m = fs::metadata(path).ok()?;
                if m.len() <= 4 * 1024 * 1024 {
                    let bytes = fs::read(path).ok()?;
                    hasher.update((bytes.len() as u64).to_le_bytes());
                    hasher.update(bytes);
                } else {
                    let mtime = m.modified().ok()?;
                    let dur = mtime.duration_since(std::time::UNIX_EPOCH).ok()?;
                    hasher.update(b"big:");
                    hasher.update(m.len().to_le_bytes());
                    hasher.update(b":");
                    hasher.update(dur.as_nanos().to_le_bytes());
                }
            }
            hasher.update(b"\0");
        }
    }
    let hash = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Some(InputsDigest { hash, same_content })
}

pub(super) fn write_override(destination: &Path, text: &str) -> Result<(), String> {
    let is_symlink =
        fs::symlink_metadata(destination).is_ok_and(|meta| meta.file_type().is_symlink());
    if !is_symlink && fs::read(destination).ok().as_deref() == Some(text.as_bytes()) {
        return Ok(());
    }
    if is_symlink {
        fs::remove_file(destination).map_err(|error| error.to_string())?;
    }
    fs::write(destination, text).map_err(|error| error.to_string())
}

pub(super) fn copy_if_changed(src: &Path, destination: &Path) -> Result<(), String> {
    let is_symlink =
        fs::symlink_metadata(destination).is_ok_and(|meta| meta.file_type().is_symlink());
    let text = fs::read(src).map_err(|error| error.to_string())?;
    if is_symlink || fs::read(destination).ok().as_deref() != Some(text.as_slice()) {
        if is_symlink {
            fs::remove_file(destination).map_err(|error| error.to_string())?;
        }
        fs::write(destination, text).map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub(super) fn is_marked_output(rel: &Path, doc_dir: &Path, outputs: &str) -> bool {
    let rel_dir = rel.parent().unwrap_or(Path::new(""));
    let name = rel.file_name().and_then(|n| n.to_str()).unwrap_or("");
    rel_dir == doc_dir && name.starts_with(outputs)
}

/// Reject traversal/absolute/prefix components and any pre-existing symlink
/// along ancestor directories of `relative` under `base` (allowing dotfiles).
pub(super) fn ensure_no_symlinks_relative(base: &Path, relative: &Path) -> Result<PathBuf, String> {
    use std::path::Component;
    let mut cur = base.to_path_buf();
    let comps: Vec<&std::ffi::OsStr> = relative
        .components()
        .map(|c| match c {
            Component::Normal(seg) => Ok(seg),
            Component::CurDir => Ok(std::ffi::OsStr::new("")),
            _ => Err(format!("Refusing unsafe relative path \"{}\".", relative.display())),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let non_empty: Vec<&std::ffi::OsStr> = comps.into_iter().filter(|s| !s.is_empty()).collect();
    if non_empty.is_empty() {
        return Err(format!("Refusing empty relative path \"{}\".", relative.display()));
    }
    let last_idx = non_empty.len() - 1;
    for (idx, seg) in non_empty.into_iter().enumerate() {
        cur.push(seg);
        if idx < last_idx {
            if let Ok(meta) = fs::symlink_metadata(&cur) {
                if meta.file_type().is_symlink() {
                    return Err(format!(
                        "Refusing symlink directory \"{}\" in review build.",
                        cur.display()
                    ));
                }
            }
        }
    }
    Ok(cur)
}

pub(super) fn prune_removed(
    target: &Path, kept: &BTreeSet<PathBuf>, preserve: Option<(&Path, &str)>,
) -> Result<(), String> {
    if !target.is_dir() {
        return Ok(());
    }
    let kept_prefix = preserve.map(|(doc_dir, prefix)| {
        let stem = prefix.trim_end_matches('.');
        doc_dir.join(format!(".{stem}-finished"))
    });
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let kept_lower: std::collections::HashSet<String> =
        kept.iter().map(|p| p.to_string_lossy().to_lowercase()).collect();
    for entry in WalkDir::new(target).contents_first(true) {
        let entry = entry.map_err(|err| {
            format!("Could not scan review build folder \"{}\": {err}", target.display())
        })?;
        if entry.depth() == 0 {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(target) else { continue };
        let is_symlink = entry.file_type().is_symlink();
        if let Some((doc_dir, prefix)) = preserve {
            if is_marked_output(rel, doc_dir, prefix) && !is_symlink {
                continue;
            }
        }
        if let Some(kp) = kept_prefix.as_deref() {
            if !is_symlink && (rel == kp || rel.starts_with(kp)) {
                continue;
            }
        }
        if entry.file_type().is_file() || is_symlink {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            let is_kept =
                kept.contains(rel) || kept_lower.contains(&rel.to_string_lossy().to_lowercase());
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            let is_kept = kept.contains(rel);
            if !is_kept {
                if let Err(err) = fs::remove_file(entry.path()) {
                    if is_symlink {
                        return Err(format!(
                            "Could not remove symlink \"{}\" in review build: {err}",
                            entry.path().display()
                        ));
                    }
                }
            }
        } else if entry.file_type().is_dir() {
            let _ = fs::remove_dir(entry.path());
        }
    }
    Ok(())
}

/// Put `source`'s files under `target`: the paper's LaTeX copied (only when it
/// changed, so latexmk sees what did), anything else linked when `link` names
/// the build's outputs (`(doc_dir, "main-changes.")`), which are neither linked
/// nor copied. Lattice's own folder, git's and other hidden folders are left out.
pub(super) fn mirror(
    source: &Path, target: &Path, link: Option<(&Path, &str)>,
    mut kept: Option<&mut BTreeSet<PathBuf>>,
) -> Result<(), String> {
    let entries = WalkDir::new(source).max_depth(8).into_iter().filter_entry(|entry| {
        entry.depth() == 0
            || !(entry.file_type().is_dir() && entry.file_name().to_string_lossy().starts_with('.'))
    });
    for entry in entries {
        let entry = entry.map_err(|error| format!("Could not read project directory: {error}"))?;
        if !entry.file_type().is_file() {
            continue;
        }
        let relative = entry.path().strip_prefix(source).map_err(|error| error.to_string())?;
        let destination = ensure_no_symlinks_relative(target, relative)?;
        if link.is_some_and(|(doc_dir, outputs)| is_marked_output(relative, doc_dir, outputs)) {
            if fs::symlink_metadata(&destination).is_ok_and(|meta| meta.file_type().is_symlink()) {
                fs::remove_file(&destination).map_err(|error| error.to_string())?;
            }
            continue;
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        if let Some(kept) = kept.as_deref_mut() {
            kept.insert(relative.to_path_buf());
        }
        // Copy resources on Windows so review builds need no symlink privilege.
        if project::is_reviewable_path(&relative.to_string_lossy())
            || link.is_none()
            || cfg!(windows)
        {
            copy_if_changed(entry.path(), &destination)?;
        } else {
            let existing = fs::symlink_metadata(&destination).ok();
            let already_linked = existing.as_ref().is_some_and(|m| m.file_type().is_symlink())
                && fs::read_link(&destination).ok().as_deref() == Some(entry.path());
            if !already_linked {
                if existing.is_some() {
                    fs::remove_file(&destination).map_err(|error| error.to_string())?;
                }
                #[cfg(unix)]
                std::os::unix::fs::symlink(entry.path(), &destination)
                    .map_err(|error| format!("Could not link {}: {error}", relative.display()))?;
            }
        }
    }
    Ok(())
}
