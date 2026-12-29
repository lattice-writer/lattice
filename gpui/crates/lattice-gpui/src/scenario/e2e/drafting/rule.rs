//! The spec's rule, checked after every step of a fixed-seed mix: local input
//! only adds text at the writing point, so the text before and after it
//! changes only as collaborators and the Agent change it.

use std::fmt::Write as _;

use anyhow::{Context as _, Result};
use gpui::{AsyncApp, ClipboardItem, Entity};
use serde_json::json;

use super::super::Steps;
use crate::{editor_panel::EditorPanel, native, scenario::Run};

const SEED: u64 = 0x4c41_5454_1003;
const CASES: usize = 240;

struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        // xorshift64
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound.max(1) as u64) as usize
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }
}

/// What the file should read, and where the next text goes.
struct Model {
    text: String,
    point: usize,
}

impl Model {
    fn write(&mut self, text: &str) {
        self.text.insert_str(self.point, text);
        self.point += text.len();
    }

    fn newline(&mut self) {
        let start = self.text[..self.point].rfind('\n').map_or(0, |end| end + 1);
        let indent: String = self.text[start..self.point]
            .chars()
            .take_while(|c| matches!(c, ' ' | '\t'))
            .collect();
        self.write(&format!("\n{indent}"));
    }

    fn boundary(&self, random: &mut Random) -> usize {
        let mut at = random.below(self.text.len() + 1);
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        at
    }
}

