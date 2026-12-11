//! Each project's Agent in the window: every project open in it has its own
//! Agent page, so a turn keeps running behind another tab, and the Agent
//! panel shows the front project's.
//!
//! - A project leaving the front keeps its page while its Agent works or
//!   waits ([`SynaraSurface::go_away`]); an idle one's page is torn down at
//!   once and built again when the project comes back.
//! - Its tab shows the Agent's light (`titlebar/agent_light.rs`).
//! - Its notices name it, and answering one brings it forward with the
//!   Agent shown ([`SurfaceEvent::BringForward`]).
//! - What it asks of the window is the front project's to give: a sheet is
//!   read and written on disk, a page preview goes through Open Slide
//!   itself, and the canvas, annotation and create-document tools are
//!   refused with a message saying how to bring the project forward; a web
//!   link it opens goes to the default browser, since the window's Browser
//!   panel is the front project's.
//! - Closing its tab, moving it to another window, closing the window or
//!   quitting asks first while its Agent works or waits.

use std::path::Path;

use gpui::{App, Context, Entity, SharedString, Window};
use lattice_i18n::{join_list, t};
use serde_json::json;

use super::super::{
    Shell,
    agent_documents::ToolFamily,
    terminal_flow::{Leaving, in_window, leave_question},
    views, windows,
};
use crate::agent::{AgentLight, SurfaceEvent, SynaraSurface};

impl Shell {
    /// The Agent page of `root`'s tab in this window, once it has one.
    pub(crate) fn project_agent(&self, root: &Path, cx: &App) -> Option<Entity<SynaraSurface>> {
        self.agent
            .projects
            .iter()
            .find(|surface| surface.read(cx).root() == Some(root))
            .cloned()
    }

    /// The Agent's light for `root`'s tab.
    pub(crate) fn agent_light(&self, root: &Path, cx: &App) -> AgentLight {
        self.project_agent(root, cx)
            .map_or(AgentLight::Idle, |surface| surface.read(cx).light())
    }

    /// The name of the window's project at `root`, as its tab shows it.
    fn tab_name(&self, root: &Path) -> SharedString {
        self.projects
            .iter()
            .find(|open| open.root == root)
            .map(|open| open.name.clone())
            .unwrap_or_else(|| windows::project_display_name(root))
    }

    /// The window shows `root` now: the panel shows its Agent page, made the
    /// first time, and the page it showed goes to the background.
    pub(super) fn show_project_agent(
        &mut self,
        root: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.agent_surface(cx);
        let blank = current.read(cx).root().is_none();
        let next = match root.and_then(|root| self.project_agent(root, cx)) {
            Some(surface) => surface,
            // The window's first project takes the panel's page.
            None if blank => current.clone(),
            None => {
                let surface = crate::agent::agent_surface(window, cx);
                cx.subscribe_in(&surface, window, |this, surface, event, window, cx| {
                    this.on_agent_event(surface, event, window, cx)
                })
                .detach();
                self.agent.projects.push(surface.clone());
                surface
            }
        };
        if next == current {
            return;
        }
        if let Some(left) = current.read(cx).root().map(Path::to_path_buf) {
            let name = self.tab_name(&left);
            current.update(cx, |surface, cx| surface.go_away(name, cx));
        }
        self.agent
            .panel
            .update(cx, |panel, cx| panel.show_surface(next, cx));
    }

