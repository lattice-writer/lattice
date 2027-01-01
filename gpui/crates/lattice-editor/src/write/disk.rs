//! lattice-core's calls that change a project's files, each under a
//! [`Permit`], which signs what the call writes on its thread for track
//! changes. A writer the app does not call yet gets its wrapper here, and
//! its line in `gpui/crates/clippy.toml`, before its first call.
//!
//! Overleaf's and git's sync are not here: they bring in what changed
//! elsewhere, which no draft or read-only role holds back. Cancelling a merge
//! is the writer's own command, so it is here.

#![allow(clippy::disallowed_methods)]

use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

use lattice_core::{
    agent_literature::{AgentBibliographyMutation, LiteratureRequest},
    export::{self, Format},
    latex,
    models::FileChange,
    papers::{self, CitationRemovalMode, FetchResult, HistoryMode, ImportResult},
    project::{self, TransactionRecord},
    signed_writes::{self, After, Signing},
};

use super::Permit;

pub fn apply_editor_transaction(
    permit: &Permit,
    root: &Path,
    path: String,
    content: String,
    base_content: Option<String>,
    expected_content: Option<String>,
) -> Result<project::EditorWriteResult, String> {
    let _signed = permit.check(&[&root.join(&path)])?;
    project::apply_editor_transaction(root, path, content, base_content, expected_content)
}

fn targets(root: &Path, paths: impl Iterator<Item = impl AsRef<Path>>) -> Vec<PathBuf> {
    paths.map(|path| root.join(path)).collect()
}

fn check_all(permit: &Permit, targets: &[PathBuf]) -> Result<Signing, String> {
    let targets: Vec<&Path> = targets.iter().map(PathBuf::as_path).collect();
    permit.check(&targets)
}

pub fn apply_annotation_restore(
    permit: &Permit,
    root: &Path,
    label: &str,
    edits: Vec<(String, String)>,
) -> Result<Option<TransactionRecord>, String> {
    let _signed = check_all(permit, &targets(root, edits.iter().map(|edit| &edit.0)))?;
    project::apply_annotation_restore(root, label, edits)
}

pub fn apply_citation_transaction_checked(
    permit: &Permit,
    root: &Path,
    label: &str,
    edits: Vec<(String, String, String)>,
) -> Result<Option<TransactionRecord>, String> {
    let _signed = check_all(permit, &targets(root, edits.iter().map(|edit| &edit.0)))?;
    project::apply_citation_transaction_checked(root, label, edits)
}

pub fn revert(
    permit: &Permit,
    root: &Path,
    transaction_id: &str,
    only_path: Option<&str>,
) -> Result<TransactionRecord, String> {
    let _signed = check_all(permit, &targets(root, only_path.iter()))?;
    project::revert(root, transaction_id, only_path)
}

pub fn write_text(permit: &Permit, root: &Path, relative: &str, text: &str) -> Result<(), String> {
    let _signed = permit.check(&[&root.join(relative)])?;
    project::write_text(root, relative, text)
}

pub fn write_bytes(
    permit: &Permit,
    root: &Path,
    relative: &str,
    base64_data: &str,
) -> Result<(), String> {
    let _signed = permit.check(&[&root.join(relative)])?;
    project::write_bytes(root, relative, base64_data)
}

pub fn replace_tracked(
    permit: &Permit,
    root: &Path,
    path: &str,
    expected: Option<&str>,
    next: Option<&str>,
) -> Result<(), String> {
    let _signed = permit.check(&[&root.join(path)])?;
    project::replace_tracked(root, path, expected, next)
}

pub fn replace_in_project_except(
    permit: &Permit,
    root: &Path,
    query: &str,
    replacement: &str,
    match_case: bool,
    use_regex: bool,
    skip: &[String],
) -> Result<project::ReplaceResult, String> {
    let _signed = permit.check_skipping(root, skip)?;
    project::replace_in_project_except(root, query, replacement, match_case, use_regex, skip)
}

pub fn rename_symbol(
    permit: &Permit,
    symbol: project::Symbol,
    root: &Path,
    old: &str,
    new: &str,
) -> Result<project::RenameSymbolResult, String> {
    let _signed = permit.check(&[])?;
    symbol.rename(root, old, new)
}

pub fn create_entry(
    permit: &Permit,
    root: &Path,
    relative: &str,
    kind: &str,
) -> Result<String, String> {
    let _signed = permit.check(&[&root.join(relative)])?;
    project::create_entry(root, relative, kind)
}

pub fn create_open_slide_deck(
    permit: &Permit,
    root: &Path,
    deck_id: &str,
) -> Result<String, String> {
    let _signed = permit.check(&[])?;
    project::create_open_slide_deck(root, deck_id)
}

