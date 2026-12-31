//! Settings › Appearance's editor type for a visual editor's page.

use gpui::{Context, Subscription};
use serde_json::{Value, json};

use super::StructuredDocument;

#[cfg(any(target_os = "macos", test))]
mod caret_blink;

impl StructuredDocument {
    /// Settings › Appearance's editor type reaches a visual editor's page as
    /// it changes, as the Tauri app's root tokens do.
    pub(super) fn watch_editor_type(cx: &mut Context<Self>) -> Subscription {
        cx.observe_global::<crate::settings::AppSettings>(|this, cx| {
            let now = page_editor_type(&crate::settings::get(cx).appearance);
            if now != this.editor_type {
                this.editor_type = now.clone();
                this.post("doc:editor-type", now, cx);
            }
        })
    }

    /// `doc:open`'s `editorType`, for a visual editor's page.
    pub(super) fn open_editor_type(&mut self, payload: &mut Value, cx: &mut Context<Self>) {
        if self.kind.is_visual_editor() {
            self.editor_type = page_editor_type(&crate::settings::get(cx).appearance);
            payload["editorType"] = self.editor_type.clone();
        }
    }
}

/// The editor type a page gets: Settings › Appearance's, and on macOS the
/// system caret's blink (`caretBlink`), which the page's carets keep
/// (editor-type.ts). Elsewhere the page keeps its own (theme.css).
#[cfg(target_os = "macos")]
fn page_editor_type(appearance: &lattice_settings::Appearance) -> Value {
    let mut page = editor_type(appearance);
    let blink = caret_blink::system();
    page["caretBlink"] = json!({ "on": blink.on, "off": blink.off });
    page
}

#[cfg(not(target_os = "macos"))]
fn page_editor_type(appearance: &lattice_settings::Appearance) -> Value {
    editor_type(appearance)
}

/// The editors' type from Settings › Appearance as a visual editor's page
/// sets it on its root (`doc:open`'s `editorType`, `doc:editor-type`;
/// `gpui/islands/shared/editor-type.ts`): the Tauri app's `use-appearance.ts`
/// sets the same tokens from the same fields. A Markdown file's page draws
/// with the prose ones; a `.tex` file's Visual page with both. The visual
/// Markdown editor also takes Smart punctuation, Typewriter mode and Check
/// spelling (WebKit's underlines, `spellcheck` on its page) from here, and the
/// `.tex` page whether completion lists open while typing.
fn editor_type(appearance: &lattice_settings::Appearance) -> Value {
    use lattice_settings::Choice as _;
    json!({
        "editorFontSize": appearance.editor_font_size,
        "sourceFont": appearance.source_font,
        "sourceLineHeight": appearance.source_line_height,
        "proseFont": appearance.prose_font,
        "proseFontSize": appearance.prose_font_size,
        "proseLineHeight": appearance.prose_line_height,
        "proseLineWidth": appearance.prose_line_width.tag(),
        "smartTypography": appearance.smart_typography,
        "typewriter": appearance.typewriter_mode,
        "spellcheck": appearance.editor_spellcheck,
        "latexCompleteOnTyping": appearance.latex_complete_on_typing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_editor_type_carries_both_editors_settings_under_the_tauri_apps_names() {
        let appearance = lattice_settings::Appearance {
            editor_font_size: 16.,
            source_font: "Fira Code".into(),
            source_line_height: 1.8,
            prose_font: "ui-serif".into(),
            prose_font_size: 18.,
            prose_line_height: 2.,
            prose_line_width: lattice_settings::ProseLineWidth::Ch120,
            ..Default::default()
        };
        assert_eq!(
            editor_type(&appearance),
            json!({
                "editorFontSize": 16.,
                "sourceFont": "Fira Code",
                "sourceLineHeight": 1.8f32,
                "proseFont": "ui-serif",
                "proseFontSize": 18.,
                "proseLineHeight": 2.,
                "proseLineWidth": "120ch",
                "smartTypography": false,
                "typewriter": false,
                "spellcheck": true,
                "latexCompleteOnTyping": true,
            })
        );
        assert_eq!(
            editor_type(&Default::default())["proseLineWidth"],
            json!("full")
        );
    }
}
