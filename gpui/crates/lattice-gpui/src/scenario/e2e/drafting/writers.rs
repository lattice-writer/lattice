//! The writers that bypass the editor's own input, each tried during a draft
//! and again after it, so a refusal is told apart from a call that does
//! nothing anyway; and time running out under a composition.

use std::{path::Path, time::Duration};

use anyhow::{Context as _, Result, anyhow, ensure};
use gpui::{AsyncApp, Entity};
use lattice_core::project::NameConflict;
use serde_json::json;

use super::super::Steps;
use crate::{
    editor_panel::EditorPanel,
    history::review_mode::store,
    native,
    scenario::Run,
    shell::{commands::ReplaceInProject, import_conflict},
};

const TEX: &str = "\\documentclass{article}\n\\begin{document}\nSome token here.\nBottomm line.\n\\end{document}\n";
const IMPORTED: &str = "imported over the draft";
const PAIRS: &str = "{$[(\"\\begin{x}";

impl Run {
    pub(super) async fn drafting_time_up(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        editor: &Entity<EditorPanel>,
    ) -> Result<()> {
        let original = cx.update(|cx| editor.read(cx).text_and_caret(cx).0);
        self.select(cx, editor, 0, 0)?;
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| editor.start_draft(5, window, cx))
        })?;
        self.flushed(cx).await;
        native::set_marked(self.native(cx)?, "shijian")?;
        cx.update(|cx| editor.update(cx, |editor, _| editor.expire_draft()));
        self.real_time(cx, Duration::from_millis(800), "the clock ticks")
            .await;
        let waited = cx.update(|cx| editor.read(cx).drafting(cx));
        native::compose(self.native(cx)?, "shijian", "时间")?;
        self.real_time(cx, Duration::from_millis(800), "the clock ticks")
            .await;
        let ended = !cx.update(|cx| editor.read(cx).drafting(cx));
        let text = self.editor_text(cx, editor);
        steps.check(
            "drafting: time running out waits for the composition, then ends",
            waited && ended && text == format!("时间{original}"),
            json!({ "waited": waited, "ended": ended, "text": text }),
        );
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| {
                let len = editor.text_and_caret(cx).0.len();
                editor.replace_range(0, len, &original, 0, window, cx)
            })
        })?;
        self.flushed(cx).await;
        Ok(())
    }

    pub(super) async fn drafting_writers(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let spellcheck = cx.update(|cx| crate::settings::get(cx).appearance.editor_spellcheck);
        cx.update(|cx| crate::settings::update_appearance(cx, |a| a.editor_spellcheck = true));
        let file = root.join("chapters/drafting-writers.tex");
        std::fs::write(&file, TEX)?;
        let result = self.drafting_writer_steps(cx, steps, root, &file).await;
        cx.update(|cx| {
            crate::settings::update_appearance(cx, |a| a.editor_spellcheck = spellcheck)
        });
        std::fs::remove_file(&file).ok();
        // The watcher closes the deleted file's tab a moment later.
        self.wait_for(cx, Duration::from_secs(10), |shell, cx| {
            shell.update(cx, |shell, cx| shell.open_editor(&file, cx).is_none())
        })
        .await;
        result
    }

    async fn drafting_writer_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
        file: &Path,
    ) -> Result<()> {
        let editor = self.open(cx, file, Some(1))?;
        self.flushed(cx).await;
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| shell.toggle_review_mode(cx))
        })?;
        self.wait_for(cx, Duration::from_secs(5), |_, cx| {
            editor.read(cx).review_bar_state(cx).is_some()
        })
        .await;
        let spelling = cx
            .update(|cx| editor.read(cx).spelling().cloned())
            .context("no spell check")?;
        self.wait_for(cx, Duration::from_secs(10), {
            let spelling = spelling.clone();
            move |_, cx| !spelling.read(cx).misspellings(cx).is_empty()
        })
        .await;
        let misspelling = cx
            .update(|cx| spelling.read(cx).misspellings(cx))
            .into_iter()
            .find(|found| found.word == "Bottomm")
            .context("Bottomm is not marked")?;

        let at = TEX.find("Some").context("no line to write on")?;
        self.select(cx, &editor, at, at)?;
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| editor.start_draft(0, window, cx))
        })?;
        self.flushed(cx).await;
        for character in PAIRS.chars() {
            self.type_text(cx, &character.to_string()).await?;
        }
        self.flushed(cx).await;
        let mut expected = TEX.to_string();
        expected.insert_str(at, PAIRS);
        let typed = self.editor_text(cx, &editor);
        steps.check(
            "drafting: brackets, quotes, math and environments close nothing by themselves",
            typed == expected,
            json!({ "text": typed }),
        );
        self.wait_for(cx, Duration::from_secs(5), |_, cx| {
            editor
                .read(cx)
                .review_bar_state(cx)
                .map(|state| state.count)
                == Some(1)
        })
        .await;

        let mut changed = Vec::new();
        let mut unchanged = |cx: &mut AsyncApp, writer: &str| {
            let text = self.editor_text(cx, &editor);
            if text != expected {
                changed.push(json!({ "writer": writer, "text": text }));
            }
        };

        cx.update(|cx| {
            spelling.update(cx, |spelling, cx| {
                spelling.correct(&misspelling, "Bottom", cx)
            })
        });
        unchanged(cx, "spelling correction");
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| {
                editor.replace_range(0, 1, "X", 0, window, cx)
            })
        })?;
        unchanged(cx, "range replacement");
        let token = expected.find("token").context("no token")?;
        self.select(cx, &editor, token, token + "token".len())?;
        self.press(cx, 'b', true).await?;
        self.flushed(cx).await;
        unchanged(cx, "bold shortcut");
        self.drafting_find_replace(cx, &editor, "token", "woven")
            .await?;
        unchanged(cx, "find bar replace all");
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| {
                editor.review_decide_at_caret(false, window, cx);
                editor.review_reject_all(cx);
                // The bar's Reject all, which rewrites the whole file.
                editor.review_reject_file(window, cx)
            })
        })?;
        self.flushed(cx).await;
        unchanged(cx, "rejecting the tracked change");
        self.drafting_import_replace(cx, file).await?;
        unchanged(cx, "importing over the file");
        steps.check(
            "drafting: the writers beside the keyboard change nothing",
            changed.is_empty(),
            json!({ "changed": changed }),
        );

        let disk = std::fs::read_to_string(file)?;
        steps.check(
            "drafting: an import set to Replace leaves the drafted file on disk",
            !disk.contains(IMPORTED),
            json!({ "disk": disk }),
        );

        let previewed = self.drafting_project_replace(cx, "token", "woven").await?;
        let text = self.editor_text(cx, &editor);
        let disk = std::fs::read_to_string(file)?;
        steps.check(
            "drafting: project replace passes over the drafted file",
            previewed == Some(0) && text == expected && !disk.contains("woven"),
            json!({ "previewed": previewed, "text": text, "disk": disk }),
        );

        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| editor.finish_draft(window, cx))
        })?;
        self.flushed(cx).await;

        // The same writers, unlocked.
        self.with_window(cx, |_, _, cx| {
            editor.update(cx, |editor, cx| editor.review_reject_all(cx))
        })?;
        self.flushed(cx).await;
        let rejected = self.editor_text(cx, &editor) == TEX;
        self.wait_for(cx, Duration::from_secs(10), {
            let spelling = spelling.clone();
            move |_, cx| {
                let found = spelling.read(cx).misspellings(cx);
                found.iter().any(|found| found.word == "Bottomm")
            }
        })
        .await;
        let misspelling = cx
            .update(|cx| spelling.read(cx).misspellings(cx))
            .into_iter()
            .find(|found| found.word == "Bottomm")
            .context("Bottomm is no longer marked")?;
        cx.update(|cx| {
            spelling.update(cx, |spelling, cx| {
                spelling.correct(&misspelling, "Bottom", cx)
            })
        });
        let corrected = self.editor_text(cx, &editor).contains("Bottom line.");
        let token = TEX.find("token").context("no token")?;
        self.select(cx, &editor, token, token + "token".len())?;
        self.press(cx, 'b', true).await?;
        self.flushed(cx).await;
        let bolded = self.editor_text(cx, &editor).contains("\\textbf{token}");
        self.drafting_find_replace(cx, &editor, "token", "woven")
            .await?;
        let replaced = self.editor_text(cx, &editor).contains("woven");
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| {
                editor.replace_range(0, 1, "X", 0, window, cx)
            })
        })?;
        let ranged = self.editor_text(cx, &editor).starts_with('X');
        steps.check(
            "drafting: after the end the same writers edit again",
            rejected && corrected && bolded && replaced && ranged,
            json!({
                "rejected": rejected, "corrected": corrected, "bolded": bolded,
                "found and replaced": replaced, "range": ranged,
            }),
        );

        let root = root.to_path_buf();
        self.with_window(cx, |_, _, cx| {
            store::store(cx).update(cx, |store, cx| store.stop(&root, cx))
        })?;
        self.wait_for(cx, Duration::from_secs(5), |_, cx| {
            editor.read(cx).review_bar_state(cx).is_none()
        })
        .await;
        self.flushed(cx).await;
        Ok(())
    }

    async fn drafting_find_replace(
        &self,
        cx: &mut AsyncApp,
        editor: &Entity<EditorPanel>,
        query: &str,
        replacement: &str,
    ) -> Result<()> {
        let bar = cx.update(|cx| editor.read(cx).find_bar().clone());
        self.with_window(cx, |_, window, cx| {
            bar.update(cx, |bar, cx| {
                bar.open(window, cx);
                bar.set_query(query, window, cx);
                bar.replacement_input().clone().update(cx, |input, cx| {
                    input.set_value(replacement.to_string(), window, cx)
                });
            })
        })?;
        self.wait_for(cx, Duration::from_secs(5), |_, cx| {
            !bar.read(cx).pending() && bar.read(cx).match_count() > 0
        })
        .await;
        self.with_window(cx, |_, window, cx| {
            bar.update(cx, |bar, cx| {
                bar.replace_all(window, cx);
                bar.close(window, cx);
            })
        })?;
        self.flushed(cx).await;
        Ok(())
    }

    /// Import a file of the drafted file's name onto it and answer Replace.
    async fn drafting_import_replace(&self, cx: &mut AsyncApp, file: &Path) -> Result<()> {
        let outside =
            std::env::temp_dir().join(format!("lattice-e2e-draft-{}", std::process::id()));
        std::fs::create_dir_all(&outside)?;
        let source = outside.join(file.file_name().context("a file name")?);
        std::fs::write(&source, IMPORTED)?;
        let sources = vec![source.to_string_lossy().into_owned()];
        let host = cx.update(import_conflict::install);
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.import_for_scenario(sources, "chapters".into(), window, cx)
            })
        })?;
        self.wait_for(cx, Duration::from_secs(5), |_, cx| {
            host.read(cx).asking().is_some()
        })
        .await;
        self.with_window(cx, |_, window, cx| {
            host.update(cx, |host, cx| {
                host.choose(NameConflict::Replace, window, cx)
            })
        })?;
        self.real_time(cx, Duration::from_secs(2), "the import runs")
            .await;
        std::fs::remove_dir_all(&outside).ok();
        Ok(())
    }

    async fn drafting_project_replace(
        &self,
        cx: &mut AsyncApp,
        query: &str,
        replacement: &str,
    ) -> Result<Option<u32>> {
        self.with_window(cx, |shell, window, cx| {
            window.focus(&shell.read(cx).focus_handle.clone(), cx);
            window.dispatch_action(Box::new(ReplaceInProject), cx)
        })?;
        self.flushed(cx).await;
        let replace = cx
            .update(|cx| self.shell.read(cx).project_replace().cloned())
            .ok_or_else(|| anyhow!("Replace in project did not open"))?;
        self.with_window(cx, |_, window, cx| {
            replace.update(cx, |replace, cx| {
                replace.fill(query, replacement, window, cx)
            })
        })?;
        self.wait_for(cx, Duration::from_secs(10), |_, cx| {
            replace.read(cx).previewed(cx).is_some()
        })
        .await;
        let previewed = cx.update(|cx| replace.read(cx).previewed(cx));
        cx.update(|cx| replace.update(cx, |replace, cx| replace.replace(cx)));
        self.real_time(cx, Duration::from_secs(2), "the replacement runs")
            .await;
        // Left up, the dialog would hold the keys the next writers send.
        self.press(cx, '\u{1b}', false).await?;
        let closed = self
            .wait_for(cx, Duration::from_secs(5), |shell, cx| {
                shell.read(cx).project_replace().is_none()
            })
            .await;
        ensure!(closed, "Replace in project stayed open");
        Ok(previewed)
    }
}
