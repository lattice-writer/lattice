//! Add papers (`add-papers-sheet.tsx`): one sheet for adding many at once.
//! Paste anything (DOIs, arXiv ids, links, titles or BibTeX, one per line or
//! a whole .bib) and each reference becomes a card, looked up as it lands
//! (`project::resolve_citation_query`, three at a time). What the library
//! already holds is set aside, a title that matches more than one record
//! waits for a choice, and nothing is written until the writer adds; then
//! the Papers panel imports them four at a time (`batch.rs`) and the sheet can
//! close while the writer keeps writing. It reads the box once typing
//! pauses (450 ms), so a half-typed DOI is not looked up letter by letter,
//! and a paste at once, since a paste is whole. ⌘/Ctrl+Enter in the box
//! adds; opened with references already addable (a list pasted into the
//! Papers box), Add takes the keyboard, so Enter adds them all.

use lattice_i18n::t;
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, Subscription,
    Task, Window,
};
use gpui_kit::component::input::{InputEvent, TextareaState};
use lattice_core::{
    models::ResolvedCitation,
    papers::{LocalPdfProbe, PaperSummary},
};

use super::{
    PapersPanel,
    batch::BatchRequest,
    model::{self, PastedReference, ReferenceKind},
};

mod pdf;
pub use pdf::is_pdf;
pub(super) mod facts;
pub(super) mod facts_view;
mod outcome;
mod tools;
mod view;

/// What a paste looks like: one of each kind the box reads. Identifiers and
/// BibTeX read the same in every locale, and so does a cited title.
const PASTE_EXAMPLE: &str = "10.1038/s41586-021-03819-2\narXiv:1706.03762\nhttps://aclanthology.org/…\nAttention is all you need\n@article{…}";
/// Lookups run a few at a time: a pasted .bib of titles must not fire a
/// hundred requests at once.
const LOOKUPS_AT_ONCE: usize = 3;
const SETTLE: Duration = Duration::from_millis(450);

pub enum AddPapersEvent {
    /// Enter a reference by hand, in its own sheet.
    EnterManually,
    /// Link a reference manager's `.bib`, in its own sheet.
    LinkLibrary,
    /// Edit bibliography entry, on a paper a row sends the writer to edit.
    EditEntry(Box<PaperSummary>),
    Dismiss,
}

enum Lookup {
    Done(Box<ResolvedCitation>),
    /// A PDF file looked at (`lattice_core::papers::inspect_local_pdf`).
    Pdf(Box<LocalPdfProbe>),
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowState {
    Resolving,
    New,
    Duplicate,
    Choose,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    All,
    New,
    Duplicate,
    Choose,
}

impl Tab {
    pub fn label(self) -> &'static str {
        match self {
            Tab::All => t!("All"),
            Tab::New => t!("New"),
            Tab::Duplicate => t!("Already in Papers"),
            Tab::Choose => t!("Several matches"),
        }
    }

    fn keeps(self, state: RowState) -> bool {
        match self {
            Tab::All => true,
            Tab::New => state == RowState::New,
            Tab::Duplicate => state == RowState::Duplicate,
            Tab::Choose => state == RowState::Choose,
        }
    }
}

/// What identifies a pasted line before its lookup; a link by its address too.
fn identity_of(reference: &PastedReference) -> model::WorkIdentity {
    let mut identity = model::identity_of_input(&reference.input);
    if reference.kind == ReferenceKind::Url {
        identity.urls.push(reference.input.clone());
    }
    identity
}

/// A reference's card: what it is, what happens to it, and what the import
/// is given once the writer adds.
#[derive(Clone)]
pub struct Row {
    pub reference: PastedReference,
    pub state: RowState,
    pub title: String,
    pub byline: String,
    /// The citation key of the paper already in the library.
    pub existing_key: Option<String>,
    pub candidates: Vec<ResolvedCitation>,
    pub import_input: Option<String>,
    pub error: Option<String>,
    /// A PDF file's lookup with the record chosen, which adding is given.
    pub pdf: Option<LocalPdfProbe>,
    /// The title, author or year the record it would add leaves out.
    pub missing: Vec<String>,
}

