//! Settings › Appearance › Interface: every place the window can leave out,
//! every region it can recolor, and the list of changes made to either
//! (by the writer, an agent or an edit to the config file), each with a way
//! back. The Title bar tools switches in `appearance_pane.rs` are part of
//! the same model.

use gpui::{
    AnyElement, ClickEvent, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, px, rgb,
};
use lattice_i18n::t;
use lattice_settings::interface::{ANCHORS, Actor, Kind, REGIONS, RegionColor};
use lattice_settings::{Choice as _, TitlebarTool};
use lattice_ui::{
    ActiveLattice as _, Appearance, LatticeTheme, TextRole, TextRoleStyle as _, TypeScale,
    components::Button,
};

use super::{
    controls::{self, PageWidth, Row, Wrap},
    dialog::SettingsDialog,
};
use crate::interface;

/// Colors Settings offers for a region, one list for each appearance, so a
/// pick reads well on its ground before the palette fits it.
const LIGHT_PRESETS: [u32; 6] = [0xF5E6D3, 0xE3EEF9, 0xE6F2E6, 0xF6E3EA, 0xEDE7F6, 0xFFF3C4];
const DARK_PRESETS: [u32; 6] = [0x2B2118, 0x18273A, 0x1D2E22, 0x33202A, 0x2A2340, 0x3A3320];

/// Places whose switch lives in the Title bar tools group, because those
/// four were Settings' switches before the interface map existed.
fn in_title_bar_tools(id: &str) -> bool {
    ANCHORS
        .iter()
        .any(|anchor| anchor.id == id && anchor.legacy.is_some())
}

