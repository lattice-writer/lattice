//! The status bar's word count with an abstract (`build/word_count.rs`,
//! `build/word_count_item.rs`): an abstract typed into the root document and
//! saved splits the footer into "Body N · Abstract M", read off the
//! drawn bar, and taking it out again brings back the one total.

use std::time::Duration;

use anyhow::{Context as _, Result};
use gpui::AsyncApp;
use serde_json::json;

use super::{Fixture, Steps};
use crate::{build::word_count::format_count, scenario::Run};

const ABSTRACT: &str = "\\begin{abstract}\nSix words make up this abstract.\n\\end{abstract}\n";

impl Run {
    async fn word_count_split(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        fixture: &Fixture,
    ) -> Result<()> {
        let main = fixture.root.join("main.tex");
        let text = std::fs::read_to_string(&main)?;
        let with_abstract = text.replacen(
            "\\begin{document}\n",
            &format!("\\begin{{document}}\n{ABSTRACT}"),
            1,
        );
        let editor = self.open(cx, &main, Some(1))?;
        let before = self.builds(cx);
        self.save_text(cx, &editor, &with_abstract).await?;
        let split = self
            .wait_for(cx, Duration::from_secs(20), |shell, cx| {
                shell
                    .read(cx)
                    .words()
                    .read(cx)
                    .count()
                    .is_some_and(|count| count.abstract_words.is_some())
            })
            .await;
        self.built_after(cx, before).await;
        let count = cx.update(|cx| self.shell.read(cx).words().read(cx).count().cloned());
        let bar = self.status_words(cx).await?;
        let expected = count.as_ref().and_then(|count| {
            let abstract_words = count.abstract_words?;
            let mark = if count.source == "texcount" {
                ""
            } else {
                "≈"
            };
            Some(format!(
                "Body {mark}{} · Abstract {mark}{}",
                format_count((count.total - abstract_words) as usize),
                format_count(abstract_words as usize)
            ))
        });
        steps.check(
            "a manuscript with an abstract shows its body and abstract apart in the status bar",
            split
                && with_abstract != text
                && count
                    .as_ref()
                    .is_some_and(|count| count.abstract_words.is_some_and(|words| words >= 6))
                && expected.as_deref() == Some(bar.as_str()),
            json!({ "bar": bar, "expected": expected, "count": count }),
        );

        self.word_count_shots(cx).await?;

        let before = self.builds(cx);
        self.save_text(cx, &editor, &text).await?;
        let single = self
            .wait_for(cx, Duration::from_secs(20), |shell, cx| {
                shell
                    .read(cx)
                    .words()
                    .read(cx)
                    .count()
                    .is_some_and(|count| count.abstract_words.is_none())
            })
            .await;
        self.built_after(cx, before).await;
        let bar = self.status_words(cx).await?;
        steps.check(
            "without the abstract the status bar shows the manuscript's one total again",
            single && bar.starts_with("Manuscript ") && bar.ends_with(" words"),
            json!({ "bar": bar }),
        );

        // LEO-224: the same abstract written from outside Lattice and taken
        // out again, with no save here: the open editor reloads each, and the
        // count follows the disk.
        let before = self.builds(cx);
        std::fs::write(&main, &with_abstract)?;
        let split = self
            .wait_for(cx, Duration::from_secs(20), |shell, cx| {
                shell
                    .read(cx)
                    .words()
                    .read(cx)
                    .count()
                    .is_some_and(|count| count.abstract_words.is_some())
            })
            .await;
        self.built_after(cx, before).await;
        let bar = self.status_words(cx).await?;
        steps.check(
            "an abstract written into the open file from outside splits the status bar",
            split && bar.starts_with("Body ") && bar.contains(" · Abstract "),
            json!({ "bar": bar }),
        );
        let before = self.builds(cx);
        std::fs::write(&main, &text)?;
        let single = self
            .wait_for(cx, Duration::from_secs(20), |shell, cx| {
                editor.read(cx).text(cx) == text
                    && shell
                        .read(cx)
                        .words()
                        .read(cx)
                        .count()
                        .is_some_and(|count| count.abstract_words.is_none())
            })
            .await;
        self.built_after(cx, before).await;
        let bar = self.status_words(cx).await?;
        steps.check(
            "an abstract removed from the open file from outside leaves the one total",
            single && bar.starts_with("Manuscript ") && bar.ends_with(" words"),
            json!({ "bar": bar }),
        );
        self.close_tab(cx, editor)?;
        Ok(())
    }

