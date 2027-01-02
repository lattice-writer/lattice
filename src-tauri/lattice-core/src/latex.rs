//! LaTeX builds through latexmk, and what they leave behind.
//!
//! - `build` runs latexmk for a project's default root document, one build at
//!   a time and abortable from the UI; `prewarm` shortens a cold first build;
//!   `preamble_format` keeps a pdfLaTeX format of the document's preamble so
//!   passes skip loading it; `build_steps` times the passes it runs.
//! - `tex_run` is the only place TeX starts: it refuses a project holding a
//!   stand-in for a TeX tool, sets the shell escape, and runs under a stop or
//!   a time limit. `engine_args` names the engine and the shell escape a
//!   latexmk run gets.
//! - `changes` builds the PDF with the changes between two versions marked,
//!   and review mode's, with the changes since its base.
//! - `compile_root` picks the document a build compiles: the manifest
//!   default, or a standalone figure open in the editor, built once.
//! - `aux_files` is where a build leaves the intermediate files: beside the
//!   document, or in a hidden folder (a global setting).
//! - `build_log` turns latexmk's log into editor diagnostics and a trimmed
//!   copy for the Log tab; `cjk_text` explains CJK text the build dropped.
//! - `synctex` maps positions between the compiled PDF and its sources;
//!   `shown_pdf` puts the last PDF and its map back when a build leaves none.
//! - `venue` reads which conference template a document's preamble loads.
//! - `arxiv` makes and checks the source pack an arXiv submission needs.
//! - `figure_preview` typesets one figure alone in a scratch folder, for the
//!   agent to look at before it inserts the figure.
//! - `pinned` is the research environment's build: root, engine, rc files
//!   and clock fixed so an agent cannot change what is graded.
//!
//! This file holds what they share: which document is built, and the PDF.

use crate::models::{Diagnostic, ProjectManifest, RootDocument};
use crate::project;
use compile_root::compiled_document;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(test)]
use tex_run::{unchecked_latexmk as latexmk, unchecked_latexmk_into as latexmk_into};

mod arxiv;
pub(crate) mod aux_files;
mod bib_log;
mod build;
mod build_log;
mod build_stall;
mod build_steps;
mod changes;
mod cjk_text;
pub use cjk_text::loaded_font_package;
mod compile_root;
mod diagnostic_paths;
mod engine_args;
mod engine_mismatch;
mod eps_figures;
mod figure_preview;
mod missing_tex;
mod outdated_lineno;
mod package_order;
mod pinned;
mod preamble_format;
pub(crate) use preamble_format::recorded;
mod prewarm;
mod project_programs;
mod rc_failure;
pub mod scroll_follow;
mod search_paths;
mod shown_pdf;
mod submission_review;
mod synctex;
mod tex_run;
mod venue;

pub use arxiv::journal::{
    export as export_journal, folder_in as journal_folder, JournalExport, JournalOptions,
};
pub(crate) use arxiv::written_by_recorder;
pub use arxiv::{
    check as check_arxiv, export as export_arxiv, ArxivCheck, ArxivChecks, ArxivOptions,
    ArxivPackage, Bibliography, CommentLine, Comments, CompileCheck, CompileOutcome, Miscased,
    PackageFile,
};
pub use aux_files::AuxFiles;
/// Register an already-running process as a project's build, for tests that
/// need one in flight without launching latexmk. They must still hand over a
/// process they own — abort signals a whole process group.
#[cfg(all(test, unix))]
pub(crate) use build::begin_active as begin_for_test;
pub use build::{
    abort, build, classify_build_error, clean, current_build, is_running, ActiveBuild,
};
pub use compile_root::BuildTarget;
pub use shown_pdf::built_pdf_digest;

/// What [`build`] answers for a Typst root document: the native app compiles
/// those itself (`lattice-typst`), and latexmk cannot.
pub const TYPST_NATIVE_ONLY: &str =
    "Typst documents build in Lattice's native app. Open this project there to compile it.";

