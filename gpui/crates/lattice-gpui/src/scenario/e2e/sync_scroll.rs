//! Sync scrolling between the source and the docked PDF, driven by native
//! wheel events: each pane follows the other while the one under the wheel
//! stays put; the source changes to the `.tex` file the PDF rests in,
//! reusing one preview tab and taking the keyboard only from the source; and
//! a `.typ` file follows both ways too.
//!
//! Where a pane is, is read off the documents themselves, not off the table
//! under test: every paragraph starts with a mark, found in the source by its
//! line and in the PDF by PDFium's text.

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::{Context as _, Result, anyhow};
use gpui::{AsyncApp, Entity, Focusable as _, Modifiers};
use serde_json::json;

use super::Steps;
use crate::{
    editor_panel::EditorPanel,
    native,
    pdf::{PdfEngine, preferences},
    scenario::Run,
};

/// Paragraphs in each file.
const PARAGRAPHS: usize = 24;

/// One wheel event, about a paragraph's height in either pane.
const NOTCH: i32 = 100;

/// A paragraph's mark, where it starts in its source and in the PDF. Its
/// place in the list is its place in reading order.
struct Mark {
    file: &'static str,
    /// 0-based.
    line: f64,
    /// (1-based page, PDF points down it).
    page: (u32, f64),
}

/// `PARAGRAPHS` paragraphs of one line each, wrapped over several rows by the
/// editor and the typesetter alike, and each mark's text and 0-based line.
fn paragraphs(letter: char, first_line: usize) -> (String, Vec<(String, f64)>) {
    let filler = "The measured values stay within the stated bounds for every sample that was \
                  taken, and the remaining spread follows from the way each sample was prepared \
                  and stored before the reading. "
        .repeat(2);
    let mut text = String::new();
    let mut marks = Vec::new();
    for n in 0..PARAGRAPHS {
        let mark = format!("Q{letter}{n:02}q");
        marks.push((mark.clone(), (first_line + 2 * n) as f64));
        text.push_str(&format!("{mark} {filler}\n\n"));
    }
    (text, marks)
}

impl Run {
    async fn sync_scroll(&self, cx: &mut AsyncApp, steps: &mut Steps, root: &Path) -> Result<()> {
        let result = self.sync_scroll_steps(cx, steps, root).await;
        // The switch is kept in the PDF's preferences, which no baseline
        // restores, and main.tex takes the live PDF back.
        preferences::update(|preferences| preferences.sync_scroll = None);
        self.open(cx, &root.join("main.tex"), Some(1))?;
        self.flushed(cx).await;
        self.build(cx).await?;
        result
    }

    async fn sync_scroll_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        // The preamble takes lines 0 and 1.
        let (main, main_marks) = paragraphs('a', 2);
        let (one, one_marks) = paragraphs('b', 0);
        let (two, two_marks) = paragraphs('c', 0);
        std::fs::write(
            root.join("sync-check.tex"),
            format!(
                "\\documentclass{{article}}\n\\begin{{document}}\n{main}\\input{{sync-one}}\n\\input{{sync-two}}\n\\end{{document}}\n"
            ),
        )?;
        std::fs::write(root.join("sync-one.tex"), one)?;
        std::fs::write(root.join("sync-two.tex"), two)?;
        let editor = self.open(cx, &root.join("sync-check.tex"), Some(1))?;
        self.flushed(cx).await;
        let (built, _) = self.build(cx).await?;
        let shown = self.wait_pdf_of(cx, "sync-check.tex").await;
        if !(built && shown) {
            steps.check(
                "sync scrolling: the three-file document builds",
                false,
                json!({ "built": built, "shown": shown }),
            );
            return Ok(());
        }
        let marks = self
            .find_marks(
                cx,
                &root.join("sync-check.pdf"),
                &[
                    ("sync-check.tex", &main_marks),
                    ("sync-one.tex", &one_marks),
                    ("sync-two.tex", &two_marks),
                ],
            )
            .await?;

