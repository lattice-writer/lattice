//! Settings › Appearance's editor type groups, and what each one's
//! Restore defaults puts back.

use crate::Appearance;

/// One editor's type settings, as Settings › Appearance groups them: what
/// its Restore defaults resets, and all it resets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorTypeGroup {
    /// The source editor's face, size and line height.
    Source,
    /// The visual Markdown editor's face, size, line height and line width.
    Prose,
}

impl EditorTypeGroup {
    /// Copy this group's fields from `from` into `into`, every other field
    /// of `into` as it was.
    pub fn copy(self, from: &Appearance, into: &mut Appearance) {
        match self {
            EditorTypeGroup::Source => {
                into.source_font.clone_from(&from.source_font);
                into.editor_font_size = from.editor_font_size;
                into.source_line_height = from.source_line_height;
            }
            EditorTypeGroup::Prose => {
                into.prose_font.clone_from(&from.prose_font);
                into.prose_font_size = from.prose_font_size;
                into.prose_line_height = from.prose_line_height;
                into.prose_line_width = from.prose_line_width;
            }
        }
    }

    /// Put this group back to its defaults.
    pub fn reset(self, appearance: &mut Appearance) {
        self.copy(&Appearance::default(), appearance);
    }

    /// Whether this group holds its defaults, so there is nothing to restore.
    pub fn is_default(self, appearance: &Appearance) -> bool {
        let mut reset = appearance.clone();
        self.reset(&mut reset);
        reset == *appearance
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    #[test]
    fn restoring_a_type_group_resets_only_its_own_fields() {
        let chosen = Appearance {
            source_font: "Fira Code".into(),
            editor_font_size: 18.,
            source_line_height: 2.,
            prose_font: "ui-serif".into(),
            prose_font_size: 20.,
            prose_line_height: 2.2,
            prose_line_width: ProseLineWidth::Full,
            agent_font_size: 16.,
            interface_scale: 1.2,
            tint: Tint::Sage,
            ..Appearance::default()
        };
        let defaults = Appearance::default();

        let mut prose = chosen.clone();
        EditorTypeGroup::Prose.reset(&mut prose);
        assert_eq!(prose.prose_font, defaults.prose_font);
        assert_eq!(prose.prose_font_size, PROSE_FONT_SIZE);
        assert_eq!(prose.prose_line_height, PROSE_LINE_HEIGHT);
        assert_eq!(prose.prose_line_width, ProseLineWidth::Default);
        assert!(EditorTypeGroup::Prose.is_default(&prose));
        assert!(!EditorTypeGroup::Source.is_default(&prose));
        // The source editor's and everything else's choices stay.
        assert_eq!(
            (
                prose.source_font.as_str(),
                prose.editor_font_size,
                prose.source_line_height
            ),
            ("Fira Code", 18., 2.)
        );
        assert_eq!(
            (prose.agent_font_size, prose.interface_scale, prose.tint),
            (16., 1.2, Tint::Sage)
        );

        let mut source = chosen.clone();
        EditorTypeGroup::Source.reset(&mut source);
        assert!(EditorTypeGroup::Source.is_default(&source));
        assert_eq!(source.editor_font_size, EDITOR_FONT_SIZE);
        assert_eq!(source.source_line_height, SOURCE_LINE_HEIGHT);
        assert!(source.source_font.is_empty());
        assert_eq!(source.prose_line_width, ProseLineWidth::Full);
        assert_eq!(source.prose_font_size, 20.);

        // Undo copies the group back over whatever changed since.
        let mut later = source.clone();
        later.tint = Tint::Dusk;
        EditorTypeGroup::Source.copy(&chosen, &mut later);
        assert_eq!(later.editor_font_size, 18.);
        assert_eq!(later.source_font, "Fira Code");
        assert_eq!(later.tint, Tint::Dusk);
        assert!(EditorTypeGroup::Source.is_default(&defaults));
        assert!(EditorTypeGroup::Prose.is_default(&defaults));
    }
}