pub fn rename_entry(
    permit: &Permit,
    root: &Path,
    relative: &str,
    new_name: &str,
) -> Result<String, String> {
    // A draft follows its file to the new name.
    let _signed = permit.check(&[])?;
    project::rename_entry(root, relative, new_name)
}

pub fn move_entry(
    permit: &Permit,
    root: &Path,
    relative: &str,
    target_directory: &str,
) -> Result<String, String> {
    // A draft follows its file to the new name.
    let _signed = permit.check(&[])?;
    project::move_entry(root, relative, target_directory)
}

pub fn delete_entry(permit: &Permit, root: &Path, relative: &str) -> Result<(), String> {
    let _signed = permit.check(&[&root.join(relative)])?;
    project::delete_entry(root, relative)
}

pub fn import_image_bytes(
    permit: &Permit,
    root: &Path,
    target_directory: &str,
    file_name: &str,
    base64_data: &str,
) -> Result<String, String> {
    let _signed = permit.check(&[])?;
    project::import_image_bytes(root, target_directory, file_name, base64_data)
}

pub fn import_assets(
    permit: &Permit,
    root: &Path,
    sources: &[String],
    target_directory: &str,
) -> Result<Vec<String>, String> {
    let _signed = permit.check(&[])?;
    project::import_assets(root, sources, target_directory)
}

pub fn import_sources(
    permit: &Permit,
    root: &Path,
    sources: &[String],
    target_directory: &str,
) -> Result<Vec<String>, String> {
    let _signed = permit.check(&[])?;
    project::import_sources(root, sources, target_directory)
}