impl Row {
    /// What the import is given when the writer adds now: a new reference's
    /// input, or an identifier still being looked up, which its import
    /// resolves anyway; a title waits, as it may need a choice.
    pub fn addable(&self) -> Option<String> {
        match self.state {
            RowState::New => self.import_input.clone(),
            RowState::Resolving
                if !matches!(
                    self.reference.kind,
                    ReferenceKind::Title | ReferenceKind::Pdf
                ) =>
            {
                Some(self.reference.input.clone())
            }
            _ => None,
        }
    }
}

pub struct AddPapers {
    papers: Entity<PapersPanel>,
    text: Entity<TextareaState>,
    /// The box as it was when typing last paused.
    settled: String,
    references: Vec<PastedReference>,
    lookups: HashMap<String, Lookup>,
    pending: HashSet<String>,
    /// The record the writer chose for a title that matched several, by row.
    chosen: HashMap<String, usize>,
    /// The entry of each row that has one, and the writer's picks there.
    compared: HashMap<String, facts::Compared>,
    /// The rows an import already compared, by row: the paper's citation key
    /// and what its page said.
    known: HashMap<String, (String, facts::Page)>,
    /// The rows Papers held when Add was pressed, which stay listed.
    held: HashSet<String>,
    /// The row whose candidates are open, and the one highlighted there.
    pub(super) choosing: Option<(String, usize)>,
    pub(super) tab: Tab,
    /// The Zotero library, browsed in place of the paste box.
    pub(super) zotero: Option<Entity<super::zotero::ZoteroBrowser>>,
    focus: FocusHandle,
    /// The Add button's, which holds the keyboard when the sheet opens with
    /// references already addable.
    pub(super) add_focus: FocusHandle,
    /// The open candidates', whose arrows choose a record and Enter uses it.
    pub(super) candidates_focus: FocusHandle,
    /// A paste landed in the box: its `Change` is read at once, without
    /// the pause.
    pub(super) pasted: bool,
    _settle: Option<Task<()>>,
    _lookups: HashMap<String, Task<()>>,
    _reading: HashMap<String, Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<AddPapersEvent> for AddPapers {}

impl AddPapers {
    pub fn new(
        papers: Entity<PapersPanel>,
        seed: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(PASTE_EXAMPLE)
                .default_value(seed.clone())
        });
        let typed = cx.subscribe_in(&text, window, |this, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.typed(cx);
            }
        });
        let refresh = cx.observe(&papers, |this, _, cx| {
            this.look_up(cx);
            this.read_entries(cx);
            cx.notify();
        });
        let mut this = Self {
            papers,
            text,
            settled: String::new(),
            references: Vec::new(),
            lookups: HashMap::new(),
            pending: HashSet::new(),
            chosen: HashMap::new(),
            compared: HashMap::new(),
            known: HashMap::new(),
            held: HashSet::new(),
            choosing: None,
            tab: Tab::default(),
            zotero: None,
            focus: cx.focus_handle(),
            add_focus: cx.focus_handle(),
            candidates_focus: cx.focus_handle().tab_stop(true),
            pasted: false,
            _settle: None,
            _lookups: HashMap::new(),
            _reading: HashMap::new(),
            _subscriptions: vec![typed, refresh],
        };
        this.settle(seed, cx);
        this
    }

    /// Give the keyboard to what the sheet opens on: Add when what it was
    /// seeded with is addable already, so Enter adds the lot, else the box
    /// (React's `focusAdd`, decided once, as the sheet opens).
    pub fn focus_on_open(&self, window: &mut Window, cx: &mut App) {
        if self.rows(cx).iter().any(|row| row.addable().is_some()) {
            window.focus(&self.add_focus, cx);
        } else {
            self.text.update(cx, |text, cx| text.focus(window, cx));
        }
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        let text = self.text.read(cx).value().to_string();
        if std::mem::take(&mut self.pasted) {
            self._settle = None;
            self.settle(text, cx);
            return;
        }
        self._settle = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            this.update(cx, |this, cx| this.settle(text, cx)).ok();
        }));
    }

    fn settle(&mut self, text: String, cx: &mut Context<Self>) {
        if text == self.settled && !self.references.is_empty() {
            return;
        }
        self.references = model::parse_pasted_references(&text);
        self.settled = text;
        self.look_up(cx);
        self.read_entries(cx);
        cx.notify();
    }

    /// Look up what still needs it, a few at a time; each answer starts the
    /// next.
    fn look_up(&mut self, cx: &mut Context<Self>) {
        let waiting: Vec<PastedReference> = self
            .rows(cx)
            .into_iter()
            .filter(|row| {
                // A link Papers holds is looked up too, to compare its page.
                let compare = row.state == RowState::Duplicate
                    && row.reference.kind == ReferenceKind::Url
                    && !self.lookups.contains_key(&row.reference.id)
                    && !self.known.contains_key(&row.reference.id);
                (row.state == RowState::Resolving || compare)
                    && !self.pending.contains(&row.reference.id)
            })
            .map(|row| row.reference)
            .collect();
        let room = LOOKUPS_AT_ONCE.saturating_sub(self.pending.len());
        for reference in waiting.into_iter().take(room) {
            self.pending.insert(reference.id.clone());
            let input = reference.input.clone();
            let root = self.papers.read(cx).root.clone();
            let lookup = cx.background_spawn(async move {
                if let Some(path) = lattice_core::papers::local_pdf_path(&input) {
                    let Some(root) = root else {
                        return Err("Open a project first.".to_string());
                    };
                    return lattice_core::papers::inspect_local_pdf(
                        &root,
                        &path,
                        &std::sync::atomic::AtomicBool::new(false),
                    )
                    .map(|probe| Lookup::Pdf(Box::new(probe)));
                }
                lattice_core::project::resolve_citation_query(&input)
                    .map(|resolved| Lookup::Done(Box::new(resolved)))
            });
            let id = reference.id.clone();
            let task = cx.spawn(async move |this, cx| {
                let found = lookup.await;
                this.update(cx, |this, cx| {
                    this.pending.remove(&id);
                    this._lookups.remove(&id);
                    this.lookups.insert(
                        id,
                        match found {
                            Ok(lookup) => lookup,
                            Err(error) => Lookup::Failed(error),
                        },
                    );
                    this.look_up(cx);
                    this.read_entries(cx);
                    cx.notify();
                })
                .ok();
            });
            self._lookups.insert(reference.id.clone(), task);
        }
    }

    fn library<'a>(&self, cx: &'a App) -> &'a [PaperSummary] {
        &self.papers.read(cx).papers
    }

    /// The record a link's lookup answered, to compare its entry with.
    fn page_of_lookup(&self, id: &str, kind: ReferenceKind) -> Option<facts::Page> {
        if let Some((_, page)) = self.known.get(id) {
            return Some(page.clone());
        }
        match self.lookups.get(id) {
            Some(Lookup::Done(resolved))
                if kind == ReferenceKind::Url && !resolved.bibtex.trim().is_empty() =>
            {
                Some((resolved.bibtex.clone(), resolved.evidence.clone()))
            }
            _ => None,
        }
    }

    /// Every reference's card, from what the box holds, what the lookups
    /// answered and what the library already has.
    pub(super) fn rows(&self, cx: &App) -> Vec<Row> {
        let library = self.library(cx);
        self.references
            .iter()
            .map(|reference| {
                let from_library = |paper: &PaperSummary| Row {
                    reference: reference.clone(),
                    state: RowState::Duplicate,
                    title: paper.title.clone(),
                    byline: model::byline_of([
                        model::short_authors(paper).as_deref().unwrap_or(""),
                        paper.year.as_deref().unwrap_or(""),
                    ]),
                    existing_key: paper.citation_key.clone(),
                    candidates: Vec::new(),
                    import_input: None,
                    error: None,
                    pdf: None,
                    missing: Vec::new(),
                };
                let row = |state, title: String, byline: String| Row {
                    reference: reference.clone(),
                    state,
                    title,
                    byline,
                    existing_key: None,
                    candidates: Vec::new(),
                    import_input: None,
                    error: None,
                    pdf: None,
                    missing: Vec::new(),
                };
                if let Some((key, _)) = self.known.get(&reference.id)
                    && let Some(paper) = library
                        .iter()
                        .find(|paper| paper.citation_key.as_deref() == Some(key.as_str()))
                {
                    return from_library(paper);
                }
                if let Some(record) = &reference.record {
                    if let Some(existing) = model::find_in_library(library, &record.identity) {
                        return from_library(existing);
                    }
                    return Row {
                        import_input: Some(reference.input.clone()),
                        ..row(RowState::New, record.title.clone(), record.byline.clone())
                    };
                }
                // An identifier the library already holds needs no lookup.
                if !matches!(reference.kind, ReferenceKind::Title | ReferenceKind::Pdf)
                    && let Some(known) = model::find_in_library(library, &identity_of(reference))
                {
                    return from_library(known);
                }
                match self.lookups.get(&reference.id) {
                    None => row(
                        RowState::Resolving,
                        reference.label.clone(),
                        t!("Looking up…").into(),
                    ),
                    Some(Lookup::Pdf(probe)) => self.pdf_row(reference, probe, library),
                    // Citation services know few PDF addresses; the import
                    // reads the paper from the file itself.
                    Some(Lookup::Failed(_))
                        if reference.kind == ReferenceKind::Url
                            && model::names_pdf(&reference.input) =>
                    {
                        Row {
                            import_input: Some(reference.input.clone()),
                            ..row(
                                RowState::New,
                                reference.label.clone(),
                                t!("Read from the PDF when added").into(),
                            )
                        }
                    }
                    Some(Lookup::Failed(error)) => Row {
                        error: Some(error.clone()),
                        ..row(
                            RowState::Failed,
                            reference.label.clone(),
                            t!("Couldn't find this one").into(),
                        )
                    },
                    Some(Lookup::Done(resolved)) => {
                        let candidates = resolved.candidates.clone();
                        let pick = self
                            .chosen
                            .get(&reference.id)
                            .and_then(|at| candidates.get(*at));
                        if !candidates.is_empty() && pick.is_none() {
                            let byline = if candidates.len() == 1 {
                                t!("One record matches").to_string()
                            } else {
                                t!("{0} records match", candidates.len())
                            };
                            return Row {
                                candidates,
                                ..row(RowState::Choose, reference.label.clone(), byline)
                            };
                        }
                        let chosen = pick.unwrap_or(resolved);
                        let mut record = model::record_of_resolved(chosen);
                        // The page's own address may differ from the one pasted.
                        record.identity.urls = identity_of(reference).urls;
                        if !record.identity.urls.is_empty() {
                            record.identity.urls.push(chosen.url.clone());
                        }
                        if let Some(existing) = model::find_in_library(library, &record.identity) {
                            return from_library(existing);
                        }
                        // An identifier imports as itself, so the pipeline
                        // can still fetch its full text; a title imports as
                        // the record it resolved to, never as a second search
                        // that could land on another work.
                        let import_input =
                            if reference.kind == ReferenceKind::Title || pick.is_some() {
                                chosen.bibtex.clone()
                            } else {
                                reference.input.clone()
                            };
                        let title = if record.title.is_empty() {
                            reference.label.clone()
                        } else {
                            record.title.clone()
                        };
                        let missing = if facts::in_scope(reference.kind, &reference.id) {
                            facts::missing_of_lookup(chosen)
                        } else {
                            Vec::new()
                        };
                        Row {
                            candidates,
                            import_input: Some(import_input),
                            missing,
                            ..row(RowState::New, title, record.byline)
                        }
                    }
                }
            })
            .collect()
    }

    /// A link an import found Papers already held, listed with the two
    /// values side by side: what the import read of the page, so the row
    /// says what its notice said.
    pub(crate) fn compare(
        &mut self,
        url: &str,
        key: String,
        page: facts::Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.zotero = None;
        self.tab = Tab::All;
        let mut text = self.text.read(cx).value().trim_end().to_string();
        if !text.lines().any(|line| line.trim() == url) {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(url);
        }
        if let Some(reference) = model::parse_pasted_references(&text)
            .into_iter()
            .find(|reference| reference.input == url)
        {
            // Listed even while a batch has the sheet.
            self.held.insert(reference.id.clone());
            // Read again, unless a write of it is under way.
            if !self.compared.get(&reference.id).is_some_and(|it| it.busy) {
                self.compared.remove(&reference.id);
            }
            self.known.insert(reference.id, (key, page));
        }
        self._settle = None;
        self.text
            .update(cx, |state, cx| state.set_value(text.clone(), window, cx));
        self.settle(text, cx);
        self.read_entries(cx);
        cx.notify();
    }

    pub(super) fn shown(&self, rows: &[Row]) -> Vec<Row> {
        rows.iter()
            .filter(|row| self.tab.keeps(row.state))
            .cloned()
            .collect()
    }

    pub(super) fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
    }

    pub(super) fn open_candidates(&mut self, id: &str, cx: &mut Context<Self>) {
        self.choosing = match &self.choosing {
            Some((open, _)) if open == id => None,
            _ => Some((id.to_string(), self.chosen.get(id).copied().unwrap_or(0))),
        };
        cx.notify();
    }

    pub(super) fn highlight_candidate(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some((_, at)) = &mut self.choosing {
            *at = index;
            cx.notify();
        }
    }

    /// The open candidates' arrows and Enter (a radio group's).
    pub(super) fn candidates_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, at)) = &mut self.choosing else {
            return;
        };
        if count == 0 || event.keystroke.modifiers.modified() {
            return;
        }
        match event.keystroke.key.as_str() {
            "down" | "right" => *at = (*at + 1) % count,
            "up" | "left" => *at = (*at + count - 1) % count,
            "enter" => {
                self.use_candidate(cx);
                window.focus(&self.add_focus, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn use_candidate(&mut self, cx: &mut Context<Self>) {
        if let Some((id, index)) = self.choosing.take() {
            self.chosen.insert(id, index);
        }
        cx.notify();
    }

    /// Add every new reference, as a batch the Papers panel imports
    /// (`run_batch` starts nothing while another import holds the pipeline).
    pub(crate) fn add(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let held = rows
            .iter()
            .filter(|row| {
                row.state == RowState::Duplicate
                    && facts::in_scope(row.reference.kind, &row.reference.id)
            })
            .map(|row| row.reference.id.clone())
            .collect();
        let requests: Vec<BatchRequest> = rows
            .into_iter()
            .filter_map(|row| {
                Some(BatchRequest {
                    input: row.addable()?,
                    id: row.reference.id.clone(),
                    label: row.title,
                    kind: row.reference.kind,
                    // A row added without a record has only a note about its
                    // lookup, "Looking up…" or what the import will do, which
                    // would stay beside its progress and result (`listed`).
                    byline: if row.state == RowState::Resolving
                        || matches!(self.lookups.get(&row.reference.id), Some(Lookup::Failed(_)))
                    {
                        String::new()
                    } else {
                        row.byline
                    },
                    zotero: None,
                    pdf: row.pdf,
                })
            })
            .collect();
        if self
            .papers
            .update(cx, |papers, cx| papers.run_batch(requests, cx))
        {
            self.held = held;
        }
    }

    /// Look a failed reference up again (the Not found row's Try again).
    pub(super) fn retry_lookup(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.lookups.remove(id).is_some() {
            self.look_up(cx);
            cx.notify();
        }
    }

    /// Copy the `\cite` command a manuscript needs for `key`.
    pub(super) fn copy_cite(&self, key: &str, cx: &mut Context<Self>) {
        let command = format!("\\cite{{{key}}}");
        lattice_ui::copy_flash::mark(command.clone(), cx);
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(command));
    }

    /// The Zotero library, in place of the paste box; its ticked papers go
    /// to the same queue, each with its PDF and annotations.
    pub fn open_zotero(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use super::zotero::{ZoteroBrowser, ZoteroBrowserEvent};
        let papers = self.papers.clone();
        let browser = cx.new(|cx| ZoteroBrowser::new(papers, window, cx));
        let previous = window.focused(cx);
        let focus = browser.read(cx).focus.clone();
        window.focus(&focus, cx);
        let events = cx.subscribe_in(&browser, window, move |this, _, event, window, cx| {
            match event {
                ZoteroBrowserEvent::Add {
                    papers,
                    library,
                    data_dir,
                } => {
                    let requests: Vec<BatchRequest> = papers
                        .iter()
                        .map(|paper| {
                            let item = &library.items[paper.item];
                            BatchRequest {
                                id: format!("zotero:{}", paper.citation_key),
                                input: item.bibtex.clone(),
                                label: paper.title.clone(),
                                kind: ReferenceKind::Bibtex,
                                byline: paper.byline.clone(),
                                zotero: Some(super::batch::ZoteroExtras {
                                    pdf: paper.pdf.clone(),
                                    existing: paper
                                        .existing
                                        .as_ref()
                                        .and_then(|existing| existing.citation_key.clone()),
                                    annotations: (paper.annotations > 0).then(|| item.key.clone()),
                                    data_dir: data_dir.clone(),
                                }),
                                pdf: None,
                            }
                        })
                        .collect();
                    // An import that started since the browser drew keeps
                    // the ticked papers in it.
                    if this
                        .papers
                        .update(cx, |papers, cx| papers.run_batch(requests, cx))
                    {
                        this.zotero = None;
                    } else if this.papers.read(cx).batch_busy() {
                        // A draft's refusal has already said why.
                        crate::notices::info(
                            t!("Add papers"),
                            t!("Another import is running. Your selection is kept; add it once that finishes."),
                            cx,
                        );
                    }
                }
                ZoteroBrowserEvent::Back => this.zotero = None,
            }
            if this.zotero.is_none()
                && let Some(previous) = &previous
            {
                window.focus(previous, cx);
            }
            cx.notify();
        });
        self._subscriptions.push(events);
        self.zotero = Some(browser);
        cx.notify();
    }

    /// The Zotero browser, while it stands in place of the paste box.
    pub fn zotero(&self) -> Option<&Entity<super::zotero::ZoteroBrowser>> {
        self.zotero.as_ref()
    }

    pub(super) fn stop(&mut self, cx: &mut Context<Self>) {
        self.papers.update(cx, |papers, cx| papers.stop_batch(cx));
    }

    pub(super) fn close(&mut self, cx: &mut Context<Self>) {
        if self.is_writing() {
            return;
        }
        self.papers.update(cx, |papers, cx| papers.clear_batch(cx));
        cx.emit(AddPapersEvent::Dismiss);
    }

    /// Whether closing would lose what was pasted.
    pub(super) fn dirty(&self, cx: &App) -> bool {
        let ticked = self
            .zotero
            .as_ref()
            .is_some_and(|zotero| zotero.read(cx).ticked_count(cx) > 0);
        (!self.text.read(cx).value().trim().is_empty() || ticked)
            && self.papers.read(cx).batch.items.is_empty()
    }

    /// The cards' titles and states, for a scenario.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn row_states(&self, cx: &App) -> Vec<(String, RowState)> {
        self.rows(cx)
            .into_iter()
            .map(|row| (row.title, row.state))
            .collect()
    }

    /// What the paste box holds, for a scenario.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn pasted_text(&self, cx: &App) -> String {
        self.text.read(cx).value().to_string()
    }

    /// Close without adding, as Cancel does, for a scenario.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn cancel(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.close(cx);
    }

    /// Paste `text` as a writer would, read at once, for a scenario.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn paste(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.text.update(cx, |state, cx| {
            state.set_value(text.to_string(), window, cx)
        });
        self.settle(text.to_string(), cx);
    }
}

impl Focusable for AddPapers {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
