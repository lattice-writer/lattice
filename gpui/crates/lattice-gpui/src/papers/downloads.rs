//! What a click or Enter fetches (`use-paper-actions.ts`,
//! `use-reference-import.ts`): a paper with text opens; one known only by
//! its arXiv id or cited page downloads first, the box saying which stage
//! it is on with Cancel; an identifier the library does not hold is
//! imported, the pending row naming its stages. Cancel forgets the request
//! at once, so whatever the backend answers later is ignored, and a download
//! opens its paper only while it is still the writer's latest navigation.

mod notice;

pub(crate) use notice::Notices;
pub(super) use notice::text_gap_sentence;
use notice::{compare_action, import_notice, refused_notice};

use crate::leave::of_kind;
use crate::leave::{permit_new_or_say, permit_or_say};
use lattice_editor::write::{disk, within};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use futures::{StreamExt as _, channel::mpsc};
use gpui::{App, AppContext as _, Context, Window};
use lattice_core::papers::{self as core_papers, HistoryMode, PaperSummary};
use lattice_i18n::t;

use super::{
    FETCHED_LINGER, FetchState, Importing, PapersEvent, PapersPanel,
    add_sheet::facts,
    model,
    model::{LineHit, RecentImport, ReferenceKind, paper_key},
};
use crate::notices;

impl PapersPanel {
    /// PDFs dropped from Finder on the panel go to Add papers, one card
    /// each, where the writer sees what was found before anything is added.
    pub(crate) fn drop_pdfs(&mut self, paths: &[std::path::PathBuf], cx: &mut Context<Self>) {
        let lines: Vec<String> = paths
            .iter()
            .filter(|path| super::add_sheet::is_pdf(path))
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        if lines.is_empty() {
            crate::notices::error(t!("Only PDF files can be added"), "", cx);
            return;
        }
        cx.emit(super::PapersEvent::AddPapers(lines.join("\n")));
    }

    /// The paper the library already holds for an id typed in the box.
    pub(crate) fn duplicate(&self, cx: &App) -> Option<&PaperSummary> {
        let query = self.query(cx);
        match model::reference_kind(&query) {
            Some(ReferenceKind::Arxiv | ReferenceKind::Doi) => {
                model::find_in_library(&self.papers, &model::identity_of_input(&query))
            }
            _ => None,
        }
    }