pub fn groups(
    dialog: &SettingsDialog,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> Vec<AnyElement> {
    let mut groups = Vec::new();
    if interface::session_default(cx) {
        groups.push(session_banner(width, cx));
    }
    groups.push(places(dialog, width, cx));
    groups.push(colors(dialog, width, cx));
    groups.push(changes(dialog, width, cx));
    groups
}

/// The notice that this session shows the default interface, with the way
/// back to the writer's own.
fn session_banner(width: PageWidth, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let back = Button::new("interface-back-to-mine", t!("Back to my interface"))
        .compact()
        .on_click(|_: &ClickEvent, _, cx| interface::set_session_default(false, cx));
    controls::group(
        None,
        vec![
            Row::new(
                "interface-session-default",
                t!("This session shows the default interface"),
            )
            .description(
                t!("Your interface settings are unchanged and come back next time Lattice opens."),
                cx,
            )
            .control(controls::in_column(back))
            .render(width, cx),
        ],
        cx,
    )
}

fn kind_title(kind: Kind) -> SharedString {
    match kind {
        Kind::Titlebar => t!("Title bar"),
        Kind::StatusBar => t!("Status bar"),
        Kind::PanelButton => t!("Panel headers"),
        _ => t!("Other"),
    }
    .into()
}

/// A switch for each place that may be hidden, by where it is.
fn places(
    dialog: &SettingsDialog,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let mut rows: Vec<AnyElement> = Vec::new();
    for kind in [Kind::Titlebar, Kind::StatusBar, Kind::PanelButton] {
        for anchor in ANCHORS
            .iter()
            .filter(|anchor| anchor.kind == kind && anchor.may_hide)
        {
            // The four legacy switches stay in Title bar tools, which
            // Settings search and the tests already know.
            if in_title_bar_tools(anchor.id) {
                continue;
            }
            let id = anchor.id;
            let shown = !interface::model(cx).hidden(id);
            let this = cx.entity();
            rows.push(
                Row::new(
                    controls::row_id("interface-place", id),
                    format!("{} · {}", kind_title(kind), interface::name_of(id)),
                )
                .control(controls::switch(id, shown, false, move |on, _, cx| {
                    interface::set_hidden(id, !on, Actor::Settings, cx);
                    this.update(cx, |_, cx| cx.notify());
                }))
                .wrap(Wrap::Never)
                .render(width, cx),
            );
        }
        // The buttons plugins add to the title bar, named by what they say.
        if kind == Kind::Titlebar {
            for entry in crate::plugins::buttons(cx).iter() {
                let id = lattice_settings::interface::plugin_button_id(
                    &entry.plugin_id,
                    &entry.button.id,
                );
                let shown = !interface::model(cx).hidden(&id);
                let this = cx.entity();
                let switch_id = controls::row_id("interface-plugin-button", &id);
                rows.push(
                    Row::new(
                        switch_id,
                        format!(
                            "{} · {}: {}",
                            kind_title(kind),
                            entry.plugin_name,
                            entry.button.tooltip
                        ),
                    )
                    .control(controls::switch(
                        switch_id,
                        shown,
                        false,
                        move |on, _, cx| {
                            interface::set_hidden(&id, !on, Actor::Settings, cx);
                            this.update(cx, |_, cx| cx.notify());
                        },
                    ))
                    .wrap(Wrap::Never)
                    .render(width, cx),
                );
            }
        }
    }
    div()
        .relative()
        .child(dialog.measure("interface-places"))
        .child(controls::group(Some(t!("Places").into()), rows, cx))
        .into_any_element()
}

/// One swatch: a click gives the region this color for the appearance in
/// use.
fn swatch(
    region: &'static str,
    value: u32,
    chosen: bool,
    appearance: Appearance,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let this = cx.entity();
    let ring = if chosen {
        cx.palette().accent
    } else {
        cx.palette().line_strong
    };
    div()
        .id(controls::row_id(
            "interface-swatch",
            &format!("{region}-{value:06x}"),
        ))
        .size(px(22.))
        .rounded(px(11.))
        .border_2()
        .border_color(ring)
        .bg(rgb(value))
        .cursor_pointer()
        .on_click(move |_: &ClickEvent, _, cx| {
            let mut color = interface::model(cx).color(region);
            match appearance {
                Appearance::Light => color.light = Some(value),
                Appearance::Dark => color.dark = Some(value),
            }
            interface::set_color(region, color, Actor::Settings, cx);
            this.update(cx, |_, cx| cx.notify());
        })
        .into_any_element()
}

/// A swatch row for each region, in the appearance in use.
fn colors(
    dialog: &SettingsDialog,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let appearance = LatticeTheme::appearance(cx);
    let presets = match appearance {
        Appearance::Light => LIGHT_PRESETS,
        Appearance::Dark => DARK_PRESETS,
    };
    let rows = REGIONS
        .iter()
        .map(|&region| {
            let current: RegionColor = interface::model(cx).color(region);
            let own = match appearance {
                Appearance::Light => current.light,
                Appearance::Dark => current.dark,
            };
            let this = cx.entity();
            let clear = Button::new(
                controls::row_id("interface-color-clear", region),
                t!("Default"),
            )
            .ghost()
            .compact()
            .disabled(own.is_none())
            .on_click(move |_: &ClickEvent, _, cx| {
                let mut color = interface::model(cx).color(region);
                match LatticeTheme::appearance(cx) {
                    Appearance::Light => color.light = None,
                    Appearance::Dark => color.dark = None,
                }
                interface::set_color(region, color, Actor::Settings, cx);
                this.update(cx, |_, cx| cx.notify());
            });
            let swatches = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .children(
                    presets
                        .into_iter()
                        .map(|value| swatch(region, value, own == Some(value), appearance, cx)),
                )
                .child(clear);
            Row::new(
                controls::row_id("interface-color", region),
                interface::name_of(&format!("region.{region}")),
            )
            .control(swatches)
            .wrap(Wrap::Line)
            .render(width, cx)
        })
        .collect();
    div()
        .relative()
        .child(dialog.measure("interface-colors"))
        .child(controls::group(Some(t!("Region colors").into()), rows, cx))
        .into_any_element()
}

/// The history: newest first, each change with who made it, when, an
/// agent's with the writer's words, and a revert; Reset all at the head.
fn changes(
    dialog: &SettingsDialog,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let now = interface::now();
    let this = cx.entity();
    let model = interface::model(cx);
    let custom = !model.config.is_default() || !model.tools.is_empty();
    let reset = {
        let this = this.clone();
        Button::new("interface-reset-all", t!("Reset all"))
            .ghost()
            .compact()
            .disabled(!custom)
            .on_click(move |_: &ClickEvent, _, cx| {
                interface::reset_all(Actor::Settings, cx);
                this.update(cx, |_, cx| cx.notify());
            })
            .into_any_element()
    };
    let mut rows: Vec<AnyElement> = Vec::new();
    for entry in model.history.iter().rev().take(40) {
        let id = entry.id;
        let what = interface::describe_change(entry).join("; ");
        let mut who = format!(
            "{} · {}",
            interface::actor_label(&entry.by),
            interface::ago(entry.at, now)
        );
        if let Some(words) = &entry.words {
            who = format!("{who} · “{words}”");
        }
        let reverted = entry.reverted;
        let this = this.clone();
        let revert = Button::new(
            controls::row_id("interface-revert", &id.to_string()),
            if reverted {
                t!("Taken back")
            } else {
                t!("Take back")
            },
        )
        .ghost()
        .compact()
        .disabled(reverted)
        .on_click(move |_: &ClickEvent, _, cx| {
            interface::revert(id, cx);
            this.update(cx, |_, cx| cx.notify());
        });
        rows.push(
            Row::new(controls::row_id("interface-change", &id.to_string()), what)
                .description(who, cx)
                .control(controls::in_column(revert))
                .render(width, cx),
        );
    }
    if rows.is_empty() {
        rows.push(
            div()
                .px(px(16.))
                .py(px(12.))
                .text_role_in(TextRole::Caption, TypeScale::Settings, cx)
                .text_color(cx.palette().text_secondary)
                .child(t!(
                    "No changes yet. Hide a place or color a region and it shows here."
                ))
                .into_any_element(),
        );
    }
    div()
        .relative()
        .child(dialog.measure("interface-changes"))
        .child(controls::group_with_action(
            t!("Changes").into(),
            reset,
            rows,
            cx,
        ))
        .into_any_element()
}

/// The Title bar tools switches: the four places that were Settings' own
/// before the interface map, now changes in its history like the rest.
pub(super) fn titlebar_tools(
    dialog: &SettingsDialog,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    // No switch for Open in browser: the title bar does not draw it
    // (`titlebar.rs`). The setting stays in the model, which is the Tauri
    // app's set.
    let tools = [
        (
            TitlebarTool::Comments,
            "titlebar-comments",
            t!("Annotations"),
        ),
        (TitlebarTool::Overleaf, "titlebar-overleaf", t!("Overleaf")),
        (
            TitlebarTool::Git,
            "titlebar-git",
            t!("Git status and commit"),
        ),
        (
            TitlebarTool::History,
            "titlebar-history",
            t!("Project history"),
        ),
    ];
    let rows = tools
        .into_iter()
        .map(|(tool, id, label)| {
            let shown = !crate::interface::anchor_of(tool)
                .is_some_and(|anchor| crate::interface::model(cx).hidden(anchor));
            let this = cx.entity();
            Row::new(id, label)
                .control(controls::switch(
                    tool.tag(),
                    shown,
                    false,
                    move |on, _, cx| {
                        if let Some(anchor) = crate::interface::anchor_of(tool) {
                            crate::interface::set_hidden(
                                anchor,
                                !on,
                                lattice_settings::interface::Actor::Settings,
                                cx,
                            );
                            this.update(cx, |_, cx| cx.notify());
                        }
                    },
                ))
                .wrap(Wrap::Never)
                .render(width, cx)
        })
        .collect();
    div()
        .relative()
        .child(dialog.measure("titlebar-tools"))
        .child(controls::group(
            Some(t!("Title bar tools").into()),
            rows,
            cx,
        ))
        .into_any_element()
}
