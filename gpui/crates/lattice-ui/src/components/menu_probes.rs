//! The menus a scripted run records (`record_menus`), and what one shows
//! now (`menu_snapshot`): its reachable rows, the lit row and the row whose
//! secondary glyph the keys are on.

use gpui::{App, Bounds, ElementId, Entity, Global, Pixels, SharedString};

use crate::fluid_hover::FluidHover;

/// The menus drawn while a scripted run records them ([`record_menus`]):
/// each menu's latest frame, by its id, the newest last.
#[derive(Default)]
pub(super) struct MenuProbes(pub(super) Vec<(ElementId, MenuProbe)>);

impl Global for MenuProbes {}

pub(super) struct MenuProbe {
    pub(super) labels: Vec<Option<SharedString>>,
    pub(super) hover: FluidHover,
    pub(super) secondary: Entity<Option<usize>>,
}

/// What a menu shows now, for a scripted check.
#[derive(Clone, Debug, Default)]
pub struct MenuSnapshot {
    /// The rows the pointer and keys can reach, laid out in the last frame:
    /// index, label, and bounds in window coordinates.
    pub rows: Vec<(usize, SharedString, Bounds<Pixels>)>,
    /// The row the fill is on.
    pub lit: Option<usize>,
    /// The row whose secondary glyph the keys are on.
    pub on_secondary: Option<usize>,
}

/// Record every menu drawn from now on, for [`menu_snapshot`]. Only a
/// scripted run calls it; a menu records nothing otherwise.
pub fn record_menus(cx: &mut App) {
    if !cx.has_global::<MenuProbes>() {
        cx.set_global(MenuProbes::default());
    }
}

/// The menu drawn last with a row labelled `label`, as it shows now.
pub fn menu_snapshot(label: &str, cx: &App) -> Option<MenuSnapshot> {
    let (_, probe) = cx
        .try_global::<MenuProbes>()?
        .0
        .iter()
        .rev()
        .find(|(_, probe)| {
            probe
                .labels
                .iter()
                .any(|row| row.as_ref().is_some_and(|row| row == label))
        })?;
    let hover = probe.hover.snapshot(cx);
    Some(MenuSnapshot {
        rows: hover
            .rows
            .into_iter()
            .filter_map(|(ix, bounds, _)| {
                let label = probe.labels.get(ix).cloned().flatten()?;
                Some((ix, label, bounds))
            })
            .collect(),
        lit: hover.lit,
        on_secondary: *probe.secondary.read(cx),
    })
}
