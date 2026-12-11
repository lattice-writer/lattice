//! The one-line offer over a terminal: an agent that Lattice knows has just
//! started in it and is not connected to Lattice, so a click can connect it.
//!
//! It is shown once per agent for as long as Lattice runs, and
//! "Don't show again" keeps the agent's choice in Settings. Starting the
//! agent is found the way the close prompt finds a running job: by what the
//! terminal's foreground process is, looked at once a second.

use std::{collections::BTreeSet, time::Duration};

use gpui::{
    AnyElement, ClickEvent, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, Task, div, px,
};
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, TextRole, TextRoleStyle as _,
    components::{Button, ButtonVariant},
};

use super::{TerminalPanel, stopping::running_command};
use crate::{
    mcp::agents::{self, Agent, Env, Status},
    settings::mcp_host_pane,
};

/// How the offer reads and what its buttons do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum OfferState {
    Ask,
    Working,
    Done,
    Failed(String),
}

/// An offer over the tab `key`, for `agent`.
pub(super) struct Offer {
    pub key: usize,
    pub agent: &'static Agent,
    pub state: OfferState,
}

/// What the panel remembers of its offers.
#[derive(Default)]
pub(super) struct Offers {
    pub current: Option<Offer>,
    /// The agents already looked at since Lattice started, offered or not.
    seen: BTreeSet<&'static str>,
    watch: Option<Task<()>>,
}

/// The agent a command runs: by its process name, or, for a program a
/// version manager names after its release, by a folder or file of its path
/// that is the agent's command (`…/share/claude/versions/2.1.97`).
pub(super) fn agent_of(name: &str, path: Option<&std::path::Path>) -> Option<&'static Agent> {
    agents::for_terminal_command(name).or_else(|| {
        path?
            .components()
            .rev()
            .find_map(|part| agents::for_terminal_command(part.as_os_str().to_str()?))
    })
}

#[cfg(target_os = "macos")]
fn program_path(pid: i32) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStrExt as _;
    let mut buffer = [0u8; 4096];
    // SAFETY: proc_pidpath writes at most the buffer's length.
    let length =
        unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
    Some(std::ffi::OsStr::from_bytes(&buffer[..length]).into())
}

#[cfg(target_os = "linux")]
fn program_path(pid: i32) -> Option<std::path::PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn program_path(_: i32) -> Option<std::path::PathBuf> {
    None
}

impl TerminalPanel {
    /// Start looking at the terminals, once.
    pub(super) fn watch_for_agents(&mut self, cx: &mut Context<Self>) {
        if self.offers.watch.is_some() {
            return;
        }
        self.offers.watch = Some(cx.spawn(async move |panel, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let Ok(seen) = panel.update(cx, |panel, cx| panel.agent_started(cx)) else {
                    return;
                };
                let Some((key, agent)) = seen else { continue };
                // Looking at an agent's own configuration can run its command.
                let status = cx
                    .background_executor()
                    .spawn(async move { agent.status(&Env::current(mcp_host_pane::bridge())) })
                    .await;
                let shown = panel.update(cx, |panel, cx| {
                    if status != Status::Connected
                        && panel.sessions.iter().any(|session| session.key == key)
                    {
                        panel.offers.current = Some(Offer {
                            key,
                            agent,
                            state: OfferState::Ask,
                        });
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    return;
                }
            }
        }));
    }

    /// The agent that started in the tab in front since the last look, when
    /// one did and has not been looked at yet; and the offer withdrawn once
    /// its agent is no longer what the tab runs.
    fn agent_started(&mut self, cx: &mut Context<Self>) -> Option<(usize, &'static Agent)> {
        let active = self.active_session()?;
        let key = active.key;
        let terminal = active.screen.as_ref()?.read(cx).terminal().read(cx);
        let foreground = running_command(terminal);
        let pid = terminal.pid().map(|pid| pid.as_u32() as i32);
        let agent = foreground
            .as_deref()
            .and_then(|name| agent_of(name, pid.and_then(program_path).as_deref()));
        if let Some(offer) = &self.offers.current
            && offer.key == key
            && matches!(offer.state, OfferState::Ask)
            && agent.map(|agent| agent.id) != Some(offer.agent.id)
        {
            self.offers.current = None;
            cx.notify();
        }
        let agent = agent?;
        if self.offers.seen.contains(agent.id)
            || crate::settings::get(cx)
                .terminal
                .agent_offer_off
                .iter()
                .any(|id| id == agent.id)
        {
            return None;
        }
        self.offers.seen.insert(agent.id);
        Some((key, agent))
    }

