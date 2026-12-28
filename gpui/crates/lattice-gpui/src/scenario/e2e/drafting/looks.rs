//! Vim and a dragged selection during a draft, and the draft's views saved
//! for a look review (`LATTICE_E2E_SHOTS`).

use std::time::Duration;

use anyhow::{Context as _, Result};
use editor::ToOffset as _;
use gpui::{AsyncApp, Entity, point, px};
use lattice_settings::{InterfaceLanguage, ThemePreference};
use serde_json::json;

use super::super::Steps;
use crate::{editor_panel::EditorPanel, native, scenario::Run};

impl Run {
    pub(super) async fn drafting_vim_and_drag(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        editor: &Entity<EditorPanel>,
    ) -> Result<()> {
        let original = cx.update(|cx| editor.read(cx).text_and_caret(cx).0);
        let at = original.find('\n').map_or(original.len(), |end| end + 1);
        self.select(cx, editor, at, at)?;
        cx.update(|cx| crate::app::set_vim_mode(true, cx));
        self.flushed(cx).await;
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| editor.start_draft(5, window, cx))
        })?;
        self.real_time(cx, Duration::from_millis(400), "Vim enters insert mode")
            .await;
        self.type_text(cx, "vimtext").await?;
        self.press(cx, '\u{1b}', false).await?;
        self.type_text(cx, "kxddpu:%s/a/b/\r").await?;
        let read = self.editor_text(cx, editor);
        // Back to insert mode from the line above: writing goes on where it was.
        self.type_text(cx, "ki").await?;
        self.flushed(cx).await;
        let caret = cx.update(|cx| editor.read(cx).text_and_caret(cx).1);
        self.type_text(cx, "more").await?;
        self.flushed(cx).await;
        let after = self.editor_text(cx, editor);
        let mut expected = original.clone();
        expected.insert_str(at, "vimtext");
        let kept = read == expected;
        expected.insert_str(at + "vimtext".len(), "more");
        steps.check(
            "drafting: Vim's commands change nothing and i returns to the writing point",
            kept && caret == at + "vimtext".len() && after == expected,
            json!({ "after_commands": read, "caret_on_insert": caret, "after_insert": after }),
        );
        cx.update(|cx| crate::app::set_vim_mode(false, cx));
        self.flushed(cx).await;

        let lattice = cx.update(|cx| editor.read(cx).lattice_editor().clone());
        let (from, _) = self.text_point(cx, editor, &lattice, "vimtext", 0).await?;
        self.select(cx, editor, from, from + "vimtext".len())?;
        self.flushed(cx).await;
        let (_, grab) = self.text_point(cx, editor, &lattice, "vimtext", 2).await?;
        let grab = grab.center();
        let drop = point(grab.x, grab.y + px(60.));
        let native = self.native(cx)?;
        native::send_mouse(native, native::Mouse::Down, grab)?;
        self.real_time(cx, Duration::from_millis(400), "a press held to drag")
            .await;
        let held = cx.update(|cx| {
            let zed = editor.read(cx).editor().read(cx);
            let text = zed.buffer().read(cx).snapshot(cx);
            let selection = zed.selections.newest_anchor();
            selection.end.to_offset(&text).0 - selection.start.to_offset(&text).0
        });
        steps.check(
            "drafting: a press on selected text keeps it selected",
            held == "vimtext".len(),
            json!({ "selected": held }),
        );
        native::send_mouse(native, native::Mouse::Dragged, drop)?;
        self.flushed(cx).await;
        native::send_mouse(native, native::Mouse::Up, drop)?;
        self.flushed(cx).await;
        let dragged = self.editor_text(cx, editor);
        steps.check(
            "drafting: dragging selected text moves nothing",
            dragged == expected,
            json!({ "text": dragged }),
        );
        // A drag begun at once from inside a selection selects from the press.
        self.select(cx, editor, from, from + "vimtext".len())?;
        self.real_time(cx, Duration::from_millis(600), "not a double click")
            .await;
        let mut edges = Vec::new();
        for index in [2, 5] {
            let (_, at) = self
                .text_point(cx, editor, &lattice, "vimtext", index)
                .await?;
            edges.push(point(at.origin.x + px(1.), at.center().y));
        }
        native::send_mouse(native, native::Mouse::Down, edges[0])?;
        native::send_mouse(native, native::Mouse::Dragged, edges[1])?;
        native::send_mouse(native, native::Mouse::Up, edges[1])?;
        self.flushed(cx).await;
        let picked = cx.update(|cx| {
            let zed = editor.read(cx).editor().read(cx);
            let text = zed.buffer().read(cx).snapshot(cx);
            let selection = zed.selections.newest_anchor();
            selection.start.to_offset(&text).0..selection.end.to_offset(&text).0
        });
        steps.check(
            "drafting: a quick drag from selected text selects anew",
            picked == (from + 2..from + 5) && self.editor_text(cx, editor) == expected,
            json!({ "selected": [picked.start, picked.end] }),
        );
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| editor.finish_draft(window, cx))
        })?;
        self.flushed(cx).await;
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| {
                let len = editor.text_and_caret(cx).0.len();
                editor.replace_range(0, len, &original, 0, window, cx)
            })
        })?;
        self.flushed(cx).await;
        Ok(())
    }

    /// The start card's Return and a refused key's notice; with the views
    /// saved in Chinese, light and dark.
    pub(super) async fn drafting_looks(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        editor: &Entity<EditorPanel>,
    ) -> Result<()> {
        let before = cx.update(|cx| crate::settings::get(cx).clone());
        let original = cx.update(|cx| editor.read(cx).text_and_caret(cx).0);
        let at = original.find('\n').map_or(original.len(), |end| end + 1);
        for (theme, name) in [
            (ThemePreference::Light, "light"),
            (ThemePreference::Dark, "dark"),
        ] {
            cx.update(|cx| {
                crate::settings::update(cx, |settings| {
                    settings.theme_preference = theme;
                    settings.appearance.interface_language = InterfaceLanguage::ZhCn;
                })
            });
            self.select(cx, editor, at, at)?;
            self.with_window(cx, |_, window, cx| {
                editor.update(cx, |editor, cx| editor.open_draft_card(window, cx))
            })?;
            self.adapter_shot(cx, &format!("start-{name}")).await;
            self.press(cx, '\r', false).await?;
            self.flushed(cx).await;
            let started = cx.update(|cx| editor.read(cx).drafting(cx));
            steps.check(
                "drafting: the start card starts a session with Return",
                started,
                json!({ "theme": name }),
            );
            native::compose(self.native(cx)?, "xianzai", "现在开始写 two words")
                .context("composing")?;
            self.adapter_shot(cx, &format!("pill-{name}")).await;
            self.press(cx, '\u{8}', false).await?;
            self.flushed(cx).await;
            let refusing = cx.update(|cx| editor.read(cx).draft_is_refusing());
            steps.check(
                "drafting: a blocked key says why in the status bar",
                refusing,
                json!({ "theme": name }),
            );
            cx.update(|cx| editor.update(cx, |editor, _| editor.hold_draft_notice()));
            self.adapter_shot(cx, &format!("refused-{name}")).await;
            self.with_window(cx, |_, window, cx| {
                editor.update(cx, |editor, cx| editor.confirm_end(true, window, cx))
            })?;
            self.adapter_shot(cx, &format!("confirm-{name}")).await;
            self.with_window(cx, |_, window, cx| {
                editor.update(cx, |editor, cx| editor.finish_draft(window, cx))
            })?;
            self.adapter_shot(cx, &format!("end-{name}")).await;
            self.with_window(cx, |_, window, cx| {
                editor.update(cx, |editor, cx| {
                    let len = editor.text_and_caret(cx).0.len();
                    editor.replace_range(0, len, &original, 0, window, cx)
                })
            })?;
            self.flushed(cx).await;
        }
        cx.update(|cx| crate::settings::update(cx, |settings| *settings = before.clone()));
        Ok(())
    }
}
