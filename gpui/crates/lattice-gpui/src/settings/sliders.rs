//! The sliders Settings keeps while it is open: each row's value state, the
//! subscriptions that write a choice as it is dragged, and the sync that
//! follows an edit made outside (the settings file, another window).

use gpui::{App, AppContext as _, Context, Entity, Subscription, Window};
use gpui_kit::base::slider::{SliderEvent, SliderState};
use lattice_settings::{
    AGENT_FONT_SIZE_RANGE, Appearance, FONT_SIZE_RANGE, LINE_HEIGHT_RANGE, OPEN_TAB_LIMIT_RANGE,
};

/// One slider's state, on a range with a step.
pub(super) fn slider(
    min: f32,
    max: f32,
    step: f32,
    value: f32,
    cx: &mut App,
) -> Entity<SliderState> {
    cx.new(|_| {
        SliderState::new()
            .min(min)
            .max(max)
            .step(step)
            .default_value(value)
    })
}

/// Settings' sliders, made as Settings opens.
pub(super) struct Sliders {
    pub editor_font_size: Entity<SliderState>,
    pub source_line_height: Entity<SliderState>,
    pub prose_font_size: Entity<SliderState>,
    pub prose_line_height: Entity<SliderState>,
    /// Settings › Agent › Display's font size.
    pub agent_font_size: Entity<SliderState>,
    /// Settings › Appearance › Open tabs' custom limit.
    pub tab_limit: Entity<SliderState>,
}

impl Sliders {
    pub(super) fn new(appearance: &Appearance, cx: &mut App) -> Self {
        let (size_min, size_max) = FONT_SIZE_RANGE;
        let (line_min, line_max) = LINE_HEIGHT_RANGE;
        let (agent_min, agent_max) = AGENT_FONT_SIZE_RANGE;
        let (tab_min, tab_max) = OPEN_TAB_LIMIT_RANGE;
        Self {
            editor_font_size: slider(size_min, size_max, 1., appearance.editor_font_size, cx),
            source_line_height: slider(line_min, line_max, 0.05, appearance.source_line_height, cx),
            prose_font_size: slider(size_min, size_max, 1., appearance.prose_font_size, cx),
            prose_line_height: slider(line_min, line_max, 0.05, appearance.prose_line_height, cx),
            agent_font_size: slider(agent_min, agent_max, 1., appearance.agent_font_size, cx),
            tab_limit: slider(
                f32::from(tab_min),
                f32::from(tab_max),
                1.,
                f32::from(appearance.max_open_tabs.max(tab_min)),
                cx,
            ),
        }
    }

    /// A slider dragged writes its choice as it moves and as it is let go.
    pub(super) fn subscribe(&self, cx: &mut Context<super::SettingsDialog>) -> Vec<Subscription> {
        let on = |state: &Entity<SliderState>,
                  field: fn(&mut Appearance, f32),
                  cx: &mut Context<super::SettingsDialog>| {
            cx.subscribe(
                state,
                move |_: &mut super::SettingsDialog,
                      _: Entity<SliderState>,
                      event: &SliderEvent,
                      cx| {
                    let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                    let value = value.start();
                    super::update_appearance(cx, |appearance| field(appearance, value));
                },
            )
        };
        vec![
            on(
                &self.editor_font_size,
                |appearance, value| appearance.editor_font_size = value.round(),
                cx,
            ),
            on(
                &self.source_line_height,
                |appearance, value| appearance.source_line_height = (value * 20.).round() / 20.,
                cx,
            ),
            on(
                &self.prose_font_size,
                |appearance, value| appearance.prose_font_size = value.round(),
                cx,
            ),
            on(
                &self.prose_line_height,
                |appearance, value| appearance.prose_line_height = (value * 20.).round() / 20.,
                cx,
            ),
            on(
                &self.agent_font_size,
                |appearance, value| appearance.agent_font_size = value.round(),
                cx,
            ),
            on(
                &self.tab_limit,
                |appearance, value| appearance.max_open_tabs = value.round() as u16,
                cx,
            ),
        ]
    }

    /// An edit from outside moves the sliders.
    pub(super) fn sync(&self, appearance: &Appearance, window: &mut Window, cx: &mut App) {
        for (state, value) in [
            (&self.editor_font_size, appearance.editor_font_size),
            (&self.source_line_height, appearance.source_line_height),
            (&self.prose_font_size, appearance.prose_font_size),
            (&self.prose_line_height, appearance.prose_line_height),
            (&self.agent_font_size, appearance.agent_font_size),
            (
                &self.tab_limit,
                f32::from(appearance.max_open_tabs.max(OPEN_TAB_LIMIT_RANGE.0)),
            ),
        ] {
            if state.read(cx).value().start() != value {
                state.update(cx, |state, cx| state.set_value(value, window, cx));
            }
        }
    }
}