pub fn import_files(
    permit: &Permit,
    root: &Path,
    request: project::ImportRequest,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<project::ProjectImport, String> {
    let _signed = permit.check(&[])?;
    project::import_files(root, request, progress)
}

pub fn import_drawing_path(
    permit: &Permit,
    root: &Path,
    dropped: &str,
) -> Result<project::ImportedFigure, String> {
    let _signed = permit.check(&[])?;
    project::import_drawing_path(root, dropped)
}

pub fn install_figure_refresh(
    permit: &Permit,
    root: &Path,
    prepared: &project::PreparedRefresh,
) -> Result<project::FigureRefresh, String> {
    let _signed = check_all(permit, &targets(root, prepared.outputs().iter()))?;
    project::install_figure_refresh(root, prepared)
}

pub fn import_editable_figure(
    permit: &Permit,
    root: &Path,
    manifest: &project::FigureManifest,
    target_directory: &str,
) -> Result<project::ImportedFigure, String> {
    let _signed = permit.check(&[])?;
    project::import_editable_figure(root, manifest, target_directory)
}

pub fn add_manuscript(
    permit: &Permit,
    root: &Path,
    folder: &str,
    template: project::ManuscriptTemplate,
) -> Result<project::AddedManuscript, project::ManuscriptError> {
    // Core refuses a folder that is there, so nothing drafted is inside.
    let _signed = signed_writes::sign(permit.author());
    project::add_manuscript(root, folder, template)
}

pub fn convert_tldr_board(permit: &Permit, root: &Path, relative: &str) -> Result<String, String> {
    let _signed = permit.check(&[&root.join(relative)])?;
    project::convert_tldr_board(root, relative)
}

pub fn save_annotation_round(
    permit: &Permit,
    root: &Path,
    number: u32,
    files: Vec<FileChange>,
    settled: bool,
) -> Result<Option<String>, String> {
    let _signed = check_all(permit, &targets(root, files.iter().map(|file| &file.path)))?;
    project::save_annotation_round(root, number, files, settled)
}

pub fn save_bib_entry(permit: &Permit, root: &Path, key: &str, bibtex: &str) -> Result<(), String> {
    let _signed = permit.check(&[])?;
    project::save_bib_entry(root, key, bibtex)
}

pub fn save_linked_bibliography(
    permit: &Permit,
    root: &Path,
    source: &str,
    target: &str,
    baseline: String,
) -> Result<project::LinkedBibliography, String> {
    let _signed = permit.check(&[&root.join(target)])?;
    project::save_linked_bibliography(root, source, target, baseline)
}

pub fn remove_unused_images(
    permit: &Permit,
    root: &Path,
    paths: &[String],
    buffers: &[String],
    destination: project::EditorImageDestination,
) -> Result<project::UnusedRemoval, String> {
    let _signed = check_all(permit, &targets(root, paths.iter()))?;
    project::remove_unused_images(root, paths, buffers, destination)
}

/// Whether the held image went back.
pub fn restore_held_image(permit: &Permit, root: &Path, path: &str) -> bool {
    permit
        .check(&[&root.join(path)])
        .is_ok_and(|_signed| project::restore_held_image(root, path))
}

pub fn import_reference(
    permit: &Permit,
    root: &Path,
    query: &str,
    history: HistoryMode,
    full_text: papers::FullText,
    progress: &dyn Fn(&str),
    cancel: &AtomicBool,
) -> Result<ImportResult, String> {
    let _signed = permit.check(&[])?;
    papers::import_reference(root, query, history, full_text, progress, cancel)
}

/// [`import_reference`], and how an entry already citing the work compares.
pub fn import_reference_with_held(
    permit: &Permit,
    root: &Path,
    query: &str,
    history: HistoryMode,
    full_text: papers::FullText,
    progress: &dyn Fn(&str),
    cancel: &AtomicBool,
) -> (Result<ImportResult, String>, Option<papers::HeldEntry>) {
    match permit.check(&[]) {
        Ok(_signed) => {
            papers::import_reference_with_held(root, query, history, full_text, progress, cancel)
        }
        Err(refusal) => (Err(refusal), None),
    }
}

pub fn add_local_pdf(
    permit: &Permit,
    root: &Path,
    probe: &papers::LocalPdfProbe,
    history: HistoryMode,
    progress: &dyn Fn(&str),
    cancel: &AtomicBool,
) -> Result<ImportResult, String> {
    let _signed = permit.check(&[])?;
    papers::add_local_pdf(root, probe, history, progress, cancel)
}

pub fn attach_pdf_file(
    permit: &Permit,
    root: &Path,
    citation_key: &str,
    path: &Path,
) -> Result<FetchResult, String> {
    let _signed = permit.check(&[])?;
    papers::attach_pdf_file(root, citation_key, path)
}

pub fn fetch_paper(
    permit: &Permit,
    root: &Path,
    requested: &str,
    progress: &dyn Fn(&str),
    cancel: &AtomicBool,
) -> Result<FetchResult, String> {
    let _signed = permit.check(&[])?;
    papers::fetch_paper(root, requested, progress, cancel)
}

pub fn fetch_web_reference(
    permit: &Permit,
    root: &Path,
    url: &str,
    cancel: &AtomicBool,
) -> Result<FetchResult, String> {
    let _signed = permit.check(&[])?;
    papers::fetch_web_reference(root, url, cancel)
}

pub fn repair_formulas_unasked(permit: &Permit, root: &Path, id: &str) -> Result<bool, String> {
    let _signed = permit.check(&[])?;
    papers::repair_formulas_unasked(root, id)
}

pub fn fix_formulas(
    permit: &Permit,
    root: &Path,
    id: &str,
    comments: &[lattice_core::project::EditorComment],
) -> Result<Vec<papers::FormulaAnchor>, String> {
    let _signed = permit.check(&[])?;
    papers::fix_formulas(root, id, comments)
}

pub fn refetch_web_paper(
    permit: &Permit,
    root: &Path,
    id: &str,
    cancel: &AtomicBool,
) -> Result<FetchResult, String> {
    let _signed = permit.check(&[])?;
    papers::refetch_web_paper(root, id, cancel)
}

/// An agent's literature request; a citation or an upgrade writes the `.bib`.
pub fn run_literature(
    permit: &Permit,
    root: &Path,
    request: LiteratureRequest,
) -> Result<Value, String> {
    let _signed = permit.check(&[])?;
    request.run_naming_bibliography(root)
}

/// The Agent panel's bibliography change.
pub fn run_bibliography_mutation(
    permit: &Permit,
    root: &Path,
    mutation: AgentBibliographyMutation,
    deadline_ms: Option<u64>,
) -> Result<Value, String> {
    let _signed = permit.check(&[])?;
    mutation.run(root, deadline_ms)
}

pub fn remove_reference(
    permit: &Permit,
    root: &Path,
    key: &str,
    mode: CitationRemovalMode,
) -> Result<papers::RemoveResult, String> {
    // A preview writes nothing.
    let _signed = match mode {
        CitationRemovalMode::Preview => None,
        _ => Some(permit.check(&[])?),
    };
    papers::remove_reference(root, key, mode)
}

pub fn apply_web_stills(
    permit: &Permit,
    root: &Path,
    plan: &papers::StillPlan,
    pictures: Vec<(usize, Vec<u8>)>,
) -> Result<bool, String> {
    let _signed = permit.check(&[])?;
    papers::apply_web_stills(root, plan, pictures)
}

pub fn apply_web_update(
    permit: &Permit,
    update: papers::WebUpdate,
    root: &Path,
) -> Result<bool, String> {
    let _signed = permit.check(&[])?;
    update.apply(root)
}

pub fn apply_citation_audit(
    permit: &Permit,
    root: &Path,
    path: &str,
    key: &str,
    before: &str,
    after: &str,
) -> Result<(), String> {
    let _signed = permit.check(&[&root.join(path)])?;
    lattice_core::citation_audit::apply(root, path, key, before, after)
}

pub fn choose_citation_values(
    permit: &Permit,
    root: &Path,
    path: &str,
    key: &str,
    before: &str,
    after: &str,
) -> Result<(), String> {
    let _signed = permit.check(&[&root.join(path)])?;
    lattice_core::citation_audit::choose(root, path, key, before, after)
}

pub fn set_citation_title(
    permit: &Permit,
    root: &Path,
    path: &str,
    key: &str,
    before: &str,
    after: &str,
) -> Result<String, String> {
    let _signed = permit.check(&[&root.join(path)])?;
    lattice_core::citation_audit::set_title(root, path, key, before, after)
}

pub fn apply_citation_format(
    permit: &Permit,
    root: &Path,
    path: &str,
    format: &lattice_core::citation_format::CitationFormat,
    previewed: &[lattice_core::citation_format::FormatChange],
) -> Result<usize, String> {
    let _signed = permit.check(&[&root.join(path)])?;
    lattice_core::citation_format::apply_file(root, path, format, previewed)
}

pub fn git_abort_merge(permit: &Permit, root: &Path) -> Result<(), String> {
    let _signed = permit.check(&[root])?;
    lattice_core::overleaf::git_abort_merge(root)
}

pub fn restore_file(permit: &Permit, root: &Path, rev: &str, path: &str) -> Result<(), String> {
    let _signed = permit.check(&[&root.join(path)])?;
    // Git writes the file itself.
    signed_writes::noting(&root.join(path), After::OnDisk, || {
        lattice_core::git::restore_file(root, rev, path)
    })
}

pub fn restore_project(permit: &Permit, root: &Path, rev: &str) -> Result<String, String> {
    let _signed = permit.check(&[])?;
    lattice_core::git::restore_project(root, rev)
}

pub fn history_revert(
    permit: &Permit,
    config_dir: &Path,
    root: &Path,
    version: i64,
    path: Option<&str>,
) -> Result<(), String> {
    let _signed = check_all(permit, &targets(root, path.iter()))?;
    lattice_core::overleaf::history_revert(config_dir, root, version, path)
}

pub fn history_restore_file(
    permit: &Permit,
    config_dir: &Path,
    root: &Path,
    version: i64,
    path: &str,
) -> Result<(), String> {
    let _signed = permit.check(&[&root.join(path)])?;
    lattice_core::overleaf::history_restore_file(config_dir, root, version, path)
}

pub fn restore_set_aside(
    permit: &Permit,
    root: &Path,
    set_aside: &str,
    path: &str,
) -> Result<(), String> {
    let _signed = permit.check(&[&root.join(path)])?;
    lattice_core::overleaf::restore_set_aside(root, set_aside, path)
}

/// A copy the writer saves wherever they choose, which may be a project file.
pub fn save_export(
    permit: &Permit,
    path: &Path,
    bytes: &[u8],
    format: &Format,
) -> Result<String, String> {
    let path = &export::destination(path, format)?;
    let _signed = permit.check(&[path])?;
    signed_writes::noting(path, After::Bytes(bytes), || {
        export::save(path, bytes, format)
    })
}

pub fn save_text_copy(permit: &Permit, path: &Path, bytes: &[u8]) -> Result<String, String> {
    let path = &export::text_copy_destination(path)?;
    let _signed = permit.check(&[path])?;
    signed_writes::noting(path, After::Bytes(bytes), || {
        export::save_text_copy(path, bytes)
    })
}

pub fn export_project_zip(permit: &Permit, root: &Path, zip: &Path) -> Result<(), String> {
    let _signed = permit.check(&[zip])?;
    project::export_project_zip(root, zip)
}

pub fn export_arxiv(
    permit: &Permit,
    root: &Path,
    options: latex::ArxivOptions,
    digest: &str,
    zip: &Path,
) -> Result<(), String> {
    let _signed = permit.check(&[zip])?;
    latex::export_arxiv(root, options, digest, zip)
}

pub fn export_journal(
    permit: &Permit,
    root: &Path,
    parent: &Path,
    options: latex::JournalOptions,
) -> Result<latex::JournalExport, String> {
    let _signed = permit.check(&[&latex::journal_folder(root, parent)])?;
    latex::export_journal(root, parent, options)
}

/// Write `bytes` to a file, project or not: std's write under a permit.
pub fn write_file(permit: &Permit, path: &Path, bytes: &[u8]) -> Result<(), String> {
    let _signed = permit.check(&[path])?;
    signed_writes::noting(path, After::Bytes(bytes), || std::fs::write(path, bytes))
        .map_err(|error| error.to_string())
}

/// Copy `source` over `destination`: std's copy under a permit.
pub fn copy_file(permit: &Permit, source: &Path, destination: &Path) -> std::io::Result<()> {
    let _signed = permit
        .check(&[destination])
        .map_err(std::io::Error::other)?;
    signed_writes::noting(destination, After::Copy(source), || {
        std::fs::copy(source, destination)
    })
    .map(|_| ())
}