/// The document a build of `target` compiles, chosen and recorded as
/// [`build`] would (the manifest default it writes, a one-off it remembers),
/// and whether it is a one-off. The native app asks first to send a Typst
/// document to its own compiler.
pub fn choose_document<'a>(
    root: &Path, target: impl Into<BuildTarget<'a>>,
) -> Result<(String, bool), String> {
    compile_root::choose_compile_root(root, target)?;
    let manifest = project::read_manifest(root)?;
    let document = compiled_document(root, &manifest)?;
    Ok((document, compile_root::is_one_off_root(root)))
}
/// What the engine menu shows while `open_document` is in the editor: the
/// document Build compiles with it open, picked without recording anything.
pub fn document_engine_state(
    root: &Path, open_document: Option<&str>,
) -> Result<project::DocumentEngineState, String> {
    let manifest = project::read_manifest(root)?;
    let target = compile_root::build_target(root, &manifest, open_document)?;
    if project::is_typst_path(&target) {
        return Err("A Typst document has no LaTeX engine.".to_string());
    }
    project::engine_state(root, target, open_document)
}

/// The engine the main document builds with, which gates the features only
/// one engine has: its own choice, else the project's.
pub fn main_document_engine(root: &Path) -> Result<String, String> {
    let manifest = project::read_manifest(root)?;
    let Some(document) = default_root(&manifest) else { return Ok(manifest.engine) };
    // An rc file may set its own engine over the document's choice, so the
    // choice does not answer for what this builds with.
    if project::has_latexmkrc(root) {
        return Ok(manifest.engine);
    }
    Ok(project::read_manifest_for(root, &document.path)?.engine)
}

/// Whether the main document's PDF is held back until it is built again
/// (`project::pdf_awaits_rebuild`).
pub fn main_pdf_awaits_rebuild(root: &Path) -> bool {
    project::read_manifest(root).is_ok_and(|manifest| {
        default_root(&manifest).is_some_and(|main| project::pdf_awaits_rebuild(root, &main.path))
    })
}

pub(crate) const AWAITS_REBUILD: &str =
    "This document's engine changed since its PDF was made. Build the document again.";

/// The root document that typesets `file` (project-relative): the one a
/// build with it open compiles, as [`choose_document`] would pick it without
/// recording anything, when `file` is that root or a file it reads (its
/// LaTeX inputs, or for a Typst document its includes). `None` for a file
/// that is gone, or that no root reads (the default is not credited with a
/// stray chapter, a Markdown note or a `.bib`).
pub fn typesetting_root(root: &Path, file: &str) -> Option<String> {
    let file = file.trim().replace('\\', "/");
    if !root.join(&file).is_file() {
        return None;
    }
    let manifest = project::read_manifest(root).ok()?;
    let target = compile_root::build_target(root, &manifest, Some(file.as_str())).ok()?;
    let reads = if project::is_typst_path(&target) {
        project::including_typst_root(root, &file).as_ref() == Some(&target)
    } else {
        changes::input_loop::flattened(root, &target).contains(&file)
    };
    (target == file || reads).then_some(target)
}

pub(crate) use build_log::{is_pass_noise_warning, unwrap_log_lines};
pub use build_steps::{BuildStep, BuildSteps};
pub use changes::{
    export_changes_pdf, review_changes_pdf, review_changes_pdf_with_overrides, ChangesExports,
    ChangesPdf, ChangesPdfOptions, MarkGap, ReviewChanges,
};
pub use figure_preview::{preview_figure, FigurePreview, FigurePreviewRequest};
pub use pinned::{build_pinned, PinnedBuild};
pub(crate) use shown_pdf::built_pdfs;
#[cfg(test)]
pub(crate) use shown_pdf::record_build;
pub use submission_review::{
    review_submission, Check as ReviewCheck, Finding as ReviewFinding, ReviewMode, SubmissionReview,
};
pub use synctex::{
    body_pages, forward_search, forward_search_in, heading_pages, inverse_search,
    inverse_search_in, scroll_map, scroll_map_as_compiled, BodySpan, PdfPlace, ScrollMap,
    SourceLine, SourcePlace, TypesetFile, TypesetMark,
};
pub(crate) use venue::{document_venue, strip_comment};

/// The document a build compiles: the one marked default, else the first.
pub(crate) fn default_root(manifest: &ProjectManifest) -> Option<&RootDocument> {
    let documents = &manifest.root_documents;
    documents.iter().find(|document| document.is_default).or_else(|| documents.first())
}

fn default_root_document(manifest: &ProjectManifest) -> Result<&RootDocument, String> {
    // Not a failure the reader caused: a folder of notes has nothing to
    // compile, and the way forward is to add a .tex, not to read an error.
    default_root(manifest).ok_or_else(|| {
        "This project has no LaTeX document to build yet. Add a .tex file, or set one as the root document in project settings."
            .to_string()
    })
}

fn compiled_pdf_path(root: &Path) -> Result<PathBuf, String> {
    let manifest = project::read_manifest(root)?;
    let document = compiled_document(root, &manifest)?;
    Ok(project::safe_path(root, &document)?.with_extension("pdf"))
}

