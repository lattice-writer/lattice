//! What the Agent is doing in the surface's project, for its project tab's
//! light (`titlebar/agent_light.rs`): Synara's report of all the project's
//! conversations (`agent:project-activity`, `islands/agent/project-activity.ts`),
//! the panel's own turn (`agent:turn`), and a question the page asked the
//! writer that waits for an answer (`away.rs`).
//!
//! The light also decides whether the page may hibernate: while the Agent
//! works or waits, its approvals and its tool calls for the window pass
//! through the page, so a hidden page stays.

use gpui::Context;
use serde_json::Value;

use super::{SurfaceEvent, SynaraSurface};

/// The Agent's state as its project's tab shows it, across all of the
/// project's conversations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AgentLight {
    #[default]
    Idle,
    /// A conversation finished and the writer has not looked at it since.
    Unread,
    /// A turn is under way.
    Working,
    /// A conversation waits on the writer: an approval, an answer, or a
    /// confirmation.
    Waiting,
}

impl AgentLight {
    /// The Agent works or waits: its page must stay.
    pub fn busy(self) -> bool {
        matches!(self, Self::Working | Self::Waiting)
    }
}

/// Synara's `synara:project-agent-activity`, as the page forwards it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct ProjectActivity {
    running: bool,
    waiting: bool,
    completed_unread: bool,
}

impl ProjectActivity {
    pub(super) fn parse(payload: &Value) -> Option<Self> {
        let flag = |key: &str| payload.get(key).and_then(Value::as_bool);
        Some(Self {
            running: flag("running")?,
            waiting: flag("waiting")?,
            completed_unread: flag("completedUnread")?,
        })
    }
}

/// The light from Synara's report, the panel's turn (its presence's
/// `state`, `running` or `waiting`) and whether a question the page asked
/// waits for the writer. Waiting outranks working, which outranks a
/// finished conversation: what needs the writer shows first.
pub(super) fn light(project: ProjectActivity, turn: Option<&str>, held: bool) -> AgentLight {
    if held || project.waiting || turn == Some("waiting") {
        AgentLight::Waiting
    } else if project.running || turn.is_some() {
        AgentLight::Working
    } else if project.completed_unread {
        AgentLight::Unread
    } else {
        AgentLight::Idle
    }
}

impl SynaraSurface {
    /// The Agent's state for its project's tab.
    pub fn light(&self) -> AgentLight {
        self.light
    }

    /// The panel's turn as the page last reported it (`AgentDeckPresence`).
    pub fn presence(&self) -> Option<&Value> {
        self.presence.as_ref()
    }

    pub(super) fn project_activity(&mut self, payload: &Value, cx: &mut Context<Self>) {
        match ProjectActivity::parse(payload) {
            Some(activity) => {
                self.activity = activity;
                self.relight(cx);
            }
            None => log::debug!("{}: malformed agent:project-activity", self.kind.name()),
        }
    }

    pub(super) fn turn_reported(&mut self, presence: Option<Value>, cx: &mut Context<Self>) {
        self.presence = presence;
        self.relight(cx);
    }

    /// Work the light out again: the page is held while the Agent is busy,
    /// and the window hears of a new light.
    pub(super) fn relight(&mut self, cx: &mut Context<Self>) {
        let turn = self.presence.as_ref().map(|presence| {
            presence
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or("running")
        });
        let next = light(self.activity, turn, self.holds_question());
        self.hold_page(next.busy(), cx);
        if next != self.light {
            self.light = next;
            cx.emit(SurfaceEvent::Light);
            cx.notify();
        }
    }

    /// Another project: nothing of this one's Agent is known yet.
    pub(super) fn forget_activity(&mut self, cx: &mut Context<Self>) {
        self.activity = ProjectActivity::default();
        self.presence = None;
        self.relight(cx);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // lattice#1090, for the native app: each project tab shows its Agent's
    // state across the project's conversations, what needs the writer
    // first. Every combination of Synara's report, the panel's turn (whose
    // own report can come before Synara's) and a question held for the
    // writer: the light is the most pressing of the lights each signal
    // calls for alone.
    #[test]
    fn the_tab_shows_what_needs_the_writer_first() {
        let pressing = |light: &AgentLight| match light {
            AgentLight::Idle => 0,
            AgentLight::Unread => 1,
            AgentLight::Working => 2,
            AgentLight::Waiting => 3,
        };
        for bits in 0..8u8 {
            let (running, waiting, unread) = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0);
            let report = ProjectActivity::parse(
                &json!({ "running": running, "waiting": waiting, "completedUnread": unread }),
            )
            .unwrap();
            for turn in [None, Some("running"), Some("waiting")] {
                for held in [false, true] {
                    let expected = [
                        (running, AgentLight::Working),
                        (waiting, AgentLight::Waiting),
                        (unread, AgentLight::Unread),
                        (turn == Some("running"), AgentLight::Working),
                        (turn == Some("waiting"), AgentLight::Waiting),
                        (held, AgentLight::Waiting),
                    ]
                    .into_iter()
                    .filter_map(|(on, light)| on.then_some(light))
                    .max_by_key(pressing)
                    .unwrap_or(AgentLight::Idle);
                    assert_eq!(
                        light(report, turn, held),
                        expected,
                        "{report:?}, turn {turn:?}, held {held}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_report_missing_a_state_is_not_read() {
        assert_eq!(
            ProjectActivity::parse(&json!({ "running": true, "waiting": false })),
            None
        );
    }
}
