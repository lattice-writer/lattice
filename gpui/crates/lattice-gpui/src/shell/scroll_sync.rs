//! Scrolling the LaTeX source in front and the project's PDF together. Both
//! panes report what the reader's hand does (`editor_panel/scroll_sync.rs`,
//! `pdf/view/follow.rs`); here one of them leads (`scroll_follow::Follow`) and
//! the other is taken to the place in the same table SyncTeX recorded.

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use gpui::{
    AppContext as _, Context, Entity, Global, InteractiveElement as _, Subscription, Task, Window,
    actions,
};
use lattice_core::latex::{
    self, PdfPlace, ScrollMap,
    scroll_follow::{Carry, Follow, Pane},
};
use lattice_i18n::t;

use super::{
    Shell,
    commands::{Command, CommandContext, Section},
    parts::Part,
};
use crate::{
    editor_panel::{EditorPanel, scroll_sync::SyncEvent},
    pdf::{FollowEvent, PdfView, PdfViewEvent, preferences},
};

actions!(lattice, [ToggleSyncScroll]);

pub(super) const PART: Part =
    Part {
        install: |window, cx| {
            // The live PDF's viewer exists once the window does.
            cx.defer_in(window, Shell::start_scroll_sync);
            Box::new(ScrollSync::default())
        },
        views: &[],
        actions: |element, cx| {
            element.on_action(cx.listener(|this, _: &ToggleSyncScroll, window, cx| {
                this.toggle_scroll_sync(window, cx)
            }))
        },
        commands,
    };

/// The one switch is every window's: each redraws its button when it flips.
struct Toggled;

impl Global for Toggled {}

/// The table of one PDF, by the digest of its bytes.
struct Table {
    digest: String,
    map: Arc<ScrollMap>,
}

#[derive(Default)]
pub(crate) struct ScrollSync {
    follow: Follow,
    table: Option<Table>,
    /// The project of the last build, and the open editors' texts it read.
    compiled: Option<(PathBuf, HashMap<String, String>)>,
    /// The newest carry between a file's compiled text and its current one.
    carry: Option<(String, String, Arc<Carry>)>,
    build: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

fn commands(context: &CommandContext, out: &mut Vec<Command>) {
    if context.latex_source {
        out.push(Command::new(
            "sync-scroll",
            t!("Sync scrolling"),
            Section::Navigate,
            ToggleSyncScroll,
        ));
    }
}

fn scrolls_with_pdf(editor: &EditorPanel) -> bool {
    editor.relative().to_ascii_lowercase().ends_with(".tex")
}

impl Shell {
    fn start_scroll_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.pdf.read(cx).live_view().clone();
        let subscriptions = vec![
            cx.subscribe_in(&view, window, Self::on_pdf_follow),
            cx.observe_global::<Toggled>(|this, cx| this.offer_scroll_sync(cx)),
        ];
        self.parts.get_mut::<ScrollSync>()._subscriptions = subscriptions;
        self.offer_scroll_sync(cx);
    }

    /// The table for the PDF on screen, when it has been built.
    fn scroll_table(&self, cx: &Context<Self>) -> Option<Arc<ScrollMap>> {
        let shown = self.pdf.read(cx).live_view().read(cx).shown_digest()?;
        let table = self.parts.get::<ScrollSync>().table.as_ref()?;
        (table.digest == shown).then(|| table.map.clone())
    }

    fn offer_scroll_sync(&mut self, cx: &mut Context<Self>) {
        let offered = (
            preferences::get().sync_scroll,
            self.scroll_table(cx).is_some(),
        );
        let view = self.pdf.read(cx).live_view().clone();
        view.update(cx, |view, cx| view.offer_sync(Some(offered), cx));
    }

    /// A build starts over these texts of the open editors: its table is read
    /// against them, whatever is typed while it runs.
    pub(super) fn scroll_compiling(&mut self, texts: &HashMap<String, String>, cx: &Context<Self>) {
        let compiled = self.root(cx).map(|root| (root, texts.clone()));
        self.parts.get_mut::<ScrollSync>().compiled = compiled;
    }

    /// Other bytes are on screen: read their table behind the window. The
    /// table before stays until this one is in, and answers for no other PDF.
    fn build_scroll_table(&mut self, cx: &mut Context<Self>) {
        let view = self.pdf.read(cx).live_view().clone();
        let (Some(digest), Some(root)) = (
            view.read(cx).shown_digest().map(str::to_string),
            self.root(cx),
        ) else {
            return;
        };
        let compiled = match &self.parts.get::<ScrollSync>().compiled {
            Some((built, texts)) if *built == root => texts.clone(),
            _ => HashMap::new(),
        };
        let read = cx.background_spawn(async move {
            latex::scroll_map_as_compiled(&root, None, &compiled)
                .inspect_err(|error| log::warn!("no table to scroll by: {error}"))
        });
        let build = cx.spawn(async move |this, cx| {
            let map = read.await.ok().flatten();
            this.update(cx, |this, cx| {
                let sync = this.parts.get_mut::<ScrollSync>();
                sync.table = map.map(|map| Table {
                    digest,
                    map: Arc::new(map),
                });
                sync.carry = None;
                this.offer_scroll_sync(cx);
            })
            .ok();
        });
        self.parts.get_mut::<ScrollSync>().build = Some(build);
        self.offer_scroll_sync(cx);
    }

