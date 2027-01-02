//! Review mode's PDF: the paper with the changes since review mode's base
//! marked (project/review_mode.rs), shown in the PDF panel beside the source
//! while the writer goes through them.
//!
//! It is the export with changes marked (the parent module) with the base as
//! the older version and the files now as the newer, and it is built where
//! review mode keeps its bases, `.research/review/build/`, so the paper's own
//! PDF, its build files and its sources are never written. The newer folder
//! is kept between builds, so latexmk reruns only what changed (after a build
//! that did not finish, from a copy of the last finished one's outputs): the paper's
//! LaTeX is copied in, everything else (figures, styles, the bibliography's
//! style) is linked, so a project's hundreds of megabytes of figures are not
//! copied on every edit. The build's own outputs (`main-changes.*`) are never
//! linked: the export saves its PDF by that name in the project, and latexmk
//! writing through a link would overwrite it. The files review mode left out
//! (too big, or not text) have no base; the project's own copy stands in for
//! one, so they show no changes.
//!
//! The same guards hold as for the export: latexdiff and latexmk under time
//! and memory limits, `\input` loops named before latexdiff starts, and each
//! new build stopping the one before it.

use super::{
    changes_name, input_loop, mark_and_build, ChangesExports, ChangesPdfOptions, Runner, Versions,
};
use crate::latex::default_root_document;
use crate::{commands, project};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// What latexdiff is asked for: every change and deleted text, on every page.
/// [`MARKUP`], not `colour`, says how they look.
const OPTIONS: ChangesPdfOptions = ChangesPdfOptions {
    colour: true,
    keep_deleted: true,
    margin_bars: false,
    only_changed_pages: false,
};

