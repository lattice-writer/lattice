//! The PDF in a window of its own: opened again when its project is shown
//! again, and leaving a right dock it shares with Project as it was.

use std::{path::Path, time::Duration};

use anyhow::{Context as _, Result};
use gpui::{App, AsyncApp, Entity};
use serde_json::json;
use trellis::model::{DockTarget, panel_of_view};

use super::{super::Steps, view_state};
use crate::{pdf::PdfView, scenario::Run};

impl Run {
    pub(super) async fn separate_window(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let windows = cx.update(|cx| cx.windows().len());
        let root = cx
            .update(|cx| self.shell.read(cx).root(cx))
            .context("no project is open")?;
        let remembered_open = || crate::pdf::preferences::get().window(&root).open;
        let in_window = |open: bool| {
            move |shell: &Entity<crate::shell::Shell>, cx: &mut App| {
                let count = if open { windows + 1 } else { windows };
                shell.read(cx).pdf().read(cx).in_window() == open && cx.windows().len() == count
            }
        };
        // From page 7 in the middle of the PDF, so neither viewer can land on
        // it by clamping to the end of the column.
        self.with_view(cx, |view, _, cx| view.go_to_page(6, cx))?;
        self.pause(cx, Duration::from_millis(400)).await;
        let at_page_seven = |view: &PdfView, _: &App| {
            view.page_count() == 12 && view.current_page() == 6 && view.visible_pages().start == 6
        };
        // The place each viewer was given, and where each one is.
        let place = |cx: &mut AsyncApp| {
            cx.update(|cx| format!("{:?}", self.live_view_of(cx).read(cx).view_place()))
        };
        let state = |cx: &mut AsyncApp| cx.update(|cx| view_state(self.live_view_of(cx).read(cx)));
        let carried_out = place(cx);
        self.detach_pdf(cx)?;
        let opened = self
            .wait_for(cx, Duration::from_secs(10), in_window(true))
            .await;
        let shown = self.wait_view(cx, 15, at_page_seven).await;
        let window_view = state(cx);
        let carried_back = place(cx);
        let remembered = remembered_open();
        self.dock_pdf(cx)?;
        let docked = self
            .wait_for(cx, Duration::from_secs(10), in_window(false))
            .await;
        let back = self.wait_view(cx, 15, at_page_seven).await;
        let panel_view = state(cx);
        let forgotten = !remembered_open();
        steps.check(
            "PDF: Open in separate window shows the PDF in a window of its own at the same page, and Return to workspace brings it back",
            opened && shown && docked && back,
            json!({
                "opened": opened,
                "shown": shown,
                "docked": docked,
                "back": back,
                "carried_out": carried_out,
                "window": window_view,
                "carried_back": carried_back,
                "panel": panel_view,
            }),
        );
        steps.check(
            "PDF: the project remembers its PDF in its own window, and Return to workspace clears that",
            remembered && forgotten,
            json!({ "remembered": remembered, "forgotten": forgotten }),
        );

        // Left in its own window (on page 7): another project shown takes the
        // window down and keeps the choice, and opens its own PDF at its
        // start; this project shown again opens its window again, behind the
        // workspace, at its PDF.
        self.detach_pdf(cx)?;
        let detached = self
            .wait_for(cx, Duration::from_secs(10), in_window(true))
            .await
            && remembered_open();
        let source = cx
            .update(|cx| {
                self.shell
                    .read(cx)
                    .pdf()
                    .read(cx)
                    .source()
                    .map(Path::to_path_buf)
            })
            .context("the live PDF has no file")?;
        let other = root.join("another-project");
        let other_pdf = other.join("main.pdf");
        std::fs::create_dir_all(&other)?;
        std::fs::copy(&source, &other_pdf)?;
        self.with_window(cx, |shell, window, cx| {
            let pdf = shell.read(cx).pdf().clone();
            pdf.update(cx, |pdf, cx| {
                pdf.show_project(other, Some(other_pdf), window, cx)
            });
        })?;
        let left = self
            .wait_for(cx, Duration::from_secs(10), in_window(false))
            .await;
        let kept = remembered_open();
        self.wait_view(cx, 15, |view, _| view.page_count() == 12)
            .await;
        self.pause(cx, Duration::from_millis(400)).await;
        let other_at_start = cx.update(|cx| {
            let view = self.live_view_of(cx);
            let view = view.read(cx);
            view.page_count() == 12 && view.current_page() == 0 && view.visible_pages().start == 0
        });
        let project = root.clone();
        self.with_window(cx, |shell, window, cx| {
            let pdf = shell.read(cx).pdf().clone();
            pdf.update(cx, |pdf, cx| {
                pdf.show_project(project, Some(source), window, cx)
            });
        })?;
        let restored = self
            .wait_for(cx, Duration::from_secs(10), in_window(true))
            .await;
        let restored_pages = self
            .wait_view(cx, 15, |view, _| view.page_count() == 12)
            .await;
        std::fs::remove_dir_all(root.join("another-project"))?;
        // Behind: the reopened window did not take the focus (on a locked
        // screen no window is active at all).
        let behind = cx.update(|cx| {
            let opened = self.shell.read(cx).pdf().read(cx).window_handle();
            opened.is_some() && cx.active_window() != opened
        });
        self.dock_pdf(cx)?;
        let docked = self
            .wait_for(cx, Duration::from_secs(10), in_window(false))
            .await
            && !remembered_open();
        steps.check(
            "PDF: another project shown opens its own PDF at its start, and a project that left its PDF in its own window opens it again behind the workspace",
            detached
                && left
                && kept
                && other_at_start
                && restored
                && restored_pages
                && behind
                && docked,
            json!({
                "detached": detached,
                "left": left,
                "kept": kept,
                "other_at_start": other_at_start,
                "restored": restored,
                "pages": restored_pages,
                "behind": behind,
                "docked": docked,
            }),
        );
        Ok(())
    }