    /// The front project's Agent page is the panel's again: what it asked
    /// while away is asked now, and the window takes up its turn, its
    /// composer's width and its checkpoints.
    pub(super) fn agent_came_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let surface = self.agent_surface(cx);
        let history = surface.update(cx, |surface, cx| surface.come_back(cx));
        let (presence, width) = {
            let surface = surface.read(cx);
            (surface.presence().cloned(), surface.minimum_width())
        };
        self.agent_turn(presence, cx);
        if let Some(width) = width {
            let size = views::agent_min_size(width);
            self.engine_do(cx, |engine| engine.set_min_size("agent", size));
        }
        if let Some(history) = history {
            self.agent_history(history, window, cx);
        }
    }

    /// `root`'s tab leaves the window, its Agent page with it.
    pub(crate) fn drop_project_tab(&mut self, root: &Path, cx: &mut Context<Self>) {
        self.projects.retain(|open| open.root != root);
        let front = self.agent_surface(cx);
        if let Some(surface) = self
            .project_agent(root, cx)
            .filter(|surface| *surface != front)
        {
            surface.update(cx, |surface, cx| surface.forget_away(cx));
            self.agent.projects.retain(|kept| *kept != surface);
        }
        cx.notify();
    }

    /// What a background project's Agent asks of the window
    /// ([`Self::on_agent_event`] hears the front one's).
    pub(super) fn background_agent_event(
        &mut self,
        surface: &Entity<SynaraSurface>,
        event: &SurfaceEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let answer = match event {
            SurfaceEvent::Light => {
                cx.notify();
                return;
            }
            SurfaceEvent::BringForward => {
                self.bring_agent_forward(surface, window, cx);
                return;
            }
            // A sheet is read and written on disk, as a sheet that is not open
            // is; a page preview goes through Open Slide itself. Both run in
            // the page, on the page's own project.
            SurfaceEvent::DocumentTool { id, family, .. }
                if matches!(
                    ToolFamily::parse(family),
                    Some(ToolFamily::Spreadsheet | ToolFamily::Presentation)
                ) =>
            {
                (*id, Ok(json!({ "local": true })))
            }
            // The canvas tools act on the board shown in front, the
            // annotation tools on the window's revision rounds, and a new
            // board or sheet opens in the window: all the front project's.
            SurfaceEvent::DocumentTool { id, .. }
            | SurfaceEvent::AnnotationTool { id, .. }
            | SurfaceEvent::CreateDocument { id, .. } => {
                (*id, Err(self.in_background(surface, cx)))
            }
            SurfaceEvent::OpenLink { url, .. } => {
                if let Err(error) = crate::opener::open_url(url, cx) {
                    log::warn!("agent: could not open a link: {error}");
                }
                return;
            }
            // The rest is the front project's to follow: the page keeps its
            // own turn and checkpoints for when its project comes back.
            _ => return,
        };
        let (id, answer) = answer;
        surface.update(cx, |surface, cx| surface.answer(id, answer, cx));
    }

    /// Why a background project's Agent cannot have what it asked: the tool
    /// error its conversation shows, saying how to bring the project forward.
    fn in_background(&self, surface: &Entity<SynaraSurface>, cx: &App) -> String {
        let name = surface
            .read(cx)
            .root()
            .map(|root| self.tab_name(root))
            .unwrap_or_default();
        t!(
            "“{project}” is in the background in Lattice, so its open documents can’t be used now. Bring the project to the front by selecting its tab, then try again.",
            project = name
        )
        .to_string()
    }

    /// One of the Agent's notices was answered: its project comes to the
    /// front of this window, with the Agent shown.
    pub(super) fn bring_agent_forward(
        &mut self,
        surface: &Entity<SynaraSurface>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.activate_window();
        let Some(root) = surface.read(cx).root().map(Path::to_path_buf) else {
            return;
        };
        if self.root(cx).as_deref() == Some(root.as_path()) {
            self.show_view("agent", true, window, cx);
            return;
        }
        if !self.projects.iter().any(|open| open.root == root) {
            return;
        }
        self.switch_project(root.clone(), window, cx);
        // Set once the switch is asked for, as asking for one drops the
        // last ([`Self::drop_agent_forward`]); the project comes in front
        // later, once the one shown is left.
        self.agent.forward = Some(root);
    }

    /// Another switch is asked for: a notice's bring-forward still waiting
    /// is dropped, as the switch it asked for never came (its question was
    /// cancelled, or a sheet still writing held the project), and would
    /// otherwise show the Agent whenever the writer next opens that project.
    pub(in crate::shell) fn drop_agent_forward(&mut self) {
        self.agent.forward = None;
    }

    /// The project a notice brought forward is in front: show its Agent.
    pub(crate) fn agent_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.agent.forward.take() else {
            return;
        };
        if self.root(cx).as_deref() == Some(root.as_path()) {
            self.show_view("agent", true, window, cx);
        }
    }

    /// The window's projects whose Agent works or waits, by name.
    fn busy_agents(&self, cx: &App) -> Vec<String> {
        self.projects
            .iter()
            .filter(|open| self.agent_light(&open.root, cx).busy())
            .map(|open| format!("“{}”", open.name))
            .collect()
    }

    /// Before `root`'s tab, behind the front one, closes or moves: its Agent
    /// page goes, so while its Agent works or waits, ask first. `then` runs
    /// once agreed. False, and nothing asked, when its Agent is idle.
    pub(crate) fn confirm_leaving_background(
        &mut self,
        root: &Path,
        leaving: Leaving,
        then: impl Fn(&mut Window, &mut App) + 'static,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.agent_light(root, cx).busy() {
            return false;
        }
        let running = [t!("the agent’s turn").to_string()];
        crate::confirm::ask(
            leave_question(leaving, &self.tab_name(root), &running)
                .on_confirm(in_window(window, then)),
            cx,
        );
        true
    }

    /// Closing the window ends its projects' Agent pages: while one of their
    /// Agents works or waits, ask first, and once agreed close as the close
    /// button would. True when it asked.
    pub(in crate::shell) fn ask_before_closing_window(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let busy = self.busy_agents(cx);
        if busy.is_empty() {
            return false;
        }
        let shell = cx.entity().downgrade();
        let close = move |window: &mut Window, cx: &mut App| {
            let now = shell
                .update(cx, |shell, cx| shell.close_after_saving(window, cx))
                .unwrap_or(false);
            if now {
                window.remove_window();
            }
        };
        crate::confirm::ask(
            crate::confirm::Confirm::new(t!("Close this window?"))
                .body(t!(
                    "Closing it interrupts the Agent’s work in {list}.",
                    list = join_list(&busy)
                ))
                .confirm_label(t!("Close window"))
                .destructive()
                .on_confirm(in_window(window, close)),
            cx,
        );
        true
    }
}

/// Before the app quits, which stops every Agent: while one works or waits,
/// ask first, and quit once agreed. True when it asked.
pub(crate) fn ask_before_quitting(cx: &mut App) -> bool {
    let busy: Vec<String> = cx
        .windows()
        .into_iter()
        .filter_map(|handle| windows::shell_of(handle, cx))
        .flat_map(|shell| shell.read(cx).busy_agents(cx))
        .collect();
    if busy.is_empty() {
        return false;
    }
    crate::confirm::ask(
        crate::confirm::Confirm::new(t!("Quit {name}?", name = crate::flavor::current().name))
            .body(t!(
                "Quitting interrupts the Agent’s work in {list}.",
                list = join_list(&busy)
            ))
            .confirm_label(t!("Quit"))
            .destructive()
            .on_confirm(|_, cx| cx.quit()),
        cx,
    );
    true
}
