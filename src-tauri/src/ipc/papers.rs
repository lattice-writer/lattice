//! Literature search and the project's paper library.

use super::{current_root, in_project, pinned_root, run_blocking};
use crate::app_state::{AppState, Lease};
use crate::citation_health::CitationHealth;
use crate::literature::LiteraturePage;
use crate::papers::{FormulaAnchor, ImportResult, PaperSummary, PaperTextMatch};
use crate::zotero::{self, ZoteroAnnotation, ZoteroLibrary};
use crate::{literature, paper_pdf_proxy, papers};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use tauri::{AppHandle, Emitter, State, Window};

/// Announce a literature pipeline stage to the window. Best-effort: a stage
/// the frontend never hears about only degrades the status line, never the
/// import itself.
fn emit_paper_progress(app: &AppHandle, window_label: &str, stage: &str) {
    // Addressed to the window that started the import. Broadcasting made a
    // second window narrate progress for a paper it was not importing.
    let _ = app.emit_to(window_label, "paper-import-progress", stage);
}

#[tauri::command]
pub async fn search_literature(
    query: String, precise: Option<bool>, page: Option<u32>,
) -> Result<LiteraturePage, String> {
    let (precise, page) = (precise.unwrap_or(false), page.unwrap_or(0));
    run_blocking("The literature search task", move || literature::search(&query, precise, page))
        .await
}

/// Import one reference. Several can run at once (the Add papers sheet adds
/// a batch a few at a time), each under its own `request_id`, which
/// `cancel_reference_import` stops. `full_text` false adds the citation
/// alone: only its metadata is resolved, and nothing is downloaded.
#[tauri::command]
pub async fn import_reference(
    app: AppHandle, state: State<'_, AppState>, window: Window, input: String, request_id: String,
    full_text: Option<bool>,
) -> Result<ImportResult, String> {
    let root = current_root(&state, &window)?;
    let window_label = window.label().to_string();
    let key = (window_label.clone(), request_id);
    let cancel = Arc::new(AtomicBool::new(false));
    state
        .paper_imports
        .lock()
        .map_err(|_| "Paper import state is unavailable.".to_string())?
        .insert(key.clone(), Arc::clone(&cancel));
    let full_text =
        if full_text.unwrap_or(true) { papers::FullText::Save } else { papers::FullText::Skip };
    let result = run_blocking("The paper import task", move || {
        let progress = |stage: &str| emit_paper_progress(&app, &window_label, stage);
        papers::import_reference(
            &root,
            &input,
            papers::HistoryMode::Record,
            full_text,
            &progress,
            &cancel,
        )
    })
    .await;
    if let Ok(mut imports) = state.paper_imports.lock() {
        imports.remove(&key);
    }
    result
}

/// A PDF card's window label and probe id.
type ProbeKey = (String, String);

/// PDFs looked at and not yet added, by window and card id, oldest first.
/// A card carries only what it shows: the file's path stays in the host.
/// Capped, so cards the writer abandoned cannot pile up.
static LOCAL_PDF_PROBES: LazyLock<Mutex<Vec<(ProbeKey, papers::LocalPdfProbe)>>> =
    LazyLock::new(Mutex::default);
const LOCAL_PDF_PROBES_KEPT: usize = 64;

/// What a PDF's card shows, and the id that adds it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalPdfCard {
    probe_id: String,
    file_name: String,
    title: String,
    authors: String,
    year: String,
    /// How the record was found: `arxiv`, `doi`, `github`, `title` or `ownInfo`.
    found: &'static str,
    /// The identifier (`arxiv`, `doi`) or repository (`github`) behind it.
    found_value: Option<String>,
    /// Where the repository cites the paper: `CITATION.cff` or `README`.
    found_origin: Option<&'static str>,
    candidates: Vec<crate::models::ResolvedCitation>,
    existing_key: Option<String>,
    same_file: bool,
    scanned: bool,
    local_only: bool,
    lookup_error: Option<String>,
}

