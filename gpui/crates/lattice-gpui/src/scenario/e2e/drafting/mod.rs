#![cfg(target_os = "macos")]
//! Timed drafting (`editor_panel/draft_session.rs`,
//! `lattice_editor::draft`): the spec's one rule, that local input only adds
//! text at the writing point, through the keys and the input method calls a
//! person's typing makes. macOS only: the input method calls are AppKit's.

mod looks;
mod pages;
mod rule;
mod writers;

use std::path::Path;

use anyhow::Result;
use gpui::AsyncApp;
use serde_json::json;

use super::Steps;
use crate::{native, scenario::Run};

impl Run {
    pub(super) async fn drafting(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let chapter = root.join("chapters/intro.tex");
        let editor = self.open(cx, &chapter, Some(2))?;
        self.flushed(cx).await;
        let original = cx.update(|cx| editor.read(cx).text_and_caret(cx).0);
        let at = original.find('\n').map_or(original.len(), |end| end + 1);
        let (head, tail) = original.split_at(at);
        self.select(cx, &editor, at, at)?;
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| editor.start_draft(25, window, cx))
        })?;
        self.flushed(cx).await;
        let front = self.foreground(cx, "drafting").await?;
        let written = |cx: &mut AsyncApp| {
            let text = self.editor_text(cx, &editor);
            text.strip_prefix(head)
                .and_then(|rest| rest.strip_suffix(tail))
                .map(str::to_string)
        };

        self.type_text(cx, "ab").await?;
        for (key, command) in [('\u{8}', false), ('z', true), ('x', true)] {
            self.press(cx, key, command).await?;
        }
        self.select(cx, &editor, 0, 3)?;
        self.type_text(cx, "c").await?;
        self.flushed(cx).await;
        let typed = written(cx);
        steps.check(
            "drafting: keys only add text at the writing point",
            typed.as_deref() == Some("abc"),
            json!({ "written": typed, "text": self.editor_text(cx, &editor) }),
        );

        native::set_marked(self.native(cx)?, "nihao")?;
        self.flushed(cx).await;
        let composing = written(cx);
        native::set_marked(self.native(cx)?, "nih")?;
        self.flushed(cx).await;
        let (marked, range) = native::compose(self.native(cx)?, "nihao", "你好")?;
        self.flushed(cx).await;
        let composed = written(cx);
        steps.check(
            "drafting: a composition can be edited and commits at the writing point",
            composing.as_deref() == Some("abcnihao") && composed.as_deref() == Some("abc你好"),
            json!({ "composing": composing, "composed": composed, "marked": marked, "range": range }),
        );

        native::insert_replacing(self.native(cx)?, "X", 0, 3)?;
        self.flushed(cx).await;
        let replaced = written(cx);
        steps.check(
            "drafting: a replacement of written text is refused",
            replaced.as_deref() == Some("abc你好"),
            json!({ "written": replaced }),
        );

        let said = self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| editor.finish_draft(window, cx))
        })?;
        self.flushed(cx).await;
        self.press(cx, 'z', true).await?;
        self.flushed(cx).await;
        let after = self.editor_text(cx, &editor);
        let kept = after
            .strip_prefix(head)
            .and_then(|rest| rest.strip_suffix(tail));
        steps.check(
            "drafting: the end unlocks, and undo takes back drafted text first",
            said.as_deref() == Some("abc你好")
                && kept.is_some_and(|kept| kept != "abc你好" && "abc你好".starts_with(kept)),
            json!({ "written": said, "after_undo": after }),
        );
        self.drafting_rule(cx, steps, &editor).await?;
        self.drafting_vim_and_drag(cx, steps, &editor).await?;
        self.drafting_looks(cx, steps, &editor).await?;
        self.drafting_time_up(cx, steps, &editor).await?;
        self.drafting_writers(cx, steps, root).await?;
        self.drafting_pages(cx, steps, root).await?;
        drop(front);
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| {
                let len = editor.text_and_caret(cx).0.len();
                editor.replace_range(0, len, &original, 0, window, cx)
            })
        })?;
        Ok(())
    }
}

/// This file's registration as the e2e module `drafting` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 114,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-editor/src/draft.rs",
        "gpui/crates/lattice-gpui/src/editor_panel/draft_session.rs",
        "gpui/crates/lattice-gpui/src/editor_panel/draft_session",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.drafting(cx, steps, &fixture.root)),
};