    /// The editor's text set to `text` and saved, as a save after typing it.
    async fn save_text(
        &self,
        cx: &mut AsyncApp,
        editor: &gpui::Entity<crate::editor_panel::EditorPanel>,
        text: &str,
    ) -> Result<()> {
        self.with_window(cx, {
            let (editor, text) = (editor.clone(), text.to_string());
            move |_, window, cx| {
                editor.update(cx, |panel, cx| {
                    panel
                        .editor()
                        .update(cx, |editor, cx| editor.set_text(text, window, cx))
                })
            }
        })?;
        let save = cx.update(|cx| editor.update(cx, |editor, cx| editor.save(cx)));
        save.await?;
        Ok(())
    }

    /// With `LATTICE_E2E_SHOTS=DIR` (and the `offscreen-shots` feature) the
    /// window is saved with the split bar, then with its popover open, in
    /// dark and light.
    async fn word_count_shots(&self, cx: &mut AsyncApp) -> Result<()> {
        if std::env::var_os("LATTICE_E2E_SHOTS").is_none() {
            return Ok(());
        }
        use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};
        use lattice_ui::{Appearance, LatticeTheme};
        for (appearance, suffix) in [(Appearance::Dark, "dark"), (Appearance::Light, "light")] {
            cx.update(|cx| LatticeTheme::set_appearance(appearance, cx));
            self.pause(cx, Duration::from_millis(300)).await;
            self.snapshot(cx, &format!("word-count-split-{suffix}"))
                .await;
            let words = lattice_ui::parity::regions()
                .get("status/words")
                .and_then(|region| region.bounds)
                .context("the word count was not drawn")?;
            self.with_window(cx, move |_, window, cx| {
                let position = words.center();
                window.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Left,
                        position,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }),
                    cx,
                );
                window.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        position,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }),
                    cx,
                );
            })?;
            self.pause(cx, Duration::from_millis(500)).await;
            self.snapshot(cx, &format!("word-count-split-popover-{suffix}"))
                .await;
            let escape =
                gpui::Keystroke::parse("escape").map_err(|error| anyhow::anyhow!("{error}"))?;
            self.with_window(cx, move |_, window, cx| {
                window.dispatch_keystroke(escape, cx);
            })?;
            self.pause(cx, Duration::from_millis(400)).await;
        }
        Ok(())
    }

    /// The word count's text as the status bar draws it, its runs in
    /// reading order.
    async fn status_words(&self, cx: &mut AsyncApp) -> Result<String> {
        lattice_ui::parity::enable();
        lattice_ui::parity::forget("status/words");
        cx.update(|cx| cx.refresh_windows());
        self.pause(cx, Duration::from_millis(300)).await;
        let region = lattice_ui::parity::regions()
            .remove("status/words")
            .context("the word count was not drawn")?;
        Ok(region
            .texts
            .values()
            .filter_map(|look| look.content.as_ref().map(|text| text.to_string()))
            .collect::<Vec<_>>()
            .join(" "))
    }
}

/// This file's registration as the e2e module `word_count_split`
/// (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Build,
    rank: 94,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/build/word_count.rs",
        "gpui/crates/lattice-gpui/src/build/word_count_item.rs",
        "src-tauri/lattice-core/src/texcount.rs",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.word_count_split(cx, steps, fixture)),
};
