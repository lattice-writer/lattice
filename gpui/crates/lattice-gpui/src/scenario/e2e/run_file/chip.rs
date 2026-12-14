//! The build chip as the `run_file` steps read and press it: its label and
//! place come from the parity probe, which holds the last chip drawn.

use std::time::Duration;

use anyhow::Result;
use gpui::AsyncApp;

use crate::scenario::Run;

/// The chip's label as drawn, from the parity probe of its text.
pub(super) fn chip_label() -> Option<String> {
    let regions = lattice_ui::parity::regions();
    let text = regions.get("build-chip")?.texts.get(&0)?;
    text.content.as_ref().map(|label| label.to_string())
}

/// Whether `label` is one the chip draws for the build, never Run or Stop:
/// Build before a build or while one runs, then the last one's time
/// ("0.3 s") or Failed (`editor_status::chip_face`).
pub(super) fn build_face(label: Option<&str>) -> bool {
    label.is_some_and(|label| {
        label == "Build"
            || label == "Failed"
            || label
                .strip_suffix(" s")
                .is_some_and(|seconds| seconds.parse::<f32>().is_ok())
    })
}

impl Run {
    /// Press the build chip with the pointer, as the writer does.
    pub(super) async fn press_chip(&self, cx: &mut AsyncApp) -> Result<bool> {
        self.wait_for(cx, Duration::from_secs(5), |_, _| {
            lattice_ui::parity::regions()
                .get("build-chip")
                .is_some_and(|region| region.bounds.is_some())
        })
        .await;
        self.flushed(cx).await;
        let Some(bounds) = lattice_ui::parity::regions()
            .get("build-chip")
            .and_then(|region| region.bounds)
        else {
            return Ok(false);
        };
        self.click_at(cx, bounds.center())?;
        Ok(true)
    }
}