    fn toggle_scroll_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.scroll_table(cx).is_none() {
            return;
        }
        preferences::update(|preferences| preferences.sync_scroll = !preferences.sync_scroll);
        cx.set_global(Toggled);
        if preferences::get().sync_scroll {
            // The PDF goes to where the source is.
            if let Some(editor) = self.active_editor() {
                self.lead_from_source(&editor, cx);
            }
        } else {
            for editor in self.open_editors() {
                editor.update(cx, |editor, cx| editor.show_pdf_elsewhere(None, cx));
            }
        }
        window.refresh();
    }

    fn on_pdf_follow(
        &mut self,
        _: &Entity<PdfView>,
        event: &PdfViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let PdfViewEvent::Follow(event) = event else {
            return;
        };
        let follow = &mut self.parts.get_mut::<ScrollSync>().follow;
        match event {
            FollowEvent::Hand(hand, at) => follow.touch(Pane::Pdf, *hand, *at),
            FollowEvent::Press => follow.press(),
            FollowEvent::Scrolled(at) => {
                if follow.scrolled(Pane::Pdf, false, *at) && preferences::get().sync_scroll {
                    self.lead_from_pdf(window, cx);
                }
            }
            FollowEvent::Toggle => self.toggle_scroll_sync(window, cx),
            FollowEvent::Shown => self.build_scroll_table(cx),
        }
    }

    pub(super) fn on_source_sync(
        &mut self,
        editor: &Entity<EditorPanel>,
        event: &SyncEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let follow = &mut self.parts.get_mut::<ScrollSync>().follow;
        match event {
            SyncEvent::Hand(hand, at) => follow.touch(Pane::Source, *hand, *at),
            SyncEvent::Press => follow.press(),
            SyncEvent::Scrolled { autoscroll, at } => {
                if follow.scrolled(Pane::Source, *autoscroll, *at) && preferences::get().sync_scroll
                {
                    self.lead_from_source(editor, cx);
                }
            }
            SyncEvent::Open { path, line } => {
                editor.update(cx, |editor, cx| editor.show_pdf_elsewhere(None, cx));
                self.open_where_the_pdf_is(path, *line, window, cx);
            }
        }
    }

    /// The carry for `path`, whose text is now `current`, from the text the
    /// table was built over.
    fn carry(&mut self, map: &ScrollMap, path: &str, current: String) -> Option<Arc<Carry>> {
        let sync = self.parts.get_mut::<ScrollSync>();
        if let Some((known, text, carry)) = &sync.carry
            && known == path
            && *text == current
        {
            return Some(carry.clone());
        }
        let carry = Arc::new(Carry::new(map.text(path)?, &current));
        sync.carry = Some((path.to_string(), current, carry.clone()));
        Some(carry)
    }

    fn lead_from_source(&mut self, editor: &Entity<EditorPanel>, cx: &mut Context<Self>) {
        let Some(map) = self.scroll_table(cx) else {
            return;
        };
        if !scrolls_with_pdf(editor.read(cx)) {
            return;
        }
        editor.update(cx, |editor, cx| editor.show_pdf_elsewhere(None, cx));
        let path = editor.read(cx).relative().to_string();
        let text = editor.read(cx).editor().read(cx).text(cx);
        let line = editor.update(cx, |editor, cx| editor.middle_line(cx));
        let (Some(line), Some(carry)) = (line, self.carry(&map, &path, text)) else {
            return;
        };
        let then = carry.to_compiled(line);
        let view = self.pdf.read(cx).live_view().clone();
        let edges = view.read(cx).page_edges();
        // A file the table does not read (`\subfile`, `\import`) moves nothing.
        let place = map.pdf_place(&path, then as u32 + 1, then.fract(), &edges);
        if let Some(place) = place {
            view.update(cx, |view, cx| view.follow_to(place.page, place.y, cx));
        }
    }

    fn lead_from_pdf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(map), Some(editor)) = (self.scroll_table(cx), self.active_editor()) else {
            return;
        };
        if !scrolls_with_pdf(editor.read(cx)) {
            return;
        }
        let view = self.pdf.read(cx).live_view().clone();
        let Some((page, y, edges)) = view.read(cx).middle_place() else {
            return;
        };
        let Some(place) = map.source_place(PdfPlace { page, y }, &edges) else {
            return;
        };
        if place.path != editor.read(cx).relative() {
            let elsewhere = Some((place.path, place.line));
            editor.update(cx, |editor, cx| editor.show_pdf_elsewhere(elsewhere, cx));
            return;
        }
        let text = editor.read(cx).editor().read(cx).text(cx);
        let Some(carry) = self.carry(&map, &place.path, text) else {
            return;
        };
        let line = carry.to_current(f64::from(place.line - 1) + place.fraction);
        editor.update(cx, |editor, cx| {
            editor.show_pdf_elsewhere(None, cx);
            editor.follow_to_line(line, window, cx);
        });
    }

    /// Open `path` at the line that was `line` when it was compiled.
    fn open_where_the_pdf_is(
        &mut self,
        path: &str,
        line: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.root(cx) else {
            return;
        };
        let file = root.join(path);
        let current = match self.open_editor(&file, cx) {
            Some(editor) => Some(editor.read(cx).editor().read(cx).text(cx)),
            None => std::fs::read_to_string(&file).ok(),
        };
        let carry = match (self.scroll_table(cx), current) {
            (Some(map), Some(current)) => self.carry(&map, path, current),
            _ => None,
        };
        let line = carry.map_or(line, |carry| {
            carry.to_current(f64::from(line - 1)) as u32 + 1
        });
        self.open_path(file, Some(line), window, cx);
    }
}
