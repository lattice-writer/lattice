//! A project tab's Agent light: what the project's Agent is doing across its
//! conversations (`agent/surface/activity.rs`), drawn in the tab's 12px slot
//! before its name, where another project's tab has its folder:
//!
//! - working: a 7px dot in the info hue, its opacity breathing between 35%
//!   and 100% every 1.6 s, a busy mark like the loading sheen, and still
//!   under reduced motion;
//! - waiting on the writer's approval or answer: an 8px ring in the warning
//!   hue, a shape of its own, so it never reads as the working dot paused;
//! - finished and not yet viewed: a 6px dot in the success hue, gone once
//!   the writer looks at the conversation.
//!
//! Each light is an image named by its state, for VoiceOver, and the same
//! words are its tooltip.

use std::time::Duration;

use gpui::{
    AnimationExt as _, AnyElement, AnyView, App, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, div, px,
};
use lattice_i18n::t;
use lattice_ui::{ActiveLattice as _, components::LatticeTooltip, tokens::RADIUS_PILL};

use crate::agent::AgentLight;

/// The light's slot, the folder icon's size.
pub(super) const AGENT_LIGHT_SLOT: f32 = 12.;
/// One breath of the working light.
const BREATH: Duration = Duration::from_millis(1_600);

/// What the light says, for its label and tooltip; `None` while the Agent
/// is idle and nothing is drawn.
pub(super) fn light_label(light: AgentLight) -> Option<&'static str> {
    match light {
        AgentLight::Idle => None,
        AgentLight::Working => Some(t!("Agent working")),
        AgentLight::Waiting => Some(t!("Agent waiting for your approval or answer")),
        AgentLight::Unread => Some(t!("Agent finished, not yet viewed")),
    }
}

/// The light for the `ix`th tab, in its 12px slot; `None` while the Agent
/// is idle.
pub(super) fn agent_light(light: AgentLight, ix: usize, cx: &App) -> Option<AnyElement> {
    let label = light_label(light)?;
    let palette = cx.palette();
    let mark = div().rounded(RADIUS_PILL);
    let mark = match light {
        AgentLight::Idle => return None,
        AgentLight::Working => {
            let dot = mark.size(px(7.)).bg(palette.info);
            if cx.reduce_motion() {
                dot.into_any_element()
            } else {
                dot.with_animation(
                    ElementId::NamedInteger("project-tab-light-breath".into(), ix as u64),
                    gpui::Animation::new(BREATH).repeat(),
                    |dot, t| {
                        let phase = (t * std::f32::consts::TAU).cos();
                        dot.opacity(0.675 + 0.325 * phase)
                    },
                )
                .into_any_element()
            }
        }
        AgentLight::Waiting => mark
            .size(px(8.))
            .border(px(2.))
            .border_color(palette.warning)
            .into_any_element(),
        AgentLight::Unread => mark.size(px(6.)).bg(palette.success).into_any_element(),
    };
    Some(
        div()
            .id(("project-tab-light", ix))
            .role(gpui::Role::Image)
            .aria_label(label)
            .flex_none()
            .size(px(AGENT_LIGHT_SLOT))
            .flex()
            .items_center()
            .justify_center()
            .tooltip(move |_, cx| -> AnyView { LatticeTooltip::view(label, None, cx) })
            .child(mark)
            .into_any_element(),
    )
}