fn local_pdf_card(probe_id: String, probe: &papers::LocalPdfProbe) -> LocalPdfCard {
    let (found, found_value, found_origin) = match &probe.found {
        papers::LocalPdfFound::Arxiv(id) => ("arxiv", Some(id.clone()), None),
        papers::LocalPdfFound::Doi(doi) => ("doi", Some(doi.clone()), None),
        papers::LocalPdfFound::Github { repository, origin } => {
            ("github", Some(repository.clone()), Some(*origin))
        }
        papers::LocalPdfFound::Title => ("title", None, None),
        papers::LocalPdfFound::OwnInfo => ("ownInfo", None, None),
    };
    LocalPdfCard {
        probe_id,
        file_name: probe.file_name.clone(),
        title: lattice_core::title_math::title_symbols(&probe.title),
        authors: probe.authors.clone(),
        year: probe.year.clone(),
        found,
        found_value,
        found_origin,
        candidates: probe.candidates.clone(),
        existing_key: probe.existing_key.clone(),
        same_file: probe.same_file,
        scanned: probe.scanned,
        local_only: probe.local_only(),
        lookup_error: probe.lookup_error.clone(),
    }
}

/// Look at the PDF a pasted line, a picked file or a drop names, and say
/// which citation it would be added under. Nothing is written.
#[tauri::command]
pub async fn inspect_local_pdf(
    state: State<'_, AppState>, window: Window, input: String,
) -> Result<LocalPdfCard, String> {
    let root = current_root(&state, &window)?;
    let label = window.label().to_string();
    run_blocking("The PDF check", move || {
        let path = papers::local_pdf_path(&input).ok_or_else(|| "Not a PDF.".to_string())?;
        let probe = papers::inspect_local_pdf(&root, &path, &AtomicBool::new(false))?;
        let probe_id = uuid::Uuid::new_v4().to_string();
        let card = local_pdf_card(probe_id.clone(), &probe);
        let mut probes =
            LOCAL_PDF_PROBES.lock().map_err(|_| "PDF check state is unavailable.".to_string())?;
        probes.push(((label, probe_id), probe));
        if probes.len() > LOCAL_PDF_PROBES_KEPT {
            probes.remove(0);
        }
        Ok(card)
    })
    .await
}

/// Add the PDF `probe_id` looked at, under the record `candidate` names when
/// the title matched several. Stopped like an import, by `request_id`.
#[tauri::command]
pub async fn add_local_pdf(
    app: AppHandle, state: State<'_, AppState>, window: Window, probe_id: String,
    candidate: Option<usize>, request_id: String,
) -> Result<ImportResult, String> {
    let root = current_root(&state, &window)?;
    let window_label = window.label().to_string();
    let probe_key = (window_label.clone(), probe_id);
    let probe = LOCAL_PDF_PROBES
        .lock()
        .map_err(|_| "PDF check state is unavailable.".to_string())?
        .iter()
        .find(|(key, _)| *key == probe_key)
        // A card the host no longer holds (the app restarted, or the card
        // aged out) is checked again by adding it again.
        .map(|(_, probe)| probe.clone())
        .ok_or_else(|| "The PDF is no longer checked. Add it again.".to_string())?;
    let probe = match candidate {
        Some(at) => {
            let chosen = probe.candidates.get(at).cloned();
            chosen
                .map(|record| probe.choosing(&record))
                .ok_or_else(|| "Choose which record this paper is.".to_string())?
        }
        None => probe,
    };
    let key = (window_label.clone(), request_id);
    let cancel = Arc::new(AtomicBool::new(false));
    state
        .paper_imports
        .lock()
        .map_err(|_| "Paper import state is unavailable.".to_string())?
        .insert(key.clone(), Arc::clone(&cancel));
    let result = run_blocking("The PDF import task", move || {
        let progress = |stage: &str| emit_paper_progress(&app, &window_label, stage);
        papers::add_local_pdf(&root, &probe, papers::HistoryMode::Record, &progress, &cancel)
    })
    .await;
    if let Ok(mut imports) = state.paper_imports.lock() {
        imports.remove(&key);
    }
    // A failed or stopped add keeps its card checked, so Try again works.
    if result.as_ref().is_ok_and(|added| !added.cancelled) {
        if let Ok(mut probes) = LOCAL_PDF_PROBES.lock() {
            probes.retain(|(held, _)| *held != probe_key);
        }
    }
    result
}

/// Stop the import started under `request_id`; false when it already ended.
#[tauri::command]
pub fn cancel_reference_import(
    state: State<'_, AppState>, window: Window, request_id: String,
) -> Result<bool, String> {
    let imports =
        state.paper_imports.lock().map_err(|_| "Paper import state is unavailable.".to_string())?;
    let Some(cancel) = imports.get(&(window.label().to_string(), request_id)) else {
        return Ok(false);
    };
    cancel.store(true, Ordering::Release);
    Ok(true)
}