/// Whether the PDF of `document` (relative to `root`) exists without the
/// SyncTeX file that pairs with it, beside it or in the hidden build folder.
fn lacks_synctex(root: &Path, document: &str) -> bool {
    root.join(document).with_extension("pdf").is_file()
        && aux_files::synctex(root, document).is_none()
}

/// Whether the project's compiled PDF does not exist yet: a project opened
/// before its first build, or after a clean. The preview asks for it on every
/// project open and expects this, so `read_compiled_pdf`'s failure then is
/// routine rather than something to log. False when the root document itself
/// cannot be resolved; that failure is worth reporting.
pub fn compiled_pdf_missing(root: &Path) -> bool {
    compiled_pdf_path(root).is_ok_and(|path| !path.exists())
}

pub fn read_compiled_pdf(root: &Path) -> Result<Vec<u8>, String> {
    let document = compiled_document(root, &project::read_manifest(root)?)?;
    checked_pdf(root, &document, &project::safe_path(root, &document)?.with_extension("pdf"))
}

/// `path` as `document`'s PDF, unless it is held back.
fn checked_pdf(root: &Path, document: &str, path: &Path) -> Result<Vec<u8>, String> {
    let bytes = project::read_released(root, document, || fs::read(path))
        .ok_or_else(|| AWAITS_REBUILD.to_string())?
        .map_err(|error| format!("The compiled PDF could not be read: {error}"))?;
    if !bytes.starts_with(b"%PDF-") {
        return Err("The compiled output is not a valid PDF.".to_string());
    }
    Ok(bytes)
}

/// The PDF this copy last built of `document`, a root document other than
/// the one on screen, for its own preview tab (`shown_pdf::kept`). Never the
/// PDF beside the document, which a sync may have replaced with a
/// collaborator's build.
pub fn read_kept_pdf(root: &Path, document: &str) -> Result<Vec<u8>, String> {
    let path = shown_pdf::kept(root, document)
        .ok_or_else(|| format!("{document} has not been built in Lattice yet."))?;
    checked_pdf(root, document, &path)
}

/// Where the copy `read_kept_pdf` reads lives, for a viewer that reads the
/// file itself: `None` until this copy has built `document`.
pub fn kept_pdf_path(root: &Path, document: &str) -> Option<PathBuf> {
    shown_pdf::kept(root, document).filter(|_| !project::pdf_awaits_rebuild(root, document))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildResult {
    pub success: bool,
    pub has_pdf: bool,
    pub log: String,
    pub duration_ms: u128,
    pub diagnostics: Vec<Diagnostic>,
    /// Project-relative path of the document latexmk was pointed at. The build
    /// may have re-targeted onto the open file (Overleaf's rule), and the
    /// frontend needs to know without re-reading the manifest.
    pub root_document: String,
    /// `root_document` compiled this once (a standalone figure, a subfiles
    /// chapter) and is not the manifest default: the frontend must not adopt
    /// it as one.
    pub one_off: bool,
    /// The conference template the typeset document loaded ("NeurIPS"), by
    /// the log rather than the manifest: the welcome screen's badge on the
    /// project's first page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub venue: Option<&'static str>,
    /// The passes latexmk (and any draft prewarm) ran, in order.
    pub steps: Vec<BuildStep>,
    /// How many pages the last pass wrote, as TeX's log says.
    pub pages: Option<u32>,
    /// Whether the PDF has its SyncTeX map beside it; absent with no PDF.
    pub synctex: Option<bool>,
    /// The project files TeX wrote, by the root document's `.fls` recorder.
    /// The project watcher reports them like any change, and an automatic
    /// build must not take a package's unfamiliar output for an edit and
    /// compile again, and again.
    pub outputs: Vec<String>,
    /// Nothing the document reads changed since its last build, which failed,
    /// and nobody asked for this one (`build::unchanged`): the result restates
    /// that build's errors, and the PDF and SyncTeX map on disk are its, of
    /// these same inputs. Nothing was typeset or written. Also set on a
    /// [`current_build`], which restates a last build that succeeded.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unchanged: bool,
    /// The project-relative folder holding this build's `.aux` and the other
    /// intermediate files (`aux_files`): the document's own folder, or its
    /// mirror under the hidden build folder. Empty for the project root. The
    /// frontend reads the `.aux` there for the numbers a build gave labels.
    pub aux_folder: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfSyncTarget {
    pub page: u32,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