    /// Enter: add an identifier the library does not hold, open the one it
    /// does; a title only searches, so Enter runs the full-text pass now.
    pub(super) fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.fetching.busy() {
            return;
        }
        match model::reference_kind(&self.query(cx)) {
            Some(ReferenceKind::Title) | None => self.search_now(cx),
            Some(_) => self.add(window, cx),
        }
    }

    /// The add row's action: open (or download) the paper the library
    /// holds, else import what the box holds.
    pub(crate) fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(duplicate) = self.duplicate(cx).cloned() {
            self.activate(&duplicate, None, window, cx);
            return;
        }
        let query = self.query(cx).trim().to_string();
        if query.is_empty() || self.importing.is_some() || self.batch.running {
            return;
        }
        // A PDF file is looked at first, in Add papers, whose card says
        // what its record will be before anything is written.
        if model::reference_kind(&query) == Some(ReferenceKind::Pdf) {
            cx.emit(super::PapersEvent::AddPapers(query));
            return;
        }
        // A title is looked up first: one record imports as it was found,
        // never a second search that could pick another work; several, or
        // one with no entry, go to Add reference for review.
        let review = model::reference_kind(&query) == Some(ReferenceKind::Title);
        // Each add from the box starts a fresh "Just added" set
        // (`startBatch`); Discover literature's adds leave it be.
        self.just_added.clear();
        self.just_lacking = None;
        self.import(query.clone(), query, review, Notices::Problems, cx);
    }

    /// Import `input` for Discover literature's Add, saying what came of it
    /// in a notice rather than as a "Just added" row; the import's ticket,
    /// whose outcome `import_outcome` reports, or none when another import
    /// holds the pipeline.
    pub(crate) fn import_id(&mut self, input: String, cx: &mut Context<Self>) -> Option<u64> {
        if self.importing.is_some() || self.batch.running {
            return None;
        }
        self.import(input.clone(), input, false, Notices::All, cx);
        self.importing.as_ref().map(|importing| importing.ticket)
    }

    /// Whether the import `ticket` added its paper (it came back with a
    /// citation key); none while it runs, or for another import.
    pub(crate) fn import_outcome(&self, ticket: u64) -> Option<bool> {
        self.last_import
            .filter(|(landed, _)| *landed == ticket)
            .map(|(_, added)| added)
    }

    /// Import an entry Add reference saved from a title the box looked up,
    /// its pending row named by `label` (`importReference` with its
    /// `label`); false when another import holds the pipeline.
    pub(crate) fn import_entry(
        &mut self,
        bibtex: String,
        label: String,
        cite: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.importing.is_some() || self.batch.running {
            return false;
        }
        self.import(bibtex, label, false, Notices::Problems, cx);
        self.cite_ticket = self
            .importing
            .as_ref()
            .filter(|_| cite)
            .map(|importing| importing.ticket);
        self.importing.is_some()
    }

    fn import(
        &mut self,
        query: String,
        label: String,
        review: bool,
        notices: Notices,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let project = root.clone();
        let Some(permit) = permit_or_say(&root, move |file| of_kind(file, &project, &["bib"]), cx)
        else {
            return;
        };
        self.import_tickets += 1;
        let ticket = self.import_tickets;
        let cancel = Arc::new(AtomicBool::new(false));
        let (stages, mut stage_events) = mpsc::unbounded::<String>();
        let job_cancel = cancel.clone();
        let input = query.clone();
        let import_root = root.clone();
        // Whether to save the full text too, as the writer last chose.
        let full_text = crate::settings::paper_full_text(cx);
        let job = cx.background_spawn(async move {
            let progress = |stage: &str| {
                stages.unbounded_send(stage.to_string()).ok();
            };
            let input = if review {
                progress("resolving");
                let resolved = lattice_core::project::resolve_citation_query(&input)?;
                if !resolved.candidates.is_empty() || resolved.bibtex.trim().is_empty() {
                    return Ok(Err(Box::new(resolved)));
                }
                resolved.bibtex
            } else {
                input
            };
            Ok(Ok(disk::import_reference_with_held(
                &permit,
                &root,
                &input,
                HistoryMode::Record,
                full_text,
                &progress,
                &job_cancel,
            )))
        });
        let task = cx.spawn(async move |this, cx| {
            let mut job = std::pin::pin!(job);
            let result = loop {
                match futures::future::select(job.as_mut(), stage_events.next()).await {
                    futures::future::Either::Left((result, _)) => break result,
                    futures::future::Either::Right((Some(stage), _)) => {
                        this.update(cx, |this, cx| {
                            if let Some(importing) = &mut this.importing {
                                if stage == "fulltext" {
                                    importing.full_text = core_papers::FullText::Save;
                                }
                                model::next_stage(
                                    &mut importing.stage,
                                    &mut importing.started,
                                    &mut importing.from,
                                    stage,
                                );
                                cx.notify();
                            }
                        })
                        .ok();
                    }
                    futures::future::Either::Right((None, _)) => break job.await,
                }
            };
            this.update(cx, |this, cx| match result {
                Ok(Err(resolved)) => this.review(query, resolved, cx),
                Ok(Ok((result, held))) => {
                    this.imported(query, import_root, result, held, notices, cx)
                }
                Err(error) => this.imported(query, import_root, Err(error), None, notices, cx),
            })
            .ok();
        });
        self.importing = Some(Importing {
            label,
            ticket,
            stage: None,
            full_text,
            started: Instant::now(),
            from: 0.,
            cancel,
            _task: task,
        });
        cx.notify();
    }

    /// The title's lookup found several works, or one without an entry:
    /// Add reference shows them, the title in its lookup, unless the writer
    /// cancelled.
    fn review(
        &mut self,
        query: String,
        resolved: Box<lattice_core::models::ResolvedCitation>,
        cx: &mut Context<Self>,
    ) {
        let importing = self.importing.take();
        self.last_import = importing
            .as_ref()
            .map(|importing| (importing.ticket, false));
        let cancelled = importing.is_some_and(|importing| importing.cancel.load(Ordering::Acquire));
        if !cancelled {
            cx.emit(PapersEvent::Review { query, resolved });
        }
        cx.notify();
    }

    fn imported(
        &mut self,
        query: String,
        root: PathBuf,
        result: Result<core_papers::ImportResult, String>,
        held: Option<core_papers::HeldEntry>,
        notices: Notices,
        cx: &mut Context<Self>,
    ) {
        let importing = self.importing.take();
        let added = result
            .as_ref()
            .is_ok_and(|imported| imported.citation_key.is_some());
        self.last_import = importing
            .as_ref()
            .map(|importing| (importing.ticket, added));
        let ticket = importing.as_ref().map(|importing| importing.ticket);
        let cancelled = importing.is_some_and(|importing| importing.cancel.load(Ordering::Acquire));
        let cite = ticket.is_some() && self.cite_ticket == ticket;
        if cite {
            self.cite_ticket = None;
        }
        // Links and PDF links say what they lack and where they differ, as
        // their rows in Add papers do.
        let link = model::reference_kind(&query).is_some_and(|kind| facts::in_scope(kind, ""));
        // A link Papers holds, from the box: what differs there is said.
        let compares = link && notices == Notices::Problems;
        match result {
            Ok(imported) => {
                if cite
                    && !imported.cancelled
                    && let Some(key) = imported.citation_key.clone()
                {
                    cx.emit(PapersEvent::Cite(key));
                }
                // The row says it was added, with its key to copy, in place
                // of a toast; a search for what was typed keeps it first. A
                // paper the library held, or an import cancelled, is no new
                // row: a notice says what came of it instead. Discover
                // literature's add is no row either: its notice says it all.
                if notices == Notices::Problems && !imported.cancelled && !imported.already_imported
                {
                    if let Some(key) = &imported.citation_key {
                        self.just_added.insert(key.clone());
                        if link {
                            self.just_lacking = Some((key.clone(), Vec::new()));
                        }
                    }
                    if !imported.arxiv_id.is_empty() {
                        self.just_added.insert(imported.arxiv_id.clone());
                    }
                }
                let differing = imported
                    .report
                    .as_ref()
                    .or(held.as_ref().map(|held| &held.report))
                    .filter(|_| compares && imported.already_imported && !imported.cancelled)
                    .map(|report| (facts::noticed(report), facts::page_of_report(report)));
                let differs = differing.as_ref().map_or(&[][..], |(fields, _)| fields);
                if let Some(said) = import_notice(&imported, notices, differs) {
                    let mut notice = crate::notices::Notice::new(
                        lattice_ui::components::ToastLevel::Info,
                        t!("Papers"),
                    )
                    .detail(said);
                    if let Some((fields, Some(page))) = &differing
                        && !fields.is_empty()
                        && let Some(key) = imported.citation_key.clone()
                    {
                        let (root, url, page) = (root.clone(), query.clone(), page.clone());
                        notice = notice.action(compare_action(root, url, key, page, cx));
                    }
                    // A paper cited before keeps its old entry; offer to
                    // bring it up to date.
                    if let Some(key) = imported
                        .citation_key
                        .clone()
                        .filter(|_| imported.already_imported && !imported.cancelled)
                    {
                        let view = cx.entity().downgrade();
                        notice = notice.action(crate::notices::NoticeAction::new(
                            t!("Refresh entry"),
                            move |_, cx| {
                                view.update(cx, |_, cx| {
                                    cx.emit(PapersEvent::RefreshEntry {
                                        root: root.clone(),
                                        key: key.clone(),
                                    })
                                })
                                .ok();
                            },
                        ));
                    }
                    crate::notices::show(notice, cx);
                }
                self.recent = Some(RecentImport {
                    query,
                    citation_key: imported.citation_key.clone(),
                    arxiv_id: imported.arxiv_id.clone(),
                });
                self.scroll
                    .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
            }
            Err(_) if cancelled => {}
            // Missing paper tools fail every import alike: offer the install.
            Err(error) if error.contains(super::audit::PAPER_TOOLS_MISSING) => {
                cx.emit(PapersEvent::MissingPaperTools(error))
            }
            // A record refused for disagreeing with the entry it would join.
            Err(error) => {
                let refused = held.filter(|_| compares).and_then(|held| {
                    let page = facts::page_of_report(&held.report)?;
                    let fields = facts::noticed(&held.report);
                    (!fields.is_empty()).then(|| {
                        let said = refused_notice(&error, &fields);
                        (said, held.key.clone(), page)
                    })
                });
                let mut notice = crate::notices::Notice::new(
                    lattice_ui::components::ToastLevel::Error,
                    t!("Could not add the paper"),
                );
                notice = match refused {
                    Some((said, key, page)) => notice
                        .detail(said)
                        .action(compare_action(root, query, key, page, cx)),
                    None => notice.detail(error),
                };
                crate::notices::show(notice, cx);
            }
        }
        self.reload(cx);
        cx.notify();
    }

    pub(crate) fn cancel_import(&mut self, cx: &mut Context<Self>) {
        if let Some(importing) = &self.importing {
            importing.cancel.store(true, Ordering::Release);
        }
        cx.notify();
    }

    /// How far the pending row's or the box's hairline has got: estimated
    /// motion over each stage, never 100% (`paperImportProgressAt`).
    pub(crate) fn progress(&self) -> Option<f32> {
        let (stage, started, from) = if let Some(importing) = &self.importing {
            (
                importing.stage.as_deref(),
                importing.started,
                importing.from,
            )
        } else if self.fetching.busy() {
            let fetching = &self.fetching;
            (fetching.stage.as_deref(), fetching.started?, fetching.from)
        } else {
            return None;
        };
        Some(model::progress_at(from, stage, started.elapsed()))
    }

    /// Open a paper with text (at a matched line), or download one that has
    /// none yet; a cited page with nothing to download opens in the browser.
    pub(crate) fn activate(
        &mut self,
        paper: &PaperSummary,
        hit: Option<&LineHit>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = paper_key(paper);
        if self.fetching.states.get(&key) == Some(&FetchState::Loading) {
            return;
        }
        // A paper chosen is a navigation of its own: a download still on
        // its way from an earlier click no longer opens its paper.
        self.navigations += 1;
        if model::readable(paper) {
            // A matched line opens the text's source there; the paper
            // itself opens in its reader.
            cx.emit(match hit {
                Some(hit) => PapersEvent::Open {
                    path: hit.path.clone(),
                    line: Some(hit.line),
                },
                None => PapersEvent::Read(Box::new(paper.clone())),
            });
        } else if model::can_download(paper) {
            self.fetch(paper.clone(), cx);
        } else if let Some(url) = model::link_url(paper) {
            // Only a web address: a shared bibliography's `file://` or
            // `smb://` url would have the system launch what it names.
            model::open_source(&url, cx);
        }
    }

    pub(super) fn fetch(&mut self, paper: PaperSummary, cx: &mut Context<Self>) {
        let key = paper_key(&paper);
        let Some(root) = self.root.clone() else {
            cx.emit(crate::shell::PaperFetched { key, failed: false });
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let (stages, mut stage_events) = mpsc::unbounded::<String>();
        let job_cancel = cancel.clone();
        // Two fetchable shapes: an arXiv id and a cited webpage; both return
        // the same bundle.
        let arxiv = !paper.arxiv_id.is_empty() && !paper.arxiv_id.starts_with("web-");
        let requested = if arxiv {
            paper.arxiv_id.clone()
        } else {
            paper.url.clone().unwrap_or_default()
        };
        // Downloading again rewrites the text kept for the paper.
        let kept = root.join(".research/papers").join(&paper.arxiv_id);
        let again = self.fetching.again.remove(&key);
        // A cited page with no id yet gets a folder of its own.
        let unnamed = paper.arxiv_id.is_empty();
        let first = unnamed || !kept.exists();
        let touches = move |file: &std::path::Path| !unnamed && within(file, &kept);
        let leave = if first {
            permit_new_or_say(&root, touches, cx)
        } else {
            permit_or_say(&root, touches, cx)
        };
        let Some(permit) = leave else {
            self.fetching.fallbacks.remove(&key);
            self.fetching.pages.remove(&key);
            cx.emit(crate::shell::PaperFetched { key, failed: false });
            return;
        };
        let job = cx.background_spawn(async move {
            let progress = |stage: &str| {
                stages.unbounded_send(stage.to_string()).ok();
            };
            if arxiv {
                disk::fetch_paper(&permit, &root, &requested, &progress, &job_cancel)
            } else if again {
                disk::refetch_web_paper(&permit, &root, &paper.arxiv_id, &job_cancel)
            } else {
                disk::fetch_web_reference(&permit, &root, &requested, &job_cancel)
            }
        });
        let fetch_key = key.clone();
        // The download opens its paper only if nothing was opened since
        // (`claim()`, `opening.isCurrent()`).
        let claim = self.navigations;
        let task = cx.spawn(async move |this, cx| {
            let mut job = std::pin::pin!(job);
            let result = loop {
                match futures::future::select(job.as_mut(), stage_events.next()).await {
                    futures::future::Either::Left((result, _)) => break result,
                    futures::future::Either::Right((Some(stage), _)) => {
                        this.update(cx, |this, cx| {
                            let fetching = &mut this.fetching;
                            let started = fetching.started.get_or_insert_with(Instant::now);
                            model::next_stage(
                                &mut fetching.stage,
                                started,
                                &mut fetching.from,
                                stage,
                            );
                            cx.notify();
                        })
                        .ok();
                    }
                    futures::future::Either::Right((None, _)) => break job.await,
                }
            };
            this.update(cx, |this, cx| this.fetched(fetch_key, claim, result, cx))
                .ok();
        });
        if !self.fetching.busy() {
            self.fetching.stage = None;
            self.fetching.started = Some(Instant::now());
            self.fetching.from = 0.;
        }
        self.fetching
            .states
            .insert(key.clone(), FetchState::Loading);
        self.fetching.cancels.insert(key, cancel);
        self.fetching.tasks.push(task);
        cx.notify();
    }

    fn fetched(
        &mut self,
        key: String,
        claim: u64,
        result: Result<core_papers::FetchResult, String>,
        cx: &mut Context<Self>,
    ) {
        // Cancel forgets the download at once; what it answers later is
        // ignored.
        let Some(cancel) = self.fetching.cancels.remove(&key) else {
            return;
        };
        if cancel.load(Ordering::Acquire) {
            return;
        }
        cx.emit(crate::shell::PaperFetched {
            key: key.clone(),
            failed: result.is_err(),
        });
        let page = self.fetching.pages.remove(&key);
        match result {
            Ok(fetched) => {
                self.fetching.fallbacks.remove(&key);
                self.fetching
                    .states
                    .insert(key.clone(), FetchState::Fetched);
                // The full text when the converter left one, else the overview.
                let path = Some(fetched.paper_path.clone())
                    .filter(|path| !path.is_empty())
                    .or(fetched.blog_path.clone());
                // The listed record predates the download: it opens with the
                // texts the download left.
                let listed = self.papers.iter().find(|paper| paper_key(paper) == key);
                let path = path.filter(|_| self.navigations == claim);
                match (listed, path) {
                    (Some(paper), Some(_)) => {
                        let mut paper = paper.clone();
                        paper.arxiv_id = fetched.arxiv_id.clone();
                        paper.has_full_text = !fetched.paper_path.is_empty();
                        paper.has_blog = fetched.blog_path.is_some();
                        let paper = Box::new(paper);
                        cx.emit(match page {
                            Some(page) => PapersEvent::ReadAt { paper, page },
                            None => PapersEvent::Read(paper),
                        });
                    }
                    (None, Some(path)) => cx.emit(PapersEvent::Open { path, line: None }),
                    (_, None) => {}
                }
                let linger_key = key.clone();
                let linger = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(FETCHED_LINGER).await;
                    this.update(cx, |this, cx| {
                        if this.fetching.states.get(&key) == Some(&FetchState::Fetched) {
                            this.fetching.states.remove(&key);
                            cx.notify();
                        }
                    })
                    .ok();
                });
                self.fetching.lingers.insert(linger_key, linger);
                self.reload(cx);
            }
            Err(error) => {
                self.fetching.states.remove(&key);
                notices::error(t!("Could not download the paper"), error, cx);
                // A citation card's Open paper reads the cited source in the
                // browser instead, unless something was opened since.
                if let Some(url) = self.fetching.fallbacks.remove(&key)
                    && self.navigations == claim
                {
                    model::open_source(&url, cx);
                }
            }
        }
        if !self.fetching.busy() {
            self.fetching.stage = None;
            self.fetching.started = None;
            self.fetching.tasks.clear();
        }
        cx.notify();
    }

    /// Stop the downloads under way: each paper is left as it was, ready to
    /// download again.
    pub(crate) fn cancel_fetches(&mut self, cx: &mut Context<Self>) {
        for (key, cancel) in &self.fetching.cancels {
            cancel.store(true, Ordering::Release);
            cx.emit(crate::shell::PaperFetched {
                key: key.clone(),
                failed: false,
            });
        }
        self.fetching.cancels.clear();
        self.fetching.fallbacks.clear();
        self.fetching.pages.clear();
        self.fetching
            .states
            .retain(|_, state| *state != FetchState::Loading);
        self.fetching.stage = None;
        self.fetching.started = None;
        self.fetching.tasks.clear();
        cx.notify();
    }
}