/// Run a full-text download that `cancel_paper_fetch` can stop under
/// `request_id`. A cancelled download kills its converter, writes nothing
/// into the library, and leaves the paper as it was.
async fn cancellable_fetch(
    state: &AppState, window: &Window, request_id: String, label: &'static str,
    fetch: impl FnOnce(&std::path::Path, &AtomicBool) -> Result<papers::FetchResult, String>
        + Send
        + 'static,
) -> Result<papers::FetchResult, String> {
    let root = current_root(state, window)?;
    let key = (window.label().to_string(), request_id);
    let cancel = Arc::new(AtomicBool::new(false));
    state
        .paper_fetches
        .lock()
        .map_err(|_| "Paper download state is unavailable.".to_string())?
        .insert(key.clone(), Arc::clone(&cancel));
    let result = run_blocking(label, move || fetch(&root, &cancel)).await;
    if let Ok(mut fetches) = state.paper_fetches.lock() {
        fetches.remove(&key);
    }
    result
}

#[tauri::command]
pub async fn fetch_paper(
    app: AppHandle, state: State<'_, AppState>, window: Window, arxiv_id: String,
    request_id: String,
) -> Result<papers::FetchResult, String> {
    let window_label = window.label().to_string();
    cancellable_fetch(&state, &window, request_id, "Paper fetch", move |root, cancel| {
        let progress = |stage: &str| emit_paper_progress(&app, &window_label, stage);
        papers::fetch_paper(root, &arxiv_id, &progress, cancel)
    })
    .await
}

/// Stop the download started under `request_id`; false when it already ended.
#[tauri::command]
pub fn cancel_paper_fetch(
    state: State<'_, AppState>, window: Window, request_id: String,
) -> Result<bool, String> {
    let fetches = state
        .paper_fetches
        .lock()
        .map_err(|_| "Paper download state is unavailable.".to_string())?;
    let Some(cancel) = fetches.get(&(window.label().to_string(), request_id)) else {
        return Ok(false);
    };
    cancel.store(true, Ordering::Release);
    Ok(true)
}

#[tauri::command]
pub async fn paper_pdf_preview_url(
    state: State<'_, AppState>, window: Window, url: String,
) -> Result<String, String> {
    current_root(&state, &window)?;
    paper_pdf_proxy::preview_url(&url).await
}

#[tauri::command]
pub async fn fetch_web_reference(
    state: State<'_, AppState>, window: Window, url: String, request_id: String,
) -> Result<papers::FetchResult, String> {
    cancellable_fetch(&state, &window, request_id, "Web reference fetch", move |root, cancel| {
        papers::fetch_web_reference(root, &url, cancel)
    })
    .await
}

#[tauri::command]
pub async fn list_papers(
    state: State<'_, AppState>, window: Window,
) -> Result<Vec<PaperSummary>, String> {
    in_project(&state, &window, "Paper scan", |root| {
        let listed = papers::list_papers(root)?;
        // Every import, download and removal ends in a listing: the search
        // after it should not wait for the index.
        papers::refresh_search_index(root);
        Ok(listed)
    })
    .await
}

/// The Papers whose full text an earlier converter wrote formulas twice into,
/// not yet tried without being asked.
#[tauri::command]
pub async fn papers_awaiting_formula_repair(
    state: State<'_, AppState>, window: Window, project_root: String,
) -> Result<Vec<String>, String> {
    let _lease = state.lease(&project_root, Lease::Shared).await;
    let root = pinned_root(&state, &window, &project_root, "the file could be written")?;
    run_blocking("Formula repair scan", move || Ok(papers::papers_awaiting_formula_repair(&root)))
        .await
}

/// Put one untouched Paper's doubled formulas right; false when it is left alone.
#[tauri::command]
pub async fn repair_paper_formulas_unasked(
    state: State<'_, AppState>, window: Window, arxiv_id: String, project_root: String,
) -> Result<bool, String> {
    let _lease = state.lease(&project_root, Lease::Shared).await;
    let root = pinned_root(&state, &window, &project_root, "the file could be written")?;
    run_blocking("Formula repair", move || papers::repair_formulas_unasked(&root, &arxiv_id)).await
}

/// Whether the Paper's menu offers to fix its formulas.
#[tauri::command]
pub async fn can_fix_paper_formulas(
    state: State<'_, AppState>, window: Window, arxiv_id: String,
) -> Result<bool, String> {
    in_project(&state, &window, "Formula check", move |root| {
        Ok(papers::can_fix_formulas(root, &arxiv_id))
    })
    .await
}