impl Run {
    pub(super) async fn drafting_rule(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        editor: &Entity<EditorPanel>,
    ) -> Result<()> {
        let original = cx.update(|cx| editor.read(cx).text_and_caret(cx).0);
        let at = original.find('\n').map_or(original.len(), |end| end + 1);
        self.select(cx, editor, at, at)?;
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| editor.start_draft(0, window, cx))
        })?;
        self.flushed(cx).await;
        let mut model = Model {
            text: original.clone(),
            point: at,
        };
        let mut random = Random(SEED);
        let mut done = [0usize; 7];
        let mut log = String::new();
        let mut broke = None;
        for case in 0..CASES {
            let kind = random.below(7);
            done[kind] += 1;
            let what = self
                .drafting_step(cx, editor, &mut model, &mut random, kind)
                .await?;
            self.flushed(cx).await;
            writeln!(log, "{case} {what}")?;
            let text = self.editor_text(cx, editor);
            let point = cx.update(|cx| {
                let gate = editor.read(cx).lattice_editor().read(cx).draft().cloned();
                gate.map(|gate| gate.read(cx).point(cx))
            });
            if text != model.text || point != Some(model.point) {
                broke = Some(json!({
                    "case": case, "step": what, "expected": model.text, "found": text,
                    "expected_point": model.point, "found_point": point,
                }));
                break;
            }
        }
        steps.check(
            "drafting: a random mix only ever adds text at the writing point",
            broke.is_none() && done.iter().all(|count| *count > 0),
            json!({
                "seed": SEED, "cases": CASES,
                "typed, composed, Enter, pasted, blocked keys, selected, outside edits": done,
                "broke": broke,
                "last steps": log.lines().rev().take(5).collect::<Vec<_>>(),
            }),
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

    async fn drafting_step(
        &self,
        cx: &mut AsyncApp,
        editor: &Entity<EditorPanel>,
        model: &mut Model,
        random: &mut Random,
        kind: usize,
    ) -> Result<String> {
        const TYPED: &[&str] = &["a", "b", " ", ".", "{", "}", "[", "(", "$", "\\", "%", "\""];
        const PASTED: &[&str] = &["pasted", "  indented", "two\r\nlines", "中文。", "\\item x"];
        const COMPOSED: &[(&str, &str)] = &[("nihao", "你好"), ("shijie", "世界")];
        const BLOCKED: &[(char, bool, &str)] = &[
            ('\u{8}', false, "backspace"),
            ('\u{8}', true, "delete to line start"),
            ('x', true, "cut"),
            ('z', true, "undo"),
            ('\t', false, "tab"),
        ];
        Ok(match kind {
            0 => {
                let text = random.pick(TYPED);
                self.type_text(cx, text).await?;
                model.write(text);
                format!("type {text:?}")
            }
            1 => {
                let (keys, word) = COMPOSED[random.below(COMPOSED.len())];
                native::set_marked(self.native(cx)?, &keys[..2])?;
                self.flushed(cx).await;
                native::compose(self.native(cx)?, keys, word)?;
                model.write(word);
                format!("compose {word}")
            }
            2 => {
                if self.completion_menu_open(cx, editor) {
                    self.accept(cx, editor, model, '\r').await?
                } else {
                    self.press(cx, '\r', false).await?;
                    model.newline();
                    "Enter".to_string()
                }
            }
            3 => {
                let text = random.pick(PASTED);
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text.into())));
                self.press(cx, 'v', true).await?;
                model.write(&text.replace("\r\n", "\n"));
                format!("paste {text:?}")
            }
            4 => {
                let (key, command, name) = BLOCKED[random.below(BLOCKED.len())];
                if key == '\t' && self.completion_menu_open(cx, editor) {
                    self.accept(cx, editor, model, key).await?
                } else {
                    self.press(cx, key, command).await?;
                    name.to_string()
                }
            }
            5 => {
                let (a, b) = (model.boundary(random), model.boundary(random));
                self.select(cx, editor, a.min(b), a.max(b))?;
                format!("select {}..{}", a.min(b), a.max(b))
            }
            _ => self.outside_edit(cx, editor, model, random)?,
        })
    }

    fn completion_menu_open(&self, cx: &mut AsyncApp, editor: &Entity<EditorPanel>) -> bool {
        cx.update(|cx| {
            let lattice = editor.read(cx).lattice_editor().read(cx);
            lattice.editor().read(cx).has_visible_completions_menu()
        })
    }

    /// Accept from the open menu: whatever it adds goes at the writing point,
    /// so only that much is taken from what the file now reads.
    async fn accept(
        &self,
        cx: &mut AsyncApp,
        editor: &Entity<EditorPanel>,
        model: &mut Model,
        key: char,
    ) -> Result<String> {
        self.press(cx, key, false).await?;
        self.flushed(cx).await;
        let text = self.editor_text(cx, editor);
        let added = text
            .len()
            .checked_sub(model.text.len())
            .and_then(|added| text.get(model.point..model.point + added))
            .unwrap_or_default()
            .to_string();
        model.write(&added);
        Ok(format!("accept {added:?}"))
    }

    /// A collaborator's or the Agent's edit: written into the buffer itself.
    fn outside_edit(
        &self,
        cx: &mut AsyncApp,
        editor: &Entity<EditorPanel>,
        model: &mut Model,
        random: &mut Random,
    ) -> Result<String> {
        let (from, to) = {
            let (a, b) = (model.boundary(random), model.boundary(random));
            let (mut from, mut to) = (a.min(b), a.max(b).min(a.min(b) + 12));
            while !model.text.is_char_boundary(to) {
                to -= 1;
            }
            // A removal stays on one side of the writing point.
            if from < model.point && to > model.point {
                to = model.point;
            }
            if random.below(2) == 0 {
                from = to;
            }
            (from, to)
        };
        let text = random.pick(&["", "远", "R ", "\n"]);
        let gate = cx
            .update(|cx| editor.read(cx).lattice_editor().read(cx).draft().cloned())
            .context("no draft is running")?;
        cx.update(|cx| {
            let buffer = gate.read(cx).buffer().clone();
            buffer.update(cx, |buffer, cx| buffer.edit([(from..to, text)], None, cx));
        });
        model.text.replace_range(from..to, text);
        // The point belongs to the character after it: what lands on it goes
        // before it.
        if to <= model.point {
            model.point = model.point - (to - from) + text.len();
        }
        Ok(format!("outside edit {from}..{to} {text:?}"))
    }
}
