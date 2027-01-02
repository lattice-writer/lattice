//! The writer's tracked changes in a Markdown file's visual editor: the same
//! hunks the source draws, sent with the text they stand in, and the card's
//! Accept and Reject decided here as the source's are.

use gpui::{Context, Entity};
use serde_json::{Value, json};

use super::EditorPanel;
use crate::history::review_mode::diff::Hunk;
use crate::structured::StructuredDocument;

/// What the page was last given. The version names one working-out of the
/// changes, so a card left up over an older one decides nothing.
#[derive(Default)]
pub(in crate::editor_panel) struct Shown {
    changes: Value,
    /// Original indices into `review_marks.hunks` for each entry in `changes`.
    indices: Vec<usize>,
    hash: u32,
    version: u64,
}

/// FNV-1a over UTF-16 units, as the page computes it (`textHash`).
fn text_hash(text: &str) -> u32 {
    text.encode_utf16().fold(0x811c_9dc5, |hash, unit| {
        (hash ^ u32::from(unit)).wrapping_mul(0x0100_0193)
    })
}

/// `hunks` of `text` against `base`, in the page's UTF-16 offsets.
fn page_changes(base: &str, text: &str, hunks: &[Hunk], authors: &[impl AsRef<str>]) -> Value {
    let (mut byte, mut unit) = (0, 0);
    let mut units = |to: usize| {
        unit += text[byte..to].encode_utf16().count();
        byte = to;
        unit
    };
    hunks
        .iter()
        .enumerate()
        .map(|(index, hunk)| {
            json!({
                "from": units(hunk.from),
                "to": units(hunk.to),
                "removed": hunk.removed(base),
                "added": hunk.added(text),
                "author": authors.get(index).map_or("", AsRef::as_ref),
            })
        })
        .collect()
}

impl EditorPanel {
    /// Give the visual editor the changes as now worked out (suppressing
    /// non-Agent local marks when Overleaf Review sync is active).
    pub(in crate::editor_panel) fn show_review_in_page(&mut self, cx: &mut Context<Self>) {
        let summary = self.overleaf_review.summary.as_ref();
        let overleaf_active = summary.is_some_and(|s| s.active);
        let auto_move = summary.is_some_and(|s| s.auto_move_agent_edits);
        let root = self.project_root(cx);
        let store = overleaf_active
            .then(|| crate::history::review_mode::store::try_store(cx))
            .flatten();
        let marks = &self.review_marks;
        let (changes, indices) = match &marks.base {
            Some(base) if !overleaf_active => (
                page_changes(base, &marks.text, &marks.hunks, &marks.names),
                (0..marks.hunks.len()).collect(),
            ),
            Some(base) if !auto_move => {
                let mut filtered_hunks = Vec::new();
                let mut filtered_names = Vec::new();
                let mut filtered_indices = Vec::new();
                for (index, hunk) in marks.hunks.iter().enumerate() {
                    let is_agent = store.as_ref().is_some_and(|st| {
                        st.read(cx)
                            .is_agent_hunk(&root, &self.relative, hunk.from, hunk.to)
                    });
                    if is_agent {
                        filtered_hunks.push(*hunk);
                        filtered_names.push(marks.names.get(index).cloned().unwrap_or_default());
                        filtered_indices.push(index);
                    }
                }
                (
                    page_changes(base, &marks.text, &filtered_hunks, &filtered_names),
                    filtered_indices,
                )
            }
            _ => (json!([]), Vec::new()),
        };
        let hash = text_hash(&marks.text);
        let page = &mut self.review_marks.page;
        if page.changes != changes || page.hash != hash || page.indices != indices {
            page.version += 1;
            page.changes = changes;
            page.indices = indices;
            page.hash = hash;
        }
        if let Some(document) = self.markdown_document().cloned() {
            self.forward_review_changes(&document, cx);
        }
    }

    /// Hand the changes last worked out to `document`, the visual editor.
    pub(in crate::editor_panel) fn forward_review_changes(
        &self,
        document: &Entity<StructuredDocument>,
        cx: &mut Context<Self>,
    ) {
        let page = &self.review_marks.page;
        let local = match page.changes.as_array() {
            Some(changes) if !changes.is_empty() => {
                json!({ "changes": changes, "version": page.version, "hash": page.hash })
            }
            _ => Value::Null,
        };
        document.update(cx, |document, cx| {
            document.set_markdown_local_changes(local, cx)
        });
    }

    /// The page's card: accept or reject the changes it numbered.
    pub(in crate::editor_panel) fn review_decide_from_page(
        &mut self,
        version: u64,
        indices: &[usize],
        accept: bool,
        cx: &mut Context<Self>,
    ) {
        if version != self.review_marks.page.version
            || self.review_marks.text != self.review_text(cx)
        {
            return;
        }
        let hunks: Option<Vec<Hunk>> = indices
            .iter()
            .map(|index| {
                let orig = self.review_marks.page.indices.get(*index).copied()?;
                self.review_marks.hunks.get(orig).copied()
            })
            .collect();
        let Some(hunks) =
            hunks.filter(|hunks| hunks.windows(2).all(|pair| pair[0].to <= pair[1].from))
        else {
            return;
        };
        self.review_decide_hunks(&hunks, accept, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::review_mode::diff::hunks;

    /// The ask marks each change where it is: the page counts UTF-16 units,
    /// so CJK and emoji before a change must not shift it.
    #[test]
    fn changes_are_sent_in_the_pages_offsets() {
        let base = "实验 😀 took one day.";
        let text = "实验 😀 took two days.";
        let found = hunks(base, text);
        let sent = page_changes(base, text, &found, &["AI Assistant", "You"]);
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut restored = units.clone();
        for change in sent.as_array().unwrap().iter().rev() {
            let at = |key: &str| change[key].as_u64().unwrap() as usize;
            assert_eq!(
                String::from_utf16(&units[at("from")..at("to")]).unwrap(),
                change["added"].as_str().unwrap()
            );
            restored.splice(
                at("from")..at("to"),
                change["removed"].as_str().unwrap().encode_utf16(),
            );
        }
        assert_eq!(String::from_utf16(&restored).unwrap(), base);
        assert_eq!(sent[0]["author"], "AI Assistant");
    }
}