/// The repair the writer asked for: the old text is kept beside the new, the
/// stored annotations move with it, and the returned anchors say where to.
#[tauri::command]
pub async fn fix_paper_formulas(
    state: State<'_, AppState>, window: Window, arxiv_id: String, project_root: String,
) -> Result<Vec<FormulaAnchor>, String> {
    let _lease = state.lease(&project_root, Lease::Shared).await;
    let root = pinned_root(&state, &window, &project_root, "the file could be written")?;
    run_blocking("Formula repair", move || papers::fix_formulas(&root, &arxiv_id)).await
}

/// The downloaded references of the project's other `.bib` files, for their
/// reference lists; the library (`list_papers`) does not list them.
#[tauri::command]
pub async fn list_bibliography_downloads(
    state: State<'_, AppState>, window: Window,
) -> Result<Vec<PaperSummary>, String> {
    in_project(&state, &window, "Bibliography download scan", papers::list_bibliography_downloads)
        .await
}

/// The Papers panel's background recheck of what `list_papers` returned with
/// cached citation health: DOI → health, for the rows to merge in.
#[tauri::command]
pub async fn refresh_citation_health(
    state: State<'_, AppState>, window: Window,
) -> Result<BTreeMap<String, CitationHealth>, String> {
    in_project(&state, &window, "Citation health check", papers::refresh_citation_health).await
}

/// The Papers panel's search: matching papers by relevance, with their lines.
#[tauri::command]
pub async fn search_paper_library(
    state: State<'_, AppState>, window: Window, query: String,
) -> Result<Vec<PaperTextMatch>, String> {
    let root = current_root(&state, &window)?;
    run_blocking("Paper library search", move || papers::search_library_text(&root, &query)).await
}

#[tauri::command]
pub async fn read_paper(
    state: State<'_, AppState>, window: Window, arxiv_id: String,
) -> Result<String, String> {
    in_project(&state, &window, "Paper read", move |root| papers::read_paper(root, &arxiv_id)).await
}

#[tauri::command]
pub async fn read_paper_blog_local(
    state: State<'_, AppState>, window: Window, arxiv_id: String,
) -> Result<Option<String>, String> {
    let root = current_root(&state, &window)?;
    run_blocking("Paper overview read", move || papers::read_paper_blog_local(&root, &arxiv_id))
        .await
}

/// The writer's Zotero library, its collections and its items, read from a
/// copy of its database (zotero.rs); `data_dir` is a folder the writer chose.
#[tauri::command]
pub async fn zotero_library(data_dir: Option<String>) -> Result<ZoteroLibrary, String> {
    run_blocking("Zotero library", move || zotero::library(data_dir.as_deref())).await
}

/// The annotations on the PDFs of the Zotero items `items` (by item key), read
/// from one fresh copy of the database; `data_dir` as for `zotero_library`.
#[tauri::command]
pub async fn zotero_annotations(
    data_dir: Option<String>, items: Vec<String>,
) -> Result<HashMap<String, Vec<ZoteroAnnotation>>, String> {
    run_blocking("Zotero annotations", move || zotero::annotations(data_dir.as_deref(), &items))
        .await
}

/// Open a note's link into Zotero's PDF reader (`zotero://open-pdf/…`). The
/// WebView's opener stays limited to web and mail links; this opens only the
/// one zotero:// shape a note's annotation writes (zotero.rs).
#[tauri::command]
pub async fn open_zotero_link(app: AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;

    if !zotero::is_annotation_link(&url) {
        return Err("This is not a link into Zotero's PDF reader.".to_string());
    }
    crate::browser_host::require_desktop()?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|error| format!("Lattice couldn't open Zotero: {error}"))
}

/// Make the Zotero attachment `attachment`'s PDF the text of the citation
/// `citation_key`. Only a PDF an earlier read found is attached, so the
/// frontend never names a path on disk.
#[tauri::command]
pub async fn attach_zotero_pdf(
    state: State<'_, AppState>, window: Window, citation_key: String, attachment: String,
) -> Result<papers::FetchResult, String> {
    in_project(&state, &window, "Zotero PDF", move |root| {
        let path = zotero::attachment_path(&attachment)?;
        papers::attach_pdf_file(root, &citation_key, &path)
    })
    .await
}
