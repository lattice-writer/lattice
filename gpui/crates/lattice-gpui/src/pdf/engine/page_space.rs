use pdfium_render::prelude::*;

/// How a page's user space (PDF points, y up, `/Rotate` not applied) maps
/// onto the page as shown: points from its top-left corner, y down, turned
/// by `/Rotate` and cut to its crop box, as PDFium draws it.
#[derive(Clone, Copy)]
pub(super) struct PageSpace {
    left: f32,
    bottom: f32,
    right: f32,
    top: f32,
    quarter_turns: u8,
}

impl PageSpace {
    pub(super) fn of(page: &PdfPage) -> Self {
        let (left, bottom, right, top) = match page.boundaries().bounding() {
            Ok(bounds) => (
                bounds.bounds.left().value,
                bounds.bounds.bottom().value,
                bounds.bounds.right().value,
                bounds.bounds.top().value,
            ),
            Err(_) => (0., 0., page.width().value, page.height().value),
        };
        let quarter_turns = match page.rotation() {
            Ok(PdfPageRenderRotation::Degrees90) => 1,
            Ok(PdfPageRenderRotation::Degrees180) => 2,
            Ok(PdfPageRenderRotation::Degrees270) => 3,
            _ => 0,
        };
        Self {
            left,
            bottom,
            right,
            top,
            quarter_turns,
        }
    }

    /// `(x, y)` in user space, on the page as shown. `/Rotate` turns the
    /// page clockwise.
    pub(super) fn to_view(self, x: f32, y: f32) -> (f32, f32) {
        match self.quarter_turns {
            1 => (y - self.bottom, x - self.left),
            2 => (self.right - x, y - self.bottom),
            3 => (self.top - y, self.right - x),
            _ => (x - self.left, self.top - y),
        }
    }

    /// A destination's point, either coordinate of which may be left open,
    /// on the page as shown: an open coordinate stays open on the axis it
    /// lands on.
    pub(super) fn point_to_view(
        self,
        x: Option<f32>,
        y: Option<f32>,
    ) -> (Option<f32>, Option<f32>) {
        let (u, v) = self.to_view(x.unwrap_or(self.left), y.unwrap_or(self.top));
        let (has_u, has_v) = if self.quarter_turns % 2 == 1 {
            (y.is_some(), x.is_some())
        } else {
            (x.is_some(), y.is_some())
        };
        (has_u.then_some(u), has_v.then_some(v))
    }
}

#[cfg(test)]
mod tests {
    use super::PageSpace;

    // A Letter page whose crop box starts at (10, 20), as `/CropBox
    // [10 20 622 812]` names it.
    fn letter(quarter_turns: u8) -> PageSpace {
        PageSpace {
            left: 10.,
            bottom: 20.,
            right: 622.,
            top: 812.,
            quarter_turns,
        }
    }

    #[test]
    fn an_unturned_page_measures_from_its_crop_box_top_left() {
        assert_eq!(letter(0).to_view(10., 812.), (0., 0.));
        assert_eq!(letter(0).to_view(622., 20.), (612., 792.));
    }

    // PDF 32000-1 §7.7.3.3: `/Rotate` turns the page clockwise when shown.
    #[test]
    fn a_quarter_turn_puts_the_top_left_corner_at_the_top_right() {
        let page = letter(1);
        // Shown 792 wide and 612 tall.
        assert_eq!(page.to_view(10., 812.), (792., 0.));
        assert_eq!(page.to_view(10., 20.), (0., 0.));
        assert_eq!(page.to_view(622., 20.), (0., 612.));
    }

    #[test]
    fn half_and_three_quarter_turns_move_the_top_left_corner_round() {
        assert_eq!(letter(2).to_view(10., 812.), (612., 792.));
        assert_eq!(letter(3).to_view(10., 812.), (0., 612.));
    }

    #[test]
    fn a_destinations_open_coordinate_follows_its_axis_round_a_turn() {
        // A `/FitH 812` destination names only the top: on a quarter-turned
        // page that is a place across the page, with the height left open.
        assert_eq!(
            letter(1).point_to_view(None, Some(812.)),
            (Some(792.), None)
        );
        assert_eq!(letter(0).point_to_view(None, Some(812.)), (None, Some(0.)));
    }
}