    /// The PDF sharing a dock with Project: its own window takes it out
    /// (`detachPdf`), the dock keeping its width, and Return puts it back.
    pub(super) async fn separate_window_shared_dock(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        let windows = cx.update(|cx| cx.windows().len());
        // Project joins the PDF's panel, behind the PDF.
        let shared = self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| {
                let doc = shell.document(cx);
                let Some(pdf) = panel_of_view(&doc, "pdf").map(|panel| panel.id.clone()) else {
                    return false;
                };
                shell.engine_do(cx, |engine| {
                    engine.dock(
                        "project",
                        Some(DockTarget::Into {
                            into: pdf.clone(),
                            index: None,
                        }),
                    );
                    engine.select("pdf");
                });
                let doc = shell.document(cx);
                panel_of_view(&doc, "project").map(|panel| panel.id.clone())
                    == panel_of_view(&doc, "pdf").map(|panel| panel.id.clone())
            })
        })?;
        // Project's panel: its width, and the PDF on screen in it.
        let dock = |cx: &mut AsyncApp| {
            cx.update(|cx| {
                let shell = self.shell.read(cx);
                let doc = shell.document(cx);
                let panel = panel_of_view(&doc, "project").map(|panel| panel.id.clone());
                let width = panel
                    .as_deref()
                    .and_then(|panel| shell.workspace().read(cx).panel_bounds(panel))
                    .map(|bounds| bounds.size.width);
                let with_pdf = panel.is_some()
                    && panel_of_view(&doc, "pdf").map(|p| p.id.clone()) == panel
                    && shell.workspace().read(cx).engine().placement_of("pdf")
                        != trellis::runtime::engine::ViewPlacement::Hidden;
                (panel.is_some(), width, with_pdf)
            })
        };
        let in_window = |open: bool| {
            move |shell: &Entity<crate::shell::Shell>, cx: &mut App| {
                let count = if open { windows + 1 } else { windows };
                shell.read(cx).pdf().read(cx).in_window() == open && cx.windows().len() == count
            }
        };
        let before = dock(cx);
        self.detach_pdf(cx)?;
        let opened = self
            .wait_for(cx, Duration::from_secs(10), in_window(true))
            .await;
        self.pause(cx, Duration::from_millis(300)).await;
        let during = dock(cx);
        self.dock_pdf(cx)?;
        let docked = self
            .wait_for(cx, Duration::from_secs(10), in_window(false))
            .await;
        self.pause(cx, Duration::from_millis(300)).await;
        let after = dock(cx);

        // The layout as it was.
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.reset_layout(window, cx));
        })?;
        self.pause(cx, Duration::from_millis(300)).await;

        let shown = |state: &(bool, Option<gpui::Pixels>, bool)| json!({ "open": state.0, "width": format!("{:?}", state.1), "with_pdf": state.2 });
        // Windows lays the window out in fractional pixels: each relayout
        // lands the panel a few hundredths of a pixel from where it was
        // (497.03px against 497.11px on the hosted runner), so the width it
        // keeps is compared to half a pixel rather than to the exact value a
        // whole-pixel scale factor reproduces on macOS.
        let kept = |now: Option<gpui::Pixels>, was: Option<gpui::Pixels>| match (now, was) {
            (Some(now), Some(was)) => ((now - was) / gpui::px(1.0)).abs() < 0.5,
            (now, was) => now.is_none() && was.is_none(),
        };
        steps.check(
            "PDF: its own window takes it out of the panel it shares with Project, which keeps its width; Return puts it back",
            shared
                && opened
                && docked
                && before.0
                && before.2
                && during.0
                && !during.2
                && kept(during.1, before.1)
                && after.0 == before.0
                && after.2 == before.2
                && kept(after.1, before.1),
            json!({
                "shared": shared,
                "opened": opened,
                "docked": docked,
                "before": shown(&before),
                "during": shown(&during),
                "after": shown(&after),
            }),
        );
        Ok(())
    }

    /// Open in separate window.
    fn detach_pdf(&self, cx: &mut AsyncApp) -> Result<()> {
        self.with_window(cx, |shell, window, cx| {
            let pdf = shell.read(cx).pdf().clone();
            pdf.update(cx, |pdf, cx| pdf.detach(window, cx));
        })
    }

    /// Return to workspace, closing the window.
    fn dock_pdf(&self, cx: &mut AsyncApp) -> Result<()> {
        self.with_window(cx, |shell, window, cx| {
            let pdf = shell.read(cx).pdf().clone();
            pdf.update(cx, |pdf, cx| pdf.dock(true, window, cx));
        })
    }
}
