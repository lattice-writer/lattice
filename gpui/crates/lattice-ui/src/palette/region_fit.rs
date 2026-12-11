//! The writer's region colors laid over a palette (the interface config's
//! `colors`): each pick fitted so the text on it stays readable.

use gpui::Hsla;

use super::{Appearance, Palette, Srgb, hex, rgb_of};
use crate::regions::{Region, RegionPicks};

/// The contrast a region's own text keeps on a recolored surface (WCAG AA),
/// and the least a PDF ground keeps against the page it holds.
const READABLE: f64 = 4.5;
const PAGE_APART: f64 = 1.15;

impl Palette {
    /// This palette with the writer's region colors laid over it: each pick
    /// for this appearance, moved to the nearest color of its hue that the
    /// region's text reads on at 4.5:1 (`fit_contrast`), or for the PDF's
    /// ground, that still sets the page apart. Call it last, on a palette
    /// just built: it replaces what a theme or the window material gave.
    pub fn with_regions(mut self, picks: &RegionPicks) -> Self {
        self.regions = *picks;
        let text = rgb_of(self.text_srgb);
        // The text is dark in light, so a ground moves lighter, away from
        // a ground of the text's kind; the other way round in dark.
        let text_kind = match self.appearance {
            Appearance::Light => Appearance::Dark,
            Appearance::Dark => Appearance::Light,
        };
        let fitted = |region: Region| -> Option<Srgb> {
            let rgb = picks.get(region).for_appearance(self.appearance)?;
            Some(hex(crate::accent_fit::fit_contrast(
                rgb,
                &[text],
                READABLE,
                text_kind,
            )))
        };
        if let Some(color) = fitted(Region::Titlebar) {
            self.titlebar = color.hsla();
        }
        if let Some(color) = fitted(Region::Editor) {
            self.editor = color.hsla();
            self.editor_srgb = color;
        }
        if let Some(color) = fitted(Region::ProjectTree) {
            self.project_tree_srgb = color;
        }
        if let Some(color) = fitted(Region::Papers) {
            self.papers_srgb = color;
        }
        if let Some(color) = fitted(Region::Agent) {
            self.agent_srgb = color;
        }
        if let Some(rgb) = picks.get(Region::PdfGround).for_appearance(self.appearance) {
            let page = rgb_of(Srgb::from_hsla(self.pdf_page));
            let page_kind = if crate::accent_fit::contrast_ratio(page, 0xFFFFFF) < 3. {
                Appearance::Light
            } else {
                Appearance::Dark
            };
            let ground = crate::accent_fit::fit_contrast(rgb, &[page], PAGE_APART, page_kind);
            self.pdf_ground = hex(ground).hsla();
        }
        self
    }

    /// The Project tree's surface, Papers' and the Agent's.
    pub fn project_tree(&self) -> Hsla {
        self.project_tree_srgb.hsla()
    }

    pub fn papers(&self) -> Hsla {
        self.papers_srgb.hsla()
    }

    pub fn agent(&self) -> Hsla {
        self.agent_srgb.hsla()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Accent, Tint};

    fn picks(light: u32, dark: u32) -> RegionPicks {
        let mut picks = RegionPicks::default();
        for region in Region::ALL {
            picks.set(
                region,
                crate::Pick {
                    light: Some(light),
                    dark: Some(dark),
                },
            );
        }
        picks
    }

    /// LATT-151: a region color the writer picks is moved until the text on
    /// it reads, in both appearances, whatever they picked.
    #[test]
    fn a_region_color_is_fitted_so_its_text_stays_readable() {
        for appearance in [Appearance::Light, Appearance::Dark] {
            let plain = Palette::new(appearance, Tint::Graphite, Accent::Graphite);
            let text = rgb_of(plain.text_srgb);
            // The worst picks: the text's own color, and its opposite.
            for pick in [text, 0x000000, 0xFFFFFF, 0x808080] {
                let palette = plain.clone().with_regions(&picks(pick, pick));
                for ground in [
                    palette.project_tree_srgb,
                    palette.papers_srgb,
                    palette.agent_srgb,
                ] {
                    assert!(
                        crate::accent_fit::contrast_ratio(rgb_of(ground), text) >= 4.5 - 0.05,
                        "{appearance:?} pick {pick:06X} gave {:06X} on text {text:06X}",
                        rgb_of(ground)
                    );
                }
            }
        }
    }

    /// LATT-151: with no pick for an appearance, the theme's own colors stay.
    #[test]
    fn a_region_without_a_pick_for_the_appearance_keeps_the_themes_color() {
        let plain = Palette::new(Appearance::Dark, Tint::Graphite, Accent::Graphite);
        let mut only_light = RegionPicks::default();
        only_light.set(
            Region::ProjectTree,
            crate::Pick {
                light: Some(0xE3EEF9),
                dark: None,
            },
        );
        let palette = plain.clone().with_regions(&only_light);
        assert_eq!(palette.project_tree(), plain.project_tree());
        assert_eq!(palette.pdf_ground, plain.pdf_ground);
    }

    /// LATT-151: the PDF ground stays apart from the page it holds.
    #[test]
    fn a_pdf_ground_pick_keeps_the_page_apart() {
        for appearance in [Appearance::Light, Appearance::Dark] {
            let plain = Palette::new(appearance, Tint::Graphite, Accent::Graphite);
            let page = rgb_of(Srgb::from_hsla(plain.pdf_page));
            let same_as_page = picks(page, page);
            let palette = plain.with_regions(&same_as_page);
            let ground = rgb_of(Srgb::from_hsla(palette.pdf_ground));
            assert!(
                crate::accent_fit::contrast_ratio(ground, page) >= 1.15 - 0.01,
                "{appearance:?}: ground {ground:06X} on page {page:06X}"
            );
        }
    }
}