/// The app's own tracked-change look: added words on pale green, deleted ones
/// grey and struck through on pale red. The PDF exported for a reviewer keeps
/// its blue and red.
///
/// The tints are ulem leaders so they break with the line, and are smashed so
/// that no line moves. In maths ulem draws its leaders over the formula, which
/// an opaque tint would hide, so there the formula is boxed and set on top.
/// The `{}` keeps the space before a relation that opens an `align` column.
const MARKUP: &str = r"%DIF LATTICE MARKUP
\RequirePackage{color}
\definecolor{latticeadd}{RGB}{217,230,225}
\definecolor{latticedel}{RGB}{247,232,232}
\definecolor{latticestrike}{RGB}{188,65,62}
\definecolor{latticeold}{RGB}{95,95,100}
\newcommand{\latticeblock}[2]{\textcolor{#1}{\vrule width #2 height .85em depth .25em}}
\newcommand{\latticestroke}[1]{\textcolor{latticestrike}{\vrule width #1 height .3em depth -.22em}}
\newsavebox{\latticebox}
\DeclareRobustCommand{\latticeadded}[1]{\ifmmode
  \sbox{\latticebox}{$\displaystyle{}#1$}%
  \rlap{\textcolor{latticeadd}{\vrule width\wd\latticebox height\ht\latticebox depth\dp\latticebox}}\usebox{\latticebox}%
\else
  \bgroup\markoverwith{\smash{\hbox to .5pt{\latticeblock{latticeadd}{1pt}\hss}}}\ULon{#1}%
\fi}
\DeclareRobustCommand{\latticedeleted}[1]{\ifmmode
  \sbox{\latticebox}{$\displaystyle{}#1$}%
  \rlap{\textcolor{latticedel}{\vrule width\wd\latticebox height\ht\latticebox depth\dp\latticebox}}%
  \rlap{\latticestroke{\wd\latticebox}}\usebox{\latticebox}%
\else
  \bgroup\markoverwith{\smash{\hbox to .5pt{\rlap{\latticeblock{latticedel}{1pt}}\latticestroke{1pt}\hss}}}\ULon{#1}%
\fi}
\renewcommand{\DIFadd}[1]{{\latticeadded{#1}}}
\renewcommand{\DIFdel}[1]{{\color{latticeold}\latticedeleted{#1}}}
%DIF END LATTICE MARKUP
";

/// What a marked PDF leaves unmarked. The numbers are what the Tauri app's
/// panel reads (`src/history/use-marked-pdf.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkGap {
    /// Only the plainer markup built: maths, figures and citations.
    Plainer = 1,
    /// Some changes, whose marks stopped the build.
    SomeChanges = 2,
}

#[derive(Debug)]
pub struct ReviewChanges {
    pub pdf: Vec<u8>,
    pub gap: Option<MarkGap>,
}

/// The PDF with the changes since review mode's base marked; the number
/// `exports.begin()` gave this build stops it once a later one starts.
pub fn review_changes_pdf(
    root: &Path, exports: &ChangesExports, export: u64,
) -> Result<ReviewChanges, String> {
    review_changes_pdf_with_overrides(root, &[], exports, export)
}

/// Like [`review_changes_pdf`], but overlays `older_overrides` (project-relative
/// path and pre-suggestion text, e.g. reconstructed from Overleaf Review
/// suggestions) onto the `older/` snapshot. When `older_overrides` is non-empty,
/// this also works when `.research/review/base/` does not exist.
pub fn review_changes_pdf_with_overrides(
    root: &Path, older_overrides: &[(String, String)], exports: &ChangesExports, export: u64,
) -> Result<ReviewChanges, String> {
    let manifest = project::read_manifest(root)?;
    let raw_document = default_root_document(&manifest)?.path.replace('\\', "/");
    let document = validate_relative_path(&raw_document, "document path")?;
    // Nor a marked one, until the paper is built with the engine chosen now.
    if project::pdf_awaits_rebuild(root, &document) {
        return Err(crate::latex::AWAITS_REBUILD.to_string());
    }
    let manifest = project::manifest_for(root, manifest, &document)?;
    if !document.to_ascii_lowercase().ends_with(".tex") {
        return Err("Only a LaTeX document can show its changes marked.".to_string());
    }
    let bases = project::review_base_directory(root);
    ensure_no_symlinks_under(root, Path::new(project::REVIEW_DIRECTORY).join("base").as_path())?;
    if !bases.is_dir() && older_overrides.is_empty() {
        return Err("Review mode is off in this project.".to_string());
    }
    let normalized_overrides = validate_overrides(older_overrides)?;
    let build = root.join(project::REVIEW_DIRECTORY).join("build");
    ensure_no_symlinks_under(root, Path::new(project::REVIEW_DIRECTORY).join("build").as_path())?;
    static REVIEW_BUILD_LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let lock_key = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let build_lock = {
        let mut map = REVIEW_BUILD_LOCKS
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        map.entry(lock_key).or_insert_with(|| Arc::new(Mutex::new(()))).clone()
    };
    let _build_guard = build_lock.lock().unwrap_or_else(|poison| poison.into_inner());
    if !exports.is_current(export) {
        return Err("Stopped.".to_string());
    }
    let (older, newer) = (build.join("older"), build.join("newer"));
    ensure_no_symlinks_under(&build, Path::new("older"))?;
    ensure_no_symlinks_under(&build, Path::new("newer"))?;
    let doc_dir = Path::new(&document).parent().unwrap_or(Path::new(""));
    let outputs = changes_name(document.rsplit('/').next().unwrap_or(&document), "");
    let finished_dir_name = format!(".{}-finished", outputs.trim_end_matches('.'));
    let finished_dir_rel = doc_dir.join(&finished_dir_name);
    let digest_file = build.join(".marked-digest");
    let cached_pdf_name = changes_name(&document, "pdf");
    let cached_tex_name = changes_name(&document, "tex");
    let finished_marker_name = changes_name(&document, super::marked::FINISHED);
    let cached_pdf = newer.join(&cached_pdf_name);
    let finished_marker = newer.join(&finished_marker_name);
    ensure_no_symlinks_under(&build, Path::new(".marked-digest"))?;
    ensure_no_symlinks_under(&newer, Path::new(&cached_pdf_name))?;
    ensure_no_symlinks_under(&newer, Path::new(&cached_tex_name))?;
    ensure_no_symlinks_under(&newer, Path::new(&finished_marker_name))?;
    ensure_no_symlinks_under(&newer, &finished_dir_rel)?;
    // Incrementally update `older/` instead of wiping and recopying unchanged bases.
    let mut kept_older = BTreeSet::new();
    if bases.is_dir() {
        mirror(&bases, &older, None, Some(&mut kept_older))?;
        for path in project::review_excluded(root)? {
            let rel_path = Path::new(&path);
            let src = ensure_no_symlinks_relative(root, rel_path)?;
            let destination = ensure_no_symlinks_relative(&older, rel_path)?;
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            if fs::symlink_metadata(&src).is_ok_and(|meta| meta.file_type().is_file()) {
                kept_older.insert(rel_path.to_path_buf());
                copy_if_changed(&src, &destination)?;
            }
        }
    } else {
        mirror(root, &older, Some((doc_dir, &outputs)), Some(&mut kept_older))?;
    }
    for (rel, text) in &normalized_overrides {
        let destination = join_safe_under(&older, rel, true)?;
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        kept_older.insert(PathBuf::from(rel));
        write_override(&destination, text)?;
    }
    prune_removed(&older, &kept_older, None)?;
    let mut kept_newer = BTreeSet::new();
    mirror(root, &newer, Some((doc_dir, &outputs)), Some(&mut kept_newer))?;
    prune_removed(&newer, &kept_newer, Some((doc_dir, &outputs)))?;
    if !older.join(&document).is_file() {
        return Err(format!("{document} was made after review mode was turned on, so there is nothing to mark its changes against."));
    }
    // Fast path: when every reviewable file matches its base and the paper's
    // own PDF exists and is strictly newer than all inputs, reuse it; when
    // inputs match the last finished clean marked build, reuse `main-changes.pdf`.
    let digest = inputs_digest(
        &older,
        &newer,
        &document,
        &manifest,
        &normalized_overrides,
        doc_dir,
        &outputs,
    );
    if let Some(digest) = &digest {
        if digest.same_content {
            let paper_pdf = root.join(&document).with_extension("pdf");
            if paper_pdf_is_fresh(&paper_pdf, root, &outputs) {
                if let Ok(pdf) = fs::read(&paper_pdf) {
                    return Ok(ReviewChanges { pdf, gap: None });
                }
            }
        }
        if finished_marker.is_file()
            && fs::read_to_string(&digest_file).ok().as_deref() == Some(digest.hash.as_str())
            && cached_pdf.is_file()
        {
            if let Ok(pdf) = fs::read(&cached_pdf) {
                return Ok(ReviewChanges { pdf, gap: None });
            }
        }
    }
    for folder in [&newer, &older] {
        if let Some(chain) = input_loop::input_loop(folder, &document) {
            return Err(format!("{} read each other with \\input, so latexdiff would never finish. Remove the \\input that closes the loop.", chain.join(" → ")));
        }
    }
    if !commands::available("latexdiff") {
        return Err(super::LATEXDIFF_MISSING.to_string());
    }
    // Clear the cached digest before building so a failed run that overwrites
    // `main-changes.pdf` can never leave a stale digest pointing at broken output.
    // Hold the export lock so a superseded run cannot delete a newer run's digest.
    let removed = exports.run_if_current(export, || fs::remove_file(&digest_file));
    match removed {
        None => return Err("Stopped.".to_string()),
        Some(Ok(())) => {}
        Some(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => {}
        Some(Err(error)) => return Err(format!("Could not reset review build cache: {error}")),
    }
    let latexdiff = commands::resolve("latexdiff");
    let run = Runner { exports, export, capture: &build };
    let versions = Versions { older: &older, newer: &newer, document: &document };
    let built = mark_and_build(&run, &latexdiff, versions, OPTIONS, MARKUP, &manifest)?;
    let gap = if built.simplified {
        Some(MarkGap::Plainer)
    } else {
        (built.unmarked > 0).then_some(MarkGap::SomeChanges)
    };
    let pdf = fs::read(&built.pdf).map_err(|error| error.to_string())?;
    if let Some(digest) = &digest {
        if gap.is_none() && finished_marker.is_file() && exports.is_current(export) {
            ensure_no_symlinks_under(&build, Path::new(".marked-digest"))?;
            let tmp_name = format!(".marked-digest.{export}.tmp");
            let tmp = build.join(&tmp_name);
            ensure_no_symlinks_under(&build, Path::new(&tmp_name))?;
            let _ = fs::remove_file(&tmp);
            let wrote = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)
                .and_then(|mut file| file.write_all(digest.hash.as_bytes()));
            if wrote.is_ok() {
                match exports.run_if_current(export, || fs::rename(&tmp, &digest_file)) {
                    Some(Ok(())) => {}
                    Some(Err(_)) | None => {
                        let _ = fs::remove_file(&tmp);
                    }
                }
            } else {
                let _ = fs::remove_file(&tmp);
            }
        }
    }
    Ok(ReviewChanges { pdf, gap })
}

mod cache;
use cache::*;

#[cfg(test)]
mod tests;
