//! The annotation roles of `foundations.css`: amber while a note is open,
//! the blue of `--glyph-tex` while the agent's proposal waits, the violet of
//! `--glyph-style` while its question does, green once accepted, and the
//! secondary text once resolved; every pin's figure in
//! `--annotation-contrast`. The palette carries the amber and its tint; the
//! glyph colours and the contrast are `theme.css`'s, the same in every tint.

use gpui::{Hsla, rgb};
use lattice_ui::{Appearance, palette::Palette};

use super::model::Status;

fn dark(palette: &Palette) -> bool {
    palette.appearance == Appearance::Dark
}

/// `--annotation-proposed-ink` (`--glyph-tex`).
pub fn proposed(palette: &Palette) -> Hsla {
    if dark(palette) {
        rgb(0x8fa5ff)
    } else {
        rgb(0x3b5bd6)
    }
    .into()
}

/// `--annotation-asked-ink` (`--glyph-style`).
pub fn asked(palette: &Palette) -> Hsla {
    if dark(palette) {
        rgb(0xbba3f2)
    } else {
        rgb(0x7a52c4)
    }
    .into()
}

/// `--annotation-pin-text` (`--annotation-contrast`).
pub fn pin_text(palette: &Palette) -> Hsla {
    if dark(palette) {
        rgb(0x1a1a1c)
    } else {
        rgb(0xffffff)
    }
    .into()
}

/// A pin's or chip's ink for `status` (`--annotation-pin-ink`).
pub fn ink(status: Status, palette: &Palette) -> Hsla {
    match status {
        Status::Proposed => proposed(palette),
        Status::Asked => asked(palette),
        Status::Accepted => palette.success,
        Status::Resolved => palette.text_secondary,
        Status::Open | Status::Rejected | Status::Failed => palette.annotation,
    }
}

/// How much of a lit mark's wash is its rule rather than its tint:
/// `comment-marks.css` mixes the rule 45% into the tint for the passage under
/// the pointer and the open card's.
const LIT_RULE_SHARE: f32 = 0.45;

/// The passage's mark in the source (`comment-marks.css`): its wash and the
/// rule along its bottom, in the note's colour.
#[derive(Clone, Copy)]
pub struct MarkColors {
    pub tint: Hsla,
    pub rule: Hsla,
}

impl MarkColors {
    /// The mark under the pointer, or with its card open: the wash takes the
    /// rule's 45% into its tint, as the Tauri app draws it, and the rule goes
    /// to full strength. Every alpha rises — a lit mark that faded would let
    /// the page's words show through it, so the passage and its words read as
    /// one unreadable overlap.
    pub fn lit(&self) -> Self {
        Self {
            tint: Hsla {
                a: self.tint.a * (1. - LIT_RULE_SHARE) + self.rule.a * LIT_RULE_SHARE,
                ..self.tint
            },
            rule: Hsla { a: 1., ..self.rule },
        }
    }
}

pub fn mark(status: Status, palette: &Palette) -> MarkColors {
    let (ink, tint) = match status {
        Status::Proposed => (proposed(palette), proposed(palette).opacity(0.10)),
        Status::Asked => (asked(palette), asked(palette).opacity(0.10)),
        _ => (palette.annotation, palette.annotation_highlight),
    };
    MarkColors {
        tint,
        rule: ink.opacity(0.70),
    }
}

/// `--annotation-highlight-edge`: the amber at 70%.
pub fn highlight_edge(palette: &Palette) -> Hsla {
    palette.annotation.opacity(0.70)
}

#[cfg(test)]
mod tests {
    use lattice_ui::palette::Tint;

    use super::*;

    /// A lit mark deepens its wash, as the Tauri app's `comment-marks.css`
    /// mixes the rule into it, and never fades it: a wash that lightened on
    /// hover left the page's words showing through the mark.
    #[test]
    fn a_lit_mark_deepens_its_wash() {
        let palette = Palette::new(Appearance::Light, Tint::Graphite, Default::default());
        for status in [
            Status::Open,
            Status::Proposed,
            Status::Asked,
            Status::Accepted,
            Status::Rejected,
            Status::Failed,
        ] {
            let rest = mark(status, &palette);
            let lit = rest.lit();
            // The Tauri app's `color-mix(rule 45%, tint)`: rule 70% of the ink,
            // the tint 14% amber or 10% blue and violet.
            let css = match status {
                Status::Proposed | Status::Asked => 0.370,
                _ => 0.392,
            };
            assert!(
                (lit.tint.a - css).abs() < 1e-3,
                "{status:?}: {}",
                lit.tint.a
            );
            assert!(lit.tint.a > rest.tint.a, "{status:?}: hover never fades");
            assert_eq!((lit.tint.h, lit.tint.s), (rest.tint.h, rest.tint.s));
            assert_eq!(lit.rule.a, 1., "{status:?}: the rule at full strength");
        }
    }
}