        // The switch is refused until the compile's table is in.
        for _ in 0..20 {
            if preferences::sync_scroll() {
                break;
            }
            self.with_window(cx, |_, window, cx| {
                match cx.build_action("lattice::ToggleSyncScroll", None) {
                    Ok(action) => window.dispatch_action(action, cx),
                    Err(error) => log::error!("no action to switch sync scrolling: {error}"),
                }
            })?;
            self.real_time(
                cx,
                Duration::from_millis(250),
                "the compile's table arrives",
            )
            .await;
        }
        steps.check(
            "sync scrolling: Sync scrolling switches on once the document is compiled",
            preferences::sync_scroll(),
            json!({}),
        );

        self.both_ways(cx, steps, "LaTeX", &editor, &marks).await?;
        self.changes_file(cx, steps, &editor, &marks).await?;
        self.typst_both_ways(cx, steps, root).await
    }

    async fn wait_pdf_of(&self, cx: &mut AsyncApp, document: &str) -> bool {
        self.wait_for(cx, Duration::from_secs(60), |shell, cx| {
            let shell = shell.read(cx);
            !shell.building()
                && shell.live_document() == Some(document)
                && shell.pdf().read(cx).page_count(cx) > 0
        })
        .await
    }

    /// Where each file's marks are in the compiled `pdf`, in reading order.
    async fn find_marks(
        &self,
        cx: &mut AsyncApp,
        pdf: &Path,
        files: &[(&'static str, &[(String, f64)])],
    ) -> Result<Vec<Mark>> {
        let engine = cx
            .update(PdfEngine::global)
            .map_err(|error| anyhow!("{error}"))?;
        let doc = engine.new_document();
        let info = engine.open(doc, std::fs::read(pdf)?).await??;
        let mut pages = Vec::new();
        for page in 0..info.page_sizes.len() {
            pages.push(engine.text(doc, info.generation, page).await??);
        }
        engine.close(doc);
        let mut marks = Vec::new();
        for &(file, wanted) in files {
            for (mark, line) in wanted {
                let wanted: Vec<char> = mark.chars().collect();
                let page = pages.iter().enumerate().find_map(|(page, text)| {
                    let at = text
                        .chars
                        .windows(wanted.len())
                        .position(|run| run.iter().map(|ch| ch.ch).eq(wanted.iter().copied()))?;
                    Some((page as u32 + 1, f64::from(text.chars[at].y0)))
                });
                let page = page.with_context(|| format!("{mark} is not in {}", pdf.display()))?;
                marks.push(Mark {
                    file,
                    line: *line,
                    page,
                });
            }
        }
        anyhow::ensure!(
            marks.is_sorted_by(|a, b| a.page <= b.page),
            "the marks are not in reading order in {}",
            pdf.display()
        );
        Ok(marks)
    }

    /// The paragraph in the middle of the PDF's view.
    fn pdf_paragraph(&self, cx: &mut AsyncApp, marks: &[Mark]) -> usize {
        let middle = cx.update(|cx| {
            let view = self.shell.read(cx).pdf().read(cx).live_view().clone();
            view.read(cx).middle_place().map(|(page, y, _)| (page, y))
        });
        let Some(middle) = middle else { return 0 };
        marks
            .partition_point(|mark| mark.page <= middle)
            .saturating_sub(1)
    }

    /// The paragraph in the middle of `editor`'s view, of those in its file.
    fn source_paragraph(
        &self,
        cx: &mut AsyncApp,
        editor: &Entity<EditorPanel>,
        marks: &[Mark],
    ) -> usize {
        let (file, line) = cx.update(|cx| {
            let file = editor.read(cx).relative().to_string();
            (file, editor.update(cx, |editor, cx| editor.middle_line(cx)))
        });
        let line = line.unwrap_or(0.);
        marks
            .iter()
            .enumerate()
            .filter(|(_, mark)| mark.file == file && mark.line <= line)
            .map(|(index, _)| index)
            .next_back()
            .or_else(|| marks.iter().position(|mark| mark.file == file))
            .unwrap_or(0)
    }

    fn source_top(&self, cx: &mut AsyncApp, editor: &Entity<EditorPanel>) -> f64 {
        cx.update(|cx| {
            let editor = editor.read(cx).editor().clone();
            editor.update(cx, |editor, cx| editor.scroll_position(cx).y)
        })
    }

    fn pdf_top(&self, cx: &mut AsyncApp) -> f32 {
        cx.update(|cx| {
            let view = self.shell.read(cx).pdf().read(cx).live_view().clone();
            view.read(cx).scroll_top()
        })
    }

    /// Wheel over `editor`, down for a negative `dy`. Gives the row the wheel
    /// itself left the view at, read before any frame, so before the other
    /// pane can have answered it.
    async fn wheel_source(
        &self,
        cx: &mut AsyncApp,
        editor: &Entity<EditorPanel>,
        dy: i32,
    ) -> Result<f64> {
        let bounds = cx
            .update(|cx| editor.read(cx).editor().read(cx).last_bounds().copied())
            .context("the source has not been drawn")?;
        native::send_wheel(self.native(cx)?, bounds.center(), dy)?;
        let left = self.source_top(cx, editor);
        self.flushed(cx).await;
        Ok(left)
    }

    /// Wheel over the PDF's pages, down for a negative `dy`.
    async fn wheel_pdf(&self, cx: &mut AsyncApp, dy: i32) -> Result<()> {
        let center = cx.update(|cx| {
            let view = self.shell.read(cx).pdf().read(cx).live_view().clone();
            view.read(cx).pages_center()
        });
        native::send_wheel(self.native(cx)?, center, dy)?;
        self.flushed(cx).await;
        Ok(())
    }

    /// Wheel the PDF until paragraph `to` is at its middle or just past it,
    /// and give how many wheel events that took.
    async fn wheel_pdf_to(&self, cx: &mut AsyncApp, marks: &[Mark], to: usize) -> Result<usize> {
        let down = self.pdf_paragraph(cx, marks) < to;
        for notches in 0..80 {
            let at = self.pdf_paragraph(cx, marks);
            if (down && at >= to) || (!down && at <= to) {
                return Ok(notches);
            }
            self.wheel_pdf(cx, if down { -NOTCH } else { NOTCH })
                .await?;
        }
        anyhow::bail!(
            "the PDF's wheel stopped at paragraph {}, short of {to}",
            self.pdf_paragraph(cx, marks)
        )
    }

    /// Let a glide land, then give a pane that should stay put the time to
    /// move if it were going to.
    async fn rest(&self, cx: &mut AsyncApp, editor: &Entity<EditorPanel>) {
        for _ in 0..2 {
            self.settled(cx, |cx| {
                let view = self.shell.read(cx).pdf().read(cx).live_view().clone();
                let top = view.read(cx).scroll_top();
                let editor = editor.read(cx).editor().clone();
                (
                    top,
                    editor.update(cx, |editor, cx| editor.scroll_position(cx).y),
                )
            })
            .await;
            self.real_time(cx, Duration::from_millis(600), "nothing scrolls back")
                .await;
        }
    }

    /// The source wheeled on, well past where the PDF already is, then the PDF
    /// further still: the other pane goes there, and the wheeled one stays.
    async fn both_ways(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        kind: &str,
        editor: &Entity<EditorPanel>,
        marks: &[Mark],
    ) -> Result<()> {
        let start = self.pdf_paragraph(cx, marks);
        // The source's paragraph, and then the PDF's, to wheel to.
        let to = (start + 5, start + 12);
        // Where a pane that leads must end up: where it was, plus what the
        // wheel events moved it. Anything else is the other pane leading back.
        let from = self.source_top(cx, editor);
        let (mut notches, mut step) = (0, 0.);
        for _ in 0..80 {
            if self.source_paragraph(cx, editor, marks) >= to.0 {
                break;
            }
            let left = self.wheel_source(cx, editor, -NOTCH).await?;
            if notches == 0 {
                step = left - from;
            }
            notches += 1;
        }
        self.rest(cx, editor).await;
        let (source, pdf) = (
            self.source_paragraph(cx, editor, marks),
            self.pdf_paragraph(cx, marks),
        );
        let kept = self.source_top(cx, editor);
        let wheeled = from + f64::from(notches) * step;
        steps.check(
            &format!("sync scrolling: the {kind} source wheeled down brings the PDF to the same paragraph"),
            source >= to.0 && pdf.abs_diff(source) <= 1 && pdf > start + 3,
            json!({ "source": source, "pdf": pdf, "pdf_before": start }),
        );
        steps.check(
            &format!("sync scrolling: the {kind} source that leads stays where the wheel left it"),
            step > 0. && (kept - wheeled).abs() < 0.01 && pdf > start + 3,
            json!({ "wheeled_to": wheeled, "after": kept, "notches": notches }),
        );

        let before = self.source_paragraph(cx, editor, marks);
        let from = self.pdf_top(cx);
        let notches = self.wheel_pdf_to(cx, marks, to.1).await?;
        let wheeled = from + notches as f32 * NOTCH as f32;
        self.rest(cx, editor).await;
        let (source, pdf) = (
            self.source_paragraph(cx, editor, marks),
            self.pdf_paragraph(cx, marks),
        );
        let kept = self.pdf_top(cx);
        steps.check(
            &format!("sync scrolling: the {kind} PDF wheeled down brings the source to the same paragraph"),
            pdf >= to.1 && source.abs_diff(pdf) <= 1 && source > before + 3,
            json!({ "pdf": pdf, "source": source, "source_before": before }),
        );
        steps.check(
            &format!("sync scrolling: the {kind} PDF that leads stays where the wheel left it"),
            (kept - wheeled).abs() < 0.5 && source > before + 3,
            json!({ "wheeled_to": wheeled, "after": kept, "notches": notches }),
        );
        Ok(())
    }

    /// Wait for the source in front to be `file`, then for the panes to rest.
    async fn source_changed_to(
        &self,
        cx: &mut AsyncApp,
        file: &str,
    ) -> Result<Entity<EditorPanel>> {
        self.wait_for(cx, Duration::from_secs(10), |shell, cx| {
            shell
                .read(cx)
                .active_editor_path(cx)
                .is_some_and(|path| path.ends_with(file))
        })
        .await;
        let editor = cx
            .update(|cx| self.shell.read(cx).active_editor())
            .context("no source in front")?;
        self.rest(cx, &editor).await;
        Ok(editor)
    }

    /// Whether the keyboard is in `editor`.
    fn keyboard_in(&self, cx: &mut AsyncApp, editor: &Entity<EditorPanel>) -> Result<bool> {
        let editor = editor.clone();
        self.with_window(cx, move |_, window, cx| {
            editor.focus_handle(cx).contains_focused(window, cx)
        })
    }

    /// The PDF wheeled on into the second and third files: the source changes
    /// to each in one preview tab, and takes the keyboard along only when the
    /// source had it.
    async fn changes_file(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        main: &Entity<EditorPanel>,
        marks: &[Mark],
    ) -> Result<()> {
        let state = |cx: &mut AsyncApp, key: &str| {
            let key = key.to_string();
            cx.update(|cx| self.shell.read(cx).tab_state(&key, cx))
        };
        let strip = |cx: &mut AsyncApp, panel: &str| {
            let panel = panel.to_string();
            cx.update(|cx| self.shell.read(cx).strip_documents(&panel, cx))
        };
        let panel = state(cx, "sync-check.tex")
            .context("sync-check.tex has a tab")?
            .0;
        let before = strip(cx, &panel);

        let had = self.keyboard_in(cx, main)?;
        let from = self.pdf_top(cx);
        let notches = self.wheel_pdf_to(cx, marks, PARAGRAPHS + 10).await?;
        let wheeled = from + notches as f32 * NOTCH as f32;
        let one = self.source_changed_to(cx, "sync-one.tex").await?;
        let (source, pdf) = (
            self.source_paragraph(cx, &one, marks),
            self.pdf_paragraph(cx, marks),
        );
        let tab = state(cx, "sync-one.tex");
        let after_one = strip(cx, &panel);
        let keyboard = self.keyboard_in(cx, &one)?;
        steps.check(
            "sync scrolling: the PDF resting in another .tex file changes the source to it, in a preview tab, at the same paragraph",
            tab.as_ref().is_some_and(|(_, _, preview, _)| *preview)
                && after_one.len() == before.len() + 1
                && source.abs_diff(pdf) <= 1
                && (self.pdf_top(cx) - wheeled).abs() < 0.5,
            json!({ "tab": tab, "before": before, "strip": after_one, "source": source, "pdf": pdf, "pdf_wheeled_to": wheeled, "pdf_top": self.pdf_top(cx) }),
        );
        steps.check(
            "sync scrolling: the source that had the keyboard hands it to the file that takes its place",
            had && keyboard,
            json!({ "had": had, "has": keyboard }),
        );

        self.wheel_pdf_to(cx, marks, 2 * PARAGRAPHS + 10).await?;
        let two = self.source_changed_to(cx, "sync-two.tex").await?;
        let tab = state(cx, "sync-two.tex");
        let after_two = strip(cx, &panel);
        let expected: Vec<String> = after_one
            .iter()
            .map(|key| key.replace("sync-one.tex", "sync-two.tex"))
            .collect();
        let (source, pdf) = (
            self.source_paragraph(cx, &two, marks),
            self.pdf_paragraph(cx, marks),
        );
        steps.check(
            "sync scrolling: the next file takes the same preview tab",
            tab.as_ref().is_some_and(|(_, _, preview, _)| *preview)
                && state(cx, "sync-one.tex").is_none()
                && after_two == expected
                && source.abs_diff(pdf) <= 1,
            json!({ "tab": tab, "before": after_one, "strip": after_two, "source": source, "pdf": pdf }),
        );

        // The reader clicks in the PDF, then reads back up into the second file.
        let center = cx.update(|cx| {
            let view = self.shell.read(cx).pdf().read(cx).live_view().clone();
            view.read(cx).pages_center()
        });
        self.click_with(cx, center, Modifiers::default()).await?;
        self.flushed(cx).await;
        let in_pdf = self.with_window(cx, |shell, window, cx| {
            let view = shell.read(cx).pdf().read(cx).live_view().clone();
            view.focus_handle(cx).contains_focused(window, cx)
        })?;
        let held = self.with_window(cx, |_, window, cx| window.focused(cx))?;
        self.wheel_pdf_to(cx, marks, PARAGRAPHS + 12).await?;
        let one = self.source_changed_to(cx, "sync-one.tex").await?;
        let still = self.with_window(cx, |_, window, cx| window.focused(cx))?;
        let taken = self.keyboard_in(cx, &one)?;
        let file = cx.update(|cx| one.read(cx).relative().to_string());
        steps.check(
            "sync scrolling: with the keyboard outside the source, the file changes and the keyboard stays where it was",
            in_pdf && file == "sync-one.tex" && held.is_some() && still == held && !taken,
            json!({ "in_pdf": in_pdf, "file": file, "same_focus": still == held, "source_took_it": taken }),
        );
        self.snapshot(cx, "sync-scroll-latex").await;
        Ok(())
    }

    /// A `.typ` file, typeset by the Typst helper, follows both ways.
    async fn typst_both_ways(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let (text, marks) = paragraphs('t', 0);
        let source = root.join("sync-notes.typ");
        std::fs::write(&source, text)?;
        let editor = self.open(cx, &source, Some(1))?;
        self.flushed(cx).await;
        // Run on its own, the module installs Typst support itself, as the
        // typst module does.
        if cx.update(|cx| crate::typst::binary(cx).is_none()) {
            self.use_stand_in_typst(cx)?;
            self.with_window(cx, |shell, window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.build(&crate::shell::Build, window, cx)
                })
            })?;
            self.wait_for(cx, Duration::from_secs(10), |_, cx| {
                crate::confirm::install(cx).read(cx).is_open()
            })
            .await;
            self.with_window(cx, |_, window, cx| {
                crate::confirm::install(cx).update(cx, |host, cx| host.accept(window, cx))
            })?;
        } else {
            self.build(cx).await?;
        }
        let shown = self.wait_pdf_of(cx, "sync-notes.typ").await;
        if !shown {
            steps.check(
                "sync scrolling: the .typ document builds",
                false,
                json!({ "shown": shown }),
            );
            return Ok(());
        }
        let marks = self
            .find_marks(
                cx,
                &root.join("sync-notes.pdf"),
                &[("sync-notes.typ", &marks)],
            )
            .await?;
        self.rest(cx, &editor).await;
        self.both_ways(cx, steps, "Typst", &editor, &marks).await?;
        self.snapshot(cx, "sync-scroll-typst").await;
        Ok(())
    }
}

pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Build,
    rank: 50,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/shell/scroll_sync",
        "gpui/crates/lattice-gpui/src/editor_panel/scroll_sync",
        "gpui/crates/lattice-gpui/src/pdf/view/follow",
        "gpui/crates/lattice-gpui/src/shell/tab_policy",
        "src-tauri/lattice-core/src/latex/scroll_follow",
        "src-tauri/lattice-core/src/latex/synctex",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.sync_scroll(cx, steps, &fixture.root)),
};