    fn connect_offered(&mut self, cx: &mut Context<Self>) {
        let Some(offer) = self.offers.current.as_mut() else {
            return;
        };
        offer.state = OfferState::Working;
        let (key, agent) = (offer.key, offer.agent);
        cx.notify();
        cx.spawn(async move |panel, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let env = Env::current(mcp_host_pane::bridge());
                    if env.bridge.exists() {
                        agent.connect(&env)
                    } else {
                        Err("Lattice's bridge program isn't in place yet. Restart Lattice and try again."
                            .to_string())
                    }
                })
                .await;
            cx.update(|cx| {
                if outcome.is_ok() {
                    mcp_host_pane::host_on_for_connect(cx);
                }
            });
            panel
                .update(cx, |panel, cx| {
                    if let Some(offer) = panel.offers.current.as_mut()
                        && offer.key == key
                        && offer.agent.id == agent.id
                    {
                        offer.state = match outcome {
                            Ok(()) => OfferState::Done,
                            Err(error) => OfferState::Failed(error),
                        };
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
    }

    fn dismiss_offer(&mut self, keep_off: bool, cx: &mut Context<Self>) {
        if let Some(offer) = self.offers.current.take()
            && keep_off
        {
            let id = offer.agent.id.to_string();
            crate::settings::update(cx, |settings| {
                if !settings.terminal.agent_offer_off.contains(&id) {
                    settings.terminal.agent_offer_off.push(id);
                }
            });
        }
        cx.notify();
    }

    /// The line over the screen of the tab it is about.
    pub(super) fn render_offer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let offer = self
            .offers
            .current
            .as_ref()
            .filter(|offer| Some(offer.key) == self.active)?;
        let palette = cx.palette().clone();
        let name = offer.agent.name;
        let (message, buttons): (String, Vec<AnyElement>) = match &offer.state {
            OfferState::Ask => (
                t!(
                    "{name} can use Lattice’s tools: the open document, build errors and notes. Connect it?",
                    name = name
                )
                .to_string(),
                vec![
                    Button::new("terminal-offer-connect", t!("Connect"))
                        .compact()
                        .variant(ButtonVariant::Primary)
                        .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                            panel.connect_offered(cx)
                        }))
                        .into_any_element(),
                    Button::new("terminal-offer-later", t!("Not now"))
                        .compact()
                        .variant(ButtonVariant::Secondary)
                        .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                            panel.dismiss_offer(false, cx)
                        }))
                        .into_any_element(),
                    Button::new("terminal-offer-never", t!("Don’t show again"))
                        .compact()
                        .variant(ButtonVariant::Secondary)
                        .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                            panel.dismiss_offer(true, cx)
                        }))
                        .into_any_element(),
                ],
            ),
            OfferState::Working => (t!("Connecting {name}…", name = name).to_string(), Vec::new()),
            OfferState::Done => (
                t!("Connected. Restart {name} to use Lattice’s tools.", name = name).to_string(),
                vec![self.offer_close_button(cx)],
            ),
            OfferState::Failed(error) => (error.clone(), vec![self.offer_close_button(cx)]),
        };
        Some(
            div()
                .id("terminal-offer")
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .pt(px(4.))
                .pb(px(4.))
                .pl(px(10.))
                .pr(px(6.))
                .border_b_1()
                .border_color(palette.line)
                .text_role(TextRole::Caption, cx)
                .text_color(palette.text_secondary)
                .child(div().flex_1().min_w_0().child(message))
                .children(buttons)
                .into_any_element(),
        )
    }

    fn offer_close_button(&self, cx: &mut Context<Self>) -> AnyElement {
        Button::new("terminal-offer-close", t!("Close"))
            .compact()
            .variant(ButtonVariant::Secondary)
            .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| panel.dismiss_offer(false, cx)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::agent_of;

    #[test]
    fn a_command_line_agent_is_found_by_its_process_name() {
        assert_eq!(
            agent_of("claude", None).map(|agent| agent.id),
            Some("claude")
        );
        assert_eq!(agent_of("codex", None).map(|agent| agent.id), Some("codex"));
    }

    #[test]
    fn a_release_named_program_is_found_by_its_path() {
        let path = Path::new("/Users/me/.local/share/claude/versions/2.1.97");
        assert_eq!(
            agent_of("2.1.97", Some(path)).map(|agent| agent.id),
            Some("claude")
        );
    }

    #[test]
    fn apps_and_ordinary_programs_are_not_offered() {
        for name in ["zsh", "vim", "cursor", "zed", "kiro", "node"] {
            assert_eq!(agent_of(name, None).map(|agent| agent.id), None, "{name}");
        }
    }
}
